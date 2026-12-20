use serde::{Deserialize, Serialize};

pub const CMSP_PROTO_VERSION: u8 = 2;
pub const CMSP_DEFAULT_PORT: u16 = 5700;
pub const CMSP_UDP_HEADER_LEN: usize = 28;
pub const CMSP_MAX_TCP_LINE: usize = 65_536;

pub const CMSP_FLAG_RETRANSMIT: u8 = 0x01;
pub const CMSP_FLAG_TRACK_SEQ: u8 = 0x04;

/// Supported CMSP v2 audio format identifiers (matching `celmusper-transport v1.3.14`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CmspFormat {
    PcmS16Le,
    PcmS24_3Le,
    PcmS32Le,
    PcmFloat,
    DsdU8,
    DsdU16Le,
    DsdU16Be,
    DsdU32Le,
    DsdU32Be,
}

impl CmspFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PcmS16Le => "PCM_S16_LE",
            Self::PcmS24_3Le => "PCM_S24_3LE",
            Self::PcmS32Le => "PCM_S32_LE",
            Self::PcmFloat => "PCM_FLOAT",
            Self::DsdU8 => "DSD_U8",
            Self::DsdU16Le => "DSD_U16_LE",
            Self::DsdU16Be => "DSD_U16_BE",
            Self::DsdU32Le => "DSD_U32_LE",
            Self::DsdU32Be => "DSD_U32_BE",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "PCM_S16_LE" => Some(Self::PcmS16Le),
            "PCM_S24_3LE" => Some(Self::PcmS24_3Le),
            "PCM_S32_LE" => Some(Self::PcmS32Le),
            "PCM_FLOAT" => Some(Self::PcmFloat),
            "DSD_U8" => Some(Self::DsdU8),
            "DSD_U16_LE" => Some(Self::DsdU16Le),
            "DSD_U16_BE" => Some(Self::DsdU16Be),
            "DSD_U32_LE" => Some(Self::DsdU32Le),
            "DSD_U32_BE" => Some(Self::DsdU32Be),
            _ => None,
        }
    }

    pub fn bytes_per_sample(self) -> usize {
        match self {
            Self::DsdU8 => 1,
            Self::PcmS16Le | Self::DsdU16Le | Self::DsdU16Be => 2,
            Self::PcmS24_3Le => 3,
            Self::PcmS32Le | Self::PcmFloat | Self::DsdU32Le | Self::DsdU32Be => 4,
        }
    }

    pub fn is_dsd(self) -> bool {
        matches!(
            self,
            Self::DsdU8 | Self::DsdU16Le | Self::DsdU16Be | Self::DsdU32Le | Self::DsdU32Be
        )
    }

    pub fn dsd_container_bits(self) -> Option<u32> {
        match self {
            Self::DsdU8 => Some(8),
            Self::DsdU16Le | Self::DsdU16Be => Some(16),
            Self::DsdU32Le | Self::DsdU32Be => Some(32),
            _ => None,
        }
    }

    pub fn silence_byte(self) -> u8 {
        if self.is_dsd() { 0x69 } else { 0x00 }
    }
}

// ---- TCP NDJSON Control Messages ----

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HelloMsg {
    #[serde(rename = "type")]
    pub msg_type: String,
    pub proto_version: u8,
    pub session_id: u32,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub extensions: Vec<String>,
}

impl HelloMsg {
    pub fn new(session_id: u32) -> Self {
        Self {
            msg_type: "hello".into(),
            proto_version: CMSP_PROTO_VERSION,
            session_id,
            extensions: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CapabilitiesQueryMsg {
    #[serde(rename = "type")]
    pub msg_type: String,
    pub proto_version: u8,
}

impl CapabilitiesQueryMsg {
    pub fn new() -> Self {
        Self {
            msg_type: "capabilities_query".into(),
            proto_version: CMSP_PROTO_VERSION,
        }
    }
}

impl Default for CapabilitiesQueryMsg {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DacAltset {
    pub format: String,
    pub max_rate: u32,
    #[serde(default)]
    pub bytes_per_sample: u8,
    #[serde(default)]
    pub channels: u8,
    #[serde(default)]
    pub bit_resolution: u8,
    #[serde(default)]
    pub altset_index: u8,
    #[serde(default)]
    pub rates: Vec<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DacInfo {
    pub card_index: u8,
    #[serde(default = "default_channels_max")]
    pub channels_max: u8,
    #[serde(default)]
    pub dac_vid: String,
    #[serde(default)]
    pub dac_pid: String,
    #[serde(default)]
    pub dac_name: String,
    #[serde(default)]
    pub altsets: Vec<DacAltset>,
}

fn default_channels_max() -> u8 {
    2
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HelloAckMsg {
    #[serde(rename = "type")]
    pub msg_type: String,
    pub proto_version: u8,
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default)]
    pub dacs: Vec<DacInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FormatMapEntry {
    pub id: u8,
    pub format: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioSettingMsg {
    #[serde(rename = "type")]
    pub msg_type: String,
    pub card_index: u8,
    pub start_play_time_ms: u32,
    pub period_size: u32,
    pub report_interval_ms: u32,
    pub format_map: Vec<FormatMapEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioSettingAckMsg {
    #[serde(rename = "type")]
    pub msg_type: String,
    pub card_index: u8,
    pub status: String,
    #[serde(default)]
    pub report_interval_ms: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlushMsg {
    #[serde(rename = "type")]
    pub msg_type: String,
    pub new_flush_epoch: u8,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlushAckMsg {
    #[serde(rename = "type")]
    pub msg_type: String,
    pub acked_epoch: u8,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimpleControlMsg {
    #[serde(rename = "type")]
    pub msg_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioStartedMsg {
    #[serde(rename = "type")]
    pub msg_type: String,
    pub epoch: u8,
    #[serde(default)]
    pub start_reason: String,
    #[serde(default)]
    pub audio_mode: String,
    #[serde(default)]
    pub channels: u8,
    #[serde(default)]
    pub first_play_seq: u32,
    #[serde(default)]
    pub sample_rate: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NackRange {
    pub seq_first: u32,
    pub seq_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportMsg {
    #[serde(rename = "type")]
    pub msg_type: String,
    #[serde(default)]
    pub epoch: u8,
    #[serde(default)]
    pub buffer_seconds: f64,
    #[serde(default)]
    pub head_seq: u32,
    #[serde(default)]
    pub play_seq: u32,
    #[serde(default)]
    pub lost_count_total: u64,
    #[serde(default)]
    pub retransmit_count: u64,
    #[serde(default)]
    pub nack_ranges: Vec<NackRange>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorMsg {
    #[serde(rename = "type")]
    pub msg_type: String,
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub detail: String,
}

#[derive(Debug, Clone)]
pub enum ReceiverMessage {
    HelloAck(HelloAckMsg),
    DacUpdate(HelloAckMsg),
    AudioSettingAck(AudioSettingAckMsg),
    FlushAck(FlushAckMsg),
    AudioStarted(AudioStartedMsg),
    Report(ReportMsg),
    Error(ErrorMsg),
    Unknown(String),
}

pub fn parse_receiver_line(line: &str) -> Result<ReceiverMessage, String> {
    let val: serde_json::Value =
        serde_json::from_str(line).map_err(|e| format!("invalid JSON: {e}"))?;
    let msg_type = val
        .get("type")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "missing 'type' field".to_string())?;

    match msg_type {
        "hello_ack" => serde_json::from_value(val)
            .map(ReceiverMessage::HelloAck)
            .map_err(|e| format!("hello_ack decode: {e}")),
        "dac_update" => serde_json::from_value(val)
            .map(ReceiverMessage::DacUpdate)
            .map_err(|e| format!("dac_update decode: {e}")),
        "audio_setting_ack" => serde_json::from_value(val)
            .map(ReceiverMessage::AudioSettingAck)
            .map_err(|e| format!("audio_setting_ack decode: {e}")),
        "flush_ack" => serde_json::from_value(val)
            .map(ReceiverMessage::FlushAck)
            .map_err(|e| format!("flush_ack decode: {e}")),
        "audio_started" => serde_json::from_value(val)
            .map(ReceiverMessage::AudioStarted)
            .map_err(|e| format!("audio_started decode: {e}")),
        "report" => serde_json::from_value(val)
            .map(ReceiverMessage::Report)
            .map_err(|e| format!("report decode: {e}")),
        "error" => serde_json::from_value(val)
            .map(ReceiverMessage::Error)
            .map_err(|e| format!("error decode: {e}")),
        other => Ok(ReceiverMessage::Unknown(other.to_string())),
    }
}

pub fn encode_ndjson<T: Serialize>(msg: &T) -> Result<Vec<u8>, String> {
    let mut bytes = serde_json::to_vec(msg).map_err(|e| format!("json encode failed: {e}"))?;
    bytes.push(b'\n');
    Ok(bytes)
}

// ---- 28-Byte Big-Endian UDP Audio Packet ----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UdpPacketHeader {
    pub version: u8,
    pub format_id: u8,
    pub flags: u8,
    pub flush_epoch: u8,
    pub channels: u8,
    pub session_id: u32,
    pub seq: u32,
    pub sample_rate: u32,
    pub payload_len: u16,
    pub channel_layout: u8,
    pub send_ts_ns: u64,
}

impl UdpPacketHeader {
    pub fn encode_into(&self, dst: &mut [u8]) -> Result<(), String> {
        if dst.len() < CMSP_UDP_HEADER_LEN {
            return Err("buffer too small for 28-byte CMSP header".into());
        }
        if self.format_id > 0x0F {
            return Err(format!("format_id {} exceeds 4-bit max (15)", self.format_id));
        }
        if (self.flags & 0xFA) != 0 {
            return Err(format!("invalid CMSP UDP flags: 0x{:02X}", self.flags));
        }
        dst[0] = if self.version == 0 {
            CMSP_PROTO_VERSION
        } else {
            self.version
        };
        dst[1] = (self.format_id << 4) | (self.flags & 0x05);
        dst[2] = self.flush_epoch;
        dst[3] = self.channels;
        dst[4..8].copy_from_slice(&self.session_id.to_be_bytes());
        dst[8..12].copy_from_slice(&self.seq.to_be_bytes());
        dst[12..16].copy_from_slice(&self.sample_rate.to_be_bytes());
        dst[16..18].copy_from_slice(&self.payload_len.to_be_bytes());
        dst[18] = self.channel_layout;
        dst[19] = 0x00; // reserved (must be 0)
        dst[20..28].copy_from_slice(&self.send_ts_ns.to_be_bytes());
        Ok(())
    }

    pub fn decode(datagram: &[u8]) -> Result<(Self, &[u8]), String> {
        if datagram.len() < CMSP_UDP_HEADER_LEN {
            return Err(format!("datagram too short ({} bytes)", datagram.len()));
        }
        if datagram[0] != CMSP_PROTO_VERSION {
            return Err(format!("unsupported version {}", datagram[0]));
        }
        if (datagram[1] & 0x0A) != 0 {
            return Err(format!("reserved flag bits set: 0x{:02X}", datagram[1]));
        }
        if datagram[19] != 0x00 {
            return Err(format!("reserved byte 19 non-zero: 0x{:02X}", datagram[19]));
        }
        let payload_len = u16::from_be_bytes([datagram[16], datagram[17]]);
        if CMSP_UDP_HEADER_LEN + payload_len as usize != datagram.len() {
            return Err(format!(
                "length mismatch: header payload_len={} + 28 != datagram {}",
                payload_len,
                datagram.len()
            ));
        }
        let hdr = Self {
            version: datagram[0],
            format_id: (datagram[1] >> 4) & 0x0F,
            flags: datagram[1] & 0x0F,
            flush_epoch: datagram[2],
            channels: datagram[3],
            session_id: u32::from_be_bytes([datagram[4], datagram[5], datagram[6], datagram[7]]),
            seq: u32::from_be_bytes([datagram[8], datagram[9], datagram[10], datagram[11]]),
            sample_rate: u32::from_be_bytes([
                datagram[12],
                datagram[13],
                datagram[14],
                datagram[15],
            ]),
            payload_len,
            channel_layout: datagram[18],
            send_ts_ns: u64::from_be_bytes([
                datagram[20],
                datagram[21],
                datagram[22],
                datagram[23],
                datagram[24],
                datagram[25],
                datagram[26],
                datagram[27],
            ]),
        };
        Ok((hdr, &datagram[CMSP_UDP_HEADER_LEN..]))
    }
}

pub fn build_udp_packet(hdr: &UdpPacketHeader, payload: &[u8]) -> Result<Vec<u8>, String> {
    if payload.len() > u16::MAX as usize {
        return Err("UDP payload exceeds u16::MAX".into());
    }
    let mut h = *hdr;
    h.payload_len = payload.len() as u16;
    let mut pkt = vec![0u8; CMSP_UDP_HEADER_LEN + payload.len()];
    h.encode_into(&mut pkt[..CMSP_UDP_HEADER_LEN])?;
    pkt[CMSP_UDP_HEADER_LEN..].copy_from_slice(payload);
    Ok(pkt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn udp_header_roundtrip_matches_wire_layout() {
        let hdr = UdpPacketHeader {
            version: 2,
            format_id: 3,
            flags: CMSP_FLAG_TRACK_SEQ | CMSP_FLAG_RETRANSMIT,
            flush_epoch: 7,
            channels: 2,
            session_id: 0x8123_4567,
            seq: 42,
            sample_rate: 2_822_400,
            payload_len: 1440,
            channel_layout: 0,
            send_ts_ns: 123_456_789_012,
        };
        let payload = vec![0x69u8; 1440];
        let pkt = build_udp_packet(&hdr, &payload).unwrap();
        assert_eq!(pkt.len(), 28 + 1440);
        assert_eq!(pkt[0], 0x02);
        assert_eq!(pkt[1], (3 << 4) | 0x05);
        assert_eq!(pkt[2], 7);
        assert_eq!(pkt[3], 2);
        assert_eq!(&pkt[4..8], &[0x81, 0x23, 0x45, 0x67]);
        assert_eq!(&pkt[8..12], &42u32.to_be_bytes());
        assert_eq!(&pkt[12..16], &2_822_400u32.to_be_bytes());
        assert_eq!(&pkt[16..18], &1440u16.to_be_bytes());
        assert_eq!(pkt[18], 0);
        assert_eq!(pkt[19], 0);
        assert_eq!(&pkt[20..28], &123_456_789_012u64.to_be_bytes());

        let (dec, body) = UdpPacketHeader::decode(&pkt).unwrap();
        assert_eq!(dec, hdr);
        assert_eq!(body, payload.as_slice());
    }
}
