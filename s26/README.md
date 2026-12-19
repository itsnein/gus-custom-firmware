# S26 — 6.0.0 Custom Public Firmware

A transparent, community-developed patch of official **6.0.0 (`build 2273`)** for the S26, built cleanly from source via https://github.com/itsnein/gus-custom-firmware.

- **Zero stock compiled binaries modified** — all unchanged files in `rootfs.tar.xz` are byte-for-byte identical to official stock `2273`. The only 2 added binaries (`scream` and `tune-bridge` v0.2.9) are open-source audio endpoints compiled from pinned Git commits (SHA-256 and upstream links listed in `diff_report.html` and `THIRD_PARTY_LICENSES.md`).
- **Zero SSH / password / kernel changes** — open [`diff_report.html`](./diff_report.html) in any browser to inspect every single line changed.
- **No SSH access required to install** — installs cleanly through the built-in Web UI updater into the inactive A/B slot.
- **1-Click Official Rollback** — inner rootfs build is `2272` (< official `2273`), so stopping Docker and clicking **Check for Update** restores 100% official stock 6.0.0 directly from `www.celaudio.com`.

---

## What's Changed (vs. Official Stock 6.0.0 build 2273)

1. **Separate Independent Toggles for All 9 Services** — CelMusper, CelCast, Roon Server, Roon Bridge, HQPlayer NAA, CelMusper Transport, UPnP Server, **Scream**, and **OAAT (Tune Bridge)** can each be toggled independently.
2. **Bundled Scream (ALSA Receiver) & OAAT (`tune-bridge` v0.2.9)** — open-source network audio endpoints with independent toggles, reboot persistence, and expandable inline Web UI configuration drawers (`>`).
3. **Qobuz Connect in CelCast Settings** — enabled on S26 (`s26_gen1_default.json`).
4. **Live No-Reboot Roon Server Disk ↔ RAM Switching** — switches between Disk and RAM with tmpfs free-space checks and automatic restart without rebooting.
5. **Direct Access to Settings Sub-Pages** — click CelMusper, CelCast, or Roon Server (`>`) anytime regardless of active app.
6. **Post-Reboot Service Persistence** — re-enabled `musicapps_all_start.sh` on boot so enabled services restart automatically after reboot.
7. **Wired Ethernet MTU Setting** — added under **Network** settings (`1500` / `4096` / `9000` presets + custom `1280–9000`, applied live & saved across reboots).
8. **Roon Bridge Disk Mode Default** (`roon_bridge_position=0`) — so Roon Bridge self-updates survive reboots.
9. **Static/DHCP Network Switch Fix** — only restarts `CelCast` / `UPnP Server` if they were already running.
10. **1-Click Official Rollback** — inner rootfs build `2272` restores official stock `2273` anytime from `www.celaudio.com`.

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

> **Prerequisites:** Your S26 should already be on **5.1.1 or 6.0.0**, and your PC/Mac must be on the **same LAN subnet** with **Docker Desktop** (or Docker Engine) running.

### 1. Start the Local OTA + DNS Server

Find your PC/Mac's LAN IP address (for example `192.168.1.50`), open a terminal in this folder, and run:

- **macOS / Linux:**
  ```bash
  OTA_HOST_IP=192.168.1.50 docker compose up -d
  ```
- **Windows (PowerShell):**
  ```powershell
  $env:OTA_HOST_IP="192.168.1.50"; docker compose up -d
  ```

Quick check (optional):
```bash
curl http://localhost/firmware/S26/build
# Expected output: 2277
```

### 2. Point Your S26's Temporary DNS to Your PC/Mac

1. Open your S26 Web UI → **Network** → **Static Network**.
2. Enter your S26's current IP, subnet mask, gateway, and set **DNS = `<your PC/Mac LAN IP>`** (e.g. `192.168.1.50`). Apply.

### 3. Run System Upgrade

1. Open S26 Web UI → **System Upgrade → Check for Update**.
2. Confirm it shows **`6.0.0-custom-public (build 2277)`**.
3. Click **Upgrade** → wait for **Upgrade Complete** → click **Reboot**.

### 4. Stop Docker

```bash
docker compose down
```

---

## How to Roll Back to Official Stock 6.0.0 (`build 2273`)

No Docker and no SSH required:
1. Run `docker compose down` and ensure your S26 is back on normal DHCP/router DNS.
2. Open S26 Web UI → **System Upgrade → Check for Update**.
3. Official `www.celaudio.com` will offer official **6.0.0 (`build 2273`)** (`2273 > 2272`).
4. Click **Upgrade → Reboot** to restore 100% official stock 6.0.0.
