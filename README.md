# gus-custom-firmware

A **free, non-commercial, community-driven project** dedicated to **fixing stock firmware bugs and limitations** and **introducing new open-source capabilities** for **S26 (6.0.0)** and **ARMv7 DAC network bridges (5.1.0: R30, X30, R26II, X26III, DR70, DR80)** — delivered as a clean-from-source, reproducible custom OTA patcher & builder.

> [!IMPORTANT]
> **Required Official Baseline Firmware Before Updating:**
> - **S26:** Upgrade is supported **only from official `6.0.0` (`build 2273`)** (or an existing `6.0.0-custom` build). If your S26 is on `4.x` or `5.1.x`, update to official `6.0.0` from `www.celaudio.com` first.
> - **ARMv7 DACs (R30, X30, R26II, X26III, DR70, DR80):** Upgrade is supported **only from official `5.1.0`** (`build 2267`, or `build 1000` on DR70 — or an existing `5.1.0-custom` build). If your DAC is on `4.x` or `5.0.x`, update to official `5.1.0` from `www.celaudio.com` first.
> - The bundled local OTA server (`ota_server.py`) verifies your device's current baseline automatically and hides the custom update option on older firmwares.

> **Disclaimer:** This is an independent, non-commercial open-source build & patch toolkit licensed under **Apache-2.0**. It is **not affiliated with, endorsed by, or supported by** any hardware manufacturer. This repository contains **zero proprietary firmware images and zero precompiled binaries** — the build scripts download the official OTA package directly on your machine, verify its pinned SHA-512 checksum, compile third-party open-source audio endpoints from pinned Git commits inside Docker, and apply transparent text patches.

---

## Repository Structure

```text
gus-custom-firmware/
├── build.sh                  # Unified 1-command builder (./build.sh s26 | dac | all)
├── build_binaries.sh         # Builds open-source endpoints from pinned Git commits in Docker
├── build_s26_ota.py          # Downloads stock S26 6.0.0 (SHA-512 verified) & applies patches
├── build_dac_ota.py          # Downloads stock DAC 5.1.0 (SHA-512 verified) & builds GDAC + DR70
├── ota_server.py             # Baseline-guarded local OTA HTTP server (hides update on unsupported older FW)
├── verify_s26.py             # Byte-for-byte audit & HTML diff report vs stock S26 (build 2273)
├── verify_dac.py             # Byte-for-byte audit & HTML diff report vs stock DAC (build 2267)
├── docker/
│   ├── Dockerfile.s26-bins   # Compiles Scream + OAAT Tune Bridge + OAAT/CMSP ALSA drivers + DSD shim (x86_64)
│   ├── Dockerfile.dac-bins   # Cross-compiles Scream + Squeezelite + OAAT Tune Bridge + RAAT memory-fix shim (armv7hf)
│   └── Dockerfile.squashfs   # Debian Bookworm helper (python3 + squashfs-tools) for macOS/Windows
├── cmsp/                     # Reverse-engineered CMSP v2 protocol technical documentation
├── cmsp-alsa-driver/         # Standalone pure-Rust CMSP v2 virtual ALSA host driver (Roon & Linux ALSA)
├── docs/                     # Protocol comparison & architecture reference docs (RAAT vs. OAAT vs. CMSP v2)
├── s26/                      # S26 6.0.0 overlays, Native DSD C shim source, OTA docker-compose.yml, README.md
└── dac/                      # ARMv7 DAC 5.1.0 overlays, OTA docker-compose.yml, README.md
```

---

## What's Included

### S26 (`s26/`, based on official 6.0.0 build `2273` → custom `2281`)
- **Native Tune Server support (NO Docker)** — adds an independent **Tune Server** toggle and a dedicated settings page (`/celmusperos/apps/tune`) with on-device SHA-256 verified **Install / Update** directly from `download.tune.audio` (Standard & Diretta x86_64 builds, plus offline `.tar.gz` install from `disk0`), live no-reboot **Disk (`/musicapps/TuneServer`) ↔ RAM (`/tmp/TuneServer`)** switching, configurable `TuneData` & `TuneBackups` paths, online WAL-safe `sqlite3` **Backup / Restore**, **Initialize / Reset DB**, **Rescan Library**, log viewer, and direct **`Open UI (:8888) ↗`** link. Zero proprietary Tune binaries are bundled into the firmware.
- **Roon Telemetry & Remote-Push Privacy Control** — opt-in toggle under **Roon Server** settings (`/celmusperos/apps/roon`) passing Roon's built-in CLI flags (`-nopush=1`, Sentry disabled, DeviceMap & 60s event analytics diverted to loopback) to both **Roon Server** and **Roon Bridge** with live `/proc/<pid>/cmdline` verification.
- **CelMusper Player Native DSD Direct fix** (`s26/src/fix_stream0_dsd.c` → `libfix_stream0_dsd.so`) — fixes DSD Direct (Native) playback on USB / I2S DACs where Linux prints `Format: SPECIAL DSD_U32_BE` in `/proc/asound/cardN/stream0`.
- **Built-in Roon Server virtual ALSA drivers for OAAT & CMSP v2 + Uncompressed RAAT toggle** — compiled from source (`itsnein/oaat-alsa-driver` from Git + in-repo `cmsp-alsa-driver/`), allowing Roon to stream bit-perfect PCM (up to 768 kHz) and Native DSD (up to DSD512) directly to remote OAAT and CMSP v2 (`celmusper-transport`) endpoints. Individually configurable under Roon Server settings (`/celmusperos/apps/roon`) — including OAAT **FEC overhead** (`0%` wired default / `6.25%` / `12.5%` / `25%` Wi-Fi) and **Max PCM depth** (`32-bit PCM_S32LE` default / `24-bit PCM_S24LE`) controls — alongside a **RAAT Wire FLAC / Uncompressed Raw PCM** toggle (`-bit:roon.broker.raat_flac=false`); discovered endpoints appear dynamically via mDNS when online and hide automatically when offline.
- **Real-time core-affinity & IRQ isolation for S26 endpoints** (`rt_audio_tune.sh` + patched `tune-bridge` v0.2.9 + `cmt` tuning) — splits NIC IRQs onto Core 0 and USB/I2S audio IRQs + `SCHED_FIFO` ALSA MMAP playback onto the dedicated audio core when using S26 as an OAAT or CMSP endpoint.
- **Independent toggles for all 10 services** (including **Tune Server**, bundled **Scream** ALSA receiver, and **OAAT / Tune Bridge v0.2.9** with bit-perfect `hw:0,0` default) with expandable inline `>` Web UI configuration drawers.
- **Qobuz Connect** enabled in CelCast Settings.
- **Live no-reboot Roon Server Disk ↔ RAM switching** (copies/frees `/celmusper/RoonServer` with tmpfs space checks and restarts Roon automatically).
- **Direct access to settings sub-pages** regardless of active service.
- **Post-reboot service persistence & clean shutdown** (`musicapps_all_start.sh` restored on boot; graceful stops for Tune Server SQLite WAL flush, Scream, and OAAT on shutdown) and **Roon Bridge Disk mode default** (`roon_bridge_position=0`).
- **Wired Ethernet MTU configuration** under Network settings (`1500` / `4096` / `9000` + custom `1280–9000`).
- **Static/DHCP network & DNS fixes** (clears stale static `/etc/resolv.conf` when switching back to DHCP, applies edited DNS/IP live when Static Network is already active, and no longer starts stopped services on IP change).
- **1-Click Official Rollback** (inner rootfs build `2272 < 2273`).

### ARMv7 DAC Bridges (`dac/`, based on official 5.1.0 build `2267` → custom `2272`)
Supports **R30** *(live-verified)*, **X30**, **R26II**, **X26III**, **DR70**, and **DR80** (all 6 share byte-for-byte identical official 5.1.0 rootfs):
- **Independent toggles for all 7 receivers** including bundled **Scream**, **OAAT (`tune-bridge` v0.2.9, bit-perfect `hw:0,0` default)**, and **Squeezelite** (LMS / Lyrion / Daphile, ALSA + DSD + static FLAC/Vorbis/MAD codecs) with inline Web UI settings.
- **Real-time dual-core audio & IRQ isolation** (`rt_audio_tune.sh` + `oaat-rt-affinity.patch` + `cmt` tuning) — isolates `eth0` interrupts on Core 0 and USB/I2S DAC interrupts (`SCHED_FIFO 90`) + `mlockall` / ALSA `MMAP` playback (`SCHED_FIFO 85`) on Core 1.
- **CelMusper Transport (CMT) as a normal independent toggle** — no longer stops other receivers or hijacks the Web UI into a full-screen takeover.
- **Roon Bridge 2.x (.NET 8 + RAAT) startup, memory-exhaustion fix, Raw PCM mode & Telemetry Privacy UI** (`dac/src/raat_memfix.c` → `libraat_memfix.so` + `.NET 8` / `glibc` memory caps in `/etc/init.d/roonbridge`) — selectable in the Web UI between **Memory Fix**, **Memory Fix + Uncompressed Raw PCM** (`RAAT_DISABLE_WIRE_FLAC=1`), and **Stock**, plus an opt-in **Block Roon Telemetry & Remote Push** toggle (`-nopush=1 -devicemapserver=http://127.0.0.1:1/`) with live verification badge.
- **CelCast Streaming Volume Mode UI** (defaults to `Fixed` for bit-perfect PCM & Native DSD).
- **Wired Ethernet MTU setting (`eth0`)** under System Settings → Network (safely capped at `1500` on Allwinner `sunxi_gmac`, clamping stock `4096` on boot to avoid silent `> 2,042 B` RX DMA corruption).
- **Static/DHCP network & DNS fixes** (clears stale static `/etc/resolv.conf` on switch to DHCP, applies edited DNS/IP live when Static Network is already active, and no longer starts stopped services).
- **1-Click Official Rollback** (inner rootfs build `2266 < 2267` for R30/X30/R26II/X26III/DR80, and `999 < 1000` for DR70).

### Standalone Linux Host Drivers & Protocol Docs
- **[Protocol Comparison: RAAT vs. OAAT vs. CMSP v2](docs/protocol-comparison.md):** Concise technical overview, core principles, architectural comparison, and drawbacks of each network audio protocol.
- **[CMSP v2 Protocol Specification](cmsp/README.md):** Unofficial reverse-engineered technical reference for CelAudio's CMSP v2 (`celmusper-transport`) protocol.
- **[`cmsp-alsa-driver/`](cmsp-alsa-driver/README.md):** Standalone pure-Rust virtual ALSA host driver so **any** Linux Roon Server (Debian/Ubuntu/Arch/DietPi/RPi/NUC) — not just S26 — can stream bit-perfect PCM & Native DSD to CMSP v2 endpoints (e.g., R30).
- **[`itsnein/oaat-alsa-driver`](https://github.com/itsnein/oaat-alsa-driver):** Standalone pure-Rust OAAT virtual ALSA host driver (automatically cloned and built from source during `./build.sh s26`).

---

## Step 1: Build From Source

### Prerequisites
- **Docker** (with Buildx enabled — included in Docker Desktop on macOS/Windows and modern Docker Engine on Linux)
- **Python 3.10+**, **Git**, and **`bash`**
- Optional: `xz` (`brew install xz` / `apt install xz-utils`) for faster multithreaded S26 repacking, and `zip` if passing `--zip`

First, clone this repository:
```bash
git clone https://github.com/itsnein/gus-custom-firmware.git
cd gus-custom-firmware
```

### Build for S26
```bash
./build.sh s26
```
This automatically:
1. Compiles `scream`, `tune-bridge` (`v0.2.9`), `libasound_module_pcm_oaat.so` (cloned from `itsnein/oaat-alsa-driver`), `libasound_module_pcm_cmsp.so` (from `cmsp-alsa-driver/`), and `libfix_stream0_dsd.so` (from `s26/src/fix_stream0_dsd.c`) for `x86_64` Linux inside Docker.
2. Downloads official stock `6.0.0` (`build 2273`) and verifies its pinned SHA-512 checksums.
3. Applies our text patches & overlays into `dist/s26-custom-build2281/firmware/S26/`.
4. Generates a byte-for-byte audit report at `dist/s26-custom-build2281/diff_report.html`.

### Build for ARMv7 DACs (Example: R30 — also covers X30, R26II, X26III, DR70, DR80)
```bash
./build.sh dac
```
This automatically:
1. Cross-compiles `scream`, `squeezelite`, `tune-bridge` (`v0.2.9`), and `libraat_memfix.so` (from `dac/src/raat_memfix.c`) for `armv7hf` Linux inside Docker.
2. Downloads official stock `5.1.0` (`build 2267`) and verifies its pinned SHA-512 checksums.
3. Builds both `firmware/GDAC` (R30 / X30 / R26II / X26III / DR80, inner build `2266`) and `firmware/DR70` (inner build `999`) inside a clean Linux SquashFS container into `dist/dac-custom-build2272/`.
4. Generates a byte-for-byte audit report at `dist/dac-custom-build2272/diff_report.html`.

### Build Both & Optional Flags
```bash
./build.sh all --zip
```
- `--zip` — also creates `dist/<target>-custom-build<N>.zip` containing the ready-to-run OTA server, `diff_report.html`, `THIRD_PARTY_LICENSES.md`, and `source/` so recipients can verify or rebuild from scratch.
- `--skip-bins` — reuse already-compiled binaries in `build/bins/<target>/` for faster rebuilds when editing scripts/UI.
- `--no-verify` — skip generating `diff_report.html`.
- `--stock-dir PATH` — use a pre-downloaded stock OTA directory instead of downloading into `cache/`.

---

## Step 2: Update Your Device (Zero SSH, Works Behind Any Router)

> **Prerequisites & Automatic Baseline Safeguard:** Your PC/Mac must be on the **same LAN subnet** as your device with Docker running, and ports `80` (HTTP) and `53` (DNS) available on the host.
> - **S26:** must already be on **official `6.0.0 (build 2273)`** (or an existing `6.0.0-custom` build). Devices on `4.x` or `5.1.x` must update to official `6.0.0` from `www.celaudio.com` first.
> - **R30 / X30 / R26II / X26III / DR70 / DR80:** must already be on **official `5.1.0` (`build 2267`, or `build 1000` on DR70)** (or an existing `5.1.0-custom` build). Devices on `4.x` or `5.0.x` must update to official `5.1.0` from `www.celaudio.com` first.
> - `ota_server.py` queries the device's baseline firmware before offering an upgrade, automatically hiding the update option on older firmwares. If you have multiple identical devices on the same `/24` subnet, you can optionally pass `DEVICE_IP=<device_lan_ip>` alongside `OTA_HOST_IP`.

### Updating S26

1. **Start the local OTA + DNS server** (replace `192.168.1.50` with your PC/Mac's LAN IP):
   ```bash
   cd dist/s26-custom-build2281
   ```
   - **macOS / Linux:**
     ```bash
     OTA_HOST_IP=192.168.1.50 docker compose up -d
     ```
   - **Windows (PowerShell):**
     ```powershell
     $env:OTA_HOST_IP="192.168.1.50"; $env:DEVICE_IP="<S26_IP>"; docker compose up -d
     ```
     *(On Windows, use `curl.exe` instead of PowerShell's `curl` alias to see plain text, and allow inbound ports `53` UDP/TCP and `80` TCP with `-Profile Any` in Windows Firewall if blocked.)*
   Quick sanity check:
   ```bash
   curl "http://localhost/firmware/S26/build?selftest=1"
   # Expected output: 2281 (on Windows PowerShell use: curl.exe)
   ```

2. **Point S26's temporary DNS to your PC/Mac:**
   - Open your S26 Web UI → **Network** → **Static Network**.
   - Enter your S26's current IP, subnet mask, gateway, and set **DNS = `<your PC/Mac LAN IP>`** (e.g. `192.168.1.50`). Apply.

3. **Run the upgrade in the S26 Web UI:**
   - Go to **System Upgrade → Check for Update**.
   - Confirm it shows **`6.0.0-custom-public (build 2281)`** and review the release notes.
   - Click **Upgrade** → wait for **Upgrade Complete** → click **Reboot**.

4. **Stop Docker:**
   ```bash
   docker compose down
   ```

---

### Updating R30 (and X30 / R26II / X26III / DR70 / DR80)

1. **Start the local OTA + DNS server** (replace `192.168.1.50` with your PC/Mac's LAN IP):
   ```bash
   cd dist/dac-custom-build2272
   ```
   - **macOS / Linux:**
     ```bash
     OTA_HOST_IP=192.168.1.50 docker compose up -d
     ```
   - **Windows (PowerShell):**
     ```powershell
     $env:OTA_HOST_IP="192.168.1.50"; docker compose up -d
     ```
   Quick sanity check (works for `R30`, `X30`, `R26II`, `X26III`, `DR70`, `DR80`):
   ```bash
   curl "http://localhost/firmware/R30/build?selftest=1"
   # Expected output: 2272
   ```

2. **Point R30's temporary DNS to your PC/Mac:**
   - Open your R30 Web UI → **Network** → **Static Network**.
   - Enter your R30's current IP, subnet mask, gateway, and set **DNS = `<your PC/Mac LAN IP>`** (e.g. `192.168.1.50`). Apply.

3. **Run the upgrade in the R30 Web UI:**
   - Go to **System Settings → System → System Upgrade → Check for Update**.
   - Confirm it shows **`5.1.0-custom-public (build 2272)`**.
   - Click **Upgrade** → wait for **Completed** → click **Reboot**.

4. **Stop Docker:**
   ```bash
   OTA_HOST_IP=192.168.1.50 docker compose down
   ```
   *(If your device remained on Static Network after reboot, switch it back to DHCP or restore your router's DNS.)*

---

## Step 3: 1-Click Rollback to Official Stock Firmware

No Docker and no SSH required on either S26 or ARMv7 DACs:
1. Make sure `docker compose down` has been run and your device is back on normal DHCP / router DNS.
2. Open the device Web UI → **System Upgrade → Check for Update**.
3. The official `www.celaudio.com` server will offer the official stock firmware:
   - **S26:** stock `6.0.0 (build 2273)` (`2273 >` inner `2272`)
   - **R30 / X30 / R26II / X26III / DR80:** stock `5.1.0 (build 2267)` (`2267 >` inner `2266`)
   - **DR70:** stock `5.1.0 (build 1000)` (`1000 >` inner `999`)
4. Click **Upgrade → Reboot** to return to 100% official stock firmware.

---

## License & Third-Party Notices

All scripts, overlays, Dockerfiles, and Web UI extensions in this repository are licensed under the **Apache License 2.0** (see [LICENSE](LICENSE)).

Third-party open-source audio endpoints built from upstream Git sources during `./build.sh` remain under their respective licenses (Scream: MS-PL; OAAT Tune Bridge: Apache-2.0; Squeezelite: GPL-3.0-or-later). See [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md) for exact upstream repositories, pinned commits, and GPL-3.0 compliance details.
