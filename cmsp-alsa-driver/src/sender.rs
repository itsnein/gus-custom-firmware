use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tracing::{debug, info, warn};

use crate::config::DriverConfig;
use crate::convert::NegotiatedStreamSpec;
use crate::protocol::{
    AudioSettingMsg, CMSP_FLAG_RETRANSMIT, CMSP_FLAG_TRACK_SEQ, CmspFormat, FlushMsg,
    FormatMapEntry, HelloMsg, ReceiverMessage, SimpleControlMsg, UdpPacketHeader,
    build_udp_packet, encode_ndjson, parse_receiver_line,
};

#[derive(Debug, Default)]
pub struct TelemetrySnapshot {
    pub buffer_seconds: f64,
    pub play_seq: u32,
    pub head_seq: u32,
    pub lost_count_total: u64,
    pub retransmit_count: u64,
    pub audio_started: bool,
    pub last_report_at: Option<Instant>,
}

struct RetransmitEntry {
    seq: u32,
    epoch: u8,
    packet: Vec<u8>,
}

struct SharedState {
    telemetry: Mutex<TelemetrySnapshot>,
    retransmit_ring: Mutex<VecDeque<RetransmitEntry>>,
    retransmit_cap: usize,
    flush_acked_epoch: Mutex<Option<u8>>,
    flush_cv: Condvar,
    stopped: AtomicBool,
    retransmits_sent: AtomicU64,
}

impl SharedState {
    fn new(retransmit_cap: usize) -> Self {
        Self {
            telemetry: Mutex::new(TelemetrySnapshot::default()),
            retransmit_ring: Mutex::new(VecDeque::with_capacity(retransmit_cap.min(2048))),
            retransmit_cap,
            flush_acked_epoch: Mutex::new(None),
            flush_cv: Condvar::new(),
            stopped: AtomicBool::new(false),
            retransmits_sent: AtomicU64::new(0),
        }
    }

    fn record_packet(&self, epoch: u8, seq: u32, packet: Vec<u8>) {
        let mut ring = self.retransmit_ring.lock().unwrap();
        if ring.len() >= self.retransmit_cap {
            ring.pop_front();
        }
        ring.push_back(RetransmitEntry { seq, epoch, packet });
    }

    fn clear_ring(&self) {
        self.retransmit_ring.lock().unwrap().clear();
    }

    fn lookup_retransmit(&self, epoch: u8, seq: u32) -> Option<Vec<u8>> {
        let ring = self.retransmit_ring.lock().unwrap();
        ring.iter()
            .rev()
            .find(|e| e.epoch == epoch && e.seq == seq)
            .map(|e| {
                let mut pkt = e.packet.clone();
                if pkt.len() >= 2 {
                    pkt[1] |= CMSP_FLAG_RETRANSMIT;
                }
                pkt
            })
    }
}

fn generate_session_id() -> u32 {
    static COUNTER: AtomicU32 = AtomicU32::new(1);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0x1357_9BDF);
    let pid = std::process::id();
    let c = COUNTER.fetch_add(1, Ordering::Relaxed);
    0x8000_0000 | ((nanos ^ pid.wrapping_mul(0x9E37_79B9) ^ c.wrapping_mul(0x85EB_CA6B)) & 0x7FFF_FFFF)
}

pub struct CmspStreamHandle {
    target: SocketAddr,
    dac_card_index: u8,
    cfg: DriverConfig,
    session_id: u32,
    tcp_writer: Option<TcpStream>,
    udp_socket: Option<UdpSocket>,
    reader_thread: Option<JoinHandle<()>>,
    shared: Arc<SharedState>,
    format_map: Vec<(u8, CmspFormat)>,
    current_spec: Option<NegotiatedStreamSpec>,
    current_format_id: u8,
    flush_epoch: u8,
    next_seq: u32,
    track_parity: bool,
    session_start: Instant,
    pending_wire: Vec<u8>,
    payload_size: usize,
    paused: bool,
}

impl CmspStreamHandle {
    pub fn new(target: SocketAddr, dac_card_index: u8, cfg: DriverConfig) -> Self {
        let retransmit_cap = cfg.retransmit_window;
        let payload_size = cfg.payload_size;
        Self {
            target,
            dac_card_index,
            cfg,
            session_id: generate_session_id(),
            tcp_writer: None,
            udp_socket: None,
            reader_thread: None,
            shared: Arc::new(SharedState::new(retransmit_cap)),
            format_map: Vec::new(),
            current_spec: None,
            current_format_id: 0,
            flush_epoch: 0,
            next_seq: 0,
            track_parity: false,
            session_start: Instant::now(),
            pending_wire: Vec::with_capacity(4096),
            payload_size,
            paused: false,
        }
    }

    pub fn target(&self) -> SocketAddr {
        self.target
    }

    pub fn telemetry(&self) -> (f64, bool, u32, u64) {
        let t = self.shared.telemetry.lock().unwrap();
        let est_buf_s = if let Some(spec) = self.current_spec
            && spec.alsa_rate > 0
            && spec.wire_frame_bytes > 0
            && t.last_report_at.is_some()
        {
            let queued_pkts = t.head_seq.wrapping_sub(t.play_seq);
            // Guard against huge wraparound before first playback packet advances
            if queued_pkts < 100_000 {
                let frames_per_pkt = (self.payload_size / spec.wire_frame_bytes) as f64;
                let from_seq = (queued_pkts as f64 * frames_per_pkt) / (spec.alsa_rate as f64);
                from_seq.max(t.buffer_seconds)
            } else {
                t.buffer_seconds
            }
        } else {
            -1.0
        };
        (
            est_buf_s,
            t.audio_started,
            t.play_seq,
            self.shared.retransmits_sent.load(Ordering::Relaxed),
        )
    }

    /// Connects TCP + UDP to `celmusper-transport`, completes `hello` -> `hello_ack` ->
    /// `audio_setting` -> `audio_setting_ack`, and prepares for streaming `spec`.
    pub fn prepare(&mut self, spec: NegotiatedStreamSpec) -> Result<(), String> {
        self.pending_wire.clear();
        self.payload_size = spec.aligned_payload_size(self.cfg.payload_size);

        // If already connected and the requested wire_format is in our negotiated format_map,
        // flush cleanly into a new epoch instead of tearing down TCP.
        if self.tcp_writer.is_some()
            && !self.shared.stopped.load(Ordering::Relaxed)
            && let Some((fid, _)) = self
                .format_map
                .iter()
                .find(|(_, fmt)| *fmt == spec.wire_format)
                .copied()
        {
            if self.current_spec.is_some() {
                let _ = self.flush_internal("prepare");
            }
            self.current_spec = Some(spec);
            self.current_format_id = fid;
            self.paused = false;
            return Ok(());
        }

        // Fresh CMSP v2 session handshake
        self.disconnect();
        self.shared = Arc::new(SharedState::new(self.cfg.retransmit_window));
        self.session_id = generate_session_id();
        self.flush_epoch = 0;
        self.next_seq = 0;
        self.track_parity = false;
        self.session_start = Instant::now();
        self.paused = false;

        let timeout = Duration::from_millis(2000);
        let mut tcp = TcpStream::connect_timeout(&self.target, timeout)
            .map_err(|e| format!("CMSP TCP connect {}: {e}", self.target))?;
        let _ = tcp.set_nodelay(true);
        let _ = tcp.set_read_timeout(Some(timeout));
        let _ = tcp.set_write_timeout(Some(timeout));

        // 1. Send hello (proto_version = 2)
        let hello_bytes = encode_ndjson(&HelloMsg::new(self.session_id))?;
        tcp.write_all(&hello_bytes)
            .map_err(|e| format!("send hello: {e}"))?;

        let mut reader = BufReader::new(
            tcp.try_clone()
                .map_err(|e| format!("clone TCP stream: {e}"))?,
        );

        let hello_ack = loop {
            let mut line = String::new();
            let n = reader
                .read_line(&mut line)
                .map_err(|e| format!("read hello_ack: {e}"))?;
            if n == 0 {
                return Err("EOF waiting for hello_ack".into());
            }
            match parse_receiver_line(line.trim())? {
                ReceiverMessage::HelloAck(ack) => break ack,
                ReceiverMessage::Error(e) => {
                    return Err(format!("hello rejected ({}): {}", e.code, e.detail));
                }
                _ => continue,
            }
        };

        // Pick matching DAC and construct format_map from its advertised altsets
        let dac = hello_ack
            .dacs
            .iter()
            .find(|d| d.card_index == self.dac_card_index)
            .or_else(|| hello_ack.dacs.first())
            .ok_or_else(|| "receiver hello_ack returned 0 DACs".to_string())?;
        let chosen_card_index = dac.card_index;

        let mut fmt_list: Vec<CmspFormat> = Vec::new();
        for alt in &dac.altsets {
            if let Some(f) = CmspFormat::parse(&alt.format)
                && !fmt_list.contains(&f)
            {
                fmt_list.push(f);
            }
        }
        if !fmt_list.contains(&spec.wire_format) {
            // Allow attempting if receiver didn't enumerate all formats (or reject cleanly via ack)
            fmt_list.push(spec.wire_format);
        }
        fmt_list.truncate(16);

        let format_map_entries: Vec<FormatMapEntry> = fmt_list
            .iter()
            .enumerate()
            .map(|(i, f)| FormatMapEntry {
                id: i as u8,
                format: f.as_str().to_string(),
            })
            .collect();
        let format_id = fmt_list
            .iter()
            .position(|f| *f == spec.wire_format)
            .ok_or_else(|| format!("format {:?} missing from format_map", spec.wire_format))?
            as u8;

        // 2. Send audio_setting
        let setting = AudioSettingMsg {
            msg_type: "audio_setting".into(),
            card_index: chosen_card_index,
            start_play_time_ms: self.cfg.start_play_time_ms,
            period_size: self.cfg.period_size,
            report_interval_ms: self.cfg.report_interval_ms,
            format_map: format_map_entries,
        };
        tcp.write_all(&encode_ndjson(&setting)?)
            .map_err(|e| format!("send audio_setting: {e}"))?;

        loop {
            let mut line = String::new();
            let n = reader
                .read_line(&mut line)
                .map_err(|e| format!("read audio_setting_ack: {e}"))?;
            if n == 0 {
                return Err("EOF waiting for audio_setting_ack".into());
            }
            match parse_receiver_line(line.trim())? {
                ReceiverMessage::AudioSettingAck(ack) => {
                    if ack.status != "ok" {
                        return Err(format!("audio_setting rejected: status={}", ack.status));
                    }
                    info!(
                        target = %self.target,
                        card_index = ack.card_index,
                        format = spec.wire_format.as_str(),
                        wire_rate = spec.wire_sample_rate,
                        payload_size = self.payload_size,
                        report_ms = ack.report_interval_ms,
                        "CMSP v2 session negotiated"
                    );
                    break;
                }
                ReceiverMessage::Error(e) => {
                    return Err(format!("audio_setting error ({}): {}", e.code, e.detail));
                }
                _ => continue,
            }
        }

        // 3. Bind UDP socket connected to target:port (same port as TCP)
        let udp = UdpSocket::bind("0.0.0.0:0").map_err(|e| format!("UDP bind: {e}"))?;
        udp.connect(self.target)
            .map_err(|e| format!("UDP connect {}: {e}", self.target))?;
        let udp_for_reader = udp
            .try_clone()
            .map_err(|e| format!("UDP clone: {e}"))?;

        // Switch TCP reader to shorter read timeout so background thread exits cleanly on stop
        let _ = reader
            .get_ref()
            .set_read_timeout(Some(Duration::from_millis(250)));

        let shared_bg = Arc::clone(&self.shared);
        let target_bg = self.target;
        let reader_thread = thread::Builder::new()
            .name("cmsp-tcp-rx".into())
            .spawn(move || {
                tcp_reader_loop(reader, udp_for_reader, shared_bg, target_bg);
            })
            .map_err(|e| format!("spawn cmsp-tcp-rx: {e}"))?;

        self.format_map = fmt_list
            .into_iter()
            .enumerate()
            .map(|(i, f)| (i as u8, f))
            .collect();
        self.current_spec = Some(spec);
        self.current_format_id = format_id;
        self.tcp_writer = Some(tcp);
        self.udp_socket = Some(udp);
        self.reader_thread = Some(reader_thread);
        Ok(())
    }

    /// Converts and transmits ALSA interleaved audio bytes as 28-byte-header CMSP v2 UDP packets.
    pub fn push_audio(&mut self, alsa_bytes: &[u8]) -> Result<(), String> {
        let spec = self
            .current_spec
            .ok_or_else(|| "push_audio called before prepare()".to_string())?;
        if self.shared.stopped.load(Ordering::Relaxed) {
            return Err("CMSP TCP control session disconnected".into());
        }
        let udp = self
            .udp_socket
            .as_ref()
            .ok_or_else(|| "UDP socket not open".to_string())?;

        spec.convert_into(alsa_bytes, &mut self.pending_wire);

        let chunk_sz = self.payload_size;
        let mut consumed = 0usize;
        while self.pending_wire.len().saturating_sub(consumed) >= chunk_sz {
            let payload = &self.pending_wire[consumed..consumed + chunk_sz];
            let send_ts_ns = self.session_start.elapsed().as_nanos() as u64;
            let flags = if self.track_parity {
                CMSP_FLAG_TRACK_SEQ
            } else {
                0
            };
            let hdr = UdpPacketHeader {
                version: 2,
                format_id: self.current_format_id,
                flags,
                flush_epoch: self.flush_epoch,
                channels: spec.channels,
                session_id: self.session_id,
                seq: self.next_seq,
                sample_rate: spec.wire_sample_rate,
                payload_len: chunk_sz as u16,
                channel_layout: 0,
                send_ts_ns,
            };
            let pkt = build_udp_packet(&hdr, payload)?;
            udp.send(&pkt).map_err(|e| format!("UDP send: {e}"))?;
            self.shared.record_packet(self.flush_epoch, self.next_seq, pkt);
            self.next_seq = self.next_seq.wrapping_add(1);
            consumed += chunk_sz;
        }
        if consumed > 0 {
            self.pending_wire.drain(..consumed);
        }
        Ok(())
    }

    /// Flushes any partial trailing audio bytes (padded with format silence to frame alignment)
    /// so short clips or track endings transmit cleanly.
    pub fn drain_tail(&mut self) -> Result<(), String> {
        let Some(spec) = self.current_spec else {
            return Ok(());
        };
        if self.pending_wire.is_empty() {
            return Ok(());
        }
        let Some(udp) = self.udp_socket.as_ref() else {
            self.pending_wire.clear();
            return Ok(());
        };
        let fb = spec.wire_frame_bytes.max(1);
        let rem = self.pending_wire.len() % fb;
        if rem != 0 {
            let pad = fb - rem;
            self.pending_wire
                .resize(self.pending_wire.len() + pad, spec.wire_format.silence_byte());
        }
        let send_ts_ns = self.session_start.elapsed().as_nanos() as u64;
        let flags = if self.track_parity {
            CMSP_FLAG_TRACK_SEQ
        } else {
            0
        };
        let hdr = UdpPacketHeader {
            version: 2,
            format_id: self.current_format_id,
            flags,
            flush_epoch: self.flush_epoch,
            channels: spec.channels,
            session_id: self.session_id,
            seq: self.next_seq,
            sample_rate: spec.wire_sample_rate,
            payload_len: self.pending_wire.len() as u16,
            channel_layout: 0,
            send_ts_ns,
        };
        let pkt = build_udp_packet(&hdr, &self.pending_wire)?;
        udp.send(&pkt).map_err(|e| format!("UDP drain send: {e}"))?;
        self.shared.record_packet(self.flush_epoch, self.next_seq, pkt);
        self.next_seq = self.next_seq.wrapping_add(1);
        self.pending_wire.clear();
        Ok(())
    }

    pub fn pause(&mut self, paused: bool) -> Result<(), String> {
        if self.paused == paused {
            return Ok(());
        }
        if let Some(ref mut tcp) = self.tcp_writer {
            let msg = SimpleControlMsg {
                msg_type: if paused { "pause" } else { "resume" }.into(),
            };
            tcp.write_all(&encode_ndjson(&msg)?)
                .map_err(|e| format!("send {}: {e}", msg.msg_type))?;
            self.paused = paused;
        }
        Ok(())
    }

    pub fn flush(&mut self, reason: &str) -> Result<(), String> {
        self.flush_internal(reason)
    }

    fn flush_internal(&mut self, reason: &str) -> Result<(), String> {
        self.pending_wire.clear();
        let Some(ref mut tcp) = self.tcp_writer else {
            return Ok(());
        };
        let new_epoch = self.flush_epoch.wrapping_add(1);
        {
            let mut ack = self.shared.flush_acked_epoch.lock().unwrap();
            *ack = None;
        }
        let msg = FlushMsg {
            msg_type: "flush".into(),
            new_flush_epoch: new_epoch,
            reason: reason.to_string(),
        };
        tcp.write_all(&encode_ndjson(&msg)?)
            .map_err(|e| format!("send flush: {e}"))?;

        let guard = self.shared.flush_acked_epoch.lock().unwrap();
        let (guard, _) = self
            .shared
            .flush_cv
            .wait_timeout_while(guard, Duration::from_millis(500), |ack| {
                *ack != Some(new_epoch) && !self.shared.stopped.load(Ordering::Relaxed)
            })
            .unwrap();
        if *guard != Some(new_epoch) {
            warn!(target = %self.target, new_epoch, "flush_ack timed out");
        }
        self.flush_epoch = new_epoch;
        self.next_seq = 0;
        self.track_parity = false;
        self.shared.clear_ring();
        {
            let mut t = self.shared.telemetry.lock().unwrap();
            t.buffer_seconds = 0.0;
            t.audio_started = false;
            t.play_seq = 0;
            t.head_seq = 0;
        }
        Ok(())
    }

    pub fn stop(&mut self, keep_session: bool) {
        if keep_session {
            let _ = self.flush_internal("stop");
        } else {
            self.disconnect();
        }
    }

    pub fn disconnect(&mut self) {
        self.shared.stopped.store(true, Ordering::Relaxed);
        self.shared.flush_cv.notify_all();
        if let Some(tcp) = self.tcp_writer.take() {
            let _ = tcp.shutdown(std::net::Shutdown::Both);
        }
        self.udp_socket = None;
        if let Some(handle) = self.reader_thread.take() {
            let _ = handle.join();
        }
        self.current_spec = None;
        self.pending_wire.clear();
        self.shared.clear_ring();
    }
}

impl Drop for CmspStreamHandle {
    fn drop(&mut self) {
        self.disconnect();
    }
}

fn tcp_reader_loop(
    mut reader: BufReader<TcpStream>,
    udp: UdpSocket,
    shared: Arc<SharedState>,
    target: SocketAddr,
) {
    let mut line = String::new();
    while !shared.stopped.load(Ordering::Relaxed) {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => {
                debug!(%target, "CMSP TCP closed by receiver");
                break;
            }
            Ok(_) => {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                match parse_receiver_line(trimmed) {
                    Ok(ReceiverMessage::Report(rep)) => {
                        for range in &rep.nack_ranges {
                            let count = range.seq_count.min(256);
                            for offset in 0..count {
                                let seq = range.seq_first.wrapping_add(offset);
                                if let Some(pkt) = shared.lookup_retransmit(rep.epoch, seq)
                                    && udp.send(&pkt).is_ok()
                                {
                                    shared.retransmits_sent.fetch_add(1, Ordering::Relaxed);
                                }
                            }
                        }
                        let (prev_lost, prev_rtx) = {
                            let mut t = shared.telemetry.lock().unwrap();
                            let prev = (t.lost_count_total, t.retransmit_count);
                            t.buffer_seconds = rep.buffer_seconds;
                            t.head_seq = rep.head_seq;
                            t.play_seq = rep.play_seq;
                            t.lost_count_total = rep.lost_count_total;
                            t.retransmit_count = rep.retransmit_count;
                            t.last_report_at = Some(Instant::now());
                            prev
                        };
                        if rep.lost_count_total > prev_lost || !rep.nack_ranges.is_empty() {
                            warn!(
                                %target,
                                head_seq = rep.head_seq,
                                play_seq = rep.play_seq,
                                lost = rep.lost_count_total,
                                retransmit = rep.retransmit_count,
                                nacks = rep.nack_ranges.len(),
                                "CMSP packet loss / NACK reported"
                            );
                        } else if rep.retransmit_count > prev_rtx {
                            debug!(%target, retransmit = rep.retransmit_count, "CMSP retransmit acked");
                        }
                    }
                    Ok(ReceiverMessage::AudioStarted(st)) => {
                        debug!(
                            %target,
                            epoch = st.epoch,
                            reason = %st.start_reason,
                            mode = %st.audio_mode,
                            rate = st.sample_rate,
                            "CMSP audio_started"
                        );
                        let mut t = shared.telemetry.lock().unwrap();
                        t.audio_started = true;
                        t.play_seq = st.first_play_seq;
                    }
                    Ok(ReceiverMessage::FlushAck(ack)) => {
                        let mut slot = shared.flush_acked_epoch.lock().unwrap();
                        *slot = Some(ack.acked_epoch);
                        shared.flush_cv.notify_all();
                    }
                    Ok(ReceiverMessage::Error(err)) => {
                        warn!(%target, code = %err.code, detail = %err.detail, "CMSP receiver error");
                    }
                    Ok(_) => {}
                    Err(e) => {
                        debug!(%target, error = %e, "ignoring unparsed CMSP TCP line");
                    }
                }
            }
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                continue;
            }
            Err(e) => {
                debug!(%target, error = %e, "CMSP TCP read error");
                break;
            }
        }
    }
    shared.stopped.store(true, Ordering::Relaxed);
    shared.flush_cv.notify_all();
}
