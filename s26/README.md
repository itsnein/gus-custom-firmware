# S26 — 6.0.2 Custom Public Firmware

A transparent, community-developed patch of official **6.0.2 (`build 2282`)** for the S26, built cleanly from source via https://github.com/itsnein/gus-custom-firmware.

> [!IMPORTANT]
> **Required Baseline Firmware:** Upgrading is supported **only from official `6.0.0` (`build 2273`), `6.0.1` (`build 2279`), `6.0.2` (`build 2282`), or an existing `6.0.x-custom` build**. If your S26 is still on `4.x` or `5.1.x`, update to official `6.0.2` from `www.celaudio.com` first (`ota_server.py` automatically hides this custom update on older firmwares).

- **Zero stock compiled binaries modified** — all unchanged files in `rootfs.tar.xz` are byte-for-byte identical to official stock `2282`. All 5 added binaries (`scream`, `tune-bridge` v0.2.9, `libasound_module_pcm_oaat.so`, `libasound_module_pcm_cmsp.so`, and private GCC 14 `libstdc++.so.6` under `/celmusper/lib/tune/` for Tune Server Diretta Edition) are open-source components built/sourced cleanly inside Docker (SHA-256 and upstream links listed in `diff_report.html` and `THIRD_PARTY_LICENSES.md`).
- **Zero SSH / password / kernel changes** — open [`diff_report.html`](./diff_report.html) in any browser to inspect every single line changed.
- **No SSH access required to install** — installs cleanly through the built-in Web UI updater into the inactive A/B slot.
- **1-Click Official Rollback** — inner rootfs build is `2281` (< official `2282`), so stopping Docker and clicking **Check for Update** restores 100% official stock 6.0.2 directly from `www.celaudio.com`.

---

## What's Changed (vs. Official Stock 6.0.2 build 2282)

*(Includes all official stock `6.0.2` & `6.0.1` fixes natively — including official OTA 30s timeout fix, hardened A/B slot commit, CelMusper Native DSD Direct USB `stream0` parsing, official production Qobuz Connect, CelCast Fixed/Software volume mode, USB DAC hot-plug/disconnect fixes, non-repeating shuffle, folder-aware album splitting & genre filtering, and NAS auto-reconnect.)*

1. **Native Tune Server Support (No Docker)** — adds an independent **Tune Server** service toggle and a dedicated **Tune Server** settings page (`/celmusperos/apps/tune`) with on-device SHA-256 verified **Install / Update** directly from `download.tune.audio` (supporting both **Standard** and **Diretta Edition** x86_64 builds, plus offline `.tar.gz` installation from `disk0`), live no-reboot **Disk (`/musicapps/TuneServer`) ↔ RAM (`/tmp/TuneServer`)** switching, configurable `TuneData` & `TuneBackups` directories, online WAL-safe `sqlite3` **Backup / Restore**, **Initialize / Reset DB**, **Rescan Library**, log viewer, and a direct **`Open UI (:8888) ↗`** shortcut. Proprietary Tune binaries are never bundled into this firmware image.
2. **Roon Telemetry & Remote-Push Privacy Control** — opt-in toggle under **Roon Server** settings (`/celmusperos/apps/roon`) passing Roon's built-in CLI flags (`-nopush=1`, Sentry disabled, DeviceMap & 60s event analytics diverted to loopback) to both **Roon Server** and **Roon Bridge** with live `/proc/<pid>/cmdline` verification.
3. **Built-in Roon Server Virtual ALSA Drivers for OAAT & CMSP v2 + Uncompressed RAAT Toggle** — bundles `libasound_module_pcm_oaat.so` (built from `itsnein/oaat-alsa-driver`) and `libasound_module_pcm_cmsp.so` (built from `cmsp-alsa-driver/`), individually configurable under Roon Server settings (`/celmusperos/apps/roon`) — including OAAT **FEC overhead** (`0%` wired default / `6.25%` / `12.5%` / `25%` Wi-Fi) and **Max PCM depth** (`32-bit` default / `24-bit` packed `PCM_S24LE`) selectors — alongside a **RAAT Wire FLAC / Uncompressed Raw PCM** toggle (`-bit:roon.broker.raat_flac=false`), allowing Roon to play bit-perfect PCM & Native DSD over LAN to any active OAAT or CMSP v2 endpoint (e.g., R30). Virtual cards appear automatically via mDNS when endpoints are online and hide automatically when offline.
4. **Real-Time Core-Affinity & IRQ Isolation for S26 Endpoints** (`rt_audio_tune.sh`) — isolates NIC IRQs on Core 0 and USB/I2S audio IRQs + ALSA `MMAP` / `mlockall` playback on the dedicated audio core (`play_cpu_core`) when using S26 as an OAAT or CelMusper Transport endpoint (compatible with stock 6.0.1 `celmusper-transport v1.3.15 --celmusperos` + `cmt.conf`).
5. **Separate Independent Toggles for All 10 Services** — CelMusper, CelCast, Roon Server, Roon Bridge, **Tune Server**, HQPlayer NAA, CelMusper Transport, UPnP Server, **Scream**, and **OAAT (Tune Bridge, bit-perfect `hw:0,0` default)** can each be toggled independently.
6. **Bundled Scream (ALSA Receiver) & OAAT (`tune-bridge` v0.2.9)** — open-source network audio endpoints with independent toggles, reboot persistence, and expandable inline Web UI configuration drawers (`>`).
7. **Live No-Reboot Roon Server Disk ↔ RAM Switching** — switches between Disk and RAM with tmpfs free-space checks and automatic restart without rebooting.
8. **Direct Access to Settings Sub-Pages** — click CelMusper, CelCast, or Roon Server (`>`) anytime regardless of active app.
9. **Post-Reboot Multi-Service Persistence & Clean Shutdown** — waits for stock 6.0.1's `celmusper` boot `endpoint_restore` to settle and reconciles all independent services against `celmusperos.conf` on boot, with graceful shutdown stops for Tune Server (SQLite WAL flush), Scream, and OAAT.
10. **Wired Ethernet MTU Setting** — added under **Network** settings (`1500` / `4096` / `9000` presets + custom `1280–9000`, applied live & saved across reboots).
11. **Roon Bridge Disk Mode Default** (`roon_bridge_position=0`) — so Roon Bridge self-updates survive reboots.
12. **OTA 30s CGI Timeout & Static/DHCP Network / DNS Fixes** — detaches `install.sh` stdio so upgrades never hit the 30s Web UI timeout on slow Wi-Fi / Windows Docker NAT, only restarts `UPnP Server` if it was already running, tags & clears `/etc/resolv.conf` cleanly on Static ↔ DHCP switches (so stale static DNS never sticks until reboot), and applies edited Static DNS/IP live when Static Network is already active.
13. **1-Click Official Rollback** — inner rootfs build `2281` restores official stock `2282` anytime from `www.celaudio.com`.

---

## Step 1 (Optional): Self-Verify or Rebuild From Source

Inspect the included `diff_report.html`, or re-verify against the official firmware yourself:

```bash
python3 source/verify_s26.py --custom-dir firmware/S26 --html-out my_diff_report.html
```

To rebuild the entire firmware package completely from upstream Git sources + official stock OTA:

```bash
./source/build.sh s26
```

---

## Step 2: Install on Your S26 (Zero SSH)

> **Prerequisites & Baseline Safeguard:** Your S26 must already be on **official `6.0.0 (2273)`, `6.0.1 (2279)`, `6.0.2 (2282)`, or an existing `6.0.x-custom` build**, and your PC/Mac must be on the **same LAN subnet** with **Docker Desktop** (or Docker Engine) running. If your S26 is still on `4.x` or `5.1.x`, update to official `6.0.2` from `www.celaudio.com` first (`ota_server.py` automatically hides this custom update on older firmwares).

### 1. Start the Local OTA + DNS Server

Find your PC/Mac's LAN IP address (for example `192.168.1.50`), open a terminal in this folder, and run:

- **macOS / Linux:**
  ```bash
  OTA_HOST_IP=192.168.1.50 docker compose up -d
  ```
- **Windows (PowerShell):**
  ```powershell
  $env:OTA_HOST_IP="192.168.1.50"; $env:DEVICE_IP="<S26_IP>"; docker compose up -d
  ```
  *(On Windows, use `curl.exe` instead of PowerShell's `curl` alias, and allow inbound ports `53` UDP/TCP and `80` TCP with `-Profile Any` in Windows Firewall if the S26 cannot reach your PC.)*

Quick check (optional):
```bash
curl "http://localhost/firmware/S26/build?selftest=1"
# Expected output: 228201 (on Windows PowerShell use: curl.exe)
```

### 2. Point Your S26's Temporary DNS to Your PC/Mac

1. Open your S26 Web UI → **Network** → **Static Network**.
2. Enter your S26's current IP, subnet mask, gateway, and set **DNS = `<your PC/Mac LAN IP>`** (e.g. `192.168.1.50`). Apply.

### 3. Run System Upgrade

1. Open S26 Web UI → **System Upgrade → Check for Update**.
2. Confirm it shows **`6.0.2-custom-public (build 228201)`**.
3. Click **Upgrade** → wait for **Upgrade Complete** → click **Reboot**.

### 4. Stop Docker

```bash
docker compose down
```

---

## How to Roll Back to Official Stock 6.0.2 (`build 2282`)

No Docker and no SSH required:
1. Run `docker compose down` and ensure your S26 is back on normal DHCP/router DNS.
2. Open S26 Web UI → **System Upgrade → Check for Update**.
3. Official `www.celaudio.com` will offer official **6.0.2 (`build 2282`)** (`2282 > 2281`).
4. Click **Upgrade → Reboot** to restore 100% official stock 6.0.2.
