use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use std::os::fd::AsRawFd;
use tracing::{debug, info, warn};

use crate::config::DriverConfig;
use crate::convert::NegotiatedStreamSpec;
use crate::protocol::{
    AudioSettingMsg, CMSP_FLAG_RETRANSMIT, CmspFormat, FlushMsg, FormatMapEntry, HelloMsg,
    ReceiverMessage, SimpleControlMsg, UdpPacketHeader, build_udp_packet, encode_ndjson,
    parse_receiver_line,
};

struct RetransmitEntry {
    seq: u32,
    epoch: u8,
    packet: Vec<u8>,
}

/// Lock-free telemetry atomics read by Roon's `SCHED_FIFO` ALSA thread with zero mutex contention.
struct TelemetryAtomics {
    /// Estimated receiver buffer depth in nanoseconds (`-1` before first `report`).
    est_buf_ns: AtomicI64,
    audio_started: AtomicBool,
    /// Current `flush_epoch` expected on incoming TCP `report` / `audio_started` messages.
    current_epoch: AtomicU8,
    /// Set to `true` when the remote CMSP TCP session drops unexpectedly mid-stream so ALSA returns `-EIO`.
    aborted: AtomicBool,
    play_seq: AtomicU32,
    lost_count_total: AtomicU64,
    retransmit_count: AtomicU64,
    retransmits_sent: AtomicU64,
    /// Packed `(alsa_rate: u32) << 32 | (frames_per_pkt: u32)` for lock-free `head_seq - play_seq` duration math.
    rate_and_frames: AtomicU64,
}

impl Default for TelemetryAtomics {
    fn default() -> Self {
        Self {
            est_buf_ns: AtomicI64::new(-1),
            audio_started: AtomicBool::new(false),
            current_epoch: AtomicU8::new(0),
            aborted: AtomicBool::new(false),
            play_seq: AtomicU32::new(0),
            lost_count_total: AtomicU64::new(0),
            retransmit_count: AtomicU64::new(0),
            retransmits_sent: AtomicU64::new(0),
            rate_and_frames: AtomicU64::new(0),
        }
    }
}

impl TelemetryAtomics {
    fn reset_epoch(&self, epoch: u8) {
        self.current_epoch.store(epoch, Ordering::Release);
        self.aborted.store(false, Ordering::Release);
        self.est_buf_ns.store(-1, Ordering::Relaxed);
        self.audio_started.store(false, Ordering::Relaxed);
        self.play_seq.store(0, Ordering::Relaxed);
    }

    fn set_stream_geometry(&self, alsa_rate: u32, frames_per_pkt: u32) {
        let packed = ((alsa_rate as u64) << 32) | (frames_per_pkt as u64);
        self.rate_and_frames.store(packed, Ordering::Relaxed);
    }
}

struct SharedState {
    atomics: Arc<TelemetryAtomics>,
    retransmit_ring: Mutex<VecDeque<RetransmitEntry>>,
    retransmit_cap: usize,
    flush_acked_epoch: Mutex<Option<u8>>,
    flush_cv: Condvar,
    stopped: AtomicBool,
    intentional_stop: AtomicBool,
}

impl SharedState {
    fn new(retransmit_cap: usize, atomics: Arc<TelemetryAtomics>) -> Self {
        Self {
            atomics,
            retransmit_ring: Mutex::new(VecDeque::with_capacity(retransmit_cap.min(2048))),
            retransmit_cap,
            flush_acked_epoch: Mutex::new(None),
            flush_cv: Condvar::new(),
            stopped: AtomicBool::new(false),
            intentional_stop: AtomicBool::new(false),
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

enum WorkerCmd {
    Prepare {
        spec: NegotiatedStreamSpec,
        reply: SyncSender<Result<(), String>>,
    },
    Audio(Vec<u8>),
    DrainTail {
        reply: SyncSender<Result<(), String>>,
    },
    Pause(bool),
    Flush {
        reason: String,
        reply: SyncSender<Result<(), String>>,
    },
    Stop {
        keep_session: bool,
    },
    Disconnect {
        reply: Option<SyncSender<()>>,
    },
}

/// Public stream handle owned by an ALSA `ioplug` PCM instance.
/// All socket I/O, packet framing, and TCP control handshakes execute on a dedicated background
/// worker thread so Roon's `SCHED_FIFO` audio thread never blocks on syscalls or mutexes.
pub struct CmspStreamHandle {
    target: SocketAddr,
    tx: Option<SyncSender<WorkerCmd>>,
    worker: Option<JoinHandle<()>>,
    atomics: Arc<TelemetryAtomics>,
}

impl CmspStreamHandle {
    pub fn new(target: SocketAddr, dac_card_index: u8, cfg: DriverConfig) -> Self {
        let atomics = Arc::new(TelemetryAtomics::default());
        let atomics_bg = Arc::clone(&atomics);
        let (tx, rx) = mpsc::sync_channel::<WorkerCmd>(512);
        let worker = thread::Builder::new()
            .name("cmsp-tx-worker".into())
            .spawn(move || {
                let mut inner = CmspWorker::new(target, dac_card_index, cfg, atomics_bg);
                inner.run_loop(rx);
            })
            .expect("failed to spawn cmsp-tx-worker");

        Self {
            target,
            tx: Some(tx),
            worker: Some(worker),
            atomics,
        }
    }

    pub fn target(&self) -> SocketAddr {
        self.target
    }

    /// True if the remote CMSP receiver closed the TCP control session unexpectedly mid-stream.
    pub fn is_aborted(&self) -> bool {
        self.atomics.aborted.load(Ordering::Acquire)
    }

    fn send_control_nonblocking(&self, cmd: WorkerCmd) {
        let Some(ref tx) = self.tx else {
            return;
        };
        match tx.try_send(cmd) {
            Ok(()) | Err(TrySendError::Disconnected(_)) => {}
            Err(TrySendError::Full(cmd)) => {
                let tx_clone = tx.clone();
                let _ = thread::Builder::new()
                    .name("cmsp-ctl-send".into())
                    .spawn(move || {
                        let _ = tx_clone.send(cmd);
                    });
            }
        }
    }

    /// Lock-free telemetry snapshot `(est_buf_seconds, audio_started, play_seq, retransmits_sent)`.
    pub fn telemetry(&self) -> (f64, bool, u32, u64) {
        let ns = self.atomics.est_buf_ns.load(Ordering::Relaxed);
        let buf_s = if ns < 0 {
            -1.0
        } else {
            (ns as f64) / 1_000_000_000.0
        };
        (
            buf_s,
            self.atomics.audio_started.load(Ordering::Relaxed),
            self.atomics.play_seq.load(Ordering::Relaxed),
            self.atomics.retransmits_sent.load(Ordering::Relaxed),
        )
    }

    pub fn prepare(&mut self, spec: NegotiatedStreamSpec) -> Result<(), String> {
        let Some(ref tx) = self.tx else {
            return Err("CMSP worker already shut down".into());
        };
        let (rtx, rrx) = mpsc::sync_channel(1);
        tx.send(WorkerCmd::Prepare { spec, reply: rtx })
            .map_err(|_| "CMSP worker disconnected".to_string())?;
        rrx.recv_timeout(Duration::from_secs(4))
            .map_err(|_| "timeout waiting for CMSP session handshake".to_string())?
    }

    pub fn push_audio(&mut self, alsa_bytes: &[u8]) -> Result<(), String> {
        if self.is_aborted() {
            return Err("CMSP TCP control session disconnected".into());
        }
        if alsa_bytes.is_empty() {
            return Ok(());
        }
        let Some(ref tx) = self.tx else {
            return Err("CMSP worker already shut down".into());
        };
        tx.send(WorkerCmd::Audio(alsa_bytes.to_vec()))
            .map_err(|_| "CMSP worker disconnected".to_string())
    }

    pub fn drain_tail(&mut self) -> Result<(), String> {
        let Some(ref tx) = self.tx else {
            return Ok(());
        };
        let (rtx, rrx) = mpsc::sync_channel(1);
        if tx.send(WorkerCmd::DrainTail { reply: rtx }).is_ok() {
            let _ = rrx.recv_timeout(Duration::from_millis(500));
        }
        Ok(())
    }

    pub fn pause(&mut self, paused: bool) -> Result<(), String> {
        self.send_control_nonblocking(WorkerCmd::Pause(paused));
        Ok(())
    }

    pub fn flush(&mut self, reason: &str) -> Result<(), String> {
        let Some(ref tx) = self.tx else {
            return Ok(());
        };
        let (rtx, rrx) = mpsc::sync_channel(1);
        tx.send(WorkerCmd::Flush {
            reason: reason.to_string(),
            reply: rtx,
        })
        .map_err(|_| "CMSP worker disconnected".to_string())?;
        rrx.recv_timeout(Duration::from_millis(800))
            .map_err(|_| "timeout waiting for CMSP flush".to_string())?
    }

    /// Non-blocking stop so `ioplug_stop` never stalls Roon's `SCHED_FIFO` thread.
    pub fn stop(&mut self, keep_session: bool) {
        self.send_control_nonblocking(WorkerCmd::Stop { keep_session });
    }

    pub fn disconnect(&mut self) {
        if let Some(tx) = self.tx.take() {
            let (rtx, rrx) = mpsc::sync_channel(1);
            if tx
                .send(WorkerCmd::Disconnect { reply: Some(rtx) })
                .is_ok()
            {
                let _ = rrx.recv_timeout(Duration::from_millis(800));
            }
        }
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

impl Drop for CmspStreamHandle {
    fn drop(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.try_send(WorkerCmd::Disconnect { reply: None });
        }
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

struct CmspWorker {
    target: SocketAddr,
    dac_card_index: u8,
    cfg: DriverConfig,
    atomics: Arc<TelemetryAtomics>,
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
    session_start: Instant,
    pending_wire: Vec<u8>,
    payload_size: usize,
    paused: bool,
}

impl CmspWorker {
    fn new(
        target: SocketAddr,
        dac_card_index: u8,
        cfg: DriverConfig,
        atomics: Arc<TelemetryAtomics>,
    ) -> Self {
        let retransmit_cap = cfg.retransmit_window;
        let payload_size = cfg.payload_size;
        let shared = Arc::new(SharedState::new(retransmit_cap, Arc::clone(&atomics)));
        Self {
            target,
            dac_card_index,
            cfg,
            atomics,
            session_id: generate_session_id(),
            tcp_writer: None,
            udp_socket: None,
            reader_thread: None,
            shared,
            format_map: Vec::new(),
            current_spec: None,
            current_format_id: 0,
            flush_epoch: 0,
            next_seq: 0,
            session_start: Instant::now(),
            pending_wire: Vec::with_capacity(8192),
            payload_size,
            paused: false,
        }
    }

    fn run_loop(&mut self, rx: Receiver<WorkerCmd>) {
        while let Ok(cmd) = rx.recv() {
            match cmd {
                WorkerCmd::Prepare { spec, reply } => {
                    let res = self.prepare(spec);
                    let _ = reply.send(res);
                }
                WorkerCmd::Audio(bytes) => {
                    if let Err(e) = self.push_audio(&bytes) {
                        warn!(target = %self.target, error = %e, "CMSP worker push_audio failed — signaling ALSA -EIO");
                        self.atomics.aborted.store(true, Ordering::Release);
                    }
                }
                WorkerCmd::DrainTail { reply } => {
                    let res = self.drain_tail();
                    let _ = reply.send(res);
                }
                WorkerCmd::Pause(p) => {
                    let _ = self.pause(p);
                }
                WorkerCmd::Flush { reason, reply } => {
                    let res = self.flush_internal(&reason);
                    let _ = reply.send(res);
                }
                WorkerCmd::Stop { keep_session } => {
                    if keep_session {
                        let _ = self.flush_internal("stop");
                    } else {
                        self.disconnect();
                    }
                }
                WorkerCmd::Disconnect { reply } => {
                    self.disconnect();
                    if let Some(r) = reply {
                        let _ = r.send(());
                    }
                    break;
                }
            }
        }
        self.disconnect();
    }

    fn prepare(&mut self, spec: NegotiatedStreamSpec) -> Result<(), String> {
        self.pending_wire.clear();
        self.payload_size = spec.aligned_payload_size(self.cfg.payload_size);
        let frames_per_pkt = (self.payload_size / spec.wire_frame_bytes.max(1)) as u32;
        self.atomics
            .set_stream_geometry(spec.alsa_rate, frames_per_pkt);

        // Reuse active TCP control session if format_id is already in format_map
        if self.tcp_writer.is_some()
            && !self.shared.stopped.load(Ordering::Acquire)
            && let Some((fid, _)) = self
                .format_map
                .iter()
                .find(|(_, fmt)| *fmt == spec.wire_format)
                .copied()
        {
            if self.current_spec.is_some() && (self.next_seq > 0 || self.paused) {
                let _ = self.flush_internal("prepare");
            } else {
                self.atomics.reset_epoch(self.flush_epoch);
            }
            self.current_spec = Some(spec);
            self.current_format_id = fid;
            self.paused = false;
            return Ok(());
        }

        // Fresh CMSP v2 session handshake
        self.disconnect();
        self.atomics.reset_epoch(0);
        self.atomics
            .set_stream_geometry(spec.alsa_rate, frames_per_pkt);
        self.shared = Arc::new(SharedState::new(
            self.cfg.retransmit_window,
            Arc::clone(&self.atomics),
        ));
        self.session_id = generate_session_id();
        self.flush_epoch = 0;
        self.next_seq = 0;
        self.session_start = Instant::now();
        self.paused = false;

        let timeout = Duration::from_millis(2000);
        let mut tcp = TcpStream::connect_timeout(&self.target, timeout)
            .map_err(|e| format!("CMSP TCP connect {}: {e}", self.target))?;
        let _ = tcp.set_nodelay(true);
        let _ = tcp.set_read_timeout(Some(timeout));
        let _ = tcp.set_write_timeout(Some(timeout));

        tcp.write_all(&encode_ndjson(&HelloMsg::new(self.session_id))?)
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

        let udp = UdpSocket::bind("0.0.0.0:0").map_err(|e| format!("UDP bind: {e}"))?;
        // Enlarge kernel UDP send buffer to 2 MB so high-rate 768kHz / DSD512 streams never drop on TX
        let sndbuf: libc::c_int = 2 * 1024 * 1024;
        unsafe {
            libc::setsockopt(
                udp.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_SNDBUF,
                &sndbuf as *const _ as *const libc::c_void,
                std::mem::size_of::<libc::c_int>() as libc::socklen_t,
            );
        }
        udp.connect(self.target)
            .map_err(|e| format!("UDP connect {}: {e}", self.target))?;
        let udp_for_reader = udp
            .try_clone()
            .map_err(|e| format!("UDP clone: {e}"))?;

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

    fn push_audio(&mut self, alsa_bytes: &[u8]) -> Result<(), String> {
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
        let mut burst_sent = 0usize;
        while self.pending_wire.len().saturating_sub(consumed) >= chunk_sz {
            // Smooth back-to-back microbursts (>4 full-MTU packets in a single period write)
            // so embedded ARMv7 GMAC RX descriptor rings never overflow on 768kHz / DSD512 bursts.
            if burst_sent > 0 && burst_sent.is_multiple_of(4) {
                thread::sleep(Duration::from_micros(35));
            }
            let payload = &self.pending_wire[consumed..consumed + chunk_sz];
            let send_ts_ns = self.session_start.elapsed().as_nanos() as u64;
            let hdr = UdpPacketHeader {
                version: 2,
                format_id: self.current_format_id,
                flags: 0,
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
            self.shared
                .record_packet(self.flush_epoch, self.next_seq, pkt);
            self.next_seq = self.next_seq.wrapping_add(1);
            consumed += chunk_sz;
            burst_sent += 1;
        }
        if consumed > 0 {
            self.pending_wire.drain(..consumed);
        }
        Ok(())
    }

    fn drain_tail(&mut self) -> Result<(), String> {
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
        let hdr = UdpPacketHeader {
            version: 2,
            format_id: self.current_format_id,
            flags: 0,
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
        self.shared
            .record_packet(self.flush_epoch, self.next_seq, pkt);
        self.next_seq = self.next_seq.wrapping_add(1);
        self.pending_wire.clear();
        Ok(())
    }

    fn pause(&mut self, paused: bool) -> Result<(), String> {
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

    fn flush_internal(&mut self, reason: &str) -> Result<(), String> {
        self.pending_wire.clear();
        if self.shared.stopped.load(Ordering::Relaxed) {
            return Ok(());
        }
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
        if let Err(e) = tcp.write_all(&encode_ndjson(&msg)?) {
            debug!(target = %self.target, error = %e, "send flush failed (session closed)");
            return Ok(());
        }

        let guard = self.shared.flush_acked_epoch.lock().unwrap();
        let (guard, _) = self
            .shared
            .flush_cv
            .wait_timeout_while(guard, Duration::from_millis(250), |ack| {
                *ack != Some(new_epoch) && !self.shared.stopped.load(Ordering::Relaxed)
            })
            .unwrap();
        if *guard != Some(new_epoch) && !self.shared.stopped.load(Ordering::Relaxed) {
            debug!(target = %self.target, new_epoch, "flush_ack timed out");
        }
        self.flush_epoch = new_epoch;
        self.next_seq = 0;
        self.paused = false;
        self.shared.clear_ring();
        self.atomics.reset_epoch(new_epoch);
        Ok(())
    }

    fn disconnect(&mut self) {
        self.shared.intentional_stop.store(true, Ordering::Release);
        self.shared.stopped.store(true, Ordering::Release);
        self.shared.flush_cv.notify_all();
        if let Some(tcp) = self.tcp_writer.take() {
            let _ = tcp.shutdown(std::net::Shutdown::Both);
        }
        self.udp_socket = None;
        if let Some(handle) = self.reader_thread.take() {
            let _ = handle.join();
        }
        self.current_spec = None;
        self.paused = false;
        self.pending_wire.clear();
        self.shared.clear_ring();
        self.atomics.reset_epoch(0);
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
                                    shared
                                        .atomics
                                        .retransmits_sent
                                        .fetch_add(1, Ordering::Relaxed);
                                }
                            }
                        }

                        // Ignore stale in-flight reports belonging to a previous flushed epoch
                        if rep.epoch != shared.atomics.current_epoch.load(Ordering::Acquire) {
                            continue;
                        }

                        let prev_lost = shared
                            .atomics
                            .lost_count_total
                            .swap(rep.lost_count_total, Ordering::Relaxed);
                        let prev_rtx = shared
                            .atomics
                            .retransmit_count
                            .swap(rep.retransmit_count, Ordering::Relaxed);
                        shared
                            .atomics
                            .play_seq
                            .store(rep.play_seq, Ordering::Relaxed);

                        let packed = shared.atomics.rate_and_frames.load(Ordering::Relaxed);
                        let alsa_rate = (packed >> 32) as u32;
                        let frames_per_pkt = (packed & 0xFFFF_FFFF) as u32;
                        let queued_pkts = rep.head_seq.wrapping_sub(rep.play_seq);
                        let est_s = if alsa_rate > 0 && frames_per_pkt > 0 && queued_pkts < 100_000
                        {
                            let from_seq = (queued_pkts as f64 * frames_per_pkt as f64)
                                / (alsa_rate as f64);
                            from_seq.max(rep.buffer_seconds)
                        } else {
                            rep.buffer_seconds
                        };
                        let est_ns = (est_s.max(0.0) * 1_000_000_000.0).round() as i64;
                        shared.atomics.est_buf_ns.store(est_ns, Ordering::Relaxed);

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
                        if st.epoch != shared.atomics.current_epoch.load(Ordering::Acquire) {
                            continue;
                        }
                        debug!(
                            %target,
                            epoch = st.epoch,
                            reason = %st.start_reason,
                            mode = %st.audio_mode,
                            rate = st.sample_rate,
                            "CMSP audio_started"
                        );
                        shared.atomics.audio_started.store(true, Ordering::Relaxed);
                        shared
                            .atomics
                            .play_seq
                            .store(st.first_play_seq, Ordering::Relaxed);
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
    shared.stopped.store(true, Ordering::Release);
    if !shared.intentional_stop.load(Ordering::Acquire) {
        warn!(%target, "CMSP TCP control connection dropped unexpectedly — signaling ALSA -EIO");
        shared.atomics.aborted.store(true, Ordering::Release);
    }
    shared.flush_cv.notify_all();
}
