# cmsp-alsa-driver

A standalone, pure-Rust **CMSP v2 (CelMusper Streaming Protocol)** virtual ALSA host driver for Linux — turning remote `celmusper-transport` (`v1.3.14`) DAC endpoints (such as **R30, X30, R26II, X26III, DR70, DR80**, or any CMSP v2 receiver) into native Linux ALSA playback devices for **Roon Server (`RAATServer`)** and standard Linux ALSA players (**MPD, Squeezelite, CamillaDSP, `aplay`**).

> **Protocol Documentation:** See [../cmsp/README.md](../cmsp/README.md) for the reverse-engineered CMSP v2 technical specification.

---

## Why We Built This Driver

Hardware DAC bridges running `celmusper-transport` (`v1.3.14`) ship a lightweight, real-time (`SCHED_FIFO 85`), receiver-clocked C daemon supporting bit-perfect **PCM up to 768 kHz / 32-bit**, **Native DSD up to DSD512**, 70 MB UDP receive buffering, and selective NACK packet retransmission over a single port (`5700`).

Normally, streaming over CMSP requires running CelMusper Player — **there was no standalone Linux ALSA host driver** allowing **any Linux audio server** (such as a DIY Debian/Ubuntu/Arch/DietPi **Roon Server** NUC, mini-PC, or streamer) to play directly to a CMSP endpoint as a local DAC.

`cmsp-alsa-driver` solves this in a single pure-Rust shared library (`libasound_module_pcm_cmsp.so`) with **zero kernel modules required**:
- **ALSA `ioplug` PCM engine:** Uses `libasound`'s official external I/O plugin API (`snd_pcm_ioplug_create`) driven by `timerfd`, smoothly slaving ALSA pointer advance to the remote receiver's TCP `report.buffer_seconds` telemetry so playback stays locked to the DAC's hardware crystal clock with zero resampling or drift.
- **`RAATServer`-scoped virtual card enumerator:** When loaded via `LD_PRELOAD` into Roon Server, it activates **only** inside `RAATServer` (checked via `/proc/self/comm`), leaves physical USB/I2S/PCI cards untouched, and automatically hot-plugs each mDNS-discovered or configured CMSP endpoint as its own ALSA hardware card (`hw:CARD=CMSP...,DEV=0`, card slots `24..31`).
- **Side-by-side coexistence with `oaat-alsa-driver`:** Uses disjoint virtual card slots (`24..31` vs `oaat-alsa-driver`'s `100+`), so Roon Server can offer **RAAT**, **OAAT**, and **CMSP** simultaneously for the same DAC.
- **Dual-mode support:** Also exports standard ALSA external plugin symbols (`_snd_pcm_cmsp_open`) so `aplay`, MPD, Squeezelite, and CamillaDSP can use `pcm.cmsp` directly without `LD_PRELOAD`.

---

## Architecture

```mermaid
flowchart LR
    subgraph Host["Any Linux Audio Server (Roon / MPD / ALSA)"]
        App["Roon RAATServer or ALSA App"]
        subgraph Driver["libasound_module_pcm_cmsp.so (Pure Rust)"]
            Shim["ALSA Card/Ctl Shim\n(RAATServer-only LD_PRELOAD)"]
            Ioplug["ALSA ioplug PCM\n(timerfd + DAC buffer_seconds trim)"]
            Sender["CMSP v2 Sender\n(mDNS + NDJSON TCP + 28B UDP + NACK Ring)"]
        end
    end
    subgraph Endpoint["CMSP Receiver (e.g. R30 / X30 / R26II / X26III / DR70 / DR80)"]
        CMT["celmusper-transport v1.3.14\n(TCP + UDP :5700, SCHED_FIFO 85)"]
        DAC["DAC (ALSA hw:0,0)"]
    end

    App -->|"hw:CARD=CMSP...,DEV=0 or pcm.cmsp"| Shim
    Shim --> Ioplug
    Ioplug --> Sender
    Sender -->|"TCP :5700 NDJSON (hello / audio_setting / report / flush)\nUDP :5700 Raw PCM & Native DSD + NACK Retransmit"| CMT
    CMT --> DAC
```

### Supported Audio Formats
| ALSA Format | CMSP v2 Wire Format | Notes |
| :--- | :--- | :--- |
| `S16_LE` | `PCM_S16_LE` | Bit-perfect, 44.1 kHz – 768 kHz |
| `S24_LE` / `S24_3LE` | `PCM_S24_3LE` | Bit-perfect packed 3-byte 24-bit |
| `S32_LE` | `PCM_S32_LE` | Bit-perfect, 44.1 kHz – 768 kHz |
| `FLOAT_LE` | `PCM_FLOAT` | 32-bit IEEE float (when advertised by DAC) |
| `DSD_U32_BE` / `DSD_U32_LE` | `DSD_U32_BE` / `DSD_U32_LE` | Native DSD64 – DSD512 (raw DSD bit rate `2.8224`–`22.5792 MHz` in UDP header) |

---

## Building Standalone From Source

You can build `libasound_module_pcm_cmsp.so` either **natively on Linux** or **inside Docker** (no Rust toolchain needed on the host; works on macOS, Windows, or any Linux distro).

### Option A: Native Build on Linux (Arch, Debian, Ubuntu, DietPi, Fedora, Raspberry Pi OS)

Install prerequisites:
- Rust toolchain (`1.89+`, Rust 2024 edition) — install via [rustup.rs](https://rustup.rs)
- ALSA development headers (`alsa-lib` on Arch, `libasound2-dev` on Debian/Ubuntu)

```bash
# Arch Linux:
sudo pacman -S --needed base-devel alsa-lib pkgconf

# Debian / Ubuntu / DietPi / Raspberry Pi OS:
sudo apt-get update && sudo apt-get install -y build-essential libasound2-dev pkg-config
```

Compile and run unit + end-to-end CMSP v2 loopback tests:
```bash
cd cmsp-alsa-driver
cargo test --release
cargo build --release
# Output: target/release/libasound_module_pcm_cmsp.so
```

### Option B: Standalone Docker Build (Zero Host Rust Toolchain, `x86_64` or `arm64`)

```bash
cd cmsp-alsa-driver

# Build for x86_64 Linux servers (Intel/AMD NUC, mini-PC, S26):
./build.sh linux/amd64

# Or build for ARM64 Linux servers (Raspberry Pi 4/5, ARM SBC):
./build.sh linux/arm64

# Output: dist/libasound_module_pcm_cmsp.so (glibc 2.36+, links only libc.so.6 + libgcc_s.so.1)
```

---

## Installation & Usage on Any Linux Server

### 1. Install the Library & Config
```bash
sudo ./scripts/install-linux.sh
```
This auto-detects your distribution's ALSA plugin directory (`/usr/lib/alsa-lib` on Arch, `/usr/lib/<arch>-linux-gnu/alsa-lib` on Debian/Ubuntu), installs `libasound_module_pcm_cmsp.so`, and copies the default config to `/etc/cmsp-alsa-driver.toml`.

### 2. Using with Roon Server (`RAATServer`)

#### Option A: `systemd` (Ubuntu, Debian, Arch Linux, DietPi, Fedora)
Create a systemd drop-in override so the hook survives Roon Server auto-updates:
```bash
sudo systemctl edit roonserver
```

Add (adjust the `.so` path to match what `install-linux.sh` printed):
```ini
[Service]
Environment="CMSP_DRIVER_CONFIG=/etc/cmsp-alsa-driver.toml"
Environment="LD_PRELOAD=/usr/lib/x86_64-linux-gnu/alsa-lib/libasound_module_pcm_cmsp.so"
```

> **Running alongside `oaat-alsa-driver`?** Load `cmsp` first so both virtual card ranges chain cleanly:
> ```ini
> Environment="CMSP_DRIVER_CONFIG=/etc/cmsp-alsa-driver.toml"
> Environment="OAAT_DRIVER_CONFIG=/etc/oaat-alsa-driver.toml"
> Environment="LD_PRELOAD=/usr/lib/alsa-lib/libasound_module_pcm_cmsp.so:/usr/lib/alsa-lib/libasound_module_pcm_oaat.so"
> ```

Reload and restart Roon Server:
```bash
sudo systemctl daemon-reload
sudo systemctl restart roonserver
```

#### Option B: SysV Init / Embedded Appliances
Export before launching Roon `start.sh` in `/etc/init.d/roonserver`:
```sh
export CMSP_DRIVER_CONFIG="/etc/cmsp-alsa-driver.toml"
export LD_PRELOAD="/usr/lib/alsa-lib/libasound_module_pcm_cmsp.so${LD_PRELOAD:+:$LD_PRELOAD}"
```

#### Enabling in Roon
1. Turn **CelMusper Transport ON** on your DAC endpoint (listens on TCP+UDP port `5700`).
2. Open **Roon → Settings → Audio**.
3. Within ~2 seconds of mDNS discovery (or immediately if pinned under `[[targets]]`), your DAC appears under **Connected to Core / This Server** as **`<Endpoint Name> (CMSP)`**.
4. Click **Enable** and configure **Fixed Volume** and **Native DSD** in Device Setup.

---

### 3. Using with Standard ALSA Apps (`aplay`, MPD, Squeezelite, CamillaDSP)

No `LD_PRELOAD` is needed. Append [config/asound.conf.example](config/asound.conf.example) to `/etc/asound.conf` (or `~/.asoundrc`):

```text
pcm.cmsp {
    type cmsp
    # Optional: pin a specific endpoint instead of mDNS auto-discovery
    # target "192.168.1.101:5700"
    hint {
        show on
        description "CMSP v2 Network Audio Endpoint"
    }
}
```

Test playback with `aplay`:
```bash
aplay -D plug:cmsp test.wav
```

Or configure **MPD** (`/etc/mpd.conf`):
```text
audio_output {
    type   "alsa"
    name   "CMSP Network DAC"
    device "cmsp"
}
```

---

## Configuration Reference (`/etc/cmsp-alsa-driver.toml`)

See [config/cmsp-alsa-driver.toml.example](config/cmsp-alsa-driver.toml.example):

| Option | Default | Description |
| :--- | :--- | :--- |
| `auto_discover` | `true` | Browse `_celmusper-transport._tcp.local.` via mDNS |
| `exclude_local` | `true` | Ignore CMSP endpoints bound to this host's own IPv4 addresses |
| `start_play_time_ms` | `200` | Receiver pre-roll buffer in milliseconds (`50..5000`) |
| `period_size` | `1024` | ALSA period size requested on receiver (`0` or `64..16384`) |
| `report_interval_ms` | `50` | Receiver TCP `report` telemetry/NACK interval (`20..1000` ms) |
| `payload_size` | `1440` | UDP audio payload bytes (`96`, `192`, `288`, `360`, `720`, or `1440`) |
| `retransmit_window` | `1024` | Recent UDP packets cached for selective NACK retransmission |
| `log_file` | *(none)* | Optional diagnostic log path (overridable via `CMSP_DRIVER_LOG`) |
| `[[targets]]` | `[]` | Optional static endpoints (`name`, `addr = "IP:5700"`, optional `id`, `card_index`) |

---

## Troubleshooting & Diagnostics

1. **Test virtual card enumeration without restarting Roon:**
   ```bash
   CMSP_FORCE_SHIM=1 CMSP_DRIVER_CONFIG=/etc/cmsp-alsa-driver.toml \
     LD_PRELOAD=/usr/lib/alsa-lib/libasound_module_pcm_cmsp.so aplay -l
   ```
   Discovered CMSP endpoints appear starting at `card 24` (`CMSP...`).
2. **Enable diagnostic logging:** Set `log_file = "/tmp/cmsp-alsa-driver.log"` in `/etc/cmsp-alsa-driver.toml` (or `CMSP_DRIVER_LOG_LEVEL=debug`) to inspect mDNS discovery, `capabilities_query` altsets, session setup, and NACK retransmissions.
3. **Check `RAATServer` logs:** Look for `[raatmanager/linux] FOUND id=hw:CARD=CMSP...,DEV=0` in `RAATServer_log.txt`.
4. **Firewall / Subnets:** Allow UDP `5353` (mDNS) and **TCP + UDP `5700`** between your Linux server and DAC endpoint — or pin the DAC IP under `[[targets]]` if mDNS does not cross VLANs.

---

## License

Licensed under the **Apache License 2.0** (see [../LICENSE](../LICENSE)).
