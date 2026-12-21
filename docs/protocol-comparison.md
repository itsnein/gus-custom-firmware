# Network Audio Transport Protocols: RAAT vs. OAAT vs. CMSP v2

> [!WARNING]
> **Disclaimer:** Details regarding **RAAT** and **CMSP v2** in this document are the result of independent reverse-engineering analysis (see [`itsnein/raat-protocol`](https://github.com/itsnein/raat-protocol) and [`cmsp/README.md`](../cmsp/README.md)) and are **NOT** official documentation from Roon Labs or CelAudio. Details regarding **OAAT** reflect the open **OAAT RFC v0.4.0 (Draft)** specification and its Apache-2.0 reference implementation (`tune-bridge`). Published for educational and technical comparison purposes only.

Modern hi-res LAN audio streamers and network bridges generally avoid legacy consumer protocols (such as UPnP/DLNA or AirPlay) in favor of purpose-built bit-perfect transports. This document provides an engineering overview and technical comparison of three protocols commonly encountered on Gustard / CelMusperOS and Roon-based setups:

1. **RAAT** — Roon Advanced Audio Transport
2. **OAAT** — Open Advanced Audio Transport
3. **CMSP v2** — CelMusper Streaming Protocol

---

## 1. Protocol Overviews & Core Principles

### 1.1 RAAT (Roon Advanced Audio Transport)

**What it is:**
RAAT is Roon Labs' proprietary network audio transport protocol designed for bit-perfect hi-res playback, tight hardware integration, and sample-accurate multi-room synchronization across heterogeneous endpoints.

**Main Principles:**
* **Endpoint-centric hardware clock:** In single-zone playback, the endpoint's DAC hardware crystal is the clock master; Roon Core synchronizes to the endpoint's clock and streams data to match its consumption rate. In multi-room grouped zones, one endpoint serves as the group clock master and followers synchronize to it.
* **Dynamic protocol scripting over TCP:** Rather than baking all transport logic into static endpoint firmware, Roon Core discovers endpoints via **SOOD** (`UDP 9003`, multicast `239.255.90.90` + ARP-table unicast fallback), connects over TCP, and pushes **RSA-SHA256 code-signed Lua scripts** (`base`, `dkjson`, `protocol`, `roon_tcp`) executed by an embedded Lua VM on the endpoint.
* **Precision UDP clock loop:** A dedicated bidirectional UDP clock exchange (`RAATCLKQ` / `RAATCLKR` in 10-nanosecond ticks, reporting hardware output delay) filters lowest-RTT samples to compute clock offset and drift, enabling scheduled absolute-time starts (`start.time`).
* **Lossless TCP audio stream (FLAC-compressed by default for remote PCM):** Audio travels over a dedicated binary TCP socket. For remote network endpoints advertising `"codecs":["flac"]` (standard on Roon Bridge / RAATServer), Roon Core negotiates `"wire_codec":"flac"` by default and transmits on-the-fly FLAC-compressed blocks (`COMMAND_CODEC_DATA 0x05`), which the endpoint decodes back to PCM in real time; Native DSD and raw streams use `COMMAND_DATA 0x00`. Control messages also carry rich device telemetry (hardware volume, standby, source selection, MQA signaling, and full signal-path reporting).

---

### 1.2 OAAT (Open Advanced Audio Transport)

**What it is:**
OAAT is an open-standard, royalty-free network audio transport protocol (Community Specification License 1.0, reference Rust implementation under Apache-2.0) created as an open, DRM-free alternative to proprietary transports like RAAT.

**Main Principles:**
* **Open, zero-DRM, Rust-first design:** Uses standard **mDNS / DNS-SD** (`_oaat._tcp.local.`, default TCP `9740`) with compact capability TXT records (`caps=pcm:768/32,dsd:256`) and a persistent JSON-over-TCP control channel supporting format proposal/counter-proposal negotiation, optional STARTTLS (TLS 1.3), and optional PSK authentication.
* **Controller-mastered PTP-inspired clock:** The **Controller (server)** is the normative clock master. Endpoints initiate 4-timestamp UDP clock exchanges (`SYNC_REQUEST` / `SYNC_RESPONSE` on default UDP `9742`, nanosecond resolution, MAD outlier rejection + EMA smoothing). Every audio packet carries an absolute Controller-domain **Presentation Timestamp (PTS)** so multiple endpoints in a multi-room zone start on the exact same sample (`< 100 µs`–`1 ms` target).
* **Raw UDP audio by default + optional XOR FEC:** Audio flows unidirectionally over UDP (default port `9741`, 32-byte packed big-endian header, max `1440 B` payload to avoid IP fragmentation) as **uncompressed** little-endian PCM or raw Native DSD (`DSD_U8`/`U16LE`/`U32LE`) by default. Optional `FLAC` or `OPUS` wire codecs exist for bandwidth-constrained links (e.g., Wi-Fi) only when explicitly proposed by a Controller. Loss resilience is provided by **XOR Forward Error Correction (FEC)** across groups of `2–16` consecutive packets (recovering 1 lost packet per group without retransmission latency).
* **Endpoint-side drift tracking:** Endpoints compare actual hardware consumption against Controller PTS, compensating via hardware clock adjustment (where supported), software frame skip/duplicate within a `±0.5 ms` deadband, or `stream_stats` feedback (~5 s cadence) to the Controller.

---

### 1.3 CMSP v2 (CelMusper Streaming Protocol)

**What it is:**
CMSP v2 is CelAudio's proprietary, unencrypted LAN audio transport protocol (implemented in `celmusper-transport`) engineered specifically for ultra-lightweight, receiver-clocked bit-perfect PCM and Native DSD playback to a single remote DAC over Ethernet.

**Main Principles:**
* **Pure DAC-mastered clock via buffer-level feedback (no NTP/PTP channel):** The endpoint opens the target DAC directly via Linux ALSA (`hw:X,0`, `MMAP_INTERLEAVED`, `SCHED_FIFO`) and feeds it from a local ring buffer (`~200 ms` pre-roll). The DAC's internal crystal oscillator pulls samples out of ALSA at its exact physical rate with zero resampling or frame dropping on the endpoint. Every `report_interval_ms` (default **`50 ms`** = 20 Hz), the receiver reports its ring-buffer fill level (`buffer_seconds`, `head_seq`, `play_seq`) over TCP: if the DAC crystal runs slightly faster than nominal, the buffer slowly drains and the sender slightly speeds up; if slower, the buffer rises and the sender slightly slows down. In this way, the sender's transmit rate naturally locks to the DAC's hardware crystal without any separate wall-clock synchronization protocol.
* **Minimalist NDJSON control + shared-port UDP audio:** Discovered via standard **mDNS** (`_celmusper-transport._tcp.local.`, default port `5700`, hotplug-aware via Linux netlink) or direct IP. A single TCP connection (`TCP_NODELAY`) carries newline-delimited JSON (`hello`, `audio_setting`, `flush` with `flush_epoch`, `pause`/`resume`, and periodic `report`), while raw uncompressed PCM/DSD audio streams over **UDP on the exact same port (`5700`)** with a compact 28-byte big-endian header (`1440 B` default payload, multiples of `24 B`).
* **Selective NACK recovery:** When sequence gaps appear in the receiver's reorder window, the 50 ms TCP `report` lists missing packet ranges in `nack_ranges` (`{seq_first, seq_count}`). The sender selectively retransmits only the missing UDP datagrams (flagged `RETRANSMIT 0x01`) while playback continues uninterrupted out of the pre-roll ring buffer.

---

## 2. Side-by-Side Technical Comparison

| Dimension | RAAT | OAAT (RFC v0.4.0) | CMSP v2 (`v1.3.14`) |
| :--- | :--- | :--- | :--- |
| **Governance / License** | Proprietary (Roon Labs, certification + RSA signing required) | Open standard (CSL 1.0 spec, Apache-2.0 reference code) | Proprietary (CelAudio, undocumented vendor protocol) |
| **Discovery** | SOOD (`UDP 9003`, multicast `239.255.90.90` + unicast ARP trickle) | mDNS / DNS-SD (`_oaat._tcp.local.`, default `9740`) | mDNS / DNS-SD (`_celmusper-transport._tcp.local.`, default `5700`) + direct IP |
| **Control Channel** | Binary-framed JSON over TCP + RSA-signed Lua runtime scripts | JSON over TCP (`9740`), format proposal & counter-proposal | NDJSON (`\n`-delimited JSON) over TCP (`5700`, `TCP_NODELAY`) |
| **Audio Transport** | **TCP** binary stream (dynamic `audio_port_tcp`) | **UDP** unicast (default `9741`, `32 B` BE header, `<= 1440 B` payload) | **UDP** unicast (same port `5700`, `28 B` BE header, `1440 B` default payload) |
| **Loss Recovery** | TCP ARQ (automatic kernel retransmission) | **XOR FEC** over groups of `2–16` packets (proactive, no NACK) | **Selective NACK ARQ** over 50 ms TCP `report.nack_ranges` (reactive, zero idle overhead) |
| **Clock Master** | **Endpoint DAC** (single zone); designated master endpoint (grouped zones) | **Controller / Server** (endpoints align to Controller PTS) | **Endpoint DAC** (DAC crystal drains ALSA ring; sender slaves to 20 Hz buffer level) |
| **Clock Sync Mechanism** | Bidirectional UDP (`RAATCLKQ`/`RAATCLKR`, 10 ns ticks, lowest-RTT filter) | Bidirectional UDP (`9742`, PTP-like `T1..T4` ns ticks, MAD + EMA filter) | **Closed-loop buffer telemetry** (no wall-clock channel; 20 Hz TCP `play_seq` / `buffer_seconds`) |
| **Drift Handling** | Core slaves to DAC clock; multi-room followers track group master | HW VCXO adjust, **SW frame skip/duplicate** (`±0.5 ms` deadband), or Controller PTS adjust | Sender paces to DAC hardware drain; **zero endpoint resampling/dropping** |
| **Multi-Room Sync** | Yes — sample-accurate grouped zones | Yes — PTS-scheduled zones (`< 100 µs`–`1 ms` target) | **No** — strictly single-endpoint / single-DAC transport |
| **Audio Formats** | PCM (up to 768 kHz/32-bit+), Native DSD (up to DSD512/1024), DoP, MQA | Little-endian PCM (`S16`/`S24`/`S32`/`F32`), raw Native DSD64–512 | PCM (`S16_LE`/`S24_3LE`/`S32_LE`/`FLOAT`), Native DSD64–512 (`U8`/`U16`/`U32`) |
| **Wire Compression** | **FLAC enabled by default** for remote PCM endpoints (`wire_codec: "flac"`); raw binary for DSD | **Uncompressed raw PCM/DSD by default**; optional controller-requested `FLAC` or `OPUS` | **None** (raw uncompressed PCM/DSD only) |
| **Security / Auth** | RSA-SHA256 signed Lua scripts (no audio encryption) | Optional **TLS 1.3** (STARTTLS) control, optional DTLS & PSK; no DRM | **None** (unencrypted plaintext control & audio; trusted LAN only) |
| **Hardware Control & Metadata** | Rich (HW/device volume, standby, source select, transport controls, signal path) | Moderate (volume capability reporting, track metadata, `endpoint_release`) | Minimal (playback state, flush/pause/resume, optional track segments; no volume/display) |
| **Typical Linux Endpoint Footprint** | Heavy on generic Roon Bridge (.NET 8 + embedded Lua VM: ~85–200+ MB RSS across 3 processes); lean only on vendor-embedded C/C++ Roon Ready firmware | Very light native Rust binary (`tune-bridge`: ~6–7 MB RSS) | Very light native C/C++ daemon (`celmusper-transport`: ~11 MB RSS, ~2% dual-core ARMv7 CPU at 24/96) |

---

## 3. How the Protocols Differ Architecturally

### 3.1 Clock Ownership & Drift Philosophy
This is the deepest architectural split among the three protocols:

```text
RAAT  :  DAC Crystal ──(10ns UDP clock sync)─────────> Server paces stream (multi-room followers sync to master DAC)
CMSP  :  DAC Crystal ──(drains ring -> 20 Hz report)─> Server adjusts feed rate to keep ring level steady
OAAT  :  Server Clock ──(T1..T4 + packet PTS)────────> Endpoint aligns DAC output to Server PTS (skip/dup or VCXO)
```

* **RAAT and CMSP** both treat the **DAC's physical oscillator as the master clock** for single-DAC playback, avoiding any sample insertion/deletion on the endpoint:
  * **RAAT** measures the DAC's clock explicitly via a 10 ns UDP clock-sync protocol (`RAATCLKQ`/`RAATCLKR`), which also allows Roon Core to align multiple endpoints to a master DAC's timeline for multi-room playback.
  * **CMSP** achieves DAC-mastered clocking **without any wall-clock sync protocol**: the DAC crystal directly pulls samples out of the endpoint's ALSA ring buffer, and the ring buffer's fill level (`buffer_seconds`, `head_seq - play_seq`) reported every 50 ms directly reflects the exact rate mismatch between sender and DAC crystal. By holding buffer depth constant, the sender's average rate matches the DAC crystal exactly (down to sub-ppm over time) while the endpoint never touches a single sample.
* **OAAT** flips the clock hierarchy so the **Controller is always clock master** (similar to PTP/AES67 media timelines). That makes multi-room zone coordination uniform across arbitrary endpoints, at the cost of pushing crystal-drift compensation onto each endpoint.

### 3.2 Audio Transport & Packet-Loss Recovery
Each protocol picks a distinct strategy from networking theory:

* **RAAT → TCP (+ default wire FLAC for PCM):** Delegates ordering and loss recovery entirely to the OS TCP stack and compresses remote PCM into FLAC frames by default. Guaranteed lossless and bandwidth-efficient, at the cost of live FLAC encode/decode overhead, TCP ACK chatter, congestion-window bursts, and head-of-line blocking when a packet drops.
* **OAAT → UDP + Proactive XOR FEC:** Avoids TCP head-of-line blocking and retransmission round-trips by sending parity packets upfront (`1` parity packet per `N` data packets). Effective against isolated single-packet Wi-Fi drops, but pays permanent bandwidth overhead (`+6%` to `+50%`) and group-reordering latency even on a lossless wired LAN.
* **CMSP v2 → UDP + Reactive Selective NACK:** Sends zero extra bytes while the LAN is clean. If packets go missing, the receiver's 50 ms TCP `report` specifies exact missing sequence ranges (`nack_ranges`), and the sender retransmits only those datagrams out of its recent cache while the endpoint plays seamlessly from its `~200 ms` pre-roll buffer.

### 3.3 Endpoint Complexity vs. Ecosystem Control
* **RAAT** optimizes for **ecosystem richness and centrally updatable endpoint logic**: pushing signed Lua modules lets Roon evolve protocol behavior without firmware flashes and provide unified volume, standby, source switching, and signal-path telemetry — at the cost of an embedded scripting VM and (on generic Linux bridges) a heavy `.NET + Lua` runtime.
* **OAAT** optimizes for **open interoperability and embeddability**: a clean, DRM-free Rust specification anyone can implement on Linux, Raspberry Pi, or microcontrollers without vendor approval.
* **CMSP v2** optimizes for **stripped-down, low-noise single-DAC playback**: direct Linux ALSA `MMAP` + `SCHED_FIFO`, minimal memory/CPU footprint, fast `flush_epoch` seeks, and tight closed-loop buffer control — intentionally omitting multi-room sync, encryption, codecs, and UI/volume features.

---

## 4. Technical Drawbacks & Limitations of Each Protocol

### 4.1 Drawbacks of RAAT
1. **Closed, proprietary protocol:** Implementing a native RAAT endpoint requires a commercial Roon Ready license, certification, and Roon's RSA code-signing keys. Open-source hardware and third-party servers cannot natively participate in RAAT.
2. **Embedded Lua scripting VM overhead on the endpoint:** Because Roon Core pushes signed Lua protocol scripts (`libraatmanager.so`) at session bootstrap, the endpoint must embed and run an interpreted Lua VM with garbage collection and C/Lua FFI marshalling directly in its session/streaming path. Beyond extra CPU and RAM overhead compared to a compiled C/Rust state machine, Lua's GC only tracks small Lua userdata handles while large C-allocated audio/packet buffers sit outside its accounting — creating memory-bloat risks on low-RAM embedded targets if not aggressively managed.
3. **Default wire FLAC compression overhead on remote PCM streams:** On remote network endpoints advertising FLAC support, Roon Core enables `"wire_codec":"flac"` by default (even when playing already-decoded or uncompressed PCM) with no user option to force raw uncompressed PCM over LAN. This requires on-the-fly FLAC encoding on the server and continuous real-time FLAC decoding on the endpoint — adding CPU load, decode memory buffers, and bursty block-decode work to lightweight embedded endpoints.
4. **Heavy software stack on generic Linux bridges (Roon Bridge):** Unlike vendor-embedded C/C++ Roon Ready firmware, generic Linux Roon Bridge runs three **.NET 8** processes (`RoonBridge`, `RoonBridgeHelper`, `RAATServer`) alongside the Lua VM, consuming ~85–200+ MB RSS — a serious burden on 256 MB embedded ARM audio boards.
5. **TCP transport characteristics:** Running audio over TCP means any lost packet stalls subsequent frames (head-of-line blocking), triggers TCP congestion backoff, and generates bidirectional kernel TCP ACK traffic and bursty segment delivery on the endpoint.

### 4.2 Drawbacks of OAAT
1. **Controller-mastered clock conflicts with strict DAC-clocked playback:** Because the Controller dictates the timeline via packet PTS, any DAC whose internal crystal differs from the server's clock by even a few ppm forces the endpoint to compensate. Since standard asynchronous USB DACs expose no software-pullable VCXO, the endpoint must eventually **skip or duplicate audio frames in software** (breaking strict sample-for-sample bit-perfection during correction events) or fall back to coarse Controller-side PTS adjustments.
2. **XOR FEC bandwidth overhead and burst-loss ceiling:** Proactive XOR FEC permanently increases LAN bandwidth and packet rate (`1/N`, e.g., `+25%` at `group_size=4`), adds `group_size × packet_duration` reordering latency, and **cannot recover two or more lost packets inside the same FEC group** because OAAT has no selective NACK/ARQ fallback.
3. **Coarse endpoint telemetry loop:** `stream_stats` is reported on a ~5-second cadence (100× slower than CMSP's 50 ms loop), limiting how tightly a Controller can track endpoint buffer occupancy or crystal drift without relying on endpoint-side sample dropping.

### 4.3 Drawbacks of CMSP v2
1. **Closed, proprietary and undocumented:** CMSP is controlled solely by CelAudio with no public specification or stability guarantees; third-party interoperability depends on reverse engineering, and breaking wire changes (such as the incompatible v1 → v2 header transition) can occur without notice.
2. **No multi-room synchronization:** Without a shared network clock (`T1..T4` / PTP) or scheduled absolute playback timestamps, CMSP cannot synchronize playback across multiple endpoints or grouped zones.
3. **Uncompressed-only transport & high kernel UDP buffer demands:** CMSP offers no lossless FLAC or compressed wire mode. High-rate streams (`768 kHz / 32-bit` ≈ `49 Mbps`, `DSD512` ≈ `45 Mbps`) travel raw over UDP, making CMSP poorly suited to congested Wi-Fi and requiring large receiver kernel UDP buffers (`SO_RCVBUFFORCE` up to 70 MB / elevated `net.ipv4.udp_mem`) to prevent kernel drops under burst load.
4. **Zero transport security or authentication:** Both the NDJSON TCP control channel and UDP audio stream are completely unencrypted with no TLS, PSK, or access control — restricting CMSP strictly to trusted private LANs.
5. **Minimal hardware control & tight Linux ALSA coupling:** CMSP lacks native protocol primitives for hardware DAC volume control, input/source switching, standby, or rich metadata/artwork. Its control schema also exposes Linux-specific ALSA constructs (`card_index`, `altset_index`, `period_size`), making non-Linux/RTOS implementations less natural than OAAT's abstract format model.
