# gus-custom-firmware

A **free, non-commercial, community-driven project** dedicated to **fixing stock firmware bugs and limitations** and **introducing new open-source capabilities** for **S26 (6.0.0)** and **ARMv7 DAC network bridges (5.1.0: R30, X30, R26II, X26III, DR70, DR80)** — delivered as a clean-from-source, reproducible custom OTA patcher & builder.

> **Disclaimer:** This is an independent, non-commercial open-source build & patch toolkit licensed under **Apache-2.0**. It is **not affiliated with, endorsed by, or supported by** any hardware manufacturer. This repository contains **zero proprietary firmware images and zero precompiled binaries** — the build scripts download the official OTA package directly on your machine, verify its pinned SHA-512 checksum, compile third-party open-source audio endpoints from pinned Git commits inside Docker, and apply transparent text patches.

---

## Repository Structure

```text
gus-custom-firmware/
├── build.sh                  # Unified 1-command builder (./build.sh s26 | dac | all)
├── build_binaries.sh         # Builds open-source endpoints from pinned Git commits in Docker
├── build_s26_ota.py          # Downloads stock S26 6.0.0 (SHA-512 verified) & applies patches
├── build_dac_ota.py          # Downloads stock DAC 5.1.0 (SHA-512 verified) & builds GDAC + DR70
├── verify_s26.py             # Byte-for-byte audit & HTML diff report vs stock S26 (build 2273)
├── verify_dac.py             # Byte-for-byte audit & HTML diff report vs stock DAC (build 2267)
├── docker/
│   ├── Dockerfile.s26-bins   # Compiles Scream + OAAT Tune Bridge v0.2.9 (x86_64 Linux)
│   ├── Dockerfile.dac-bins   # Cross-compiles Scream + Squeezelite + OAAT Tune Bridge (armv7hf)
│   └── Dockerfile.squashfs   # Debian Bookworm helper (python3 + squashfs-tools) for macOS/Windows
├── s26/                      # S26 6.0.0 overlays, OTA docker-compose.yml, nginx.conf, README.md
└── dac/                      # ARMv7 DAC 5.1.0 overlays, OTA docker-compose.yml, nginx.conf, README.md
```

---

## What's Included

### S26 (`s26/`, based on official 6.0.0 build `2273` → custom `2277`)
- **Independent toggles for all 9 services** (including bundled **Scream** ALSA receiver and **OAAT / Tune Bridge v0.2.9**) with expandable inline `>` Web UI configuration drawers.
- **Qobuz Connect** enabled in CelCast Settings.
- **Live no-reboot Roon Server Disk ↔ RAM switching** (copies/frees `/celmusper/RoonServer` with tmpfs space checks and restarts Roon automatically).
- **Direct access to settings sub-pages** regardless of active service.
- **Post-reboot service persistence** (`musicapps_all_start.sh` restored on boot) and **Roon Bridge Disk mode default** (`roon_bridge_position=0`).
- **Wired Ethernet MTU configuration** under Network settings (`1500` / `4096` / `9000` + custom `1280–9000`).
- **Static/DHCP network switch fix** (no longer starts stopped services on IP change).
- **1-Click Official Rollback** (inner rootfs build `2272 < 2273`).

### ARMv7 DAC Bridges (`dac/`, based on official 5.1.0 build `2267` → custom `2268`)
Supports **R30** *(live-verified)*, **X30**, **R26II**, **X26III**, **DR70**, and **DR80** (all 6 share byte-for-byte identical official 5.1.0 rootfs):
- **Independent toggles for all 7 receivers** including bundled **Scream**, **OAAT (`tune-bridge` v0.2.9)**, and **Squeezelite** (LMS / Lyrion / Daphile, ALSA + DSD + static FLAC/Vorbis/MAD codecs) with inline Web UI settings.
- **CelMusper Transport (CMT) as a normal independent toggle** — no longer stops other receivers or hijacks the Web UI into a full-screen takeover.
- **Roon Bridge 2.x (.NET) fix** (`DOTNET_SYSTEM_GLOBALIZATION_INVARIANT=1` in `/etc/init.d/roonbridge`) + installed Roon Bridge version badge on the home screen.
- **CelCast Streaming Volume Mode UI** (defaults to `Fixed` for bit-perfect PCM & Native DSD).
- **Wired Ethernet MTU setting (`eth0`)** under System Settings → Network.
- **Static/DHCP network switch fix**.
- **1-Click Official Rollback** (inner rootfs build `2266 < 2267` for R30/X30/R26II/X26III/DR80, and `999 < 1000` for DR70).

---

## Quick Start: Build From Source

### Prerequisites
- **Docker** (with Buildx enabled — included in Docker Desktop on macOS/Windows and modern Docker Engine on Linux)
- **Python 3.10+** and `bash`
- Optional: `xz` (`brew install xz` / `apt install xz-utils`) for faster multithreaded S26 repacking, and `zip` if using `--zip`.

### Build Commands

```bash
# Build S26 custom OTA (downloads stock 2273, compiles x86_64 binaries, patches, verifies)
./build.sh s26

# Build ARMv7 DAC custom OTA (GDAC + DR70 variants, cross-compiles armv7hf binaries, verifies)
./build.sh dac

# Build both targets and package distributable ZIPs (including source/ rebuild scripts)
./build.sh all --zip
```

Optional flags:
- `--zip` — also package `dist/<target>-custom-build<N>.zip` (includes ready-to-run OTA server, `diff_report.html`, `THIRD_PARTY_LICENSES.md`, and `source/` so recipients can rebuild from scratch).
- `--skip-bins` — reuse already-compiled binaries in `build/bins/<target>/` for fast iteration on scripts/UI.
- `--no-verify` — skip generating `diff_report.html`.
- `--stock-dir PATH` — use a pre-downloaded stock OTA directory instead of `cache/`.

### Flash & Roll Back
After building, follow the generated `dist/<target>/README.md` (or [s26/README.md](s26/README.md) / [dac/README.md](dac/README.md)) to serve the OTA locally with `docker compose up -d` — **zero SSH required**, installs into the inactive A/B partition, and rolls back to official stock firmware in 1 click from the Web UI.

---

## License & Third-Party Notices

All scripts, overlays, Dockerfiles, and Web UI extensions in this repository are licensed under the **Apache License 2.0** (see [LICENSE](LICENSE)).

Third-party open-source audio endpoints built from upstream Git sources during `./build.sh` remain under their respective licenses (Scream: MS-PL; OAAT Tune Bridge: Apache-2.0; Squeezelite: GPL-3.0-or-later). See [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md) for exact upstream repositories, pinned commits, and GPL-3.0 compliance details.
