# Network Audio Transport Protocols: RAAT vs. OAAT vs. CMSP v2

> [!WARNING]
> **Disclaimer:** Details regarding **RAAT** and **CMSP v2** in this document are the result of independent reverse-engineering analysis (see [`itsnein/raat-protocol`](https://github.com/itsnein/raat-protocol) and [`cmsp/README.md`](../cmsp/README.md)) and are **NOT** official documentation from Roon Labs or CelAudio. Details regarding **OAAT** reflect the open **OAAT RFC v0.4.0 (Draft)** specification and its Apache-2.0 reference implementation (`tune-bridge`). Published for educational and technical comparison purposes only.

Modern hi-res LAN audio streamers and network bridges generally avoid legacy consumer protocols (such as UPnP/DLNA or AirPlay) in favor of purpose-built bit-perfect transports. This document provides an engineering overview and comparison of three protocols commonly encountered on Gustard / CelMusperOS and Roon-based setups:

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
* **Dynamic protocol scripting over TCP:** Rather than baking all transport logic into static endpoint firmware, Roon Core discovers endpoints via **SOOD** (`UDP 9003`, multicast `239.255.90.90` + ARP-table unicast fallback), connects over TCP, and pushes **RSA-SHA256 code-signed Lua scripts** (`base`, `dkjson`, `protocol`, `roon_tcp`) at session bootstrap.
* **Precision UDP clock loop:** A dedicated bidirectional UDP clock exchange (`RAATCLKQ` / `RAATCLKR` in 10-nanosecond ticks, reporting hardware output delay) filters lowest-RTT samples to compute clock offset and drift, enabling scheduled absolute-time starts (`start.time`).
* **Lossless TCP audio stream:** Audio travels over a dedicated binary TCP socket (`COMMAND_DATA 0x00` for raw PCM/DSD or `COMMAND_CODEC_DATA 0x05` for on-the-fly lossless FLAC frames), accompanied by rich control metadata (hardware volume, standby, source selection, MQA signaling, and full signal-path telemetry).

---

### 1.2 OAAT (Open Advanced Audio Transport)

**What it is:**
OAAT is an open-standard, royalty-free network audio transport protocol (Community Specification License 1.0, reference Rust implementation under Apache-2.0) created as an open, DRM-free alternative to proprietary transports like RAAT.

**Main Principles:**
* **Open, zero-DRM, Rust-first design:** Uses standard **mDNS / DNS-SD** (`_oaat._tcp.local.`, default TCP `9740`) with compact capability TXT records (`caps=pcm:768/32,dsd:256`) and a persistent JSON-over-TCP control channel supporting format proposal/counter-proposal negotiation, optional STARTTLS (TLS 1.3), and optional PSK authentication.
* **Controller-mastered PTP-inspired clock:** The **Controller (server)** is the normative clock master. Endpoints initiate 4-timestamp UDP clock exchanges (`SYNC_REQUEST` / `SYNC_RESPONSE` on default UDP `9742`, nanosecond resolution, MAD outlier rejection + EMA smoothing). Every audio packet carries an absolute Controller-domain **Presentation Timestamp (PTS)** so multiple endpoints in a multi-room zone start on the exact same sample (`< 100 µs`–`1 ms` target).
* **UDP audio with optional XOR FEC:** Audio flows unidirectionally over UDP (default port `9741`, 32-byte packed big-endian header, max `1440 B` payload to avoid IP fragmentation) in little-endian PCM, raw native DSD (`DSD_U8`/`U16LE`/`U32LE`), or optional `FLAC`/`OPUS`. Loss resilience is provided by **XOR Forward Error Correction (FEC)** across groups of `2–16` consecutive packets (recovering 1 lost packet per group without retransmission latency).
* **Endpoint-side drift tracking:** Endpoints track actual hardware consumption against Controller PTS, compensating via hardware clock adjustment (where supported), software frame skip/duplicate within a `±0.5 ms` deadband, or `stream_stats` feedback (~5 s cadence) to the Controller.

---

### 1.3 CMSP v2 (CelMusper Streaming Protocol)

**What it is:**
CMSP v2 is CelAudio's proprietary, unencrypted LAN audio transport protocol (implemented in `celmusper-transport`) engineered specifically for ultra-lightweight, receiver-clocked bit-perfect PCM and Native DSD playback to a single remote DAC over Ethernet.

**Main Principles:**
* **Pure DAC-mastered clock (no NTP/PTP channel):** CMSP omits any network wall-clock synchronization protocol entirely. The endpoint opens the target DAC directly via Linux ALSA (`hw:X,0`, `MMAP_INTERLEAVED`, `SCHED_FIFO`), letting the DAC's hardware crystal dictate playback drain with zero sample-rate conversion or frame dropping on the endpoint.
* **Minimalist NDJSON control + shared-port UDP audio:** Discovered via standard **mDNS** (`_celmusper-transport._tcp.local.`, default port `5700`, hotplug-aware via Linux netlink) or direct IP. A single TCP connection (`TCP_NODELAY`) carries newline-delimited JSON (`hello`, `audio_setting`, `flush` with `flush_epoch`, `pause`/`resume`, and periodic `report`), while raw uncompressed PCM/DSD audio streams over **UDP on the exact same port (`5700`)** with a compact 28-byte big-endian header (`1440 B` default payload, multiples of `24 B`).
* **Closed-loop buffer telemetry & selective NACK recovery:** Every `report_interval_ms` (default **`50 ms`** = 20 Hz), the receiver sends a TCP `report` containing `buffer_seconds`, `head_seq`, `play_seq`, and `nack_ranges` (`{seq_first, seq_count}`). The sender regulates its rate smoothly to hold target buffer depth and selectively retransmits only missing UDP packets (flagged `RETRANSMIT 0x01`) while playback continues uninterrupted out of the pre-roll ring buffer (`~200 ms`).

---

## 2. Side-by-Side Technical Comparison

| Dimension | RAAT | OAAT (RFC v0.4.0) | CMSP v2 (`v1.3.14`) |
| :--- | :--- | :--- | :--- |
| **Governance / License** | Proprietary (Roon Labs, certification + RSA signing required) | Open standard (CSL 1.0 spec, Apache-2.0 reference code) | Proprietary (CelAudio, undocumented vendor protocol) |
| **Discovery** | SOOD (`UDP 9003`, multicast `239.255.90.90` + unicast ARP trickle) | mDNS / DNS-SD (`_oaat._tcp.local.`, default `9740`) | mDNS / DNS-SD (`_celmusper-transport._tcp.local.`, default `5700`) + direct IP |
| **Control Channel** | Binary-framed JSON over TCP + RSA-signed Lua runtime scripts | JSON over TCP (`9740`), format proposal & counter-proposal | NDJSON (`\n`-delimited JSON) over TCP (`5700`, `TCP_NODELAY`) |
| **Audio Transport** | **TCP** binary stream (dynamic `audio_port_tcp`) | **UDP** unicast (default `9741`, `32 B` BE header, `<= 1440 B` payload) | **UDP** unicast (same port `5700`, `28 B` BE header, `1440 B` default payload) |
| **Loss Recovery** | TCP ARQ (automatic kernel retransmission) | **XOR FEC** over groups of `2–16` packets (proactive, no NACK) | **Selective NACK ARQ** over 50 ms TCP `report.nack_ranges` (reactive, zero idle overhead) |
| **Clock Master** | **Endpoint DAC** (single zone); designated master endpoint (grouped zones) | **Controller / Server** (endpoints align to Controller PTS) | **Endpoint DAC** (pure hardware drain; no shared wall-clock) |
| **Clock Sync Channel** | Bidirectional UDP (`RAATCLKQ`/`RAATCLKR`, 10 ns ticks, lowest-RTT filter) | Bidirectional UDP (`9742`, PTP-like `T1..T4` ns ticks, MAD + EMA filter) | **None** — closed-loop 20 Hz TCP buffer occupancy (`play_seq` / `buffer_seconds`) |
| **Drift Handling** | Core slaves to DAC clock; multi-room followers track group master | HW VCXO adjust, **SW frame skip/duplicate** (`±0.5 ms` deadband), or Controller PTS adjust | Sender paces to DAC hardware drain; **zero endpoint resampling/dropping** |
| **Multi-Room Sync** | Yes — sample-accurate grouped zones | Yes — PTS-scheduled zones (`< 100 µs`–`1 ms` target) | **No** — strictly single-endpoint / single-DAC transport |
| **Audio Formats** | PCM (up to 768 kHz/32-bit+), Native DSD (up to DSD512/1024), DoP, MQA | Little-endian PCM (`S16`/`S24`/`S32`/`F32`), raw Native DSD64–512 | PCM (`S16_LE`/`S24_3LE`/`S32_LE`/`FLOAT`), Native DSD64–512 (`U8`/`U16`/`U32`) |
| **Wire Compression** | Optional lossless **FLAC** (`COMMAND_CODEC_DATA`) | Optional lossless **FLAC** or lossy **OPUS** | **None** (raw uncompressed PCM/DSD only) |
| **Security / Auth** | RSA-SHA256 signed Lua scripts (no audio encryption) | Optional **TLS 1.3** (STARTTLS) control, optional DTLS & PSK; no DRM | **None** (unencrypted plaintext control & audio; trusted LAN only) |
| **Hardware Control & Metadata** | Rich (HW/device volume, standby, source select, transport controls, signal path) | Moderate (volume capability reporting, track metadata, `endpoint_release`) | Minimal (playback state, flush/pause/resume, optional track segments; no volume/display) |
| **Typical Linux Endpoint Footprint** | Heavy on generic Roon Bridge (.NET 8 + Lua VM: ~85–200+ MB RSS across 3 processes); lean only on vendor-embedded C/C++ Roon Ready firmware | Very light native Rust binary (`tune-bridge`: ~6–7 MB RSS) | Very light native C/C++ daemon (`celmusper-transport`: ~11 MB RSS, ~2% dual-core ARMv7 CPU at 24/96) |

---

## 3. How the Protocols Differ Architecturally

### 3.1 Clock Ownership & Drift Philosophy
This is the single deepest architectural split among the three protocols:

```text
RAAT  :  DAC Crystal ──(10ns UDP clock sync)──> Server paces stream (multi-room followers sync to master DAC)
CMSP  :  DAC Crystal ──(20 Hz buffer report)──> Server paces stream (zero endpoint sample manipulation)
OAAT  :  Server Clock ──(T1..T4 + PTS)────────> Endpoint aligns DAC output to Server PTS (skip/dup or VCXO)
```

* **RAAT and CMSP** both treat the **DAC's physical oscillator as the source of truth** for single-DAC playback, avoiding any sample insertion/deletion on the endpoint. RAAT achieves this with an explicit 10 ns UDP clock-sync protocol (which also unlocks multi-room grouping), whereas CMSP achieves it with zero clock-sync protocol by simply reporting ring-buffer level and played sequence number every 50 ms.
* **OAAT** flips the clock hierarchy so the **Controller is always clock master** (like PTP/AES67-style media timelines). That makes multi-room zone coordination simpler and uniform across arbitrary endpoints, at the cost of pushing crystal-drift compensation onto each endpoint.

### 3.2 Audio Transport & Packet-Loss Recovery
Each protocol picks a completely different strategy from networking theory:

* **RAAT → TCP:** Delegates ordering and loss recovery entirely to the OS TCP stack. Guaranteed lossless, works smoothly over imperfect networks, and supports wire-level FLAC compression — at the cost of TCP ACK chatter, congestion-window bursts, and head-of-line blocking when a packet drops.
* **OAAT → UDP + Proactive XOR FEC:** Avoids TCP head-of-line blocking and retransmission round-trips by sending parity packets upfront (`1` parity packet per `N` data packets). Great for isolated single-packet Wi-Fi drops, but pays permanent bandwidth overhead (`+6%` to `+50%`) and group-reordering latency even on a lossless wired LAN.
* **CMSP v2 → UDP + Reactive Selective NACK:** Sends zero extra bytes while the LAN is clean. If packets go missing, the receiver's 50 ms TCP `report` specifies exact missing sequence ranges (`nack_ranges`), and the sender retransmits only those datagrams out of its recent cache while the endpoint plays seamlessly from its `~200 ms` pre-roll buffer.

### 3.3 Endpoint Complexity vs. Ecosystem Control
* **RAAT** optimizes for **ecosystem richness and zero endpoint obsolescence**: pushing signed Lua modules lets Roon update protocol behavior centrally and provide unified volume, standby, source switching, and signal-path UI across hundreds of certified devices — at the cost of a closed ecosystem and (on generic Linux bridges) a heavy `.NET + Lua` stack.
* **OAAT** optimizes for **open interoperability and embeddability**: a clean, well-documented, DRM-free Rust specification anyone can implement on Linux, Raspberry Pi, or microcontrollers without vendor approval.
* **CMSP v2** optimizes for **stripped-down, low-noise single-DAC playback**: direct Linux ALSA `MMAP` + `SCHED_FIFO`, tiny memory/CPU footprint, fast seek/flush epochs, and tight closed-loop buffer control — intentionally omitting multi-room sync, encryption, codecs, and UI/volume features.

---

## 4. Drawbacks & Limitations of Each Protocol

### 4.1 Drawbacks of RAAT
1. **Closed, proprietary ecosystem:** Implementing a native RAAT endpoint requires a commercial Roon Ready license, certification, and Roon's RSA code-signing keys. Open-source hardware and DIY endpoints cannot natively speak RAAT, and only Roon Core can act as a RAAT server.
2. **Heavy runtime on generic Linux bridges (Roon Bridge):** While commercial embedded Roon Ready streamers run lean native C/C++ implementations, generic Linux ARM/x86 bridges rely on Roon Bridge's multi-process **.NET 8** runtime (`RoonBridge`, `RoonBridgeHelper`, `RAATServer`) plus an embedded Lua VM (`libraatmanager.so`). On memory-constrained 256 MB embedded boards, this leaves little headroom and makes the system vulnerable to memory pressure or freezes if native Lua/C buffers grow unchecked.
3. **TCP transport characteristics:** Because audio runs over TCP, any lost packet stalls the entire TCP stream (head-of-line blocking), triggers TCP congestion backoff, and generates bidirectional kernel TCP ACK traffic and bursty segment delivery on the endpoint.
4. **Protocol complexity:** Combining SOOD + ARP trickling, dynamically downloaded RSA-verified Lua scripts, a separate UDP clock sync daemon, and a binary TCP streaming channel results in a significantly larger attack/bug surface and higher operational complexity than a single-purpose UDP streamer.

### 4.2 Drawbacks of OAAT
1. **Controller-mastered clock conflicts with strict DAC-clocked audiophile playback:** Because the Controller dictates the timeline via PTS, any USB DAC whose internal crystal differs from the server's clock by even a few ppm forces the endpoint to compensate. Since standard asynchronous USB DACs have no software-pullable VCXO, the endpoint must eventually **skip or duplicate audio frames in software** (breaking strict sample-for-sample bit-perfection at correction boundaries) or rely on coarse Controller-side PTS adjustments.
2. **XOR FEC overhead and burst-loss weakness:** Proactive XOR FEC increases LAN traffic permanently (e.g., `+25%` bandwidth and packets/sec at `group_size=4`), adds `group_size × packet_duration` buffering latency, and **cannot recover two or more lost packets inside the same FEC group** because OAAT has no selective NACK/ARQ fallback.
3. **Coarse endpoint feedback loop:** `stream_stats` telemetry is sent only every ~5 seconds (vs. CMSP's 50 ms loop), giving controllers much coarser visibility into endpoint buffer occupancy and drift.
4. **Young specification & limited ecosystem adoption:** OAAT is still a Draft RFC (`v0.4.0`). Native player and commercial hardware adoption is still small (using it with Roon or mainstream servers currently requires third-party virtual ALSA/bridge adapters), and early reference-tooling quirks (for example, `tune-bridge --list-devices` advertising ALSA `sysdefault:` names that silently route PCM through `dmix` 48 kHz resampling unless mapped to `hw:`) require careful integration.

### 4.3 Drawbacks of CMSP v2
1. **Proprietary and undocumented:** CMSP is controlled solely by CelAudio with no public RFC, governance, or compatibility guarantees. Third-party interoperability relies on reverse engineering, and breaking wire changes (such as the incompatible CMSP v1 → v2 header transition) can be introduced without public notice.
2. **No multi-room synchronization:** With no shared network clock (`T1..T4` / PTP) and no scheduled playback timestamp, CMSP cannot synchronize playback across multiple rooms or grouped zones.
3. **Uncompressed-only transport & high kernel buffer demands:** CMSP has no lossless FLAC or compressed wire mode. Extreme formats (`768 kHz / 32-bit` ≈ `49 Mbps`, `DSD512` ≈ `45 Mbps`) stream raw over UDP, making CMSP poorly suited to congested Wi-Fi and requiring large receiver kernel UDP buffers (`SO_RCVBUFFORCE` up to 70 MB / elevated `net.ipv4.udp_mem`) to prevent kernel socket drops under burst load.
4. **Zero transport security or authentication:** Both the NDJSON TCP control channel and UDP audio stream are completely unencrypted with no TLS, PSK, or access control — CMSP is strictly suitable for trusted private LANs only.
5. **Minimal feature set & tight Linux ALSA coupling:** CMSP lacks native protocol primitives for hardware DAC volume control, input/source switching, standby, or rich metadata/artwork. Its wire control messages also expose Linux-specific ALSA concepts (`card_index`, `altset_index`, `period_size`), making it less OS-agnostic than OAAT.

---

## 5. Practical Summary: When Each Protocol Fits Best

* **Choose RAAT** when you want **full Roon ecosystem integration** — sample-accurate multi-room grouping, hardware volume/standby control, signal-path reporting, or reliable playback over Wi-Fi (via TCP + optional FLAC) — especially on a certified native Roon Ready endpoint or a host with ample RAM.
* **Choose OAAT** when you want an **open, royalty-free, multi-room-capable** protocol with optional TLS/FLAC/Opus and a tiny native Rust endpoint footprint, without vendor lock-in or proprietary certification.
* **Choose CMSP v2** when you want the **leanest possible single-DAC wired Ethernet path** — DAC-mastered hardware clocking with zero endpoint resampling, tiny ARM CPU/RAM footprint (`~11 MB` RSS, `~2%` CPU), bit-perfect PCM up to 768 kHz and Native DSD512, and zero-overhead selective UDP NACK recovery — and do not need multi-room grouping or encryption.
