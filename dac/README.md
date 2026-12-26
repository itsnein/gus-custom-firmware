# ARMv7 DAC Bridges — 5.1.0 Custom Public Firmware

A transparent, community-developed patch of official **5.1.0 (`build 2267`)** for the **6 ARMv7 DAC models** that share byte-for-byte identical official firmware, built cleanly from source via https://github.com/itsnein/gus-custom-firmware:

- **R30** *(live-verified)*, **X30**, **R26II**, **X26III**, **DR70**, **DR80**

> [!IMPORTANT]
> **Required Baseline Firmware:** Upgrading is supported **only from official `5.1.0`** (`build 2267`, or `build 1000` on DR70 — or an existing `5.1.0-custom` build). If your DAC is still on `4.x` or `5.0.x`, update to official `5.1.0` from `www.celaudio.com` first (`ota_server.py` automatically hides this custom update on older firmwares).

- **Zero stock compiled binaries modified** — every stock binary, `/etc/shadow`, and kernel file is byte-for-byte identical to official `2267`. The only 4 added binaries (`scream`, `tune-bridge` v0.2.9, `squeezelite`, and `libraat_memfix.so` built from `dac/src/raat_memfix.c`) are open-source `armv7hf` components compiled from source inside Docker (SHA-256 and upstream links listed in `diff_report.html` and `THIRD_PARTY_LICENSES.md`).
- **No SSH access required to install** — installs cleanly through the built-in Web UI updater into the inactive A/B SquashFS slot.
- **1-Click Official Rollback** — inner rootfs build is `2266` (`2267 - 1`) for R30/X30/R26II/X26III/DR80 and `999` (`1000 - 1`) for DR70, so stopping Docker and clicking **Check for Update** restores 100% official stock `5.1.0` directly from `www.celaudio.com` on all 6 models.

---

## What's Changed (vs. Official Stock 5.1.0 build 2267)

1. **Independent Toggles for All 7 Music Receivers** — CelCast, Roon Bridge, HQPlayer NAA, CelMusper Transport, **Scream**, **OAAT (Tune Bridge)**, and **Squeezelite**.
2. **Bundled Open-Source Audio Endpoints (`armv7hf`)** with expandable inline `>` Web UI configuration drawers:
   - **Scream** (ALSA receiver, default `plughw:0,0`)
   - **OAAT (`tune-bridge` v0.2.9)** (32-bit / 768 kHz PCM + Native DSD over LAN, bit-perfect `hw:0,0` default, `mlockall` + ALSA `MMAP` + Core 0/1 RT isolation)
   - **Squeezelite** (LMS / Lyrion / Daphile, ALSA + DSD/DoP + static FLAC/Vorbis/MAD codecs)
3. **Real-Time Dual-Core Audio & IRQ Isolation** (`rt_audio_tune.sh`) — splits `eth0` IRQs onto Core 0 and USB/I2S DAC IRQs (`SCHED_FIFO 90`) + `SCHED_FIFO 85` ALSA `MMAP` / `mlockall` playback onto Core 1 for both OAAT and CelMusper Transport.
4. **CelMusper Transport (CMT) as a Normal Independent Toggle** — no longer stops other receivers or redirects the Web UI into a full-screen takeover.
5. **Roon Bridge 2.x (.NET 8 + RAAT) Startup, Memory-Exhaustion Fix, Uncompressed Raw PCM & Telemetry Privacy UI** — exports `DOTNET_SYSTEM_GLOBALIZATION_INVARIANT=1`, `.NET 8` / `glibc` low-RAM heap constraints, configurable Web UI modes (**Memory Fix**, **Memory Fix + Uncompressed Raw PCM** via `RAAT_DISABLE_WIRE_FLAC=1`, or **Stock**), and an opt-in **Block Roon Telemetry & Remote Push** toggle (`-nopush=1 -devicemapserver=http://127.0.0.1:1/`) in `/etc/init.d/roonbridge`, surviving Roon Bridge auto-updates and displaying live verified status.
6. **CelCast Streaming Volume Mode UI (Default: Fixed)** — defaults `disable_softvol = true` (**Fixed: Bit-Perfect PCM & Native DSD**) with a **Fixed / Software** selector under **Music App Settings → CelCast**.
7. **Wired Ethernet MTU Setting (`eth0`, Safely Capped at `1500`)** — added under **System Settings → Network** (`1500` / `1492` / `1400` presets + custom `1280–1500`, applied live & saved across reboots). Also switches the default `wired_mtu` from stock `4096` to `1500` and clamps carried-over `> 1500` values at boot, preventing silent 2-byte RX DMA corruption in Allwinner `sunxi_gmac` (`v2.5.12`) on incoming frames `> 2,042 B`.
8. **OTA 30s CGI Timeout & Static/DHCP Network / DNS Fixes** — detaches `install.sh` stdio so upgrades never hit the 30s Web UI timeout on slow Wi-Fi / Windows Docker NAT, only restarts `CelCast` / `UPnP Server` if they were already running, tags & clears `/etc/resolv.conf` cleanly on Static ↔ DHCP switches (so stale static DNS never sticks until reboot), and applies edited Static DNS/IP live when Static Network is already active.
9. **1-Click Official Rollback** — inner rootfs build `2266` (or `999` on DR70) restores official stock `5.1.0` anytime from `www.celaudio.com`.

---

## Step 1 (Optional): Self-Verify or Rebuild From Source

Inspect the included `diff_report.html`, or re-verify against official firmware using Docker:

```bash
docker run --rm -v "$PWD:/work" debian:bookworm-slim bash -c \
  "apt-get update -qq && apt-get install -y -qq python3 squashfs-tools >/dev/null && \
   python3 /work/source/verify_dac.py --custom-dir /work/firmware/GDAC --html-out /work/my_diff_report.html"
```

To rebuild the entire firmware package completely from upstream Git sources + official stock OTA:

```bash
./source/build.sh dac
```

---

## Step 2: Install on Your DAC (Zero SSH)

> **Prerequisites & Baseline Safeguard:** Your DAC must already be on **official `5.1.0` (`build 2267`, or `build 1000` on DR70)** (or an existing `5.1.0-custom` build), and your PC/Mac must be on the **same LAN subnet** with **Docker Desktop** (or Docker Engine) running. If your DAC is still on `4.x` or `5.0.x`, update to official `5.1.0` from `www.celaudio.com` first (`ota_server.py` automatically hides this custom update on older firmwares).

### 1. Start the Local OTA + DNS Server

Find your PC/Mac's LAN IP address (for example `192.168.1.50`), open a terminal in this folder, and run:

- **macOS / Linux:**
  ```bash
  OTA_HOST_IP=192.168.1.50 docker compose up -d
  ```
- **Windows (PowerShell):**
  ```powershell
  $env:OTA_HOST_IP="192.168.1.50"; $env:DEVICE_IP="<DAC_IP>"; docker compose up -d
  ```
  *(On Windows, use `curl.exe` instead of PowerShell's `curl` alias, and allow inbound ports `53` UDP/TCP and `80` TCP with `-Profile Any` in Windows Firewall if your DAC cannot reach your PC.)*

Quick check (optional — works for `R30`, `X30`, `R26II`, `X26III`, `DR70`, `DR80`):
```bash
curl "http://localhost/firmware/R30/build?selftest=1"
# Expected output: 2272 (on Windows PowerShell use: curl.exe)
```

### 2. Point Your Device's Temporary DNS to Your PC/Mac

1. Open your device's Web UI → **Network** → **Static Network**.
2. Enter your device's current IP, subnet mask, gateway, and set **DNS = `<your PC/Mac LAN IP>`** (e.g. `192.168.1.50`). Apply.

### 3. Run System Upgrade

1. Open Web UI → **System Settings → System → System Upgrade → Check for Update**.
2. Confirm it shows **`5.1.0-custom-public (build 2272)`**.
3. Click **Upgrade** → wait for **Completed** → click **Reboot**.

### 4. Stop Docker

```bash
OTA_HOST_IP=192.168.1.50 docker compose down
```

---

## How to Roll Back to Official Stock 5.1.0 (`build 2267`)

No Docker and no SSH required:
1. Run `OTA_HOST_IP=192.168.1.50 docker compose down` and restore DHCP/router DNS on your DAC.
2. Open Web UI → **System Settings → System → System Upgrade → Check for Update**.
3. Official `www.celaudio.com` will offer official **5.1.0** (`2267 > 2266`, or `1000 > 999` on DR70).
4. Click **Upgrade → Reboot** to restore 100% official stock 5.1.0.
