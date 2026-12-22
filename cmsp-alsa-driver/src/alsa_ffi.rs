#![allow(non_camel_case_types, clippy::missing_safety_doc)]

use std::collections::{HashMap, HashSet};
use std::ffi::{CStr, CString, c_char, c_int, c_long, c_uint, c_ulong, c_ushort, c_void};
use std::net::SocketAddr;
use std::panic::catch_unwind;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use tracing::{debug, error, info, warn};

use crate::convert::{
    NegotiatedStreamSpec, SND_PCM_FORMAT_DSD_U32_BE, SND_PCM_FORMAT_DSD_U32_LE,
    SND_PCM_FORMAT_FLOAT_LE, SND_PCM_FORMAT_S16_LE, SND_PCM_FORMAT_S24_3LE, SND_PCM_FORMAT_S24_LE,
    SND_PCM_FORMAT_S32_LE,
};
use crate::protocol::CmspFormat;
use crate::registry::{
    MAX_VIRTUAL_CARDS, VIRTUAL_CARD_BASE, VirtualCmspCard, apply_dac_info,
    probe_endpoint_capabilities, registry, truncate_utf8,
};
use crate::sender::CmspStreamHandle;

// ---- ALSA C ABI types & constants (Linux alsa-lib 1.2.x) ----

pub type snd_pcm_t = c_void;
pub type snd_ctl_t = c_void;
pub type snd_mixer_t = c_void;
pub type snd_config_t = c_void;
pub type snd_output_t = c_void;
pub type snd_pcm_hw_params_t = c_void;
pub type snd_pcm_sw_params_t = c_void;
pub type snd_ctl_card_info_t = c_void;
pub type snd_pcm_info_t = c_void;
pub type snd_ctl_elem_info_t = c_void;
pub type snd_ctl_elem_value_t = c_void;
pub type snd_pcm_chmap_t = c_void;
pub type snd_pcm_chmap_query_t = c_void;

pub type snd_pcm_uframes_t = c_ulong;
pub type snd_pcm_sframes_t = c_long;
pub type snd_pcm_stream_t = c_int;
pub type snd_pcm_state_t = c_int;
pub type snd_pcm_access_t = c_int;
pub type snd_pcm_format_t = c_int;

const SND_PCM_STREAM_PLAYBACK: snd_pcm_stream_t = 0;
const SND_PCM_ACCESS_RW_INTERLEAVED: c_uint = 3;

const SND_PCM_IOPLUG_VERSION: c_uint = (1 << 16) | (0 << 8) | 2;
const SND_PCM_IOPLUG_FLAG_LISTED: c_uint = 1 << 0;
const SND_PCM_IOPLUG_FLAG_MONOTONIC: c_uint = 1 << 1;

const SND_PCM_IOPLUG_HW_ACCESS: c_int = 0;
const SND_PCM_IOPLUG_HW_FORMAT: c_int = 1;
const SND_PCM_IOPLUG_HW_CHANNELS: c_int = 2;
const SND_PCM_IOPLUG_HW_RATE: c_int = 3;
const SND_PCM_IOPLUG_HW_PERIOD_BYTES: c_int = 4;
const SND_PCM_IOPLUG_HW_BUFFER_BYTES: c_int = 5;
const SND_PCM_IOPLUG_HW_PERIODS: c_int = 6;

#[repr(C)]
pub struct snd_pcm_channel_area_t {
    pub addr: *mut c_void,
    pub first: c_uint,
    pub step: c_uint,
}

#[repr(C)]
pub struct snd_pcm_ioplug_t {
    pub version: c_uint,
    pub name: *const c_char,
    pub flags: c_uint,
    pub poll_fd: c_int,
    pub poll_events: c_uint,
    pub mmap_rw: c_uint,
    pub callback: *const snd_pcm_ioplug_callback_t,
    pub private_data: *mut c_void,
    pub pcm: *mut snd_pcm_t,

    pub stream: snd_pcm_stream_t,
    pub state: snd_pcm_state_t,
    pub appl_ptr: snd_pcm_uframes_t,
    pub hw_ptr: snd_pcm_uframes_t,
    pub nonblock: c_int,

    pub access: snd_pcm_access_t,
    pub format: snd_pcm_format_t,
    pub channels: c_uint,
    pub rate: c_uint,
    pub period_size: snd_pcm_uframes_t,
    pub buffer_size: snd_pcm_uframes_t,
}

#[repr(C)]
pub struct snd_pcm_ioplug_callback_t {
    pub start: Option<unsafe extern "C" fn(*mut snd_pcm_ioplug_t) -> c_int>,
    pub stop: Option<unsafe extern "C" fn(*mut snd_pcm_ioplug_t) -> c_int>,
    pub pointer: Option<unsafe extern "C" fn(*mut snd_pcm_ioplug_t) -> snd_pcm_sframes_t>,
    pub transfer: Option<
        unsafe extern "C" fn(
            *mut snd_pcm_ioplug_t,
            *const snd_pcm_channel_area_t,
            snd_pcm_uframes_t,
            snd_pcm_uframes_t,
        ) -> snd_pcm_sframes_t,
    >,
    pub close: Option<unsafe extern "C" fn(*mut snd_pcm_ioplug_t) -> c_int>,
    pub hw_params:
        Option<unsafe extern "C" fn(*mut snd_pcm_ioplug_t, *mut snd_pcm_hw_params_t) -> c_int>,
    pub hw_free: Option<unsafe extern "C" fn(*mut snd_pcm_ioplug_t) -> c_int>,
    pub sw_params:
        Option<unsafe extern "C" fn(*mut snd_pcm_ioplug_t, *mut snd_pcm_sw_params_t) -> c_int>,
    pub prepare: Option<unsafe extern "C" fn(*mut snd_pcm_ioplug_t) -> c_int>,
    pub drain: Option<unsafe extern "C" fn(*mut snd_pcm_ioplug_t) -> c_int>,
    pub pause: Option<unsafe extern "C" fn(*mut snd_pcm_ioplug_t, c_int) -> c_int>,
    pub resume: Option<unsafe extern "C" fn(*mut snd_pcm_ioplug_t) -> c_int>,
    pub poll_descriptors_count: Option<unsafe extern "C" fn(*mut snd_pcm_ioplug_t) -> c_int>,
    pub poll_descriptors: Option<
        unsafe extern "C" fn(*mut snd_pcm_ioplug_t, *mut libc::pollfd, c_uint) -> c_int,
    >,
    pub poll_revents: Option<
        unsafe extern "C" fn(
            *mut snd_pcm_ioplug_t,
            *mut libc::pollfd,
            c_uint,
            *mut c_ushort,
        ) -> c_int,
    >,
    pub dump: Option<unsafe extern "C" fn(*mut snd_pcm_ioplug_t, *mut snd_output_t)>,
    pub delay:
        Option<unsafe extern "C" fn(*mut snd_pcm_ioplug_t, *mut snd_pcm_sframes_t) -> c_int>,
    pub query_chmaps:
        Option<unsafe extern "C" fn(*mut snd_pcm_ioplug_t) -> *mut *mut snd_pcm_chmap_query_t>,
    pub get_chmap: Option<unsafe extern "C" fn(*mut snd_pcm_ioplug_t) -> *mut snd_pcm_chmap_t>,
    pub set_chmap:
        Option<unsafe extern "C" fn(*mut snd_pcm_ioplug_t, *const snd_pcm_chmap_t) -> c_int>,
}

unsafe impl Sync for snd_pcm_ioplug_callback_t {}

static IOPLUG_CALLBACKS: snd_pcm_ioplug_callback_t = snd_pcm_ioplug_callback_t {
    start: Some(ioplug_start),
    stop: Some(ioplug_stop),
    pointer: Some(ioplug_pointer),
    transfer: Some(ioplug_transfer),
    close: Some(ioplug_close),
    hw_params: Some(ioplug_hw_params),
    hw_free: Some(ioplug_hw_free),
    sw_params: None,
    prepare: Some(ioplug_prepare),
    drain: Some(ioplug_drain),
    pause: Some(ioplug_pause),
    resume: None,
    poll_descriptors_count: None,
    poll_descriptors: None,
    poll_revents: Some(ioplug_poll_revents),
    dump: None,
    delay: Some(ioplug_delay),
    query_chmaps: None,
    get_chmap: None,
    set_chmap: None,
};

struct RealAlsa {
    snd_card_next: unsafe extern "C" fn(*mut c_int) -> c_int,
    snd_ctl_open: unsafe extern "C" fn(*mut *mut snd_ctl_t, *const c_char, c_int) -> c_int,
    snd_ctl_close: unsafe extern "C" fn(*mut snd_ctl_t) -> c_int,
    snd_ctl_card_info: unsafe extern "C" fn(*mut snd_ctl_t, *mut snd_ctl_card_info_t) -> c_int,
    snd_ctl_pcm_next_device: unsafe extern "C" fn(*mut snd_ctl_t, *mut c_int) -> c_int,
    snd_ctl_pcm_info: unsafe extern "C" fn(*mut snd_ctl_t, *mut snd_pcm_info_t) -> c_int,
    snd_ctl_elem_info: unsafe extern "C" fn(*mut snd_ctl_t, *mut snd_ctl_elem_info_t) -> c_int,
    snd_ctl_elem_read: unsafe extern "C" fn(*mut snd_ctl_t, *mut snd_ctl_elem_value_t) -> c_int,
    snd_mixer_attach: unsafe extern "C" fn(*mut snd_mixer_t, *const c_char) -> c_int,
    snd_pcm_open:
        unsafe extern "C" fn(*mut *mut snd_pcm_t, *const c_char, snd_pcm_stream_t, c_int) -> c_int,
    snd_pcm_info: unsafe extern "C" fn(*mut snd_pcm_t, *mut snd_pcm_info_t) -> c_int,
    snd_pcm_hw_params_any:
        unsafe extern "C" fn(*mut snd_pcm_t, *mut snd_pcm_hw_params_t) -> c_int,
    snd_pcm_hw_params_test_rate:
        unsafe extern "C" fn(*mut snd_pcm_t, *mut snd_pcm_hw_params_t, c_uint, c_int) -> c_int,
    snd_pcm_hw_params_test_format:
        unsafe extern "C" fn(*mut snd_pcm_t, *mut snd_pcm_hw_params_t, snd_pcm_format_t) -> c_int,
    snd_pcm_hw_params_get_format:
        unsafe extern "C" fn(*const snd_pcm_hw_params_t, *mut snd_pcm_format_t) -> c_int,
    snd_pcm_hw_params_get_rate:
        unsafe extern "C" fn(*const snd_pcm_hw_params_t, *mut c_uint, *mut c_int) -> c_int,
    snd_pcm_ioplug_create:
        unsafe extern "C" fn(*mut snd_pcm_ioplug_t, *const c_char, snd_pcm_stream_t, c_int) -> c_int,
    snd_pcm_ioplug_delete: unsafe extern "C" fn(*mut snd_pcm_ioplug_t) -> c_int,
    snd_pcm_ioplug_set_param_list:
        unsafe extern "C" fn(*mut snd_pcm_ioplug_t, c_int, c_uint, *const c_uint) -> c_int,
    snd_pcm_ioplug_set_param_minmax:
        unsafe extern "C" fn(*mut snd_pcm_ioplug_t, c_int, c_uint, c_uint) -> c_int,
    snd_config_search:
        Option<unsafe extern "C" fn(*const snd_config_t, *const c_char, *mut *mut snd_config_t) -> c_int>,
    snd_config_get_string:
        Option<unsafe extern "C" fn(*const snd_config_t, *mut *const c_char) -> c_int>,
}

static REAL_ALSA: OnceLock<RealAlsa> = OnceLock::new();

unsafe fn load_sym(lib: *mut c_void, name: &[u8]) -> *mut c_void {
    unsafe {
        let p = libc::dlsym(libc::RTLD_NEXT, name.as_ptr() as *const c_char);
        if !p.is_null() {
            return p;
        }
        if !lib.is_null() {
            let p2 = libc::dlsym(lib, name.as_ptr() as *const c_char);
            if !p2.is_null() {
                return p2;
            }
        }
        panic!(
            "cmsp-alsa-driver: required libasound symbol missing: {}",
            String::from_utf8_lossy(name)
        );
    }
}

unsafe fn load_opt_sym(lib: *mut c_void, name: &[u8]) -> *mut c_void {
    unsafe {
        let p = libc::dlsym(libc::RTLD_NEXT, name.as_ptr() as *const c_char);
        if !p.is_null() {
            return p;
        }
        if !lib.is_null() {
            return libc::dlsym(lib, name.as_ptr() as *const c_char);
        }
        std::ptr::null_mut()
    }
}

fn real_alsa() -> &'static RealAlsa {
    REAL_ALSA.get_or_init(|| unsafe {
        let lib = libc::dlopen(
            b"libasound.so.2\0".as_ptr() as *const c_char,
            libc::RTLD_LAZY | libc::RTLD_GLOBAL,
        );
        macro_rules! sym {
            ($n:literal) => {
                std::mem::transmute(load_sym(lib, concat!($n, "\0").as_bytes()))
            };
        }
        let search_ptr = load_opt_sym(lib, b"snd_config_search\0");
        let get_str_ptr = load_opt_sym(lib, b"snd_config_get_string\0");

        RealAlsa {
            snd_card_next: sym!("snd_card_next"),
            snd_ctl_open: sym!("snd_ctl_open"),
            snd_ctl_close: sym!("snd_ctl_close"),
            snd_ctl_card_info: sym!("snd_ctl_card_info"),
            snd_ctl_pcm_next_device: sym!("snd_ctl_pcm_next_device"),
            snd_ctl_pcm_info: sym!("snd_ctl_pcm_info"),
            snd_ctl_elem_info: sym!("snd_ctl_elem_info"),
            snd_ctl_elem_read: sym!("snd_ctl_elem_read"),
            snd_mixer_attach: sym!("snd_mixer_attach"),
            snd_pcm_open: sym!("snd_pcm_open"),
            snd_pcm_info: sym!("snd_pcm_info"),
            snd_pcm_hw_params_any: sym!("snd_pcm_hw_params_any"),
            snd_pcm_hw_params_test_rate: sym!("snd_pcm_hw_params_test_rate"),
            snd_pcm_hw_params_test_format: sym!("snd_pcm_hw_params_test_format"),
            snd_pcm_hw_params_get_format: sym!("snd_pcm_hw_params_get_format"),
            snd_pcm_hw_params_get_rate: sym!("snd_pcm_hw_params_get_rate"),
            snd_pcm_ioplug_create: sym!("snd_pcm_ioplug_create"),
            snd_pcm_ioplug_delete: sym!("snd_pcm_ioplug_delete"),
            snd_pcm_ioplug_set_param_list: sym!("snd_pcm_ioplug_set_param_list"),
            snd_pcm_ioplug_set_param_minmax: sym!("snd_pcm_ioplug_set_param_minmax"),
            snd_config_search: if search_ptr.is_null() {
                None
            } else {
                Some(std::mem::transmute(search_ptr))
            },
            snd_config_get_string: if get_str_ptr.is_null() {
                None
            } else {
                Some(std::mem::transmute(get_str_ptr))
            },
        }
    })
}

fn is_shim_active_for_process() -> bool {
    static ACTIVE: OnceLock<bool> = OnceLock::new();
    *ACTIVE.get_or_init(|| {
        if std::env::var("CMSP_FORCE_SHIM")
            .ok()
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        {
            crate::init_logging();
            return true;
        }
        let comm = std::fs::read_to_string("/proc/self/comm").unwrap_or_default();
        let trimmed = comm.trim();
        let active = trimmed.starts_with("RAATServer");
        if active {
            crate::init_logging();
            info!(comm = trimmed, pid = std::process::id(), "CMSP RAATServer ALSA shim active");
        }
        active
    })
}

struct VirtualCtl {
    card: VirtualCmspCard,
}

#[derive(Clone)]
struct VirtualPcmMeta {
    card: VirtualCmspCard,
}

fn open_ctls() -> &'static Mutex<HashSet<usize>> {
    static SET: OnceLock<Mutex<HashSet<usize>>> = OnceLock::new();
    SET.get_or_init(|| Mutex::new(HashSet::new()))
}

fn open_pcms() -> &'static Mutex<HashMap<usize, VirtualPcmMeta>> {
    static MAP: OnceLock<Mutex<HashMap<usize, VirtualPcmMeta>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

unsafe fn write_c_field(base: *mut u8, offset: usize, cap: usize, text: &str) {
    unsafe {
        let dst = std::slice::from_raw_parts_mut(base.add(offset), cap);
        dst.fill(0);
        let safe = truncate_utf8(text, cap.saturating_sub(1));
        let bytes = safe.as_bytes();
        let n = bytes.len().min(cap.saturating_sub(1));
        dst[..n].copy_from_slice(&bytes[..n]);
    }
}

fn monotonic_ns() -> u64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    unsafe {
        libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts);
    }
    (ts.tv_sec as u64)
        .saturating_mul(1_000_000_000)
        .saturating_add(ts.tv_nsec as u64)
}

// ---- Virtual ALSA ioplug PCM Engine ----

struct IoplugContext {
    io: snd_pcm_ioplug_t,
    c_name: CString,
    card: VirtualCmspCard,
    timer_fd: c_int,
    target_buf_s: f64,
    stream: CmspStreamHandle,
    spec: Option<NegotiatedStreamSpec>,
    running: bool,
    draining: bool,
    written_frames: u64,
    played_frames_f64: f64,
    clock_anchor_ns: u64,
}

impl IoplugContext {
    /// Advances the ALSA hardware pointer with sub-sample f64 precision (zero integer
    /// truncation drift even under high-frequency polling) and applies a gentle proportional
    /// crystal-lock trim (+/- 0.15%) derived from the receiver's `head_seq - play_seq` queue
    /// depth so Roon stays locked to the remote DAC's hardware crystal without underruns.
    fn current_played_frames(&mut self, now_ns: u64) -> u64 {
        if !self.running || self.io.rate == 0 {
            return self.played_frames_f64.floor() as u64;
        }
        let elapsed_ns = now_ns.saturating_sub(self.clock_anchor_ns);
        if elapsed_ns == 0 {
            return self.played_frames_f64.floor() as u64;
        }
        self.clock_anchor_ns = now_ns;

        let (est_buf_s, started, _, _) = self.stream.telemetry();
        let trim = if started && est_buf_s >= 0.0 {
            // Positive err_s means receiver queue is below target -> advance slightly faster
            // so Roon feeds slightly more frames until the receiver buffer settles at target_buf_s.
            let err_s = self.target_buf_s - est_buf_s;
            (err_s * 0.015).clamp(-0.0015, 0.0015)
        } else {
            0.0
        };
        let eff_rate = self.io.rate as f64 * (1.0 + trim);
        let delta_f = (elapsed_ns as f64 * eff_rate) / 1_000_000_000.0;
        self.played_frames_f64 += delta_f;
        let max_f = self.written_frames as f64;
        if self.played_frames_f64 >= max_f {
            self.played_frames_f64 = max_f;
        }
        self.played_frames_f64.floor() as u64
    }

    fn arm_timer(&self, interval_ns: u64) {
        let clamped_ns = interval_ns.clamp(1_000_000, 5_000_000);
        let spec = libc::itimerspec {
            it_interval: libc::timespec {
                tv_sec: (clamped_ns / 1_000_000_000) as libc::time_t,
                tv_nsec: (clamped_ns % 1_000_000_000) as libc::c_long,
            },
            it_value: libc::timespec {
                tv_sec: 0,
                tv_nsec: 1,
            },
        };
        unsafe {
            libc::timerfd_settime(self.timer_fd, 0, &spec, std::ptr::null_mut());
        }
    }

    fn disarm_timer(&self) {
        let zero = libc::itimerspec {
            it_interval: libc::timespec {
                tv_sec: 0,
                tv_nsec: 0,
            },
            it_value: libc::timespec {
                tv_sec: 0,
                tv_nsec: 0,
            },
        };
        unsafe {
            libc::timerfd_settime(self.timer_fd, 0, &zero, std::ptr::null_mut());
        }
    }
}

fn configure_ioplug_hw_constraints(io: *mut snd_pcm_ioplug_t, card: &VirtualCmspCard) -> c_int {
    let alsa = real_alsa();
    unsafe {
        let accesses: [c_uint; 1] = [SND_PCM_ACCESS_RW_INTERLEAVED];
        let rc = (alsa.snd_pcm_ioplug_set_param_list)(
            io,
            SND_PCM_IOPLUG_HW_ACCESS,
            accesses.len() as c_uint,
            accesses.as_ptr(),
        );
        if rc < 0 {
            return rc;
        }

        let mut formats: Vec<c_uint> = Vec::new();
        let has = |f: CmspFormat| card.supported_formats.is_empty() || card.supported_formats.contains(&f);
        if has(CmspFormat::PcmS16Le) || has(CmspFormat::PcmS32Le) {
            formats.push(SND_PCM_FORMAT_S16_LE as c_uint);
        }
        if has(CmspFormat::PcmS24_3Le) || has(CmspFormat::PcmS32Le) {
            formats.push(SND_PCM_FORMAT_S24_LE as c_uint);
            formats.push(SND_PCM_FORMAT_S24_3LE as c_uint);
        }
        if has(CmspFormat::PcmS32Le) {
            formats.push(SND_PCM_FORMAT_S32_LE as c_uint);
        }
        if has(CmspFormat::PcmFloat) {
            formats.push(SND_PCM_FORMAT_FLOAT_LE as c_uint);
        }
        if card.dsd_max_rate.is_some()
            && (has(CmspFormat::DsdU32Be) || has(CmspFormat::DsdU32Le))
        {
            formats.push(SND_PCM_FORMAT_DSD_U32_BE as c_uint);
            formats.push(SND_PCM_FORMAT_DSD_U32_LE as c_uint);
        }
        if formats.is_empty() {
            formats.push(SND_PCM_FORMAT_S32_LE as c_uint);
        }

        let rc = (alsa.snd_pcm_ioplug_set_param_list)(
            io,
            SND_PCM_IOPLUG_HW_FORMAT,
            formats.len() as c_uint,
            formats.as_ptr(),
        );
        if rc < 0 {
            return rc;
        }

        let max_ch = (card.channels_max as c_uint).clamp(2, 8);
        let rc = (alsa.snd_pcm_ioplug_set_param_minmax)(io, SND_PCM_IOPLUG_HW_CHANNELS, 2, max_ch);
        if rc < 0 {
            return rc;
        }

        let all_rates: [c_uint; 10] = [
            44_100, 48_000, 88_200, 96_000, 176_400, 192_000, 352_800, 384_000, 705_600, 768_000,
        ];
        let dsd_alsa_max = card
            .dsd_max_rate
            .map(|m| (m * 44_100) / 32)
            .unwrap_or(0);
        let max_rate = card.pcm_max_rate.max(dsd_alsa_max).max(44_100);
        let rates: Vec<c_uint> = all_rates
            .iter()
            .copied()
            .filter(|r| *r <= max_rate)
            .collect();
        let rc = (alsa.snd_pcm_ioplug_set_param_list)(
            io,
            SND_PCM_IOPLUG_HW_RATE,
            rates.len() as c_uint,
            rates.as_ptr(),
        );
        if rc < 0 {
            return rc;
        }

        let rc = (alsa.snd_pcm_ioplug_set_param_minmax)(
            io,
            SND_PCM_IOPLUG_HW_PERIOD_BYTES,
            1024,
            1024 * 1024,
        );
        if rc < 0 {
            return rc;
        }
        let rc = (alsa.snd_pcm_ioplug_set_param_minmax)(
            io,
            SND_PCM_IOPLUG_HW_BUFFER_BYTES,
            4096,
            4 * 1024 * 1024,
        );
        if rc < 0 {
            return rc;
        }
        (alsa.snd_pcm_ioplug_set_param_minmax)(io, SND_PCM_IOPLUG_HW_PERIODS, 2, 32)
    }
}

fn create_cmsp_ioplug_pcm(
    pcmp: *mut *mut snd_pcm_t,
    pcm_name: &str,
    card: VirtualCmspCard,
    stream: snd_pcm_stream_t,
    mode: c_int,
) -> c_int {
    if stream != SND_PCM_STREAM_PLAYBACK {
        return -libc::EINVAL;
    }
    let alsa = real_alsa();
    let cfg = registry().config().clone();
    let target_buf_s = (cfg.start_play_time_ms as f64 / 1000.0) + 0.05;

    let timer_fd = unsafe {
        libc::timerfd_create(
            libc::CLOCK_MONOTONIC,
            libc::TFD_NONBLOCK | libc::TFD_CLOEXEC,
        )
    };
    if timer_fd < 0 {
        return -libc::ENOMEM;
    }

    let c_name = CString::new(pcm_name).unwrap_or_else(|_| CString::new("cmsp").unwrap());
    let stream_handle = CmspStreamHandle::new(card.addr, card.dac_card_index, cfg);

    let mut ctx = Box::new(IoplugContext {
        io: unsafe { std::mem::zeroed() },
        c_name,
        card: card.clone(),
        timer_fd,
        target_buf_s,
        stream: stream_handle,
        spec: None,
        running: false,
        draining: false,
        written_frames: 0,
        played_frames_f64: 0.0,
        clock_anchor_ns: 0,
    });

    ctx.io.version = SND_PCM_IOPLUG_VERSION;
    ctx.io.name = ctx.c_name.as_ptr();
    ctx.io.flags = SND_PCM_IOPLUG_FLAG_LISTED | SND_PCM_IOPLUG_FLAG_MONOTONIC;
    ctx.io.poll_fd = timer_fd;
    ctx.io.poll_events = libc::POLLIN as c_uint;
    ctx.io.mmap_rw = 0;
    ctx.io.callback = &IOPLUG_CALLBACKS;

    let raw_ctx = Box::into_raw(ctx);
    unsafe {
        (*raw_ctx).io.private_data = raw_ctx as *mut c_void;
        let rc = (alsa.snd_pcm_ioplug_create)(
            &mut (*raw_ctx).io,
            (*raw_ctx).c_name.as_ptr(),
            stream,
            mode,
        );
        if rc < 0 {
            libc::close((*raw_ctx).timer_fd);
            drop(Box::from_raw(raw_ctx));
            return rc;
        }
        let c_rc = configure_ioplug_hw_constraints(&mut (*raw_ctx).io, &(*raw_ctx).card);
        if c_rc < 0 {
            (alsa.snd_pcm_ioplug_delete)(&mut (*raw_ctx).io);
            return c_rc;
        }
        let pcm_ptr = (*raw_ctx).io.pcm;
        *pcmp = pcm_ptr;
        registry().mark_stream_active(card.addr);
        open_pcms()
            .lock()
            .unwrap()
            .insert(pcm_ptr as usize, VirtualPcmMeta { card });
        // Arm timer so initial pre-fill polling in SND_PCM_STATE_PREPARED never stalls
        (*raw_ctx).arm_timer(2_000_000);
    }
    0
}

// ---- ALSA ioplug Callbacks ----

unsafe extern "C" fn ioplug_hw_params(
    io: *mut snd_pcm_ioplug_t,
    _params: *mut snd_pcm_hw_params_t,
) -> c_int {
    catch_unwind(|| unsafe {
        let ctx = &mut *((*io).private_data as *mut IoplugContext);
        match NegotiatedStreamSpec::from_alsa(
            (*io).format,
            (*io).rate,
            (*io).channels as u8,
            &ctx.card.supported_formats,
        ) {
            Ok(spec) => {
                // Enforce hardware PCM / DSD rate ceilings even for ALSA CLI clients (`aplay`, `mpd`)
                // that call `snd_pcm_hw_params_set_rate` directly without `snd_pcm_hw_params_test_rate`.
                if let Some(req_dsd) = spec.dsd_multiplier() {
                    match ctx.card.dsd_max_rate {
                        Some(max_d) if req_dsd <= max_d => {}
                        _ => return -libc::EINVAL,
                    }
                } else if spec.alsa_rate > ctx.card.pcm_max_rate {
                    return -libc::EINVAL;
                }
                debug!(
                    target = %ctx.card.addr,
                    alsa_format = (*io).format,
                    alsa_rate = (*io).rate,
                    wire_format = spec.wire_format.as_str(),
                    wire_rate = spec.wire_sample_rate,
                    "CMSP hw_params negotiated"
                );
                ctx.spec = Some(spec);
                0
            }
            Err(e) => {
                warn!(error = %e, "CMSP hw_params rejected");
                -libc::EINVAL
            }
        }
    })
    .unwrap_or(-libc::EIO)
}

unsafe extern "C" fn ioplug_hw_free(io: *mut snd_pcm_ioplug_t) -> c_int {
    catch_unwind(|| unsafe {
        let ctx = &mut *((*io).private_data as *mut IoplugContext);
        ctx.disarm_timer();
        ctx.running = false;
        ctx.draining = false;
        ctx.spec = None;
        0
    })
    .unwrap_or(0)
}

unsafe extern "C" fn ioplug_prepare(io: *mut snd_pcm_ioplug_t) -> c_int {
    catch_unwind(|| unsafe {
        let ctx = &mut *((*io).private_data as *mut IoplugContext);
        let Some(spec) = ctx.spec else {
            return -libc::EINVAL;
        };
        ctx.running = false;
        ctx.draining = false;
        ctx.written_frames = 0;
        ctx.played_frames_f64 = 0.0;
        ctx.clock_anchor_ns = monotonic_ns();
        ctx.disarm_timer();

        if let Err(e) = ctx.stream.prepare(spec) {
            let msg = e.to_string();
            let gone = msg.contains("Connection refused")
                || msg.contains("os error 111")
                || msg.contains("Connection reset")
                || msg.contains("Host is unreachable")
                || msg.contains("Network is unreachable");
            error!(error = %msg, target = %ctx.card.addr, "CMSP prepare failed");
            // Back off so ALSA callers cannot spin-loop thousands of TCP connects/sec
            // while an endpoint is shutting down; return -ENODEV so Roon cleanly tears down.
            std::thread::sleep(std::time::Duration::from_millis(200));
            return if gone { -libc::ENODEV } else { -libc::EIO };
        }

        // Re-arm timerfd in SND_PCM_STATE_PREPARED so poll()-first non-blocking ALSA clients
        // (`mpv`, PipeWire, `ffmpeg`, or post-XRUN prepare) receive immediate POLLOUT readiness.
        let period_ns = if (*io).rate > 0 && (*io).period_size > 0 {
            ((*io).period_size as u64 * 1_000_000_000) / ((*io).rate as u64 * 2)
        } else {
            2_000_000
        };
        ctx.arm_timer(period_ns);
        0
    })
    .unwrap_or(-libc::EIO)
}

unsafe extern "C" fn ioplug_start(io: *mut snd_pcm_ioplug_t) -> c_int {
    catch_unwind(|| unsafe {
        let ctx = &mut *((*io).private_data as *mut IoplugContext);
        ctx.running = true;
        ctx.draining = false;
        ctx.clock_anchor_ns = monotonic_ns();
        let period_ns = if (*io).rate > 0 && (*io).period_size > 0 {
            ((*io).period_size as u64 * 1_000_000_000) / ((*io).rate as u64 * 2)
        } else {
            2_000_000
        };
        ctx.arm_timer(period_ns);
        0
    })
    .unwrap_or(-libc::EIO)
}

unsafe extern "C" fn ioplug_stop(io: *mut snd_pcm_ioplug_t) -> c_int {
    catch_unwind(|| unsafe {
        let ctx = &mut *((*io).private_data as *mut IoplugContext);
        ctx.disarm_timer();
        ctx.running = false;
        ctx.draining = false;
        ctx.stream.stop(true);
        0
    })
    .unwrap_or(0)
}

unsafe extern "C" fn ioplug_drain(io: *mut snd_pcm_ioplug_t) -> c_int {
    catch_unwind(|| unsafe {
        let ctx = &mut *((*io).private_data as *mut IoplugContext);
        ctx.draining = true;
        let _ = ctx.stream.drain_tail();
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while ctx.running && std::time::Instant::now() < deadline {
            let played = ctx.current_played_frames(monotonic_ns());
            if played >= ctx.written_frames {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        // Also allow the remote receiver's ~200-250 ms pre-roll ring buffer (plus short sub-buffer clips
        // where `ioplug_start` never ran) to finish playing out on the DAC before close/flush.
        if ctx.written_frames > 0 && (*io).rate > 0 {
            let unplayed = if ctx.running {
                0
            } else {
                ctx.written_frames
                    .saturating_sub(ctx.played_frames_f64.floor() as u64)
            };
            let local_ms = (unplayed * 1000) / (*io).rate as u64;
            let remote_ms = (ctx.target_buf_s * 1000.0).round().max(0.0) as u64;
            let wait_ms = (local_ms + remote_ms).min(2500);
            if wait_ms > 0 {
                std::thread::sleep(Duration::from_millis(wait_ms));
            }
        }
        ctx.played_frames_f64 = ctx.written_frames as f64;
        ctx.disarm_timer();
        ctx.running = false;
        ctx.draining = false;
        0
    })
    .unwrap_or(0)
}

unsafe extern "C" fn ioplug_pause(io: *mut snd_pcm_ioplug_t, enable: c_int) -> c_int {
    catch_unwind(|| unsafe {
        let ctx = &mut *((*io).private_data as *mut IoplugContext);
        let now = monotonic_ns();
        if enable != 0 {
            let _ = ctx.current_played_frames(now);
            ctx.running = false;
            ctx.disarm_timer();
            let _ = ctx.stream.pause(true);
        } else {
            ctx.clock_anchor_ns = now;
            ctx.running = true;
            let period_ns = if (*io).rate > 0 && (*io).period_size > 0 {
                ((*io).period_size as u64 * 1_000_000_000) / ((*io).rate as u64 * 2)
            } else {
                2_000_000
            };
            ctx.arm_timer(period_ns);
            let _ = ctx.stream.pause(false);
        }
        0
    })
    .unwrap_or(0)
}

unsafe extern "C" fn ioplug_pointer(io: *mut snd_pcm_ioplug_t) -> snd_pcm_sframes_t {
    catch_unwind(|| unsafe {
        let ctx = &mut *((*io).private_data as *mut IoplugContext);
        if ctx.running && ctx.stream.is_aborted() {
            return -libc::EIO as snd_pcm_sframes_t;
        }
        let buf_sz = (*io).buffer_size as u64;
        if buf_sz == 0 {
            return 0;
        }
        let played = ctx.current_played_frames(monotonic_ns());
        (played % buf_sz) as snd_pcm_sframes_t
    })
    .unwrap_or(0)
}

unsafe extern "C" fn ioplug_delay(
    io: *mut snd_pcm_ioplug_t,
    delayp: *mut snd_pcm_sframes_t,
) -> c_int {
    catch_unwind(|| unsafe {
        if delayp.is_null() {
            return -libc::EINVAL;
        }
        let ctx = &mut *((*io).private_data as *mut IoplugContext);
        if ctx.stream.is_aborted() {
            return -libc::EIO;
        }
        let played = ctx.current_played_frames(monotonic_ns());
        // Report only the local ALSA ring buffer occupancy (0..buffer_size), matching standard
        // ALSA `hw:` card semantics so Roon RAATServer does not inflate `min_offset` and clip
        // ~290 ms of initial audio when resuming from Pause.
        let local_queued = ctx.written_frames.saturating_sub(played);
        *delayp = local_queued as snd_pcm_sframes_t;
        0
    })
    .unwrap_or(0)
}

unsafe extern "C" fn ioplug_poll_revents(
    io: *mut snd_pcm_ioplug_t,
    pfds: *mut libc::pollfd,
    nfds: c_uint,
    revents: *mut c_ushort,
) -> c_int {
    catch_unwind(|| unsafe {
        if pfds.is_null() || nfds == 0 || revents.is_null() {
            return -libc::EINVAL;
        }
        let ctx = &mut *((*io).private_data as *mut IoplugContext);
        if ctx.stream.is_aborted() {
            *revents = (libc::POLLERR | libc::POLLOUT) as c_ushort;
            return 0;
        }
        let played = ctx.current_played_frames(monotonic_ns());
        let queued = ctx.written_frames.saturating_sub(played);
        let buf_size = ((*io).buffer_size as u64).max(1);
        let period_size = ((*io).period_size as u64).max(1);
        let avail = buf_size.saturating_sub(queued);

        if avail >= period_size || (!ctx.running && avail > 0) {
            // Leave timerfd unread (level-triggered) while >= 1 period is available so
            // multi-period catch-up writes and initial pre-fill proceed without poll stalls.
            *revents = libc::POLLOUT as c_ushort;
        } else {
            let mut expirations: u64 = 0;
            let _ = libc::read(
                ctx.timer_fd,
                &mut expirations as *mut u64 as *mut c_void,
                std::mem::size_of::<u64>(),
            );
            *revents = 0;
        }
        0
    })
    .unwrap_or(-libc::EIO)
}

unsafe extern "C" fn ioplug_transfer(
    io: *mut snd_pcm_ioplug_t,
    areas: *const snd_pcm_channel_area_t,
    offset: snd_pcm_uframes_t,
    size: snd_pcm_uframes_t,
) -> snd_pcm_sframes_t {
    catch_unwind(|| unsafe {
        if areas.is_null() || size == 0 {
            return 0;
        }
        let ctx = &mut *((*io).private_data as *mut IoplugContext);
        if ctx.stream.is_aborted() {
            return -libc::ENODEV as snd_pcm_sframes_t;
        }
        let Some(spec) = ctx.spec else {
            return -libc::EINVAL as snd_pcm_sframes_t;
        };

        let ch = spec.channels as usize;
        let area_slice = std::slice::from_raw_parts(areas, ch);
        let a0 = &area_slice[0];
        let frame_bytes = spec.alsa_frame_bytes;
        let sample_bytes = frame_bytes / ch;

        let is_contiguous_interleaved = a0.first == 0
            && (a0.step as usize) == frame_bytes * 8
            && (1..ch).all(|i| {
                area_slice[i].addr == a0.addr
                    && area_slice[i].step == a0.step
                    && (area_slice[i].first as usize) == i * sample_bytes * 8
            });

        let res = if is_contiguous_interleaved {
            let start_ptr = (a0.addr as *const u8).add((offset as usize) * frame_bytes);
            let slice = std::slice::from_raw_parts(start_ptr, (size as usize) * frame_bytes);
            ctx.stream.push_audio(slice)
        } else {
            let frames = size as usize;
            let mut packed = Vec::with_capacity(frames * frame_bytes);
            for f in 0..frames {
                let frame_idx = (offset as usize + f) as c_uint;
                for a in area_slice {
                    let byte_off = ((a.first + frame_idx * a.step) / 8) as usize;
                    let p = (a.addr as *const u8).add(byte_off);
                    packed.extend_from_slice(std::slice::from_raw_parts(p, sample_bytes));
                }
            }
            ctx.stream.push_audio(&packed)
        };

        if let Err(e) = res {
            let msg = e.to_string();
            let gone = ctx.stream.is_aborted()
                || msg.contains("disconnected")
                || msg.contains("Connection refused")
                || msg.contains("Broken pipe");
            warn!(error = %msg, "CMSP ioplug_transfer failed");
            return if gone {
                -libc::ENODEV as snd_pcm_sframes_t
            } else {
                -libc::EIO as snd_pcm_sframes_t
            };
        }

        ctx.written_frames += size as u64;
        size as snd_pcm_sframes_t
    })
    .unwrap_or(-libc::EIO as snd_pcm_sframes_t)
}

unsafe extern "C" fn ioplug_close(io: *mut snd_pcm_ioplug_t) -> c_int {
    catch_unwind(|| unsafe {
        let pcm_ptr = (*io).pcm;
        if let Some(meta) = open_pcms().lock().unwrap().remove(&(pcm_ptr as usize)) {
            registry().mark_stream_inactive(meta.card.addr);
        }

        let ctx_ptr = (*io).private_data as *mut IoplugContext;
        if !ctx_ptr.is_null() {
            (*io).private_data = std::ptr::null_mut();
            let mut ctx = Box::from_raw(ctx_ptr);
            ctx.disarm_timer();
            ctx.stream.disconnect();
            libc::close(ctx.timer_fd);
            drop(ctx);
        }
        0
    })
    .unwrap_or(0)
}

// ---- Standard ALSA External Plugin Entry Point (`pcm.cmsp { type cmsp ... }`) ----

#[unsafe(no_mangle)]
pub static __snd_pcm_cmsp_open_dlsym_pcm_001: u8 = 0;

#[unsafe(no_mangle)]
pub unsafe extern "C" fn _snd_pcm_cmsp_open(
    pcmp: *mut *mut snd_pcm_t,
    name: *const c_char,
    _root: *mut snd_config_t,
    conf: *mut snd_config_t,
    stream: snd_pcm_stream_t,
    mode: c_int,
) -> c_int {
    catch_unwind(|| unsafe {
        crate::init_logging();
        let alsa = real_alsa();
        let pcm_name = if name.is_null() {
            "cmsp"
        } else {
            CStr::from_ptr(name).to_str().unwrap_or("cmsp")
        };

        let mut explicit_target: Option<SocketAddr> = None;
        if !conf.is_null()
            && let (Some(search), Some(get_str)) =
                (alsa.snd_config_search, alsa.snd_config_get_string)
        {
            let mut node: *mut snd_config_t = std::ptr::null_mut();
            if search(conf, b"target\0".as_ptr() as *const c_char, &mut node) >= 0
                && !node.is_null()
            {
                let mut val_ptr: *const c_char = std::ptr::null();
                if get_str(node, &mut val_ptr) >= 0
                    && !val_ptr.is_null()
                    && let Ok(s) = CStr::from_ptr(val_ptr).to_str()
                {
                    explicit_target = s.parse::<SocketAddr>().ok();
                }
            }
        }

        let reg = registry();
        let card = if let Some(addr) = explicit_target {
            let mut c = VirtualCmspCard {
                card_num: -1,
                card_id: "CMSPCLI".into(),
                card_name: format!("CMSP ({addr})"),
                long_name: format!("CMSP Direct ({addr})"),
                addr,
                device_uuid: None,
                mdns_fullname: None,
                dac_card_index: 0,
                supported_formats: VirtualCmspCard::default_formats(),
                pcm_max_rate: 768_000,
                dsd_max_rate: Some(512),
                channels_max: 2,
                probed: false,
                online: true,
                consecutive_failures: 0,
                is_static: true,
            };
            if let Ok(dac) = probe_endpoint_capabilities(addr, None, Duration::from_millis(400)) {
                apply_dac_info(&mut c, &dac);
            }
            c
        } else {
            let deadline = std::time::Instant::now() + Duration::from_millis(2500);
            loop {
                if let Some(c) = reg.first_card() {
                    break c;
                }
                if std::time::Instant::now() >= deadline {
                    error!("_snd_pcm_cmsp_open: no CMSP endpoints discovered on LAN");
                    return -libc::ENODEV;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        };

        create_cmsp_ioplug_pcm(pcmp, pcm_name, card, stream, mode)
    })
    .unwrap_or(-libc::EIO)
}

// ---- RAATServer Virtual Card Enumeration & Interception Hooks (LD_PRELOAD) ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn snd_card_next(rcard: *mut c_int) -> c_int {
    let alsa = real_alsa();
    if !is_shim_active_for_process() || rcard.is_null() {
        return unsafe { (alsa.snd_card_next)(rcard) };
    }
    catch_unwind(|| unsafe {
        let cur = *rcard;
        let vcards = registry().list_online_cards();
        let in_cmsp_range = (VIRTUAL_CARD_BASE..VIRTUAL_CARD_BASE + MAX_VIRTUAL_CARDS).contains(&cur);

        // Chain cleanly with real ALSA AND any downstream LD_PRELOAD shim (e.g. oaat-alsa-driver)
        if !in_cmsp_range {
            let rc = (alsa.snd_card_next)(rcard);
            if rc < 0 {
                return rc;
            }
            if *rcard == -1
                && let Some(first) = vcards.first()
            {
                *rcard = first.card_num;
            }
            return 0;
        }

        if let Some(next_v) = vcards.iter().find(|c| c.card_num > cur) {
            *rcard = next_v.card_num;
        } else {
            *rcard = -1;
        }
        0
    })
    .unwrap_or(-libc::EIO)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn snd_ctl_open(
    ctlp: *mut *mut snd_ctl_t,
    name: *const c_char,
    mode: c_int,
) -> c_int {
    let alsa = real_alsa();
    if !is_shim_active_for_process() || ctlp.is_null() || name.is_null() {
        return unsafe { (alsa.snd_ctl_open)(ctlp, name, mode) };
    }
    let name_str = match unsafe { CStr::from_ptr(name).to_str() } {
        Ok(s) => s,
        Err(_) => return unsafe { (alsa.snd_ctl_open)(ctlp, name, mode) },
    };

    if let Some(card) = registry().resolve_alsa_name(name_str) {
        let boxed = Box::new(VirtualCtl { card });
        let raw = Box::into_raw(boxed) as *mut snd_ctl_t;
        open_ctls().lock().unwrap().insert(raw as usize);
        unsafe {
            *ctlp = raw;
        }
        return 0;
    }

    unsafe { (alsa.snd_ctl_open)(ctlp, name, mode) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn snd_ctl_close(ctl: *mut snd_ctl_t) -> c_int {
    let alsa = real_alsa();
    if !ctl.is_null() && open_ctls().lock().unwrap().remove(&(ctl as usize)) {
        unsafe {
            drop(Box::from_raw(ctl as *mut VirtualCtl));
        }
        return 0;
    }
    unsafe { (alsa.snd_ctl_close)(ctl) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn snd_ctl_card_info(
    ctl: *mut snd_ctl_t,
    info: *mut snd_ctl_card_info_t,
) -> c_int {
    let alsa = real_alsa();
    if !ctl.is_null()
        && !info.is_null()
        && open_ctls().lock().unwrap().contains(&(ctl as usize))
    {
        return catch_unwind(|| unsafe {
            let vctl = &*(ctl as *const VirtualCtl);
            let base = info as *mut u8;
            std::ptr::write_bytes(base, 0, 376);
            *(base as *mut i32) = vctl.card.card_num;
            write_c_field(base, 0x08, 16, &vctl.card.card_id);
            write_c_field(base, 0x18, 16, "CMSP-Rust");
            write_c_field(base, 0x28, 32, &vctl.card.card_name);
            write_c_field(base, 0x48, 80, &vctl.card.long_name);
            write_c_field(base, 0xa8, 80, "CMSP v2 Bit-Perfect");
            write_c_field(base, 0xf8, 128, "CMSP:Rust");
            0
        })
        .unwrap_or(-libc::EIO);
    }
    unsafe { (alsa.snd_ctl_card_info)(ctl, info) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn snd_ctl_pcm_next_device(
    ctl: *mut snd_ctl_t,
    device: *mut c_int,
) -> c_int {
    let alsa = real_alsa();
    if !ctl.is_null()
        && !device.is_null()
        && open_ctls().lock().unwrap().contains(&(ctl as usize))
    {
        unsafe {
            *device = if *device < 0 { 0 } else { -1 };
        }
        return 0;
    }
    unsafe { (alsa.snd_ctl_pcm_next_device)(ctl, device) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn snd_ctl_pcm_info(
    ctl: *mut snd_ctl_t,
    info: *mut snd_pcm_info_t,
) -> c_int {
    let alsa = real_alsa();
    if !ctl.is_null()
        && !info.is_null()
        && open_ctls().lock().unwrap().contains(&(ctl as usize))
    {
        return catch_unwind(|| unsafe {
            let vctl = &*(ctl as *const VirtualCtl);
            let base = info as *mut u8;
            let dev = *(base as *const u32);
            let subdev = *(base.add(0x04) as *const u32);
            let stream = *(base.add(0x08) as *const i32);
            if dev != 0 || subdev != 0 || stream != SND_PCM_STREAM_PLAYBACK {
                return -libc::ENOENT;
            }
            std::ptr::write_bytes(base, 0, 272);
            *(base as *mut u32) = dev;
            *(base.add(0x04) as *mut u32) = subdev;
            *(base.add(0x08) as *mut i32) = stream;
            *(base.add(0x0c) as *mut i32) = vctl.card.card_num;
            write_c_field(base, 0x10, 64, "CMSP v2 Network Audio");
            write_c_field(base, 0x50, 80, &vctl.card.card_name);
            write_c_field(base, 0xa0, 32, "Subdevice #0");
            *(base.add(0xc8) as *mut u32) = 1;
            *(base.add(0xcc) as *mut u32) = 1;
            0
        })
        .unwrap_or(-libc::EIO);
    }
    unsafe { (alsa.snd_ctl_pcm_info)(ctl, info) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn snd_ctl_elem_info(
    ctl: *mut snd_ctl_t,
    info: *mut snd_ctl_elem_info_t,
) -> c_int {
    let alsa = real_alsa();
    if !ctl.is_null() && open_ctls().lock().unwrap().contains(&(ctl as usize)) {
        return -libc::ENOENT;
    }
    unsafe { (alsa.snd_ctl_elem_info)(ctl, info) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn snd_ctl_elem_read(
    ctl: *mut snd_ctl_t,
    value: *mut snd_ctl_elem_value_t,
) -> c_int {
    let alsa = real_alsa();
    if !ctl.is_null() && open_ctls().lock().unwrap().contains(&(ctl as usize)) {
        return -libc::ENOENT;
    }
    unsafe { (alsa.snd_ctl_elem_read)(ctl, value) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn snd_mixer_attach(
    mixer: *mut snd_mixer_t,
    name: *const c_char,
) -> c_int {
    let alsa = real_alsa();
    if is_shim_active_for_process()
        && !name.is_null()
        && let Ok(s) = unsafe { CStr::from_ptr(name).to_str() }
        && registry().resolve_alsa_name(s).is_some()
    {
        return -libc::ENOENT;
    }
    unsafe { (alsa.snd_mixer_attach)(mixer, name) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn snd_pcm_open(
    pcmp: *mut *mut snd_pcm_t,
    name: *const c_char,
    stream: snd_pcm_stream_t,
    mode: c_int,
) -> c_int {
    let alsa = real_alsa();
    if is_shim_active_for_process()
        && !pcmp.is_null()
        && !name.is_null()
        && let Ok(name_str) = unsafe { CStr::from_ptr(name).to_str() }
        && let Some(card) = registry().resolve_alsa_name(name_str)
    {
        debug!(alsa_name = name_str, card_id = %card.card_id, addr = %card.addr, "opening virtual CMSP PCM");
        return create_cmsp_ioplug_pcm(pcmp, name_str, card, stream, mode);
    }
    unsafe { (alsa.snd_pcm_open)(pcmp, name, stream, mode) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn snd_pcm_info(
    pcm: *mut snd_pcm_t,
    info: *mut snd_pcm_info_t,
) -> c_int {
    let alsa = real_alsa();
    let rc = unsafe { (alsa.snd_pcm_info)(pcm, info) };
    if rc >= 0 && !pcm.is_null() && !info.is_null() {
        let meta_opt = open_pcms().lock().unwrap().get(&(pcm as usize)).cloned();
        if let Some(meta) = meta_opt {
            unsafe {
                let base = info as *mut u8;
                *(base.add(0x0c) as *mut i32) = meta.card.card_num;
                write_c_field(base, 0x10, 64, "CMSP v2 Network Audio");
                write_c_field(base, 0x50, 80, &meta.card.card_name);
            }
        }
    }
    rc
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn snd_pcm_hw_params_any(
    pcm: *mut snd_pcm_t,
    params: *mut snd_pcm_hw_params_t,
) -> c_int {
    let alsa = real_alsa();
    let rc = unsafe { (alsa.snd_pcm_hw_params_any)(pcm, params) };
    // alsa-lib ioplug returns 1 from snd_pcm_hw_params_any(), which causes Roon RAATServer
    // to treat the device as a generic virtual PCM and skip Native DSD format probing.
    if rc > 0
        && !pcm.is_null()
        && open_pcms().lock().unwrap().contains_key(&(pcm as usize))
    {
        return 0;
    }
    rc
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn snd_pcm_hw_params_test_rate(
    pcm: *mut snd_pcm_t,
    params: *mut snd_pcm_hw_params_t,
    val: c_uint,
    dir: c_int,
) -> c_int {
    let alsa = real_alsa();
    if !pcm.is_null() && !params.is_null() {
        let meta_opt = open_pcms().lock().unwrap().get(&(pcm as usize)).cloned();
        if let Some(meta) = meta_opt {
            let mut fmt: snd_pcm_format_t = -1;
            if unsafe { (alsa.snd_pcm_hw_params_get_format)(params, &mut fmt) } == 0 {
                if fmt == SND_PCM_FORMAT_DSD_U32_BE || fmt == SND_PCM_FORMAT_DSD_U32_LE {
                    let req_dsd = match val {
                        88_200 => Some(64u32),
                        176_400 => Some(128u32),
                        352_800 => Some(256u32),
                        705_600 => Some(512u32),
                        _ => None,
                    };
                    match (req_dsd, meta.card.dsd_max_rate) {
                        (Some(r), Some(max_d)) if r <= max_d => {}
                        _ => return -libc::EINVAL,
                    }
                } else if val > meta.card.pcm_max_rate {
                    return -libc::EINVAL;
                }
            } else if val > meta.card.pcm_max_rate {
                // No single format pinned yet (e.g. Roon RAATServer PCM probing after
                // snd_pcm_hw_params_any + snd_pcm_hw_params_test_format; DSD probing calls
                // snd_pcm_hw_params_set_format first): cap PCM rates at pcm_max_rate.
                return -libc::EINVAL;
            }
        }
    }
    unsafe { (alsa.snd_pcm_hw_params_test_rate)(pcm, params, val, dir) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn snd_pcm_hw_params_test_format(
    pcm: *mut snd_pcm_t,
    params: *mut snd_pcm_hw_params_t,
    fmt: snd_pcm_format_t,
) -> c_int {
    let alsa = real_alsa();
    if !pcm.is_null() && !params.is_null() {
        let meta_opt = open_pcms().lock().unwrap().get(&(pcm as usize)).cloned();
        if let Some(meta) = meta_opt {
            let mut rate: c_uint = 0;
            let mut dir: c_int = 0;
            if unsafe { (alsa.snd_pcm_hw_params_get_rate)(params, &mut rate, &mut dir) } == 0
                && rate > 0
            {
                if fmt == SND_PCM_FORMAT_DSD_U32_BE || fmt == SND_PCM_FORMAT_DSD_U32_LE {
                    let req_dsd = match rate {
                        88_200 => Some(64u32),
                        176_400 => Some(128u32),
                        352_800 => Some(256u32),
                        705_600 => Some(512u32),
                        _ => None,
                    };
                    match (req_dsd, meta.card.dsd_max_rate) {
                        (Some(r), Some(max_d)) if r <= max_d => {}
                        _ => return -libc::EINVAL,
                    }
                } else if rate > meta.card.pcm_max_rate {
                    return -libc::EINVAL;
                }
            }
        }
    }
    unsafe { (alsa.snd_pcm_hw_params_test_format)(pcm, params, fmt) }
}
