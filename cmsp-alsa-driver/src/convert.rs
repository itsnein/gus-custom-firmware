use crate::protocol::CmspFormat;

// Linux ALSA `snd_pcm_format_t` integer constants (from `<alsa/pcm.h>`).
pub const SND_PCM_FORMAT_S16_LE: i32 = 2;
pub const SND_PCM_FORMAT_S24_LE: i32 = 6; // 24-bit in low 3 bytes of 32-bit LE container
pub const SND_PCM_FORMAT_S32_LE: i32 = 10;
pub const SND_PCM_FORMAT_FLOAT_LE: i32 = 14;
pub const SND_PCM_FORMAT_S24_3LE: i32 = 32; // Packed 3-byte 24-bit LE
pub const SND_PCM_FORMAT_DSD_U8: i32 = 48;
pub const SND_PCM_FORMAT_DSD_U16_LE: i32 = 49;
pub const SND_PCM_FORMAT_DSD_U32_LE: i32 = 50;
pub const SND_PCM_FORMAT_DSD_U16_BE: i32 = 51;
pub const SND_PCM_FORMAT_DSD_U32_BE: i32 = 52;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleTransform {
    /// Direct zero-copy pass-through (e.g., S16_LE, S24_3LE, S32_LE, FLOAT_LE, DSD_U32_BE).
    Identity,
    /// ALSA `S16_LE` -> lossless zero-padded `PCM_S32_LE` (`sample << 16`).
    S16LeToS32Le,
    /// ALSA `S24_LE` (low 3 bytes of 32-bit LE word) -> packed `PCM_S24_3LE`.
    S24Le4ToS24Le3,
    /// ALSA `S24_LE` (low 3 bytes of 32-bit LE word) -> lossless zero-padded `PCM_S32_LE` (`sample << 8`).
    S24Le4ToS32Le,
    /// ALSA `S24_3LE` (packed 3-byte LE) -> lossless zero-padded `PCM_S32_LE` (`sample << 8`).
    S24Le3ToS32Le,
    /// ALSA `DSD_U32_LE` -> `DSD_U32_BE` (reverse byte order of every 4-byte word).
    SwapU32Bytes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NegotiatedStreamSpec {
    pub alsa_format: i32,
    pub alsa_rate: u32,
    pub channels: u8,
    pub alsa_frame_bytes: usize,
    pub wire_format: CmspFormat,
    /// Sample rate carried in the 28-byte CMSP UDP header:
    /// - PCM: ALSA sample rate in Hz (e.g. 44100..768000)
    /// - DSD: raw DSD bit rate in Hz (e.g. 2822400 for DSD64 = 88200 * 32)
    pub wire_sample_rate: u32,
    pub wire_frame_bytes: usize,
    pub transform: SampleTransform,
}

impl NegotiatedStreamSpec {
    /// Negotiates ALSA `(format, rate, channels)` into a bit-perfect CMSP v2 stream spec.
    /// When `supported_formats` is non-empty, prefers an exact match advertised by the receiver DAC.
    pub fn from_alsa(
        alsa_format: i32,
        alsa_rate: u32,
        channels: u8,
        supported_formats: &[CmspFormat],
    ) -> Result<Self, String> {
        if channels == 0 || alsa_rate == 0 {
            return Err("channels and sample rate must be >= 1".into());
        }
        let ch = channels as usize;
        let has = |f: CmspFormat| supported_formats.is_empty() || supported_formats.contains(&f);

        match alsa_format {
            SND_PCM_FORMAT_S16_LE => {
                if has(CmspFormat::PcmS16Le) {
                    Ok(Self {
                        alsa_format,
                        alsa_rate,
                        channels,
                        alsa_frame_bytes: 2 * ch,
                        wire_format: CmspFormat::PcmS16Le,
                        wire_sample_rate: alsa_rate,
                        wire_frame_bytes: 2 * ch,
                        transform: SampleTransform::Identity,
                    })
                } else if has(CmspFormat::PcmS32Le) {
                    Ok(Self {
                        alsa_format,
                        alsa_rate,
                        channels,
                        alsa_frame_bytes: 2 * ch,
                        wire_format: CmspFormat::PcmS32Le,
                        wire_sample_rate: alsa_rate,
                        wire_frame_bytes: 4 * ch,
                        transform: SampleTransform::S16LeToS32Le,
                    })
                } else {
                    Err("receiver DAC does not advertise PCM_S16_LE or PCM_S32_LE".into())
                }
            }
            SND_PCM_FORMAT_S24_LE => {
                // ALSA S24_LE is 24-bit sample in low 3 bytes of 4-byte LE container.
                // Prefer PCM_S24_3LE if supported; otherwise losslessly shift into PCM_S32_LE.
                if has(CmspFormat::PcmS24_3Le) {
                    Ok(Self {
                        alsa_format,
                        alsa_rate,
                        channels,
                        alsa_frame_bytes: 4 * ch,
                        wire_format: CmspFormat::PcmS24_3Le,
                        wire_sample_rate: alsa_rate,
                        wire_frame_bytes: 3 * ch,
                        transform: SampleTransform::S24Le4ToS24Le3,
                    })
                } else if has(CmspFormat::PcmS32Le) {
                    Ok(Self {
                        alsa_format,
                        alsa_rate,
                        channels,
                        alsa_frame_bytes: 4 * ch,
                        wire_format: CmspFormat::PcmS32Le,
                        wire_sample_rate: alsa_rate,
                        wire_frame_bytes: 4 * ch,
                        transform: SampleTransform::S24Le4ToS32Le,
                    })
                } else {
                    Err("receiver DAC does not advertise PCM_S24_3LE or PCM_S32_LE".into())
                }
            }
            SND_PCM_FORMAT_S24_3LE => {
                if has(CmspFormat::PcmS24_3Le) {
                    Ok(Self {
                        alsa_format,
                        alsa_rate,
                        channels,
                        alsa_frame_bytes: 3 * ch,
                        wire_format: CmspFormat::PcmS24_3Le,
                        wire_sample_rate: alsa_rate,
                        wire_frame_bytes: 3 * ch,
                        transform: SampleTransform::Identity,
                    })
                } else if has(CmspFormat::PcmS32Le) {
                    Ok(Self {
                        alsa_format,
                        alsa_rate,
                        channels,
                        alsa_frame_bytes: 3 * ch,
                        wire_format: CmspFormat::PcmS32Le,
                        wire_sample_rate: alsa_rate,
                        wire_frame_bytes: 4 * ch,
                        transform: SampleTransform::S24Le3ToS32Le,
                    })
                } else {
                    Err("receiver DAC does not advertise PCM_S24_3LE or PCM_S32_LE".into())
                }
            }
            SND_PCM_FORMAT_S32_LE => {
                if !has(CmspFormat::PcmS32Le) {
                    return Err("receiver DAC does not advertise PCM_S32_LE".into());
                }
                Ok(Self {
                    alsa_format,
                    alsa_rate,
                    channels,
                    alsa_frame_bytes: 4 * ch,
                    wire_format: CmspFormat::PcmS32Le,
                    wire_sample_rate: alsa_rate,
                    wire_frame_bytes: 4 * ch,
                    transform: SampleTransform::Identity,
                })
            }
            SND_PCM_FORMAT_FLOAT_LE => {
                if !has(CmspFormat::PcmFloat) {
                    return Err("receiver DAC does not advertise PCM_FLOAT".into());
                }
                Ok(Self {
                    alsa_format,
                    alsa_rate,
                    channels,
                    alsa_frame_bytes: 4 * ch,
                    wire_format: CmspFormat::PcmFloat,
                    wire_sample_rate: alsa_rate,
                    wire_frame_bytes: 4 * ch,
                    transform: SampleTransform::Identity,
                })
            }
            SND_PCM_FORMAT_DSD_U32_BE => {
                let raw_dsd_bps = alsa_rate
                    .checked_mul(32)
                    .ok_or_else(|| "DSD sample rate overflow".to_string())?;
                if dsd_multiplier_from_bps(raw_dsd_bps).is_none() {
                    return Err(format!("invalid DSD32 container rate {alsa_rate} Hz"));
                }
                if has(CmspFormat::DsdU32Be) {
                    Ok(Self {
                        alsa_format,
                        alsa_rate,
                        channels,
                        alsa_frame_bytes: 4 * ch,
                        wire_format: CmspFormat::DsdU32Be,
                        wire_sample_rate: raw_dsd_bps,
                        wire_frame_bytes: 4 * ch,
                        transform: SampleTransform::Identity,
                    })
                } else if has(CmspFormat::DsdU32Le) {
                    Ok(Self {
                        alsa_format,
                        alsa_rate,
                        channels,
                        alsa_frame_bytes: 4 * ch,
                        wire_format: CmspFormat::DsdU32Le,
                        wire_sample_rate: raw_dsd_bps,
                        wire_frame_bytes: 4 * ch,
                        transform: SampleTransform::SwapU32Bytes,
                    })
                } else {
                    Err("receiver DAC does not advertise DSD_U32_BE or DSD_U32_LE".into())
                }
            }
            SND_PCM_FORMAT_DSD_U32_LE => {
                let raw_dsd_bps = alsa_rate
                    .checked_mul(32)
                    .ok_or_else(|| "DSD sample rate overflow".to_string())?;
                if dsd_multiplier_from_bps(raw_dsd_bps).is_none() {
                    return Err(format!("invalid DSD32 container rate {alsa_rate} Hz"));
                }
                if has(CmspFormat::DsdU32Le) {
                    Ok(Self {
                        alsa_format,
                        alsa_rate,
                        channels,
                        alsa_frame_bytes: 4 * ch,
                        wire_format: CmspFormat::DsdU32Le,
                        wire_sample_rate: raw_dsd_bps,
                        wire_frame_bytes: 4 * ch,
                        transform: SampleTransform::Identity,
                    })
                } else if has(CmspFormat::DsdU32Be) {
                    Ok(Self {
                        alsa_format,
                        alsa_rate,
                        channels,
                        alsa_frame_bytes: 4 * ch,
                        wire_format: CmspFormat::DsdU32Be,
                        wire_sample_rate: raw_dsd_bps,
                        wire_frame_bytes: 4 * ch,
                        transform: SampleTransform::SwapU32Bytes,
                    })
                } else {
                    Err("receiver DAC does not advertise DSD_U32_LE or DSD_U32_BE".into())
                }
            }
            other => Err(format!("unsupported ALSA format code: {other}")),
        }
    }

    pub fn convert_into(&self, src: &[u8], dst: &mut Vec<u8>) {
        match self.transform {
            SampleTransform::Identity => dst.extend_from_slice(src),
            SampleTransform::S16LeToS32Le => {
                let words = src.len() / 2;
                dst.reserve(words * 4);
                for chunk in src.chunks_exact(2) {
                    dst.extend_from_slice(&[0x00, 0x00, chunk[0], chunk[1]]);
                }
            }
            SampleTransform::S24Le4ToS24Le3 => {
                let words = src.len() / 4;
                dst.reserve(words * 3);
                for chunk in src.chunks_exact(4) {
                    dst.extend_from_slice(&[chunk[0], chunk[1], chunk[2]]);
                }
            }
            SampleTransform::S24Le4ToS32Le => {
                let words = src.len() / 4;
                dst.reserve(words * 4);
                for chunk in src.chunks_exact(4) {
                    dst.extend_from_slice(&[0x00, chunk[0], chunk[1], chunk[2]]);
                }
            }
            SampleTransform::S24Le3ToS32Le => {
                let words = src.len() / 3;
                dst.reserve(words * 4);
                for chunk in src.chunks_exact(3) {
                    dst.extend_from_slice(&[0x00, chunk[0], chunk[1], chunk[2]]);
                }
            }
            SampleTransform::SwapU32Bytes => {
                dst.reserve(src.len());
                for chunk in src.chunks_exact(4) {
                    dst.extend_from_slice(&[chunk[3], chunk[2], chunk[1], chunk[0]]);
                }
            }
        }
    }

    /// Computes a frame-aligned UDP payload size <= `preferred_payload_size`.
    pub fn aligned_payload_size(&self, preferred_payload_size: usize) -> usize {
        let fb = self.wire_frame_bytes.max(1);
        let aligned = (preferred_payload_size / fb) * fb;
        aligned.max(fb)
    }

    /// Wire bytes per second for exact buffer duration calculations.
    pub fn wire_bytes_per_sec(&self) -> f64 {
        self.alsa_rate as f64 * self.wire_frame_bytes as f64
    }

    /// Returns `Some(64 | 128 | 256 | 512)` for DSD streams, or `None` for PCM.
    pub fn dsd_multiplier(&self) -> Option<u32> {
        if self.wire_format.is_dsd() {
            dsd_multiplier_from_bps(self.wire_sample_rate)
        } else {
            None
        }
    }
}

pub fn dsd_multiplier_from_bps(raw_bps: u32) -> Option<u32> {
    match raw_bps {
        2_822_400 => Some(64),
        5_644_800 => Some(128),
        11_289_600 => Some(256),
        22_579_200 => Some(512),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn s24_le_packs_to_s24_3le_bit_perfectly() {
        let spec = NegotiatedStreamSpec::from_alsa(
            SND_PCM_FORMAT_S24_LE,
            96_000,
            2,
            &[CmspFormat::PcmS24_3Le],
        )
        .unwrap();
        let src = [0x11, 0x22, 0x33, 0x00, 0xAA, 0xBB, 0xCC, 0xFF];
        let mut out = Vec::new();
        spec.convert_into(&src, &mut out);
        assert_eq!(out, vec![0x11, 0x22, 0x33, 0xAA, 0xBB, 0xCC]);
    }

    #[test]
    fn dsd_u32_be_converts_alsa_rate_to_raw_dsd_bps() {
        let spec = NegotiatedStreamSpec::from_alsa(
            SND_PCM_FORMAT_DSD_U32_BE,
            88_200,
            2,
            &[CmspFormat::DsdU32Be],
        )
        .unwrap();
        assert_eq!(spec.wire_format, CmspFormat::DsdU32Be);
        assert_eq!(spec.wire_sample_rate, 2_822_400);
        assert_eq!(spec.wire_sample_rate % 32, 0);
        assert_eq!(spec.aligned_payload_size(1440), 1440);
    }

    #[test]
    fn dsd_u32_le_swaps_to_be_when_receiver_only_supports_be() {
        let spec = NegotiatedStreamSpec::from_alsa(
            SND_PCM_FORMAT_DSD_U32_LE,
            176_400,
            2,
            &[CmspFormat::DsdU32Be],
        )
        .unwrap();
        assert_eq!(spec.wire_format, CmspFormat::DsdU32Be);
        assert_eq!(spec.wire_sample_rate, 5_644_800);
        let mut out = Vec::new();
        spec.convert_into(&[0x01, 0x02, 0x03, 0x04], &mut out);
        assert_eq!(out, vec![0x04, 0x03, 0x02, 0x01]);
    }

    #[test]
    fn s16_and_s24_pad_losslessly_to_s32_le_on_s32_only_dacs() {
        let s16_spec = NegotiatedStreamSpec::from_alsa(
            SND_PCM_FORMAT_S16_LE,
            44_100,
            2,
            &[CmspFormat::PcmS32Le],
        )
        .unwrap();
        assert_eq!(s16_spec.wire_format, CmspFormat::PcmS32Le);
        let mut out16 = Vec::new();
        s16_spec.convert_into(&[0x34, 0x12, 0xFE, 0xFF], &mut out16);
        assert_eq!(out16, vec![0x00, 0x00, 0x34, 0x12, 0x00, 0x00, 0xFE, 0xFF]);

        let s24_spec = NegotiatedStreamSpec::from_alsa(
            SND_PCM_FORMAT_S24_LE,
            192_000,
            2,
            &[CmspFormat::PcmS32Le],
        )
        .unwrap();
        assert_eq!(s24_spec.wire_format, CmspFormat::PcmS32Le);
        let mut out24 = Vec::new();
        s24_spec.convert_into(&[0x56, 0x34, 0x12, 0x00, 0xAA, 0xBB, 0xCC, 0xFF], &mut out24);
        assert_eq!(out24, vec![0x00, 0x56, 0x34, 0x12, 0x00, 0xAA, 0xBB, 0xCC]);
    }
}
