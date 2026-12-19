# CelMusper Streaming Protocol (CMSP v2) Specifications

> [!WARNING]
> **Disclaimer:** This document is the result of reverse engineering analysis and is **NOT** official documentation. It is published for educational purposes only, as anyone could repeat such an exercise.

This document provides a detailed technical specification of the **CelMusper Streaming Protocol (CMSP v2)**, reconstructed from static analysis of the `celmusper-transport` (`v1.3.14`), `cel-cms`, `celmusper_sender`, and `celdiscovery2` binaries.

CMSP v2 is CelAudio's unencrypted, receiver-clocked LAN audio transport protocol designed for bit-perfect PCM and Native DSD audio streaming over Ethernet with low overhead, closed-loop receiver buffer telemetry, and selective UDP packet retransmission.

---

## 1. Network Discovery Layer: mDNS (`_celmusper-transport._tcp`)

Before establishing an audio stream, a CMSP sender discovers compatible transport receivers on the local network using standard mDNS (published by `celmusper-transport` via `avahi-publish-service`).

### Transport Details
* **Protocol:** mDNS (Multicast DNS / DNS-SD)
* **Service Type:** `_celmusper-transport._tcp.local.`
* **Default Port:** `5700` (fixed well-known port on 5.x/6.x firmware; dynamic if `--ctl-port 0`)
* **Direct Fallback:** Senders may also connect directly via TCP+UDP to `<host>:5700` without mDNS.

### TXT Record Attributes
Each `_celmusper-transport._tcp` announcement publishes the following key-value TXT records:

| Key | Format | Description |
| :--- | :--- | :--- |
| `device_uuid` | `8-4-4-4-12` UUID | Device UUID read from `/musicapps/model/device.conf` |
| `transport_id` | `%016lx` (16 hex chars) | 64-bit transport instance identifier |
| `capabilities_query` | `1` | Indicates support for lightweight `capabilities_query` JSON probing |
| `dac<N>_name` | UTF-8 string | ALSA DAC name for card slot `N` (`0`, `1`, ...) |
| `dac<N>_vid` | `%04x` | USB Vendor ID (`0000` reserved for internal/I2S declared DACs) |
| `dac<N>_pid` | `%04x` | USB Product ID |
| `dac<N>_card` | integer | Linux ALSA card index (`0`, `1`, ...) |

`celmusper-transport` monitors Linux netlink (`SUBSYSTEM=sound`, `ACTION=add`/`remove`) and refreshes its mDNS TXT records automatically on USB DAC hotplug.

### Auxiliary Device Discovery (`celdiscovery2`)
Separately from CMSP, `celdiscovery2` periodically broadcasts device discovery JSON via UDP (`SO_BROADCAST`):
```json
{"type":"CelAudio","name":"<model>","deviceinfo":"<info>","ip":"<ip>","version":"<ver>","build":2267,"vendor":"<vendor>"}
```

---

## 2. Session Control Layer: NDJSON-over-TCP

Once a receiver's IP and port (`5700`) are known, the sender opens a TCP control connection (`TCP_NODELAY = 1`).

### Control Framing
Unlike binary-prefixed protocols, CMSP v2 uses **Newline-Delimited JSON (NDJSON)**:
* Every message is a single compact UTF-8 JSON object terminated by `\n` (`0x0A`).
* Maximum frame length is `65,536` bytes (`0x10000`).
* Every message contains a `"type"` string field identifying the command or event.
* There is **no encryption, no TLS requirement, and no code-signing bootstrap**.

### Handshake & Capability Exchange

#### `hello` (Sender → Receiver)
Initiates a control session and registers the sender's `session_id`:
```json
{
  "type": "hello",
  "proto_version": 2,
  "session_id": 2147483649,
  "extensions": ["audio_segments_v1"]
}
```
* `proto_version`: Must be `2`. Any other value is rejected (`proto_version mismatch (expected 2)`).
* `session_id`: Sender-generated `uint32` (typically high bit set + random) echoed in every UDP audio datagram.
* `extensions`: Optional array. `"audio_segments_v1"` enables explicit track-segment declaration (`audio_segment` / `audio_segment_ack`). Standard streaming works without declaring extensions.

#### `capabilities_query` (Sender → Receiver)
Non-exclusive capability probe (`{"type":"capabilities_query","proto_version":2}`) that returns `hello_ack` with the current DAC list without taking ownership of the active playback session.

#### `hello_ack` / `dac_update` (Receiver → Sender)
Describes all attached USB and declared (`/etc/celmusper_transport/cmt.conf`) DACs and their ALSA hardware altsets:
```json
{
  "type": "hello_ack",
  "proto_version": 2,
  "extensions": ["audio_segments_v1"],
  "dacs": [
    {
      "card_index": 0,
      "channels_max": 2,
      "dac_vid": "0x0000",
      "dac_pid": "0x0001",
      "dac_name": "DACR30",
      "altsets": [
        {
          "format": "PCM_S32_LE",
          "max_rate": 768000,
          "bytes_per_sample": 4,
          "channels": 2,
          "bit_resolution": 32,
          "altset_index": 1,
          "rates": [44100, 48000, 88200, 96000, 176400, 192000, 352800, 384000, 705600, 768000]
        },
        {
          "format": "DSD_U32_BE",
          "max_rate": 22579200,
          "bytes_per_sample": 4,
          "channels": 2,
          "bit_resolution": 32,
          "altset_index": 3,
          "rates": [2822400, 5644800, 11289600, 22579200]
        }
      ]
    }
  ]
}
```
*(Hotplug updates are pushed asynchronously with `"type": "dac_update"` using the same `dacs` schema.)*

#### Supported Format Identifiers
| Format String | Bytes / Sample | Family | Notes |
| :--- | :---: | :---: | :--- |
| `PCM_S16_LE` | `2` | PCM | 16-bit signed little-endian |
| `PCM_S24_3LE` | `3` | PCM | 24-bit packed 3-byte little-endian |
| `PCM_S32_LE` | `4` | PCM | 32-bit signed little-endian |
| `PCM_FLOAT` | `4` | PCM | 32-bit IEEE 754 float little-endian |
| `DSD_U8` | `1` | DSD | 8-bit native DSD (`sample_rate % 8 == 0`) |
| `DSD_U16_LE` / `DSD_U16_BE` | `2` | DSD | 16-bit native DSD (`sample_rate % 16 == 0`) |
| `DSD_U32_LE` / `DSD_U32_BE` | `4` | DSD | 32-bit native DSD (`sample_rate % 32 == 0`) |

---

### Stream Setup (`audio_setting` / `audio_setting_ack`)

Sent in `WAIT_AUDIO_SETTING` state to bind the target DAC, pre-roll buffer, ALSA period size, report cadence, and the 4-bit UDP `format_id` mapping table:
```json
{
  "type": "audio_setting",
  "card_index": 0,
  "start_play_time_ms": 200,
  "period_size": 1024,
  "report_interval_ms": 50,
  "format_map": [
    { "id": 0, "format": "PCM_S16_LE" },
    { "id": 1, "format": "PCM_S24_3LE" },
    { "id": 2, "format": "PCM_S32_LE" },
    { "id": 3, "format": "DSD_U32_BE" }
  ]
}
```
* `card_index`: Target ALSA card index from `hello_ack.dacs[]`.
* `start_play_time_ms`: Pre-roll buffer duration (ms) accumulated before transitioning `PRE_ROLL → PLAYING`.
* `period_size`: `0` (receiver default) or `64..=16384` frames (`0x40..=0x4000`).
* `report_interval_ms`: Optional; receiver defaults to `50` ms (`timerfd`).
* `format_map`: Up to 16 entries (`id: 0..15`), each referencing a format supported by the selected DAC.

Receiver response (`audio_setting_ack`):
```json
{
  "type": "audio_setting_ack",
  "card_index": 0,
  "status": "ok",
  "report_interval_ms": 50
}
```
Error statuses: `"card_not_found"`, `"invalid_period_size"`, `"invalid_format_map"`, `"invalid_report_interval"`, `"invalid_start_time"`.

---

### Playback Control & Status Messages

#### `flush` (Sender → Receiver) & `flush_ack` (Receiver → Sender)
Drops the ALSA hardware buffer (`snd_pcm_drop` + `snd_pcm_prepare`), drains pending kernel UDP packets, clears the reorder buffer, and advances `flush_epoch`:
```json
{"type":"flush","new_flush_epoch":1,"reason":"seek"}
{"type":"flush_ack","acked_epoch":1,"status":"ok"}
```

#### `pause` / `resume` (Sender → Receiver)
```json
{"type":"pause"}
{"type":"resume"}
```

#### `audio_started` (Receiver → Sender)
Emitted when playback begins (`epoch_start`), crosses a track toggle (`track_boundary`), or finishes an inline format change (`format_change_complete`):
```json
{
  "type": "audio_started",
  "epoch": 0,
  "start_reason": "epoch_start",
  "audio_mode": "PCM",
  "channels": 2,
  "first_play_seq": 0,
  "sample_rate": 44100
}
```

#### `report` (Receiver → Sender)
Emitted periodically every `report_interval_ms` (default `50 ms`) to drive sender pacing and selective UDP retransmission:
```json
{
  "type": "report",
  "epoch": 0,
  "buffer_seconds": 0.24,
  "head_seq": 412,
  "play_seq": 380,
  "lost_count_total": 0,
  "retransmit_count": 0,
  "nack_ranges": [
    { "seq_first": 395, "seq_count": 2 }
  ]
}
```

#### `audio_segment` / `audio_segment_ack` (Optional `audio_segments_v1` Extension)
Used by file-based players for explicit gapless segment tracking (`phase`: `"declare"` → `"seal"` → `"sent"`):
```json
{"type":"audio_segment","segment_id":"1","phase":"declare","epoch":0,"first_seq":0,"sample_rate":44100,"channels":2,"track_seq":0,"payload_size":1440,"format_id":2,"length_bytes":null}
{"type":"audio_segment_ack","epoch":0,"segment_id":"1","phase":"declare","status":"ok"}
```

#### `error` (Receiver → Sender)
```json
{"type":"error","code":"E0008","detail":"unknown format_id"}
```
Known codes: `E0001` (malformed JSON), `E0008` (unknown `format_id` or unsupported format/channels/rate), `E0FFF` (invalid state machine transition).

---

## 3. Audio Transmission Layer: Binary UDP Stream

The receiver binds a **UDP socket on the exact same port as the TCP control port (`5700`)** with a **70 MB** kernel receive buffer (`SO_RCVBUFFORCE = 0x4600000`, fallback `SO_RCVBUF`).

### 28-Byte Big-Endian Packet Header (CMSP v2)

```text
 0                   1                   2                   3
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|  version (2)  | fmt_id| flags |  flush_epoch  |   channels    |  Bytes 0..3
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                       session_id (BE)                         |  Bytes 4..7
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                          seq (BE)                             |  Bytes 8..11
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                      sample_rate (BE)                         |  Bytes 12..15
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|        payload_len (BE)       | channel_layout| reserved (0)  |  Bytes 16..19
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                                                               |
+                       send_ts_ns (BE)                         +  Bytes 20..27
|                                                               |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                   raw PCM / DSD audio bytes ...               |  Bytes 28..
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
```

| Offset (Bytes) | Size | Type | Field | Description & Validation Rules |
| :--- | :---: | :--- | :--- | :--- |
| `0` | `1` | `uint8` | `version` | Must be **`0x02`** (`CMSP v2`). Packets with any other value are discarded. |
| `1` | `1` | `uint8` | `fmt_flags` | Upper 4 bits `(b >> 4) & 0x0F` = **`format_id`** (index into `format_map`). Lower 4 bits = flags: bit `0` (`0x01`) = **`RETRANSMIT`**, bit `2` (`0x04`) = **`TRACK_SEQ`** parity bit (toggled `0`/`1` on track changes to trigger `audio_started(track_boundary)`). Bits `1` and `3` (`0x0A`) **MUST be `0`**. |
| `2` | `1` | `uint8` | `flush_epoch` | Current `flush_epoch` (`0..255`). Packets not matching the active epoch are silently dropped. |
| `3` | `1` | `uint8` | `channels` | Channel count (e.g., `2`). Receiver enforces `payload_len % (channels * bytes_per_sample) == 0`. |
| `4 - 7` | `4` | `uint32` (BE) | `session_id` | Session ID from `hello`. Mismatched packets are ignored. |
| `8 - 11` | `4` | `uint32` (BE) | `seq` | Monotonic 32-bit packet sequence number per epoch (`0, 1, 2, ...`). |
| `12 - 15` | `4` | `uint32` (BE) | `sample_rate` | **PCM:** ALSA sample rate in Hz (`44100`..`768000`). **DSD:** **raw DSD bit rate in Hz** (`2822400` = DSD64, `5644800` = DSD128, `11289600` = DSD256, `22579200` = DSD512). Receiver verifies `sample_rate % container_bits == 0` (e.g. `% 32 == 0` for `DSD_U32_BE`) and divides by `container_bits` when configuring ALSA. |
| `16 - 17` | `2` | `uint16` (BE) | `payload_len` | Byte length of audio payload. Receiver enforces `payload_len + 28 == udp_datagram_len`. |
| `18` | `1` | `uint8` | `channel_layout` | Channel layout enum (`0` = default interleaved stereo). |
| `19` | `1` | `uint8` | `reserved` | **MUST be `0x00`**. |
| `20 - 27` | `8` | `uint64` (BE) | `send_ts_ns` | Sender monotonic elapsed nanoseconds since session start. |
| `28...` | `payload_len` | Binary | `payload` | Uncompressed interleaved PCM or native DSD sample bytes. |

### Payload Alignment & Silence Conventions
* Standard payload sizes are multiples of `24` bytes (`96`, `192`, `288`, `360`, `720`, `1440` bytes) so every 16-bit, 24-bit, 32-bit, and DSD32 stereo frame divides cleanly without splitting frames across datagrams.
* Default payload size is **`1440` bytes** (`1468`-byte UDP datagram, fits standard `MTU 1500` without IP fragmentation).
* Silence padding bytes: **`0x00`** for PCM, **`0x69`** for Native DSD.
* *(Legacy note: older CMSP v1 senders such as `celmusper_sender v0.1.30` used a 20-byte header omitting `send_ts_ns`; `celmusper-transport v1.3.14` strictly requires the 28-byte CMSP v2 header.)*

---

## 4. Flow Control, Reliability & State Machine

CMSP v2 does **not** use a separate NTP/PTP clock synchronization channel. Instead, the DAC's hardware clock governs ALSA output drain, and the receiver drives flow control and loss recovery over the TCP `report` loop:

1. **Pre-Roll (`WAIT_MEDIA → PRE_ROLL → PLAYING`):** Upon receiving the first valid UDP packet of an epoch, the receiver configures ALSA (`SCHED_FIFO 85` on ARMv7 or `--no_wait` busy-poll on x86_64) and buffers audio into its `ring_buffer_mb` ring buffer until `start_play_time_ms` is reached, then starts playback and emits `audio_started`.
2. **Closed-Loop Buffer Feedback:** Every `report_interval_ms` (default `50 ms`), the receiver sends `report` containing `buffer_seconds`, `head_seq`, and `play_seq`.
   * File-based senders (`cel-cms`) run a rate machine (`startup2x` fast pre-fill → `normal1x` steady-state) to hold a target buffer depth.
   * Real-time ALSA host drivers can mirror `play_seq` / `buffer_seconds` into ALSA's hardware pointer so upstream audio engines (e.g., Roon) remain naturally locked to the DAC's crystal clock.
3. **Selective NACK Retransmission:** When sequence gaps appear in the receiver's reorder window, `report.nack_ranges` lists missing `{seq_first, seq_count}` ranges. The sender retransmits those cached datagrams with flag bit `0x01` (`RETRANSMIT`) set.

### Receiver State Transitions
```text
IDLE
  ├─(hello v2 -> hello_ack)─────────────> WAIT_AUDIO_SETTING
  └─(audio_setting -> audio_setting_ack)> WAIT_MEDIA
       └─(first valid UDP packet)───────> PRE_ROLL
            └─(buffer >= start_play_ms)─> PLAYING ──(pause)──> PAUSED
                                             ▲                   │
                                             └────(resume)───────┘
  (PRE_ROLL / PLAYING / PAUSED)
       └─(flush -> flush_ack)───────────> FLUSHING ──> WAIT_MEDIA
  (TCP disconnect / fatal DAC loss)─────> TERMINATED
```
