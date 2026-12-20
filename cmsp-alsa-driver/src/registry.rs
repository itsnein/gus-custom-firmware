use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use mdns_sd::{ServiceDaemon, ServiceEvent};
use tracing::{debug, info, warn};

use crate::config::DriverConfig;
use crate::protocol::{
    CMSP_DEFAULT_PORT, CapabilitiesQueryMsg, CmspFormat, DacInfo, ReceiverMessage, encode_ndjson,
    parse_receiver_line,
};

pub const CMSP_SERVICE_TYPE: &str = "_celmusper-transport._tcp.local.";

/// Virtual ALSA card range 24..39 — intentionally disjoint from physical cards (0..23) and
/// `oaat-alsa-driver` (100..115) so both shims can be loaded simultaneously in `LD_PRELOAD`.
pub const VIRTUAL_CARD_BASE: i32 = 24;
pub const MAX_VIRTUAL_CARDS: i32 = 16;

const HEALTH_POLL_INTERVAL: Duration = Duration::from_secs(10);
const HEALTH_PROBE_TIMEOUT: Duration = Duration::from_millis(400);
const MDNS_VERIFY_TIMEOUT: Duration = Duration::from_secs(3);
const OFFLINE_FAILURE_THRESHOLD: u8 = 2;

#[derive(Debug, Clone)]
pub struct VirtualCmspCard {
    pub card_num: i32,
    pub card_id: String,
    pub card_name: String,
    pub long_name: String,
    pub addr: SocketAddr,
    pub device_uuid: Option<String>,
    pub mdns_fullname: Option<String>,
    pub dac_card_index: u8,
    pub supported_formats: Vec<CmspFormat>,
    pub pcm_max_rate: u32,
    pub dsd_max_rate: Option<u32>, // 64, 128, 256, 512
    pub channels_max: u8,
    pub probed: bool,
    pub online: bool,
    pub consecutive_failures: u8,
    pub is_static: bool,
}

impl VirtualCmspCard {
    pub fn default_formats() -> Vec<CmspFormat> {
        vec![
            CmspFormat::PcmS16Le,
            CmspFormat::PcmS24_3Le,
            CmspFormat::PcmS32Le,
            CmspFormat::DsdU32Be,
        ]
    }
}

pub struct CmspRegistry {
    cfg: DriverConfig,
    local_ips: HashSet<Ipv4Addr>,
    cards: Mutex<Vec<VirtualCmspCard>>,
    active_streams: Mutex<HashMap<SocketAddr, usize>>,
    poll_tick: AtomicU64,
    _daemon: Option<ServiceDaemon>,
}

static REGISTRY: OnceLock<CmspRegistry> = OnceLock::new();

pub fn registry() -> &'static CmspRegistry {
    REGISTRY.get_or_init(|| {
        crate::init_logging();
        let cfg = DriverConfig::load();
        let reg = CmspRegistry::new_unstarted(cfg);
        reg
    });
    // Ensure background discovery + health monitor threads start once after OnceLock finishes init
    static THREADS_STARTED: OnceLock<()> = OnceLock::new();
    THREADS_STARTED.get_or_init(|| {
        spawn_background_threads();
    });
    REGISTRY.get().unwrap()
}

fn collect_local_ipv4s() -> HashSet<Ipv4Addr> {
    let mut set = HashSet::new();
    set.insert(Ipv4Addr::LOCALHOST);
    #[cfg(unix)]
    unsafe {
        let mut ifap: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut ifap) == 0 && !ifap.is_null() {
            let mut cur = ifap;
            while !cur.is_null() {
                let ifa = &*cur;
                if !ifa.ifa_addr.is_null() && (*ifa.ifa_addr).sa_family as i32 == libc::AF_INET {
                    let sin = &*(ifa.ifa_addr as *const libc::sockaddr_in);
                    let ip = Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr));
                    set.insert(ip);
                }
                cur = ifa.ifa_next;
            }
            libc::freeifaddrs(ifap);
        }
    }
    set
}

fn sanitize_card_id(prefix: &str, raw: &str, existing: &[VirtualCmspCard]) -> String {
    let mut clean: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .take(15usize.saturating_sub(prefix.len()))
        .collect();
    if clean.is_empty() {
        clean = "DAC".to_string();
    }
    let base = format!("{prefix}{clean}");
    if !existing.iter().any(|c| c.card_id == base) {
        return base;
    }
    for idx in 2..=9 {
        let trunc: String = base.chars().take(14).collect();
        let cand = format!("{trunc}{idx}");
        if !existing.iter().any(|c| c.card_id == cand) {
            return cand;
        }
    }
    format!("{prefix}{}", existing.len() + 1)
}

/// Performs a lightweight non-exclusive CMSP v2 TCP `capabilities_query` probe.
pub fn probe_endpoint_capabilities(
    addr: SocketAddr,
    preferred_card_index: Option<u8>,
    timeout: Duration,
) -> Result<DacInfo, String> {
    let mut stream = TcpStream::connect_timeout(&addr, timeout)
        .map_err(|e| format!("TCP connect {addr}: {e}"))?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));

    let req = encode_ndjson(&CapabilitiesQueryMsg::new())?;
    stream
        .write_all(&req)
        .map_err(|e| format!("send capabilities_query to {addr}: {e}"))?;

    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    let n = reader
        .read_line(&mut line)
        .map_err(|e| format!("read capabilities_query reply from {addr}: {e}"))?;
    if n == 0 {
        return Err(format!("EOF waiting for capabilities_query reply from {addr}"));
    }
    match parse_receiver_line(line.trim())? {
        ReceiverMessage::HelloAck(ack) => {
            if let Some(pref) = preferred_card_index
                && let Some(d) = ack.dacs.iter().find(|d| d.card_index == pref)
            {
                return Ok(d.clone());
            }
            ack.dacs
                .into_iter()
                .next()
                .ok_or_else(|| format!("{addr} reported 0 DACs in hello_ack"))
        }
        ReceiverMessage::Error(e) => Err(format!("CMSP error {}: {}", e.code, e.detail)),
        other => Err(format!("unexpected probe reply from {addr}: {other:?}")),
    }
}

fn tcp_reachable(addr: SocketAddr, timeout: Duration) -> bool {
    TcpStream::connect_timeout(&addr, timeout).is_ok()
}

pub(crate) fn apply_dac_info(card: &mut VirtualCmspCard, dac: &DacInfo) {
    card.dac_card_index = dac.card_index;
    card.channels_max = dac.channels_max.max(2);

    let mut formats = Vec::new();
    let mut max_pcm: u32 = 0;
    let mut max_dsd_mul: Option<u32> = None;

    for alt in &dac.altsets {
        if let Some(fmt) = CmspFormat::parse(&alt.format) {
            if !formats.contains(&fmt) {
                formats.push(fmt);
            }
            if fmt.is_dsd() {
                let bits = fmt.dsd_container_bits().unwrap_or(32);
                let top = alt.rates.iter().copied().max().unwrap_or(alt.max_rate);
                let raw_bps = if top >= 2_000_000 {
                    top
                } else {
                    top.saturating_mul(bits)
                };
                let mul = raw_bps / 44_100;
                if mul >= 64 {
                    max_dsd_mul = Some(max_dsd_mul.map_or(mul, |cur| cur.max(mul)));
                }
            } else {
                let top = alt.rates.iter().copied().max().unwrap_or(alt.max_rate);
                max_pcm = max_pcm.max(top);
            }
        }
    }

    if !formats.is_empty() {
        card.supported_formats = formats;
    }
    if max_pcm > 0 {
        card.pcm_max_rate = max_pcm;
    }
    card.dsd_max_rate = max_dsd_mul;
    card.probed = true;
}

fn spawn_background_threads() {
    let reg = REGISTRY.get().unwrap();

    if let Some(ref d) = reg._daemon {
        match d.browse(CMSP_SERVICE_TYPE) {
            Ok(receiver) => {
                std::thread::Builder::new()
                    .name("cmsp-mdns-browser".into())
                    .spawn(move || {
                        info!(service = CMSP_SERVICE_TYPE, "CMSP mDNS browser thread started");
                        while let Ok(event) = receiver.recv() {
                            registry().handle_mdns_event(event);
                        }
                    })
                    .ok();
            }
            Err(e) => {
                warn!(error = %e, "failed to browse {CMSP_SERVICE_TYPE}");
            }
        }
    }

    // Background presence monitor: automatically hides offline/powered-off endpoints
    // and brings them back online (preserving the same ALSA card_id) when they return.
    std::thread::Builder::new()
        .name("cmsp-health-monitor".into())
        .spawn(move || {
            loop {
                std::thread::sleep(HEALTH_POLL_INTERVAL);
                registry().poll_health_once();
            }
        })
        .ok();
}

impl CmspRegistry {
    pub fn new_unstarted(cfg: DriverConfig) -> Self {
        let local_ips = collect_local_ipv4s();
        let mut initial_cards = Vec::new();

        for (i, t) in cfg.targets.iter().enumerate() {
            if i as i32 >= MAX_VIRTUAL_CARDS {
                break;
            }
            let card_id = match &t.id {
                Some(custom) if !custom.is_empty() => {
                    sanitize_card_id("CMSP", custom, &initial_cards)
                }
                _ => sanitize_card_id("CMSP", &t.name, &initial_cards),
            };
            let card_name = truncate_utf8(&format!("{} (CMSP)", t.name.trim()), 31);
            let long_name =
                truncate_utf8(&format!("{} via CMSP v2 ({})", t.name.trim(), t.addr), 79);
            let mut card = VirtualCmspCard {
                card_num: VIRTUAL_CARD_BASE + i as i32,
                card_id,
                card_name,
                long_name,
                addr: t.addr,
                device_uuid: None,
                mdns_fullname: None,
                dac_card_index: t.card_index.unwrap_or(0),
                supported_formats: VirtualCmspCard::default_formats(),
                pcm_max_rate: 768_000,
                dsd_max_rate: Some(512),
                channels_max: 2,
                probed: false,
                online: false, // Hidden from Roon until live endpoint responds
                consecutive_failures: 0,
                is_static: true,
            };

            // Fast initial reachability + capability check (takes ~1-2 ms on LAN, max 300 ms if blackholed)
            if let Ok(dac) =
                probe_endpoint_capabilities(t.addr, t.card_index, Duration::from_millis(300))
            {
                apply_dac_info(&mut card, &dac);
                card.online = true;
                info!(
                    card_num = card.card_num,
                    card_id = %card.card_id,
                    addr = %t.addr,
                    "static CMSP target online"
                );
            } else {
                debug!(
                    card_num = card.card_num,
                    card_id = %card.card_id,
                    addr = %t.addr,
                    "static CMSP target currently offline (hidden until reachable)"
                );
            }
            initial_cards.push(card);
        }

        let daemon = if cfg.auto_discover {
            match ServiceDaemon::new() {
                Ok(d) => Some(d),
                Err(e) => {
                    warn!(error = %e, "failed to start CMSP mDNS daemon; using static targets only");
                    None
                }
            }
        } else {
            None
        };

        Self {
            cfg,
            local_ips,
            cards: Mutex::new(initial_cards),
            active_streams: Mutex::new(HashMap::new()),
            poll_tick: AtomicU64::new(0),
            _daemon: daemon,
        }
    }

    pub fn config(&self) -> &DriverConfig {
        &self.cfg
    }

    /// Marks an endpoint as actively streaming so the background health monitor never probes it mid-playback.
    pub fn mark_stream_active(&self, addr: SocketAddr) {
        let mut active = self.active_streams.lock().unwrap();
        *active.entry(addr).or_insert(0) += 1;
    }

    pub fn mark_stream_inactive(&self, addr: SocketAddr) {
        let mut active = self.active_streams.lock().unwrap();
        if let Some(count) = active.get_mut(&addr) {
            if *count <= 1 {
                active.remove(&addr);
            } else {
                *count -= 1;
            }
        }
    }

    fn is_stream_active(&self, addr: SocketAddr) -> bool {
        self.active_streams
            .lock()
            .unwrap()
            .get(&addr)
            .copied()
            .unwrap_or(0)
            > 0
    }

    /// Runs one pass of the idle presence check across all known cards (static + mDNS-discovered).
    pub fn poll_health_once(&self) {
        let tick = self.poll_tick.fetch_add(1, Ordering::Relaxed);
        let snapshot: Vec<(SocketAddr, u8, bool, bool, Option<String>)> = {
            let cards = self.cards.lock().unwrap();
            cards
                .iter()
                .map(|c| {
                    (
                        c.addr,
                        c.dac_card_index,
                        c.online,
                        c.probed,
                        c.mdns_fullname.clone(),
                    )
                })
                .collect()
        };

        for (addr, dac_idx, was_online, was_probed, mdns_fullname) in snapshot {
            if self.is_stream_active(addr) {
                continue;
            }
            if let Some(fullname) = mdns_fullname
                && was_online
                && was_probed
            {
                if let Some(ref d) = self._daemon {
                    let _ = d.verify(fullname, MDNS_VERIFY_TIMEOUT);
                }
                // Run a fallback TCP port check only every 30s (every 3rd 10s tick) to minimize socket churn
                if !tick.is_multiple_of(3) {
                    continue;
                }
            }
            if !was_online || !was_probed {
                match probe_endpoint_capabilities(addr, Some(dac_idx), HEALTH_PROBE_TIMEOUT) {
                    Ok(dac) => {
                        self.update_card_capabilities(addr, &dac);
                    }
                    Err(_) => {
                        self.record_probe_failure(addr);
                    }
                }
            } else if tcp_reachable(addr, HEALTH_PROBE_TIMEOUT) {
                let mut cards = self.cards.lock().unwrap();
                if let Some(c) = cards.iter_mut().find(|c| c.addr == addr) {
                    c.consecutive_failures = 0;
                    c.online = true;
                }
            } else {
                self.record_probe_failure(addr);
            }
        }
    }

    fn record_probe_failure(&self, addr: SocketAddr) {
        let mut cards = self.cards.lock().unwrap();
        if let Some(c) = cards.iter_mut().find(|c| c.addr == addr) {
            c.consecutive_failures = c.consecutive_failures.saturating_add(1);
            if c.online && c.consecutive_failures >= OFFLINE_FAILURE_THRESHOLD {
                info!(
                    card_id = %c.card_id,
                    %addr,
                    failures = c.consecutive_failures,
                    "CMSP endpoint unreachable — hiding virtual ALSA card until it returns"
                );
                c.online = false;
            }
        }
    }

    fn handle_mdns_event(&self, event: ServiceEvent) {
        match event {
            ServiceEvent::ServiceResolved(info) => {
                let port = if info.get_port() == 0 {
                    CMSP_DEFAULT_PORT
                } else {
                    info.get_port()
                };
                let ipv4 = info.get_addresses().iter().find_map(|a| match a.to_ip_addr() {
                    IpAddr::V4(v4) if !v4.is_loopback() => Some(v4),
                    _ => None,
                });
                let Some(ip) = ipv4 else {
                    return;
                };
                if self.cfg.exclude_local && self.local_ips.contains(&ip) {
                    debug!(%ip, "ignoring local CMSP transport endpoint");
                    return;
                }
                let addr = SocketAddr::new(IpAddr::V4(ip), port);

                let fullname = info.get_fullname().to_string();
                let instance_name = fullname.split('.').next().unwrap_or("CMSP").to_string();
                let host_label = info
                    .get_hostname()
                    .trim_end_matches('.')
                    .trim_end_matches(".local")
                    .to_string();
                let dac_name = info
                    .get_property_val_str("dac0_name")
                    .map(percent_decode)
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
                let dac_card = info
                    .get_property_val_str("dac0_card")
                    .and_then(|s| s.parse::<u8>().ok())
                    .unwrap_or(0);
                let device_uuid = info
                    .get_property_val_str("device_uuid")
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let display = format_discovered_display(&instance_name, &host_label, dac_name.as_deref());

                self.register_or_update_discovered(
                    &display,
                    addr,
                    dac_card,
                    device_uuid.as_deref(),
                    Some(&fullname),
                );

                std::thread::Builder::new()
                    .name("cmsp-cap-probe".into())
                    .spawn(move || {
                        if let Ok(dac) = probe_endpoint_capabilities(
                            addr,
                            Some(dac_card),
                            Duration::from_millis(800),
                        ) {
                            registry().update_card_capabilities(addr, &dac);
                        }
                    })
                    .ok();
            }
            ServiceEvent::ServiceRemoved(_ty, fullname) => {
                let mut cards = self.cards.lock().unwrap();
                if let Some(c) = cards
                    .iter_mut()
                    .find(|c| c.mdns_fullname.as_deref() == Some(fullname.as_str()))
                {
                    if c.online {
                        info!(card_id = %c.card_id, addr = %c.addr, "CMSP endpoint mDNS removed — hiding virtual card");
                    }
                    c.online = false;
                    c.consecutive_failures = OFFLINE_FAILURE_THRESHOLD;
                }
            }
            _ => {}
        }
    }

    fn register_or_update_discovered(
        &self,
        display_name: &str,
        addr: SocketAddr,
        dac_card: u8,
        device_uuid: Option<&str>,
        mdns_fullname: Option<&str>,
    ) {
        let mut cards = self.cards.lock().unwrap();
        // Match by factory device_uuid, mDNS fullname, or IP:port so DHCP IP changes update in place
        // without creating duplicate cards or exhausting MAX_VIRTUAL_CARDS.
        if let Some(existing) = cards.iter_mut().find(|c| {
            c.addr == addr
                || (device_uuid.is_some() && c.device_uuid.as_deref() == device_uuid)
                || (mdns_fullname.is_some() && c.mdns_fullname.as_deref() == mdns_fullname)
        }) {
            if existing.addr != addr {
                info!(
                    card_id = %existing.card_id,
                    old_addr = %existing.addr,
                    new_addr = %addr,
                    "CMSP endpoint IP updated in place"
                );
                existing.addr = addr;
                existing.long_name =
                    truncate_utf8(&format!("{display_name} via CMSP v2 ({addr})"), 79);
            }
            if !existing.online {
                info!(card_id = %existing.card_id, %addr, "CMSP endpoint came back online");
            }
            if let Some(u) = device_uuid {
                existing.device_uuid = Some(u.to_string());
            }
            if let Some(f) = mdns_fullname {
                existing.mdns_fullname = Some(f.to_string());
            }
            existing.online = true;
            existing.consecutive_failures = 0;
            if !existing.probed {
                existing.dac_card_index = dac_card;
            }
            return;
        }
        if cards.len() as i32 >= MAX_VIRTUAL_CARDS {
            warn!(%addr, "max virtual CMSP cards reached ({MAX_VIRTUAL_CARDS})");
            return;
        }
        let card_num = VIRTUAL_CARD_BASE + cards.len() as i32;
        let card_id = sanitize_card_id("CMSP", display_name, &cards);
        let base_card_name = truncate_utf8(&format!("{display_name} (CMSP)"), 31);
        let card_name = if cards
            .iter()
            .any(|c| c.card_name.eq_ignore_ascii_case(&base_card_name))
        {
            let suffix = match addr.ip() {
                IpAddr::V4(v4) => format!("#{}", v4.octets()[3]),
                IpAddr::V6(_) => format!("#{}", cards.len() + 1),
            };
            truncate_utf8(&format!("{display_name} {suffix} (CMSP)"), 31)
        } else {
            base_card_name
        };
        let long_name = truncate_utf8(&format!("{display_name} via CMSP v2 ({addr})"), 79);
        info!(card_num, %card_id, %card_name, %addr, "discovered CMSP v2 endpoint");
        cards.push(VirtualCmspCard {
            card_num,
            card_id,
            card_name,
            long_name,
            addr,
            device_uuid: device_uuid.map(str::to_string),
            mdns_fullname: mdns_fullname.map(str::to_string),
            dac_card_index: dac_card,
            supported_formats: VirtualCmspCard::default_formats(),
            pcm_max_rate: 768_000,
            dsd_max_rate: Some(512),
            channels_max: 2,
            probed: false,
            online: true,
            consecutive_failures: 0,
            is_static: false,
        });
    }

    fn update_card_capabilities(&self, addr: SocketAddr, dac: &DacInfo) {
        let mut cards = self.cards.lock().unwrap();
        if let Some(c) = cards.iter_mut().find(|c| c.addr == addr) {
            let was_offline = !c.online;
            let was_probed = c.probed;
            apply_dac_info(c, dac);
            c.online = true;
            c.consecutive_failures = 0;
            if was_offline || !was_probed {
                info!(
                    card_id = %c.card_id,
                    card_name = %c.card_name,
                    %addr,
                    dac_card_index = c.dac_card_index,
                    pcm_max_rate = c.pcm_max_rate,
                    dsd_max_rate = ?c.dsd_max_rate,
                    "probed CMSP endpoint capabilities"
                );
            }
        }
    }

    pub fn list_online_cards(&self) -> Vec<VirtualCmspCard> {
        let cards = self.cards.lock().unwrap();
        cards.iter().filter(|c| c.online).cloned().collect()
    }

    pub fn first_card(&self) -> Option<VirtualCmspCard> {
        self.list_online_cards().into_iter().next()
    }

    pub fn resolve_alsa_name(&self, name: &str) -> Option<VirtualCmspCard> {
        let matched = {
            let cards = self.cards.lock().unwrap();
            let rest = name
                .strip_prefix("hw:")
                .or_else(|| name.strip_prefix("plughw:"))
                .or_else(|| name.strip_prefix("sysdefault:"))
                .or_else(|| name.strip_prefix("default:"))?;

            if let Some(after_card) = rest.strip_prefix("CARD=") {
                let id_part = after_card.split(',').next().unwrap_or("");
                if let Ok(num) = id_part.parse::<i32>() {
                    cards.iter().find(|c| c.online && c.card_num == num).cloned()
                } else {
                    cards
                        .iter()
                        .find(|c| c.online && c.card_id.eq_ignore_ascii_case(id_part))
                        .cloned()
                }
            } else {
                let first_tok = rest.split(',').next().unwrap_or("");
                if let Ok(num) = first_tok.parse::<i32>() {
                    cards.iter().find(|c| c.online && c.card_num == num).cloned()
                } else {
                    cards
                        .iter()
                        .find(|c| c.online && c.card_id.eq_ignore_ascii_case(first_tok))
                        .cloned()
                }
            }
        }?;

        if !matched.probed
            && let Ok(dac) = probe_endpoint_capabilities(
                matched.addr,
                Some(matched.dac_card_index),
                Duration::from_millis(400),
            )
        {
            self.update_card_capabilities(matched.addr, &dac);
            let cards = self.cards.lock().unwrap();
            if let Some(updated) = cards.iter().find(|c| c.card_num == matched.card_num) {
                return Some(updated.clone());
            }
        }

        Some(matched)
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn is_generic_instance_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("celaudiocelmusperos")
        || lower == "celmusperos"
        || lower == "celmusper-transport"
        || lower == "cmsp"
}

fn format_discovered_display(instance_name: &str, host_label: &str, dac_name: Option<&str>) -> String {
    match dac_name {
        Some(dac) if !dac.is_empty() => {
            if is_generic_instance_name(instance_name) || instance_name.eq_ignore_ascii_case(dac) {
                dac.to_string()
            } else {
                format!("{instance_name} {dac}")
            }
        }
        _ => {
            if is_generic_instance_name(instance_name) && !host_label.is_empty() {
                host_label.to_string()
            } else {
                instance_name.to_string()
            }
        }
    }
}

pub(crate) fn truncate_utf8(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.trim().to_string();
    }
    let mut end = 0;
    for (idx, ch) in s.char_indices() {
        let next = idx + ch.len_utf8();
        if next > max_bytes {
            break;
        }
        end = next;
    }
    s[..end].trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::TargetEndpointConfig;

    #[test]
    fn decodes_celaudio_mdns_dac_name_cleanly() {
        assert_eq!(percent_decode("Gustard%20DAC-R30"), "Gustard DAC-R30");
        assert_eq!(
            format_discovered_display("CelAudioCelMusperOS", "R30", Some("Gustard DAC-R30")),
            "Gustard DAC-R30"
        );
        assert_eq!(
            format_discovered_display("CelAudioCelMusperOS", "R30", None),
            "R30"
        );
        assert_eq!(
            format_discovered_display("Study", "R30", Some("Gustard DAC-R30")),
            "Study Gustard DAC-R30"
        );
    }

    #[test]
    fn offline_static_target_stays_hidden_until_reachable() {
        // Bind then immediately drop a listener to guarantee an unused refused localhost port
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let unused_addr = listener.local_addr().unwrap();
        drop(listener);

        let cfg = DriverConfig {
            auto_discover: false,
            targets: vec![TargetEndpointConfig {
                name: "Offline DAC".into(),
                addr: unused_addr,
                id: Some("OFF".into()),
                card_index: Some(0),
            }],
            ..DriverConfig::default()
        };
        let reg = CmspRegistry::new_unstarted(cfg);
        assert!(
            reg.list_online_cards().is_empty(),
            "offline endpoint must not be exposed to Roon"
        );
    }
}
