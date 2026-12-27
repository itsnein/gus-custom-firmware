# gus-custom-firmware

A **free, non-commercial, community-driven firmware project** that fixes stock firmware bugs and adds new music servers, receivers, privacy controls, and quality-of-life features for the **S26 (6.0.0)** and supported **network DACs (5.1.0: R30, X30, R26II, X26III, DR70, DR80)**.

> [!IMPORTANT]
> **Required Official Baseline Firmware Before Updating:**
> - **S26:** Upgrade is supported **only from official `6.0.0` (`build 2273`)** (or an existing `6.0.0-custom` build). If your S26 is on `4.x` or `5.1.x`, update to official `6.0.0` from `www.celaudio.com` first.
> - **Network DACs (R30, X30, R26II, X26III, DR70, DR80):** Upgrade is supported **only from official `5.1.0`** (`build 2267`, or `build 1000` on DR70 — or an existing `5.1.0-custom` build). If your DAC is on `4.x` or `5.0.x`, update to official `5.1.0` from `www.celaudio.com` first.
> - The bundled local update server (`ota_server.py`) verifies your device's current firmware automatically and hides the custom update on older versions.

> **Disclaimer:** This is an independent, non-commercial open-source build & patch toolkit licensed under **Apache-2.0**. It is **not affiliated with, endorsed by, or supported by** any hardware manufacturer. This repository contains **zero proprietary firmware images and zero precompiled binaries** — the build scripts download the official firmware directly on your machine, verify its checksum, compile open-source audio components from source inside Docker, and apply transparent patches.

---

## What's Included

### S26 (based on official `6.0.0` → custom build `2281`)

- **Added Tune Server support** — install, update, and use Tune Server directly from the Web UI:
  - Choose between **Disk** or **RAM** mode (similar to Roon) and switch live without rebooting
  - Dedicated, rich configuration page with one-click database backup & restore, library rescan, log viewer, and direct shortcut to the Tune Web UI
  - Supports both **Standard** and **Diretta** editions (plus offline install from local storage)
  - Downloaded directly from Tune on demand — nothing proprietary is bundled into the firmware

- **Added Roon privacy & telemetry blocker** — opt-in toggle to stop Roon Server and Roon Bridge from sending background data, including:
  - Remote push commands
  - Remote log and crash report access
  - Background usage telemetry and analytics
  - Music playback, library, Qobuz, and TIDAL continue working normally

- **Stream directly from Roon to OAAT and CelMusper Transport DACs** — play bit-perfect high-res PCM (up to 768 kHz) and Native DSD (up to DSD512) straight from Roon to compatible network DACs (such as the R30):
  - Compatible DACs appear automatically in Roon when online and disappear when turned off
  - Simple Roon settings for network packet protection (`0%` recommended for wired Ethernet, up to `25%` for Wi-Fi) and `24-bit` vs. `32-bit` PCM output
  - Option to disable Roon's stream compression and send **raw, uncompressed PCM audio** over the network

- **Fixed Native DSD playback in CelMusper Player** — resolves issues where DSD Direct (Native) playback failed on connected USB and I2S DACs

- **Independent toggles for all 10 music services** — enable or disable any service on its own without interrupting the others:
  - Adds built-in **Tune Server**, **Scream** (PC/Windows network audio receiver), and **OAAT (Tune Bridge)** receiver alongside the stock apps
  - Each receiver has its own expandable settings panel in the Web UI
  - Built-in audio optimization separates network traffic from audio playback for smoother, lower-jitter sound when using the S26 as a receiver

- **Qobuz Connect enabled** — unlocked in CelCast settings

- **Live Roon Server Disk ↔ RAM switching** — switch Roon Server between Disk and RAM mode anytime without rebooting

- **Everyday usability & network fixes:**
  - Open any app's settings page directly, even while another music app is running
  - Services remember their on/off state after a reboot and shut down cleanly without losing data
  - Roon Bridge defaults to Disk mode so Roon updates survive reboots
  - Added Wired Ethernet packet size (MTU) option in Network settings
  - Fixed Static / Automatic (DHCP) network switching so changing DNS or returning to automatic settings takes effect immediately without rebooting, and stopped apps stay off
  - Fixed update timeouts on slower network connections

- **Easy 1-click return to official firmware** — roll back to official `6.0.0` anytime using the standard **Check for Update** button in the Web UI

### R30 and Supported Network DACs — X30, R26II, X26III, DR70, DR80 (based on official `5.1.0` → custom build `2272`)

*(Live-tested on **R30**; all six models share the exact same official `5.1.0` system.)*

- **Independent toggles for all 7 music receivers** — enable, disable, and configure each receiver individually right in the Web UI:
  - Keeps all stock receivers (**CelCast**, **Roon Bridge**, **HQPlayer NAA**, **CelMusper Transport**)
  - Adds **OAAT (Tune Bridge)** for bit-perfect high-res PCM (up to 768 kHz) and Native DSD streaming over your network (works with Tune Server and Roon on S26)
  - Adds **Squeezelite** for Lyrion Music Server (LMS) and Daphile
  - Adds **Scream** for streaming audio directly from a Windows PC

- **CelMusper Transport works like a normal app** — turning it on no longer stops your other music receivers or takes over the entire Web UI

- **Dedicated audio optimization** — separates network traffic and audio output onto separate processor cores for smoother, lower-jitter playback on OAAT and CelMusper Transport

- **Improved Roon Bridge stability, Raw PCM mode & privacy** — fixes Roon Bridge startup failures and long-session memory crashes, with simple controls in the Web UI:
  - Choose between **Memory Fix** (recommended), **Memory Fix + Uncompressed Raw PCM** (turns off stream compression from Roon), or **Stock**
  - Opt-in feature to stop Roon Bridge from sending telemetry, including remote push commands and background usage data
  - Settings automatically persist even after Roon Bridge updates itself

- **Bit-perfect Fixed Volume for CelCast** — defaults to **Fixed** volume for bit-perfect PCM and Native DSD playback, with a toggle in CelCast settings to switch to **Software** volume whenever needed

- **Network & audio distortion fixes:**
  - Fixes a stock network packet-size (MTU) bug that could cause audio distortion with certain network players (such as Tune Server), while adding a safe Wired Ethernet MTU setting in Network settings
  - Fixed Static / Automatic (DHCP) network switching so changing DNS or returning to automatic settings takes effect immediately without rebooting, and stopped receivers stay off
  - Fixed update timeouts on slower network connections

- **Easy 1-click return to official firmware** — roll back to official `5.1.0` anytime using the standard **Check for Update** button in the Web UI

> **Looking for deep technical details?** Full engineering changelogs, protocol comparisons, and standalone Linux host drivers are available in [s26/README.md](s26/README.md), [dac/README.md](dac/README.md), [Protocol Comparison (RAAT vs. OAAT vs. CMSP v2)](docs/protocol-comparison.md), [CMSP v2 Specification](cmsp/README.md), [`cmsp-alsa-driver`](cmsp-alsa-driver/README.md), and [`oaat-alsa-driver`](https://github.com/itsnein/oaat-alsa-driver).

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
