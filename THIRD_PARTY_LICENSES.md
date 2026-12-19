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
