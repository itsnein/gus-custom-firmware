#!/usr/bin/env python3
"""
build_s26_ota.py — Clean-from-Source S26 6.0.0 Custom OTA Firmware Builder

Automatically downloads and SHA-512-verifies the official stock 6.0.0 (build 2273)
OTA package (unless already cached in --stock-dir), stream-repacks rootfs.tar.xz
in memory (preserving 100% of original Linux UIDs, GIDs, permissions, symlinks,
hardlinks, and device nodes), and outputs a ready-to-serve custom OTA package
with 1-click official rollback (inner build 2272 < stock 2273).
"""

import argparse
import hashlib
import io
import shutil
import subprocess
import sys
import tarfile
import time
import urllib.request
from pathlib import Path

ROOT_DIR = Path(__file__).resolve().parent
DEFAULT_STOCK_DIR = ROOT_DIR / "cache" / "stock_s26_2273"
DEFAULT_BINS_DIR = ROOT_DIR / "build" / "bins" / "s26"
OVERLAY_DIR = ROOT_DIR / "s26" / "overlay"

OFFICIAL_BASE = "http://www.celaudio.com/firmware/S26"
PINNED_STOCK_SHA512 = {
    "rootfs.tar.gz": "60db4b3edcf92451fcf9b31d0b820f44c96b0a9282e1ef1191b8244b5341982d488a7398981499d8a428bd94820bf6f98ff3408bac4c3322fe884aa331b09bb6",
    "install.tar.gz": "dcbe64fbee2b54a843d01a7a2cd8a26897d83c80e0dc0ce69c677e284edbadc80729e5f3667118a2f82848b764ca9bb282326a4fe8a4d6f90d294e4c7c9063e1",
}


def sha512_file(path: Path) -> str:
    h = hashlib.sha512()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def ensure_stock_files(stock_dir: Path) -> tuple[Path, Path]:
    """Ensure stock rootfs.tar.xz and install.sh are present and SHA-512 verified."""
    stock_dir.mkdir(parents=True, exist_ok=True)

    # Support pre-extracted layout if provided via --stock-dir
    ext_rootfs = stock_dir / "extracted" / "rootfs" / "rootfs.tar.xz"
    ext_install = stock_dir / "extracted" / "install.sh"
    if ext_rootfs.is_file() and ext_install.is_file():
        return ext_rootfs, ext_install

    out_rootfs = stock_dir / "stock_rootfs.tar.xz"
    out_install = stock_dir / "stock_install.sh"
    if out_rootfs.is_file() and out_install.is_file():
        return out_rootfs, out_install

    for fname, expected_sha in PINNED_STOCK_SHA512.items():
        dst = stock_dir / fname
        if not dst.is_file():
            url = f"{OFFICIAL_BASE}/{fname}"
            print(f"  Downloading official stock {url}...")
            urllib.request.urlretrieve(url, dst)
        actual_sha = sha512_file(dst)
        if actual_sha != expected_sha:
            raise RuntimeError(
                f"SHA-512 mismatch for stock {fname}!\n"
                f"  expected: {expected_sha}\n"
                f"  actual:   {actual_sha}\n"
                "Official firmware may have been updated upstream; supply cached stock 2273 via --stock-dir."
            )

    print("  Verified official stock 6.0.0 (build 2273) SHA-512 checksums.")
    with tarfile.open(stock_dir / "rootfs.tar.gz", "r:gz") as tg:
        for m in tg:
            if m.name.endswith("rootfs.tar.xz"):
                with tg.extractfile(m) as src, out_rootfs.open("wb") as dst:
                    shutil.copyfileobj(src, dst)
                break
    with tarfile.open(stock_dir / "install.tar.gz", "r:gz") as tg:
        for m in tg:
            if m.name.endswith("install.sh"):
                with tg.extractfile(m) as src, out_install.open("wb") as dst:
                    shutil.copyfileobj(src, dst)
                break

    if not out_rootfs.is_file() or not out_install.is_file():
        raise RuntimeError("Failed to extract rootfs.tar.xz or install.sh from stock archives")
    return out_rootfs, out_install


def make_tarinfo(name: str, data: bytes, mode: int = 0o644) -> tarfile.TarInfo:
    ti = tarfile.TarInfo(name=name)
    ti.size = len(data)
    ti.mode = mode
    ti.uid = 0
    ti.gid = 0
    ti.uname = "root"
    ti.gname = "root"
    ti.mtime = int(time.time())
    return ti


def make_dirinfo(name: str, mode: int = 0o755) -> tarfile.TarInfo:
    ti = tarfile.TarInfo(name=name)
    ti.type = tarfile.DIRTYPE
    ti.size = 0
    ti.mode = mode
    ti.uid = 0
    ti.gid = 0
    ti.uname = "root"
    ti.gname = "root"
    ti.mtime = int(time.time())
    return ti


def patch_index_html(raw: bytes, build_id: str) -> bytes:
    html = raw.decode("utf-8")
    if "custom-multiapp.js" not in html:
        inject = (
            f'    <link rel="stylesheet" href="/assets/custom-multiapp.css?v={build_id}">\n'
            f'    <script defer src="/assets/custom-multiapp.js?v={build_id}"></script>\n'
            "  </head>"
        )
        if "</head>" not in html:
            raise RuntimeError("Could not locate </head> in vue6/index.html")
        html = html.replace("</head>", inject, 1)
    return html.encode("utf-8")


def patch_vue_index_js(raw: bytes, build_id: str) -> bytes:
    """Allow opening /celmusperos/apps/* and /player/* regardless of alsaOwner, and cache-bust AppSettings."""
    text = raw.decode("utf-8")
    target = '"CelmusperosAppSettings"===e.name&&e.params.app!==a.alsaOwner'
    if target not in text:
        raise RuntimeError("Could not locate CelmusperosAppSettings guard in vue6 index.js")
    text = text.replace(target, "false", 1)
    lock_target = 'a.isLocked&&e.path.startsWith("/player")'
    if lock_target in text:
        text = text.replace(lock_target, "false", 1)
    text = text.replace(
        '"./AppSettings-IJer6Ze0.js"',
        f'"./AppSettings-IJer6Ze0.js?v={build_id}"',
        1,
    )
    return text.encode("utf-8")


def patch_vue_appsettings_js(raw: bytes) -> bytes:
    """Allow AppSettings to render regardless of alsaOwner."""
    text = raw.decode("utf-8")
    target = "h=s(()=>b.alsaOwner===A.value)"
    if target not in text:
        raise RuntimeError("Could not locate alsaOwner guard in AppSettings.js")
    return text.replace(target, "h=s(()=>!0)", 1).encode("utf-8")


def patch_celmusperos_conf_default(raw: bytes) -> bytes:
    """Default Roon Bridge to Disk mode and add Scream/OAAT/Roon-driver toggles."""
    text = raw.decode("utf-8")
    text = text.replace("roon_bridge_position=1", "roon_bridge_position=0", 1)
    anchor = "hqplayer_naa=1"
    if anchor in text and "scream=" not in text:
        text = text.replace(
            anchor,
            anchor
            + "\n\n# Scream ALSA receiver (0=off, 1=on)\nscream=0"
            + "\n\n# OAAT / Tune Bridge endpoint (0=off, 1=on)\noaat=0"
            + "\n\n# Virtual ALSA host drivers loaded with Roon Server (0=off, 1=on)\nroon_oaat_driver=1\nroon_cmsp_driver=1"
            + "\n\n# RAAT wire FLAC compression for remote endpoints (1=FLAC default, 0=Uncompressed Raw PCM)\nroon_raat_flac=1",
            1,
        )
    return text.encode("utf-8")


def patch_musicapps_all_start(raw: bytes) -> bytes:
    """Auto-start Scream and OAAT on boot if enabled in celmusperos.conf."""
    text = raw.decode("utf-8")
    anchor = 'echo "Music applications restoration completed" >&2'
    if anchor not in text:
        raise RuntimeError("Could not locate completion anchor in musicapps_all_start.sh")
    inject = (
        "# ========== Scream (Virtual Network Sound Card) ==========\n"
        'SCREAM=$(get_celmusperos_value "scream")\n'
        'if [ "$SCREAM" = "1" ]; then\n'
        "    cel_start scream\n"
        '    echo "  - Scream started" >&2\n'
        "fi\n\n"
        "# ========== OAAT (Tune Bridge) ==========\n"
        'OAAT=$(get_celmusperos_value "oaat")\n'
        'if [ "$OAAT" = "1" ]; then\n'
        "    cel_start oaat\n"
        '    echo "  - OAAT (tune-bridge) started" >&2\n'
        "fi\n\n"
        + anchor
    )
    return text.replace(anchor, inject, 1).encode("utf-8")


def patch_s26_model_json(raw: bytes) -> bytes:
    """Enable native Qobuz Connect card in CelCast settings for S26."""
    text = raw.decode("utf-8")
    return text.replace('"celcast_no_qobuz"', '"celcast"', 1).encode("utf-8")


def patch_staticnetwork_switch(raw: bytes) -> bytes:
    """Only restart minidlna/celcast on IP change if they were actually running."""
    text = raw.decode("utf-8")
    old_block_1 = (
        "            cel_stop minidlna >/dev/null 2>&1\n"
        "            sleep 1\n"
        "            cel_start minidlna >/dev/null 2>&1\n"
        "            cel_restart celcast >/dev/null 2>&1"
    )
    new_block_1 = (
        "            if cel_is_active minidlna; then cel_stop minidlna >/dev/null 2>&1; sleep 1; cel_start minidlna >/dev/null 2>&1; fi\n"
        "            if cel_is_active celcast; then cel_restart celcast >/dev/null 2>&1; fi"
    )
    old_block_2 = (
        "                cel_stop minidlna >/dev/null 2>&1\n"
        "                sleep 1\n"
        "                cel_start minidlna >/dev/null 2>&1\n"
        "                cel_restart celcast >/dev/null 2>&1"
    )
    new_block_2 = (
        "                if cel_is_active minidlna; then cel_stop minidlna >/dev/null 2>&1; sleep 1; cel_start minidlna >/dev/null 2>&1; fi\n"
        "                if cel_is_active celcast; then cel_restart celcast >/dev/null 2>&1; fi"
    )
    return text.replace(old_block_1, new_block_1, 1).replace(old_block_2, new_block_2, 1).encode("utf-8")


def patch_celmusper_start(raw: bytes) -> bytes:
    """Restore musicapps_all_start.sh on boot so persisted toggles survive reboot."""
    text = raw.decode("utf-8")
    return text.replace(
        "# /celmusper/sbin/utils/musicapps_all_start.sh",
        "/celmusper/sbin/utils/musicapps_all_start.sh",
        1,
    ).encode("utf-8")


def patch_celmusper_init(raw: bytes) -> bytes:
    """Preload libfix_stream0_dsd.so into celmusper so Native DSD Direct works on USB/I2S DACs."""
    text = raw.decode("utf-8")
    anchor = '        start-stop-daemon -S -b -m -p "$PIDFILE" -x "$DAEMON" -- $DAEMON_ARGS'
    if anchor not in text:
        raise RuntimeError("Could not locate start-stop-daemon line in /etc/init.d/celmusper")
    inject = (
        '        [ -f /celmusper/lib/libfix_stream0_dsd.so ] && '
        'export LD_PRELOAD="/celmusper/lib/libfix_stream0_dsd.so${LD_PRELOAD:+:$LD_PRELOAD}"\n'
        + anchor
    )
    return text.replace(anchor, inject, 1).encode("utf-8")


def patch_s26_cmt_script(raw: bytes) -> bytes:
    """Apply RT audio endpoint tuning (MMAP, mlockall, Core 0 network vs play_cpu_core audio + IRQ split)
    to S26's CelMusper Transport (CMSP receiver) init/start scripts while preserving x86_64 --no_wait."""
    text = raw.decode("utf-8")

    # 1. Default MMAP & MLOCK to true when unset in celcast.conf, and default CPU_CORE to highest core
    #    only if model.conf play_cpu_core is absent.
    args_anchor = '    [ -n "$MMAP" ]     && ARGS+=(--mmap "$MMAP")'
    args_anchor_top = '[ -n "$MMAP" ]     && ARGS+=(--mmap "$MMAP")'
    if args_anchor in text:
        inject = (
            '    [ -z "$MMAP" ]  && MMAP="true"\n'
            '    [ -z "$MLOCK" ] && MLOCK="true"\n'
            '    if [ -z "$CPU_CORE" ] && [ "$(nproc 2>/dev/null || echo 1)" -ge 2 ]; then\n'
            '        CPU_CORE=$(( $(nproc 2>/dev/null || echo 2) - 1 ))\n'
            '    fi\n'
            + args_anchor
        )
        text = text.replace(args_anchor, inject, 1)
    elif args_anchor_top in text:
        inject = (
            '[ -z "$MMAP" ]  && MMAP="true"\n'
            '[ -z "$MLOCK" ] && MLOCK="true"\n'
            'if [ -z "$CPU_CORE" ] && [ "$(nproc 2>/dev/null || echo 1)" -ge 2 ]; then\n'
            '    CPU_CORE=$(( $(nproc 2>/dev/null || echo 2) - 1 ))\n'
            'fi\n'
            + args_anchor_top
        )
        text = text.replace(args_anchor_top, inject, 1)
    else:
        raise RuntimeError("Could not locate MMAP args block in S26 CMT script")

    # 2. Isolate NIC IRQs on Core 0 and USB/I2S audio IRQs on play_cpu_core, launch parent/network
    #    threads pinned to Core 0 (taskset 0x1) while --cpu_core places ALSA MMAP on play_cpu_core.
    launch_init = '    "$TRANSPORT_BIN" "${ARGS[@]}" > "$LOGFILE" 2>&1 < /dev/null'
    launch_start = '"$TRANSPORT_BIN" "${ARGS[@]}" > /var/log/celmusper-transport.log 2>&1 < /dev/null'
    if launch_init in text:
        repl = (
            '    [ -x /celmusper/sbin/utils/rt_audio_tune.sh ] && /celmusper/sbin/utils/rt_audio_tune.sh irqs >/dev/null 2>&1 || true\n'
            '    if command -v taskset >/dev/null 2>&1 && [ "$(nproc 2>/dev/null || echo 1)" -ge 2 ]; then\n'
            '        taskset 0x1 "$TRANSPORT_BIN" "${ARGS[@]}" > "$LOGFILE" 2>&1 < /dev/null\n'
            '    else\n'
            '        "$TRANSPORT_BIN" "${ARGS[@]}" > "$LOGFILE" 2>&1 < /dev/null\n'
            '    fi\n'
            '    _cmt_rc=$?\n'
            '    if [ "$_cmt_rc" -eq 0 ] && [ -x /celmusper/sbin/utils/rt_audio_tune.sh ]; then\n'
            '        sleep 0.1\n'
            '        _cmt_pid=$(cat "$PIDFILE" 2>/dev/null || true)\n'
            '        [ -n "$_cmt_pid" ] && /celmusper/sbin/utils/rt_audio_tune.sh cmt "$_cmt_pid" >/dev/null 2>&1 || true\n'
            '    fi\n'
            '    return $_cmt_rc'
        )
        text = text.replace(launch_init + "\n    return $?", repl, 1)
    elif launch_start in text:
        repl = (
            '[ -x /celmusper/sbin/utils/rt_audio_tune.sh ] && /celmusper/sbin/utils/rt_audio_tune.sh irqs >/dev/null 2>&1 || true\n'
            'if command -v taskset >/dev/null 2>&1 && [ "$(nproc 2>/dev/null || echo 1)" -ge 2 ]; then\n'
            '    taskset 0x1 "$TRANSPORT_BIN" "${ARGS[@]}" > /var/log/celmusper-transport.log 2>&1 < /dev/null\n'
            'else\n'
            '    "$TRANSPORT_BIN" "${ARGS[@]}" > /var/log/celmusper-transport.log 2>&1 < /dev/null\n'
            'fi'
        )
        text = text.replace(launch_start, repl, 1)
        pid_anchor = '[ -f "$PIDFILE" ] && TRANSPORT_PID=$(cat "$PIDFILE" 2>/dev/null)'
        if pid_anchor in text:
            text = text.replace(
                pid_anchor,
                pid_anchor
                + '\n[ -x /celmusper/sbin/utils/rt_audio_tune.sh ] && [ -f "$PIDFILE" ] && /celmusper/sbin/utils/rt_audio_tune.sh cmt "$TRANSPORT_PID" >/dev/null 2>&1 || true',
                1,
            )
    else:
        raise RuntimeError("Could not locate celmusper-transport launch line in S26 CMT script")

    return text.encode("utf-8")


def patch_roonserver_init(raw: bytes) -> bytes:
    """Conditionally load CMSP v2 and/or OAAT virtual ALSA host drivers and optional RAAT raw PCM flag into Roon Server."""
    text = raw.decode("utf-8")
    anchor = "export DOTNET_SYSTEM_GLOBALIZATION_INVARIANT=1"
    if anchor not in text:
        raise RuntimeError("Could not locate DOTNET_SYSTEM_GLOBALIZATION_INVARIANT anchor in Roon init script")
    inject = (
        anchor
        + "\n\n"
        + '_ROON_EXTRA_ARGS=""\n'
        + "# Virtual ALSA host drivers and RAAT wire format for Roon Server (configurable via celmusperos.conf)\n"
        + 'if [ "$1" = start ] || [ "$1" = restart ]; then\n'
        + "    _roon_drv_flag() {\n"
        + '        _k="$1"\n'
        + '        _v=""\n'
        + "        for _f in /musicapps/celmusper/etc/celmusperos.conf /celmusper/etc.default/celmusperos.conf; do\n"
        + '            if [ -f "$_f" ]; then\n'
        + '                _v=$(sed -n "s/^[[:space:]]*${_k}[[:space:]]*=[[:space:]]*\\([01]\\)[[:space:]]*$/\\1/p" "$_f" | tail -n 1)\n'
        + '                [ -n "$_v" ] && break\n'
        + "            fi\n"
        + "        done\n"
        + '        echo "${_v:-1}"\n'
        + "    }\n"
        + "    _EN_OAAT=$(_roon_drv_flag roon_oaat_driver)\n"
        + "    _EN_CMSP=$(_roon_drv_flag roon_cmsp_driver)\n"
        + "    _EN_RAAT_FLAC=$(_roon_drv_flag roon_raat_flac)\n"
        + '    if [ "$_EN_RAAT_FLAC" = "0" ]; then\n'
        + '        _ROON_EXTRA_ARGS="-bit:roon.broker.raat_flac=false"\n'
        + "    fi\n"
        + '    _CUSTOM_RAAT_PRELOAD=""\n'
        + '    if [ "$_EN_CMSP" = "1" ] && [ -f /usr/lib/alsa-lib/libasound_module_pcm_cmsp.so ]; then\n'
        + "        if [ -f /musicapps/celmusper/etc/cmsp_driver.toml ]; then\n"
        + '            export CMSP_DRIVER_CONFIG="/musicapps/celmusper/etc/cmsp_driver.toml"\n'
        + "        elif [ -f /celmusper/etc.default/cmsp_driver.toml ]; then\n"
        + '            export CMSP_DRIVER_CONFIG="/celmusper/etc.default/cmsp_driver.toml"\n'
        + "        fi\n"
        + '        _CUSTOM_RAAT_PRELOAD="/usr/lib/alsa-lib/libasound_module_pcm_cmsp.so"\n'
        + "    fi\n"
        + '    if [ "$_EN_OAAT" = "1" ] && [ -f /usr/lib/alsa-lib/libasound_module_pcm_oaat.so ]; then\n'
        + "        if [ -f /musicapps/celmusper/etc/oaat_driver.toml ]; then\n"
        + '            export OAAT_DRIVER_CONFIG="/musicapps/celmusper/etc/oaat_driver.toml"\n'
        + "        elif [ -f /celmusper/etc.default/oaat_driver.toml ]; then\n"
        + '            export OAAT_DRIVER_CONFIG="/celmusper/etc.default/oaat_driver.toml"\n'
        + "        fi\n"
        + '        _CUSTOM_RAAT_PRELOAD="${_CUSTOM_RAAT_PRELOAD:+${_CUSTOM_RAAT_PRELOAD}:}/usr/lib/alsa-lib/libasound_module_pcm_oaat.so"\n'
        + "    fi\n"
        + '    [ -n "$_CUSTOM_RAAT_PRELOAD" ] && export LD_PRELOAD="${_CUSTOM_RAAT_PRELOAD}${LD_PRELOAD:+:$LD_PRELOAD}"\n'
        + "    unset _CUSTOM_RAAT_PRELOAD _EN_OAAT _EN_CMSP _EN_RAAT_FLAC\n"
        + "fi"
    )
    text = text.replace(anchor, inject, 1)

    launch_target = '    nohup "$DAEMON_EXECUTABLE" >>"$LOGFILE" 2>&1 &'
    if launch_target not in text:
        raise RuntimeError("Could not locate DAEMON_EXECUTABLE launch line in Roon init script")
    text = text.replace(
        launch_target,
        '    nohup "$DAEMON_EXECUTABLE" $_ROON_EXTRA_ARGS >>"$LOGFILE" 2>&1 &',
        1,
    )
    return text.encode("utf-8")


def patch_install_sh(raw: bytes, rootfs_build: str, ota_build: str) -> bytes:
    """Detach inherited CGI stdio (prevents 30s cgi-action2 timeout on slow links)
    and write rootfs_build to SERVER_BUILD_FILE for 1-click official rollback."""
    text = raw.decode("utf-8")

    # Stock firmware_upgrade.sh launches install.sh in background without closing stdout/stderr.
    # Detach stdio immediately so cgi-action2 gets EOF in <0.1s even over slow Wi-Fi / Windows NAT.
    url_anchor = 'BASE_URL="${BASE_URL%/}"'
    if url_anchor not in text:
        raise RuntimeError("Could not locate BASE_URL normalization line in install.sh")
    if "exec </dev/null >/dev/null 2>&1" not in text:
        text = text.replace(
            url_anchor,
            url_anchor + "\nexec </dev/null >/dev/null 2>&1",
            1,
        )

    if rootfs_build != ota_build:
        anchor = 'log "==== install.sh completed'
        inject = f'echo "{rootfs_build}" > "$SERVER_BUILD_FILE"\nsync\n{anchor}'
        if anchor not in text:
            raise RuntimeError("Could not locate install.sh completed log line in install.sh")
        text = text.replace(anchor, inject, 1)

    return text.encode("utf-8")


def stream_repack_rootfs(
    stock_rootfs_xz: Path,
    out_rootfs_xz: Path,
    replacements: dict[str, tuple[bytes, int]],
    additions: list[tuple[str, bytes, int]],
    transform_funcs: dict[str, callable],
) -> None:
    xz_bin = shutil.which("xz")
    if xz_bin:
        print(f"  Using multithreaded xz ({xz_bin} -T0)...")
        dec = subprocess.Popen([xz_bin, "-dc", str(stock_rootfs_xz)], stdout=subprocess.PIPE)
        enc = subprocess.Popen(
            [xz_bin, "-T0", "-6", "-c"],
            stdin=subprocess.PIPE,
            stdout=out_rootfs_xz.open("wb"),
        )
        in_stream, out_stream, in_mode, out_mode = dec.stdout, enc.stdin, "r|", "w|"
    else:
        print("  Using Python built-in lzma (install xz for faster multithreaded compression)...")
        dec = enc = None
        in_stream, out_stream, in_mode, out_mode = stock_rootfs_xz, out_rootfs_xz, "r:xz", "w:xz"

    seen = set()
    replaced_count = 0

    def open_in():
        return tarfile.open(fileobj=in_stream, mode=in_mode) if dec else tarfile.open(in_stream, mode=in_mode)

    def open_out():
        return tarfile.open(fileobj=out_stream, mode=out_mode) if enc else tarfile.open(out_stream, mode=out_mode)

    with open_in() as tin, open_out() as tout:
        for member in tin:
            norm = member.name if member.name.startswith("./") else f"./{member.name}"
            seen.add(norm)

            if norm in replacements:
                data, mode = replacements[norm]
                tout.addfile(make_tarinfo(member.name, data, mode), io.BytesIO(data))
                replaced_count += 1
            elif norm in transform_funcs and member.isfile():
                raw = tin.extractfile(member).read()
                new_data = transform_funcs[norm](raw)
                tout.addfile(make_tarinfo(member.name, new_data, member.mode), io.BytesIO(new_data))
                replaced_count += 1
            else:
                if member.isfile():
                    tout.addfile(member, tin.extractfile(member))
                else:
                    tout.addfile(member)

        for path_name, data, mode in additions:
            # Ensure parent directories exist in the tar archive for new nested paths
            parts = path_name.split("/")
            for depth in range(2, len(parts)):
                parent = "/".join(parts[:depth])
                if parent not in seen:
                    tout.addfile(make_dirinfo(parent, 0o755))
                    seen.add(parent)
            if path_name not in seen:
                tout.addfile(make_tarinfo(path_name, data, mode), io.BytesIO(data))
                seen.add(path_name)

    if dec and enc:
        enc.stdin.close()
        enc_rc = enc.wait()
        dec_rc = dec.wait()
        if dec_rc != 0 or enc_rc != 0:
            raise RuntimeError(f"xz pipeline failed (dec={dec_rc}, enc={enc_rc})")

    print(f"  Stream-repacked rootfs.tar.xz ({replaced_count} modified, {len(additions)} added)")


def main() -> int:
    parser = argparse.ArgumentParser(description="Build custom S26 6.0.0 OTA firmware from source")
    parser.add_argument("--build", default="2280", help="OTA server build number (default: 2280)")
    parser.add_argument(
        "--rootfs-build",
        default="2272",
        help="Inner rootfs build number (default: 2272, < stock 2273 for 1-click official rollback)",
    )
    parser.add_argument("--version", default="", help="Display version string")
    parser.add_argument("--stock-dir", default=str(DEFAULT_STOCK_DIR), help="Stock OTA cache directory")
    parser.add_argument("--bins-dir", default=str(DEFAULT_BINS_DIR), help="Compiled x86_64 binaries directory")
    parser.add_argument("--output", default="", help="Output directory (default: dist/s26-custom-build<build>)")
    args = parser.parse_args()

    version_str = args.version or f"CelMusperOS@S 6.0.0-custom-public (build {args.build})"
    bins_dir = Path(args.bins_dir)
    for req_bin in (
        "scream",
        "tune-bridge",
        "libasound_module_pcm_oaat.so",
        "libasound_module_pcm_cmsp.so",
        "libfix_stream0_dsd.so",
    ):
        if not (bins_dir / req_bin).is_file():
            print(f"ERROR: Missing compiled binary {bins_dir / req_bin}. Run ./build_binaries.sh s26 first.", file=sys.stderr)
            return 1

    stock_rootfs_xz, stock_install_sh = ensure_stock_files(Path(args.stock_dir))

    out_root = Path(args.output) if args.output else (ROOT_DIR / "dist" / f"s26-custom-build{args.build}")
    s26_dir = out_root / "firmware" / "S26"
    s26_dir.mkdir(parents=True, exist_ok=True)

    print("=== Building S26 Custom OTA (6.0.0) ===")
    print(f"  OTA Build:    {args.build}")
    print(f"  Rootfs Build: {args.rootfs_build}")
    print(f"  Version:      {version_str}")
    print(f"  Output dir:   {s26_dir}")

    replacements = {
        "./celmusper/etc.default/build": (f"{args.rootfs_build}\n".encode("utf-8"), 0o644),
        "./celmusper/etc.default/version": (f"{version_str}\n".encode("utf-8"), 0o644),
        "./celmusper/sbin/musicapps/roonserver_position_set.sh": (
            (OVERLAY_DIR / "celmusper/sbin/musicapps/roonserver_position_set.sh").read_bytes(),
            0o755,
        ),
    }
    transforms = {
        "./celmusper/share/celmusper/vue6/index.html": lambda raw: patch_index_html(raw, args.build),
        "./celmusper/share/celmusper/vue6/assets/index-Bd-ksP-M.js": lambda raw: patch_vue_index_js(raw, args.build),
        "./celmusper/share/celmusper/vue6/assets/AppSettings-IJer6Ze0.js": patch_vue_appsettings_js,
        "./celmusper/etc.default/celmusperos.conf": patch_celmusperos_conf_default,
        "./celmusper/etc.default/models_json/s26_gen1_default.json": patch_s26_model_json,
        "./celmusper/sbin/utils/musicapps_all_start.sh": patch_musicapps_all_start,
        "./celmusper/sbin/home/staticnetwork_switch.sh": patch_staticnetwork_switch,
        "./celmusper/sbin/startup/celmusper_start.sh": patch_celmusper_start,
        "./etc/init.d/celmusper": patch_celmusper_init,
        "./etc/init.d/cmt": patch_s26_cmt_script,
        "./celmusper/etc.default/init.d/cmt": patch_s26_cmt_script,
        "./celmusper/sbin/transport/start.sh": patch_s26_cmt_script,
        "./etc/init.d/roonserver": patch_roonserver_init,
        "./etc/init.d/roonserverram": patch_roonserver_init,
    }
    additions = [
        ("./celmusper/bin/scream", (bins_dir / "scream").read_bytes(), 0o755),
        ("./celmusper/bin/tune-bridge", (bins_dir / "tune-bridge").read_bytes(), 0o755),
        ("./celmusper/lib/libfix_stream0_dsd.so", (bins_dir / "libfix_stream0_dsd.so").read_bytes(), 0o755),
        ("./usr/lib/alsa-lib/libasound_module_pcm_oaat.so", (bins_dir / "libasound_module_pcm_oaat.so").read_bytes(), 0o755),
        ("./usr/lib/alsa-lib/libasound_module_pcm_cmsp.so", (bins_dir / "libasound_module_pcm_cmsp.so").read_bytes(), 0o755),
        ("./celmusper/etc.default/oaat_driver.toml", (OVERLAY_DIR / "celmusper/etc.default/oaat_driver.toml").read_bytes(), 0o644),
        ("./celmusper/etc.default/cmsp_driver.toml", (OVERLAY_DIR / "celmusper/etc.default/cmsp_driver.toml").read_bytes(), 0o644),
        ("./etc/alsa/conf.d/99-oaat-cmsp.conf", (OVERLAY_DIR / "etc/alsa/conf.d/99-oaat-cmsp.conf").read_bytes(), 0o644),
        ("./etc/init.d/scream", (OVERLAY_DIR / "etc/init.d/scream").read_bytes(), 0o755),
        ("./etc/init.d/oaat", (OVERLAY_DIR / "etc/init.d/oaat").read_bytes(), 0o755),
        ("./celmusper/sbin/utils/rt_audio_tune.sh", (OVERLAY_DIR / "celmusper/sbin/utils/rt_audio_tune.sh").read_bytes(), 0o755),
        ("./celmusper/sbin/home/multiapp_ctl.sh", (OVERLAY_DIR / "celmusper/sbin/home/multiapp_ctl.sh").read_bytes(), 0o755),
        ("./celmusper/sbin/home/wired_mtu_ctl.sh", (OVERLAY_DIR / "celmusper/sbin/home/wired_mtu_ctl.sh").read_bytes(), 0o755),
        ("./celmusper/sbin/home/endpoint_extra_ctl.sh", (OVERLAY_DIR / "celmusper/sbin/home/endpoint_extra_ctl.sh").read_bytes(), 0o755),
        ("./celmusper/share/celmusper/vue6/assets/custom-multiapp.js", (OVERLAY_DIR / "celmusper/share/celmusper/vue6/assets/custom-multiapp.js").read_bytes(), 0o644),
        ("./celmusper/share/celmusper/vue6/assets/custom-multiapp.css", (OVERLAY_DIR / "celmusper/share/celmusper/vue6/assets/custom-multiapp.css").read_bytes(), 0o644),
    ]

    t0 = time.time()
    tmp_rootfs_xz = s26_dir / "_tmp_rootfs.tar.xz"
    stream_repack_rootfs(stock_rootfs_xz, tmp_rootfs_xz, replacements, additions, transforms)
    print(f"  Repacked in {time.time() - t0:.1f}s ({tmp_rootfs_xz.stat().st_size / (1024*1024):.1f} MB)")

    rootfs_xz_sha = sha512_file(tmp_rootfs_xz)
    manifest_bytes = f"{rootfs_xz_sha}  ./rootfs.tar.xz\n".encode("utf-8")
    rootfs_tar_gz = s26_dir / "rootfs.tar.gz"
    with tarfile.open(rootfs_tar_gz, "w:gz") as tg:
        tg.add(tmp_rootfs_xz, arcname="./rootfs.tar.xz")
        tg.addfile(make_tarinfo("./MANIFEST.sha512", manifest_bytes, 0o644), io.BytesIO(manifest_bytes))
    tmp_rootfs_xz.unlink()

    (s26_dir / "rootfs.tar.gz.sha512").write_text(f"{sha512_file(rootfs_tar_gz)}  rootfs.tar.gz\n", encoding="utf-8")

    install_tar_gz = s26_dir / "install.tar.gz"
    install_sh_bytes = patch_install_sh(stock_install_sh.read_bytes(), args.rootfs_build, args.build)
    with tarfile.open(install_tar_gz, "w:gz") as tg:
        tg.addfile(make_tarinfo("install.sh", install_sh_bytes, 0o755), io.BytesIO(install_sh_bytes))
    (s26_dir / "install.tar.gz.sha512").write_text(f"{sha512_file(install_tar_gz)}  install.tar.gz\n", encoding="utf-8")

    (s26_dir / "build").write_text(f"{args.build}\n", encoding="utf-8")
    (s26_dir / "version").write_text(f"{version_str}\n", encoding="utf-8")
    (s26_dir / "kernel_version").write_text("3\n", encoding="utf-8")
    (s26_dir / "musicapps_version").write_text("3\n", encoding="utf-8")

    features = [
        "• Fixed CelMusper Player Native DSD Direct playback on USB / I2S DACs",
        "• Built-in Roon Server virtual ALSA host drivers for remote OAAT and CMSP v2 endpoints + Web UI toggle for Uncompressed Raw PCM RAAT streaming",
        "• Added real-time core-affinity & IRQ isolation (Core 0 NIC vs dedicated audio core) for S26 OAAT & CelMusper Transport endpoints",
        "• Separate independent toggles for all 9 services (including Scream and OAAT with bit-perfect hw:0,0 default)",
        "• Bundled open-source Scream (ALSA) and OAAT (Tune Bridge v0.2.9) with inline Web UI configuration",
        "• Enabled Qobuz Connect in CelCast Settings",
        "• Live no-reboot Roon Server Disk <-> RAM switching",
        "• Direct access to service settings pages regardless of active app",
        "• Enabled services automatically persist and restart after reboot",
        "• Added Wired Ethernet MTU configuration under Network settings",
        "• Default Roon Bridge to Disk mode so updates survive reboots",
        "• Fixed OTA installer 30s CGI timeout on slow links / Windows Docker NAT and Static/DHCP switch starting stopped services",
        "• Easy rollback: check for updates from www.celaudio.com to restore official 6.0.0",
    ]
    note = f"{version_str}\n\n" + "\n".join(features) + "\n"
    for fname in ("releasenote", "releasenote_en", "releasenote_cn"):
        (s26_dir / fname).write_text(note, encoding="utf-8")

    print(f"=== Build complete: {s26_dir} ===")
    return 0


if __name__ == "__main__":
    sys.exit(main())
