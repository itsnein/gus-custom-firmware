use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, UdpSocket};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use asound_module_pcm_cmsp::config::DriverConfig;
use asound_module_pcm_cmsp::convert::{
    NegotiatedStreamSpec, SND_PCM_FORMAT_DSD_U32_BE, SND_PCM_FORMAT_S24_LE,
};
use asound_module_pcm_cmsp::protocol::{
    AudioSettingAckMsg, AudioStartedMsg, CMSP_FLAG_RETRANSMIT, CmspFormat, DacAltset, DacInfo,
    FlushAckMsg, HelloAckMsg, NackRange, ReportMsg, UdpPacketHeader, encode_ndjson,
};
use asound_module_pcm_cmsp::registry::probe_endpoint_capabilities;
use asound_module_pcm_cmsp::sender::CmspStreamHandle;

#[derive(Default)]
struct MockReceiverLog {
    pcm_packets: BTreeMap<u32, Vec<u8>>,
    dsd_packets: BTreeMap<u32, Vec<u8>>,
    saw_retransmit: bool,
    dsd_wire_rate: u32,
}

/// Spawns a strict mock `celmusper-transport v1.3.14` receiver on `127.0.0.1:<ephemeral>`
/// (TCP & UDP bound to the exact same port, matching real `celmusper-transport`).
fn start_mock_cmsp_receiver() -> (SocketAddr, Arc<Mutex<MockReceiverLog>>) {
    let tcp_listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = tcp_listener.local_addr().unwrap();
    let udp_sock = UdpSocket::bind(addr).unwrap();
    udp_sock
        .set_read_timeout(Some(Duration::from_millis(50)))
        .unwrap();

    let log = Arc::new(Mutex::new(MockReceiverLog::default()));
    let log_bg = Arc::clone(&log);

    thread::spawn(move || {
        let dac = DacInfo {
            card_index: 0,
            channels_max: 2,
            dac_vid: "0x0000".into(),
            dac_pid: "0x0001".into(),
            dac_name: "MockR30".into(),
            altsets: vec![
                DacAltset {
                    format: "PCM_S24_3LE".into(),
                    max_rate: 768_000,
                    bytes_per_sample: 3,
                    channels: 2,
                    bit_resolution: 24,
                    altset_index: 1,
                    rates: vec![44_100, 96_000, 192_000, 768_000],
                },
                DacAltset {
                    format: "PCM_S32_LE".into(),
                    max_rate: 768_000,
                    bytes_per_sample: 4,
                    channels: 2,
                    bit_resolution: 32,
                    altset_index: 2,
                    rates: vec![44_100, 96_000, 192_000, 768_000],
                },
                DacAltset {
                    format: "DSD_U32_BE".into(),
                    max_rate: 22_579_200,
                    bytes_per_sample: 4,
                    channels: 2,
                    bit_resolution: 32,
                    altset_index: 3,
                    rates: vec![2_822_400, 5_644_800, 11_289_600, 22_579_200],
                },
            ],
        };

        // Connection 1: capabilities_query probe
        if let Ok((mut s, _)) = tcp_listener.accept() {
            let mut reader = BufReader::new(s.try_clone().unwrap());
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) > 0 {
                let v: serde_json::Value = serde_json::from_str(line.trim()).unwrap();
                assert_eq!(v["type"], "capabilities_query");
                assert_eq!(v["proto_version"], 2);
                let ack = HelloAckMsg {
                    msg_type: "hello_ack".into(),
                    proto_version: 2,
                    extensions: vec!["audio_segments_v1".into()],
                    dacs: vec![dac.clone()],
                };
                s.write_all(&encode_ndjson(&ack).unwrap()).unwrap();
            }
        }

        // Connection 2: active streaming session
        let (mut tcp, _) = tcp_listener.accept().unwrap();
        tcp.set_read_timeout(Some(Duration::from_millis(50)))
            .unwrap();
        let mut reader = BufReader::new(tcp.try_clone().unwrap());

        let mut session_id: u32 = 0;
        let mut epoch: u8 = 0;
        let mut fmt_map: BTreeMap<u8, CmspFormat> = BTreeMap::new();
        let mut dropped_seq1_once = false;
        let mut sent_nack = false;
        let mut buf = [0u8; 4096];

        for _ in 0..160 {
            // 1. Poll TCP control messages
            let mut line = String::new();
            if let Ok(n) = reader.read_line(&mut line) {
                if n == 0 {
                    break;
                }
                let v: serde_json::Value = serde_json::from_str(line.trim()).unwrap();
                match v["type"].as_str().unwrap_or("") {
                    "hello" => {
                        assert_eq!(v["proto_version"], 2);
                        session_id = v["session_id"].as_u64().unwrap() as u32;
                        let ack = HelloAckMsg {
                            msg_type: "hello_ack".into(),
                            proto_version: 2,
                            extensions: vec!["audio_segments_v1".into()],
                            dacs: vec![dac.clone()],
                        };
                        tcp.write_all(&encode_ndjson(&ack).unwrap()).unwrap();
                    }
                    "audio_setting" => {
                        fmt_map.clear();
                        for entry in v["format_map"].as_array().unwrap() {
                            let id = entry["id"].as_u64().unwrap() as u8;
                            let fmt = CmspFormat::parse(entry["format"].as_str().unwrap()).unwrap();
                            fmt_map.insert(id, fmt);
                        }
                        let ack = AudioSettingAckMsg {
                            msg_type: "audio_setting_ack".into(),
                            card_index: 0,
                            status: "ok".into(),
                            report_interval_ms: 50,
                        };
                        tcp.write_all(&encode_ndjson(&ack).unwrap()).unwrap();
                    }
                    "flush" => {
                        epoch = v["new_flush_epoch"].as_u64().unwrap() as u8;
                        let ack = FlushAckMsg {
                            msg_type: "flush_ack".into(),
                            acked_epoch: epoch,
                            status: "ok".into(),
                        };
                        tcp.write_all(&encode_ndjson(&ack).unwrap()).unwrap();
                    }
                    _ => {}
                }
            }

            // 2. Drain UDP audio datagrams
            while let Ok((n, _)) = udp_sock.recv_from(&mut buf) {
                let (hdr, payload) = UdpPacketHeader::decode(&buf[..n]).unwrap();
                assert_eq!(hdr.session_id, session_id);
                if hdr.flush_epoch != epoch {
                    continue;
                }
                let fmt = *fmt_map.get(&hdr.format_id).expect("known format_id");
                let frame_bytes = fmt.bytes_per_sample() * hdr.channels as usize;
                assert_eq!(payload.len() % frame_bytes, 0);

                // Simulate dropping packet seq=1 on epoch 0 once, then requesting NACK retransmit
                if epoch == 0
                    && hdr.seq == 1
                    && (hdr.flags & CMSP_FLAG_RETRANSMIT) == 0
                    && !dropped_seq1_once
                {
                    dropped_seq1_once = true;
                    continue;
                }

                let mut g = log_bg.lock().unwrap();
                if (hdr.flags & CMSP_FLAG_RETRANSMIT) != 0 {
                    g.saw_retransmit = true;
                }
                if fmt.is_dsd() {
                    // Verify celmusper-transport's strict `sample_rate % 32 == 0` requirement
                    assert_eq!(hdr.sample_rate % 32, 0);
                    g.dsd_wire_rate = hdr.sample_rate;
                    g.dsd_packets.insert(hdr.seq, payload.to_vec());
                } else {
                    g.pcm_packets.insert(hdr.seq, payload.to_vec());
                }

                if epoch == 0 && dropped_seq1_once && !sent_nack && g.pcm_packets.len() >= 3 {
                    sent_nack = true;
                    let started = AudioStartedMsg {
                        msg_type: "audio_started".into(),
                        epoch,
                        start_reason: "epoch_start".into(),
                        audio_mode: "PCM".into(),
                        channels: 2,
                        first_play_seq: 0,
                        sample_rate: hdr.sample_rate,
                    };
                    let _ = tcp.write_all(&encode_ndjson(&started).unwrap());
                    let rep = ReportMsg {
                        msg_type: "report".into(),
                        epoch,
                        buffer_seconds: 0.22,
                        head_seq: 3,
                        play_seq: 0,
                        lost_count_total: 1,
                        retransmit_count: 0,
                        nack_ranges: vec![NackRange {
                            seq_first: 1,
                            seq_count: 1,
                        }],
                    };
                    let _ = tcp.write_all(&encode_ndjson(&rep).unwrap());
                }
            }
        }
    });

    (addr, log)
}

#[test]
fn end_to_end_pcm24_nack_retransmit_and_dsd64_bit_perfect() {
    let (addr, log) = start_mock_cmsp_receiver();

    // 1. Verify lightweight capabilities_query probe
    let dac = probe_endpoint_capabilities(addr, Some(0), Duration::from_secs(2)).unwrap();
    assert_eq!(dac.dac_name, "MockR30");
    assert_eq!(dac.altsets.len(), 3);

    // 2. Stream 4 packets of S24_LE (packed -> PCM_S24_3LE) with simulated packet #1 loss + NACK recovery
    let cfg = DriverConfig {
        payload_size: 1440,
        start_play_time_ms: 200,
        ..DriverConfig::default()
    };
    let mut handle = CmspStreamHandle::new(addr, 0, cfg);
    let pcm_spec = NegotiatedStreamSpec::from_alsa(
        SND_PCM_FORMAT_S24_LE,
        96_000,
        2,
        &[CmspFormat::PcmS24_3Le, CmspFormat::DsdU32Be],
    )
    .unwrap();
    handle.prepare(pcm_spec).unwrap();

    // 4 packets * 1440 wire bytes = 5760 wire bytes = 960 stereo S24_3LE frames -> 960 * 8 = 7680 ALSA S24_LE bytes
    let mut alsa_pcm = Vec::with_capacity(960 * 8);
    let mut expected_wire_pcm = Vec::with_capacity(960 * 6);
    for i in 0..1920u32 {
        let b0 = (i & 0xFF) as u8;
        let b1 = ((i >> 4) & 0xFF) as u8;
        let b2 = ((i * 7) & 0xFF) as u8;
        alsa_pcm.extend_from_slice(&[b0, b1, b2, 0x00]);
        expected_wire_pcm.extend_from_slice(&[b0, b1, b2]);
    }
    handle.push_audio(&alsa_pcm).unwrap();

    // Wait for mock receiver to send NACK report and receive the retransmitted packet #1
    for _ in 0..40 {
        if log.lock().unwrap().pcm_packets.len() == 4 {
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }

    {
        let g = log.lock().unwrap();
        assert!(g.saw_retransmit, "expected NACK retransmit flag to be observed");
        assert_eq!(g.pcm_packets.len(), 4);
        let mut reconstructed = Vec::new();
        for seq in 0..4u32 {
            reconstructed.extend_from_slice(&g.pcm_packets[&seq]);
        }
        assert_eq!(reconstructed, expected_wire_pcm, "PCM 24-bit stream must be bit-perfect after NACK recovery");
    }

    let (buf_s, started, _, retransmits) = handle.telemetry();
    assert!(started);
    assert!((buf_s - 0.22).abs() < 1e-6);
    assert!(retransmits >= 1);

    // 3. Inline flush + switch to Native DSD64 (DSD_U32_BE @ ALSA 88200 -> wire 2,822,400 Hz)
    let dsd_spec = NegotiatedStreamSpec::from_alsa(
        SND_PCM_FORMAT_DSD_U32_BE,
        88_200,
        2,
        &[CmspFormat::PcmS24_3Le, CmspFormat::DsdU32Be],
    )
    .unwrap();
    handle.prepare(dsd_spec).unwrap();

    let dsd_payload: Vec<u8> = (0..(1440 * 2)).map(|i| ((i * 13 + 0x55) & 0xFF) as u8).collect();
    handle.push_audio(&dsd_payload).unwrap();

    for _ in 0..40 {
        if log.lock().unwrap().dsd_packets.len() == 2 {
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }

    {
        let g = log.lock().unwrap();
        assert_eq!(g.dsd_wire_rate, 2_822_400);
        assert_eq!(g.dsd_packets.len(), 2);
        let mut reconstructed = Vec::new();
        for seq in 0..2u32 {
            reconstructed.extend_from_slice(&g.dsd_packets[&seq]);
        }
        assert_eq!(reconstructed, dsd_payload, "Native DSD64 stream must be bit-perfect");
    }

    handle.disconnect();
}

#[test]
fn stale_epoch_reports_ignored_and_unexpected_tcp_drop_aborts_stream() {
    let tcp_listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = tcp_listener.local_addr().unwrap();
    let _udp_sock = UdpSocket::bind(addr).unwrap();

    let server = thread::spawn(move || {
        let dac = DacInfo {
            card_index: 0,
            channels_max: 2,
            dac_vid: "0x0000".into(),
            dac_pid: "0x0001".into(),
            dac_name: "MockDropDAC".into(),
            altsets: vec![DacAltset {
                format: "PCM_S24_3LE".into(),
                max_rate: 192_000,
                bytes_per_sample: 3,
                channels: 2,
                bit_resolution: 24,
                altset_index: 1,
                rates: vec![44_100, 96_000, 192_000],
            }],
        };

        let (mut tcp, _) = tcp_listener.accept().unwrap();
        let mut reader = BufReader::new(tcp.try_clone().unwrap());

        // Expect hello -> hello_ack
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let ack = HelloAckMsg {
            msg_type: "hello_ack".into(),
            proto_version: 2,
            extensions: vec![],
            dacs: vec![dac],
        };
        tcp.write_all(&encode_ndjson(&ack).unwrap()).unwrap();

        // Expect audio_setting -> audio_setting_ack
        line.clear();
        reader.read_line(&mut line).unwrap();
        let sack = AudioSettingAckMsg {
            msg_type: "audio_setting_ack".into(),
            card_index: 0,
            status: "ok".into(),
            report_interval_ms: 50,
        };
        tcp.write_all(&encode_ndjson(&sack).unwrap()).unwrap();

        // Expect flush(epoch=1) -> flush_ack(epoch=1), then inject a STALE epoch=0 report
        line.clear();
        reader.read_line(&mut line).unwrap();
        let fack = FlushAckMsg {
            msg_type: "flush_ack".into(),
            acked_epoch: 1,
            status: "ok".into(),
        };
        tcp.write_all(&encode_ndjson(&fack).unwrap()).unwrap();

        let stale_started = AudioStartedMsg {
            msg_type: "audio_started".into(),
            epoch: 0, // stale epoch!
            start_reason: "epoch_start".into(),
            audio_mode: "PCM".into(),
            channels: 2,
            first_play_seq: 99,
            sample_rate: 96_000,
        };
        tcp.write_all(&encode_ndjson(&stale_started).unwrap())
            .unwrap();
        let stale_rep = ReportMsg {
            msg_type: "report".into(),
            epoch: 0, // stale epoch!
            buffer_seconds: 0.99,
            head_seq: 100,
            play_seq: 50,
            lost_count_total: 0,
            retransmit_count: 0,
            nack_ranges: vec![],
        };
        tcp.write_all(&encode_ndjson(&stale_rep).unwrap()).unwrap();
        thread::sleep(Duration::from_millis(80));

        // Now abruptly drop TCP connection mid-stream (simulating receiver crash / power-off)
        let _ = tcp.shutdown(std::net::Shutdown::Both);
        drop(tcp);
    });

    let mut handle = CmspStreamHandle::new(addr, 0, DriverConfig::default());
    let spec = NegotiatedStreamSpec::from_alsa(
        SND_PCM_FORMAT_S24_LE,
        96_000,
        2,
        &[CmspFormat::PcmS24_3Le],
    )
    .unwrap();
    handle.prepare(spec).unwrap();
    assert!(!handle.is_aborted());

    // Flush advances current_epoch to 1; server sends stale epoch=0 AudioStarted + Report
    handle.flush("seek").unwrap();
    thread::sleep(Duration::from_millis(50));
    let (buf_s, started, _, _) = handle.telemetry();
    assert!(
        !started && buf_s < 0.0,
        "stale epoch=0 report must be ignored after flush to epoch=1 (got started={started}, buf_s={buf_s})"
    );

    server.join().unwrap();
    for _ in 0..40 {
        if handle.is_aborted() {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    assert!(
        handle.is_aborted(),
        "unexpected receiver TCP close must mark CMSP stream aborted so ALSA returns -EIO"
    );
    assert!(handle.push_audio(&[0u8; 64]).is_err());
}
