# Third-Party Open-Source Licenses & Source Attribution

All build scripts, patch logic, init scripts, control scripts, Dockerfiles, and Web UI assets in `gus-custom-firmware` are original works licensed under the **Apache License, Version 2.0** (see `LICENSE`).

During the build (`./build.sh` / `./build_binaries.sh`), the following independent open-source audio endpoints are cloned from their official upstream Git repositories at pinned commits/tags and compiled from source inside Docker:

---

## 1. Scream (ALSA Receiver)
- **Upstream Repository:** https://github.com/duncanthrax/scream
- **Pinned Commit:** `d789743c248b11d1df7e5ecc546b1bc60b90cd91`
- **Build Target:** `Receivers/unix` (ALSA-only, `x86_64` for S26 and `armv7hf` for DAC)
- **License:** Microsoft Public License (**MS-PL**)
- **License Text:** https://github.com/duncanthrax/scream/blob/master/LICENSE

---

## 2. OAAT / Tune Bridge (`v0.2.9`)
- **Upstream Repository:** https://github.com/Tune-Audio/oaat
- **Pinned Tag / Commit:** `v0.2.9` (`4707033e927dba7e54f385818606aefbc0f7f077`)
- **Build Target:** `tune-bridge` (`x86_64` for S26 and `armv7-unknown-linux-gnueabihf` for DAC)
- **License:** **Apache License, Version 2.0**
- **License Text:** https://github.com/Tune-Audio/oaat/blob/v0.2.9/LICENSE

---

## 3. Squeezelite (ARMv7 DAC target only)
- **Upstream Repository:** https://github.com/ralph-irving/squeezelite
- **Pinned Commit:** `b02a9ac77794c9914fa2b70caa98010e9f23cc2d`
- **Build Options:** `LINUX ALSA EVENTFD NO_FAAD DSD NO_MPG123 LINKALL` (`armv7hf`), statically linked with Debian Bookworm `armhf` codec libraries:
  - `libFLAC` (BSD-3-Clause)
  - `libogg` / `libvorbis` / `libvorbisfile` (BSD-3-Clause)
  - `libmad` (GPL-2.0-or-later)
- **License:** GNU General Public License v3.0 or later (**GPL-3.0-or-later**)
- **License Text:** https://github.com/ralph-irving/squeezelite/blob/master/LICENSE.txt
- **GPL-3.0 Corresponding Source Notice:** The exact build recipe (`docker/Dockerfile.dac-bins`) and pinned commit hash (`b02a9ac77794c9914fa2b70caa98010e9f23cc2d`) needed to reproduce the `squeezelite` binary from unmodified upstream source are published in `https://github.com/itsnein/gus-custom-firmware` and bundled in the `source/` directory of every generated firmware archive.

---

## 4. OAAT Virtual ALSA Host Driver (S26 target)
- **Upstream Repository:** https://github.com/itsnein/oaat-alsa-driver
- **Pinned Commit:** `540c1eef2eb213c979c9731c0b57678c4ea0de9e`
- **Build Target:** `libasound_module_pcm_oaat.so` (`x86_64` Linux)
- **License:** **Apache License, Version 2.0**
- **License Text:** https://github.com/itsnein/oaat-alsa-driver/blob/main/LICENSE

---

## 5. In-Repository S26 Open-Source Components (Apache-2.0)
Compiled directly from source inside this repository during `./build.sh s26`:
- **CMSP v2 Virtual ALSA Host Driver (`cmsp-alsa-driver/` → `libasound_module_pcm_cmsp.so`):** Pure-Rust virtual ALSA host driver for Roon (`RAATServer`) and ALSA clients targeting remote CMSP v2 (`celmusper-transport`) endpoints.
- **CelMusper 6.0.0 Native DSD Direct Shim (`s26/src/fix_stream0_dsd.c` → `libfix_stream0_dsd.so`):** Minimal C `LD_PRELOAD` shim stripping `"SPECIAL "` after `"Format: "` on read-only `/proc/asound/card<N>/stream0` opens so CelMusper Player Native DSD Direct works on USB / I2S DACs.
