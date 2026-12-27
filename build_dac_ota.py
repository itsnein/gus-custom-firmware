#!/usr/bin/env python3
"""
build_dac_ota.py — Clean-from-Source ARMv7 DAC 5.1.0 Custom OTA Firmware Builder
Supports R30, X30, R26II, X26III, DR70, and DR80 (all share identical official 5.1.0 rootfs).

Automatically downloads and SHA-512-verifies official stock 5.1.0 (build 2267),
unpacks rootfs.squashfs, applies documented text patches and compiled armv7hf
open-source endpoint binaries, repacks with mksquashfs (-comp gzip -b 131072 -all-root),
and outputs both firmware/GDAC (inner build 2266) and firmware/DR70 (inner build 999)
for 1-click official rollback across all 6 models.
"""

import argparse
import hashlib
import io
import os
import shutil
import subprocess
import sys
import tarfile
import tempfile
import time
import urllib.request
from pathlib import Path

ROOT_DIR = Path(__file__).resolve().parent
DEFAULT_STOCK_DIR = ROOT_DIR / "cache" / "stock_dac_2267"
DEFAULT_BINS_DIR = ROOT_DIR / "build" / "bins" / "dac"
OVERLAY_DIR = ROOT_DIR / "dac" / "overlay"

OFFICIAL_BASE = "http://www.celaudio.com/firmware/R30"
PINNED_STOCK_SHA512 = {
    "rootfs.tar.gz": "2b6881f02e1e8a9a168f602e46f7dd19bf39503ca49e2c27d24b05db4c1ea30791837cf0d7f824cba5edd420bd33e26d219819ce5f4927bb89a8b102393f33ce",
    "install.tar.gz": "b01fb71f630263d96db9d357b70047d00a3ea4e93c246db4d563f0e493e02abe607faaeb8ea82356a3df26d162b9f86bbe6904d0abd1bef9e737b7d7c1e3cc59",
}


def sha512_file(path: Path) -> str:
    h = hashlib.sha512()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def ensure_stock_files(stock_dir: Path) -> tuple[Path, Path]:
    """Ensure stock rootfs.squashfs and install.sh are present and SHA-512 verified."""
    stock_dir.mkdir(parents=True, exist_ok=True)

    ext_sq = stock_dir / "extracted" / "rootfs" / "rootfs.squashfs"
    ext_in = stock_dir / "extracted" / "install.sh"
    if ext_sq.is_file() and ext_in.is_file():
        return ext_sq, ext_in

    out_sq = stock_dir / "stock_rootfs.squashfs"
    out_in = stock_dir / "stock_install.sh"
    if out_sq.is_file() and out_in.is_file():
        return out_sq, out_in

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
                "Official firmware may have been updated upstream; supply cached stock 2267 via --stock-dir."
            )

    print("  Verified official stock 5.1.0 (build 2267) SHA-512 checksums.")
    with tarfile.open(stock_dir / "rootfs.tar.gz", "r:gz") as tg:
        for m in tg:
            if m.name.endswith("rootfs.squashfs"):
                with tg.extractfile(m) as src, out_sq.open("wb") as dst:
                    shutil.copyfileobj(src, dst)
                break
    with tarfile.open(stock_dir / "install.tar.gz", "r:gz") as tg:
        for m in tg:
            if m.name.endswith("install.sh"):
                with tg.extractfile(m) as src, out_in.open("wb") as dst:
                    shutil.copyfileobj(src, dst)
                break

    if not out_sq.is_file() or not out_in.is_file():
        raise RuntimeError("Failed to extract rootfs.squashfs or install.sh from stock archives")
    return out_sq, out_in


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


def patch_vue_index_js(path: Path) -> None:
    """Disable forced redirect to /cmt when CelMusper Transport is active (allow free navigation)."""
    text = path.read_text(encoding="utf-8")
    target = 'return"/cmt"===e.path?t():"/cmt"===a.path?t(!1):t({path:"/cmt",replace:!0})'
    if target not in text:
        raise RuntimeError("Could not locate /cmt router redirect guard in index-Ck-u88Ye.js")
    path.write_text(text.replace(target, "return t()", 1), encoding="utf-8")


def patch_index_html(path: Path, asset_ver: str) -> None:
    html = path.read_text(encoding="utf-8")
    entry_target = '<script type="module" crossorigin src="/assets/index-Ck-u88Ye.js"></script>'
    if entry_target not in html:
        raise RuntimeError("Could not locate index-Ck-u88Ye.js script tag in index.html")
    entry_replacement = (
        '    <script type="importmap">\n'
        '      {\n'
        '        "imports": {\n'
        f'          "/assets/index-Ck-u88Ye.js": "/assets/index-Ck-u88Ye.js?v={asset_ver}"\n'
        '        }\n'
        '      }\n'
        '    </script>\n'
        f'    <script type="module" crossorigin src="/assets/index-Ck-u88Ye.js?v={asset_ver}"></script>'
    )
    html = html.replace(entry_target, entry_replacement, 1)
    if "custom-r30.js" not in html:
        inject = (
            f'    <link rel="stylesheet" href="/assets/custom-r30.css?v={asset_ver}">\n'
            f'    <script defer src="/assets/custom-r30.js?v={asset_ver}"></script>\n'
            "  </head>"
        )
        if "</head>" not in html:
            raise RuntimeError("Could not locate </head> in index.html")
        html = html.replace("</head>", inject, 1)
    path.write_text(html, encoding="utf-8")


def patch_celmusperos_conf(path: Path) -> None:
    text = path.read_text(encoding="utf-8")
    # Allwinner T113 sunxi_gmac v2.5.12 silently drops 2 bytes at offset 2042 on
    # incoming Ethernet frames > 2042 B (IP MTU > 2028); safe default is 1500.
    text = text.replace("wired_mtu=4096", "wired_mtu=1500", 1)
    anchor = "hqplayer_naa=1"
    if anchor in text and "scream=" not in text:
        text = text.replace(
            anchor,
            anchor + "\n\n# Scream ALSA receiver (0=off, 1=on)\nscream=0\n\n# OAAT / Tune Bridge endpoint (0=off, 1=on)\noaat=0",
            1,
        )
    path.write_text(text, encoding="utf-8")


def patch_wired_mtu_sh(path: Path) -> None:
    """Clamp boot-time wired_mtu > 1500 on Allwinner T113 sunxi_gmac to prevent >2042B RX DMA corruption."""
    if not path.is_file():
        return
    text = path.read_text(encoding="utf-8")
    anchor = '    if [ "$original" = "$target" ]; then'
    if anchor not in text:
        raise RuntimeError(f"Could not locate MTU comparison anchor in {path}")
    clamp = (
        '    if [ "$target" -gt 1500 ]; then\n'
        '        logger -p user.warning -t wired_mtu "$iface clamping wired_mtu=$target to 1500 (sunxi_gmac corrupts RX frames > 2042B)"\n'
        '        target=1500\n'
        '    fi\n'
        + anchor
    )
    path.write_text(text.replace(anchor, clamp, 1), encoding="utf-8")


def patch_celcast_conf(path: Path) -> None:
    text = path.read_text(encoding="utf-8")
    path.write_text(text.replace("disable_softvol = false", "disable_softvol = true", 1), encoding="utf-8")


def patch_celcast_volume_mode_set(path: Path) -> None:
    text = path.read_text(encoding="utf-8")
    text = text.replace(
        "cel_restart celcast >/dev/null 2>&1",
        "if cel_is_active celcast; then cel_restart celcast >/dev/null 2>&1; fi",
        1,
    )
    path.write_text(text, encoding="utf-8")


def patch_celcast_switch(path: Path) -> None:
    """Allow CelCast to toggle independently without stopping Squeezelite or CelMusper Transport."""
    text = path.read_text(encoding="utf-8")
    old_stop = (
        "    if [ -f /run/squeezelite_active ] || cel_is_active squeezelite; then\n"
        "        cel_stop squeezelite >&2 || reply false 'LMS 接收端停止失败'\n"
        "    fi\n"
        "    rm -f /run/squeezelite_active\n"
        "    /celmusper/sbin/utils/transport_stop.sh >&2 || reply false 'CMT 停止失败'\n"
    )
    old_cmt = (
        'if [ "$enabled" = 1 ] && [ "$mode" = 1 ]; then\n'
        "    set_cmt_mode 0 || restore_cmt_on_failure 'CMT 停用配置保存失败'\n"
        "fi\n"
    )
    path.write_text(text.replace(old_stop, "", 1).replace(old_cmt, "", 1), encoding="utf-8")


def patch_staticnetwork_switch(path: Path) -> None:
    text = path.read_text(encoding="utf-8")

    static_dns_1_old = '            echo "nameserver ${dns}" > /etc/resolv.conf'
    static_dns_1_new = '            echo "nameserver ${dns} # ${iface}" > /etc/resolv.conf'
    if static_dns_1_old not in text:
        raise RuntimeError(f"Could not locate apply_hot_static resolv.conf write in {path}")
    text = text.replace(static_dns_1_old, static_dns_1_new, 1)

    static_dns_2_old = '            echo "nameserver ${DNS}" > /etc/resolv.conf'
    static_dns_2_new = '            echo "nameserver ${DNS} # ${NET_IFACE}" > /etc/resolv.conf'
    if static_dns_2_old not in text:
        raise RuntimeError(f"Could not locate sysv static resolv.conf write in {path}")
    text = text.replace(static_dns_2_old, static_dns_2_new, 1)

    dhcp_clear_old = "            rm -f /run/net_ready\n"
    dhcp_clear_new = "            rm -f /run/net_ready\n            : > /etc/resolv.conf\n"
    if dhcp_clear_old not in text:
        raise RuntimeError(f"Could not locate apply_hot_dhcp net_ready reset in {path}")
    text = text.replace(dhcp_clear_old, dhcp_clear_new, 1)

    old_1 = (
        "            cel_stop minidlna >/dev/null 2>&1\n"
        "            sleep 1\n"
        "            cel_start minidlna >/dev/null 2>&1\n"
        "            cel_restart celcast >/dev/null 2>&1"
    )
    new_1 = (
        "            if cel_is_active minidlna; then cel_stop minidlna >/dev/null 2>&1; sleep 1; cel_start minidlna >/dev/null 2>&1; fi\n"
        "            if cel_is_active celcast; then cel_restart celcast >/dev/null 2>&1; fi"
    )
    old_2 = (
        "                cel_stop minidlna >/dev/null 2>&1\n"
        "                sleep 1\n"
        "                cel_start minidlna >/dev/null 2>&1\n"
        "                cel_restart celcast >/dev/null 2>&1"
    )
    new_2 = (
        "                if cel_is_active minidlna; then cel_stop minidlna >/dev/null 2>&1; sleep 1; cel_start minidlna >/dev/null 2>&1; fi\n"
        "                if cel_is_active celcast; then cel_restart celcast >/dev/null 2>&1; fi"
    )
    path.write_text(text.replace(old_1, new_1, 1).replace(old_2, new_2, 1), encoding="utf-8")


def patch_staticnetwork_set(path: Path) -> None:
    """Apply updated DNS (and changed IP/gateway) immediately when Static Network is already active."""
    text = path.read_text(encoding="utf-8")
    anchor = 'set_celmusperos_value "dns" "${DNS}"'
    if anchor not in text:
        raise RuntimeError(f"Could not locate dns save anchor in {path}")
    inject = (
        anchor
        + "\n\n"
        + "# If Static Network is already active, apply updated DNS (and changed IP/gateway) live\n"
        + "if [ -f /celmusper/sbin/utils/network_state.sh ]; then\n"
        + "    . /celmusper/sbin/utils/network_state.sh\n"
        + "    _st_if=$(net_state_ifaces 2>/dev/null | head -1)\n"
        + '    if [ -n "$_st_if" ] && [ "$(net_state_get "$_st_if" 2>/dev/null)" = "static" ]; then\n'
        + '        echo "nameserver ${DNS} # ${_st_if}" > /etc/resolv.conf\n'
        + "        cat > /etc/network/interfaces <<EOF2\n"
        + "auto lo\n"
        + "iface lo inet loopback\n\n"
        + "auto ${_st_if}\n"
        + "iface ${_st_if} inet static\n"
        + "  address ${IP_ADDRESS}\n"
        + "  netmask ${SUBNET_MASK:-255.255.255.0}\n"
        + "  gateway ${GATEWAY}\n"
        + "  pre-up /etc/network/nfs_check\n"
        + "EOF2\n"
        + "        _cur_cidr=$(ip -4 -o addr show dev \"$_st_if\" scope global 2>/dev/null | awk '{print $4; exit}')\n"
        + "        _cur_gw=$(ip -4 route show default dev \"$_st_if\" 2>/dev/null | awk '{print $3; exit}')\n"
        + '        if [ "$_cur_cidr" != "${IP_ADDRESS}/${NETMASK:-24}" ] || [ "$_cur_gw" != "${GATEWAY}" ]; then\n'
        + "            (\n"
        + "                (\n"
        + "                    exec </dev/null >/dev/null 2>&1\n"
        + "                    sleep 1\n"
        + '                    ip addr flush dev "$_st_if"\n'
        + '                    ip addr add "${IP_ADDRESS}/${NETMASK:-24}" dev "$_st_if"\n'
        + '                    ip link set "$_st_if" up\n'
        + '                    ip route replace default via "${GATEWAY}" dev "$_st_if"\n'
        + "                ) &\n"
        + "            ) &\n"
        + "        fi\n"
        + "    fi\n"
        + "fi"
    )
    path.write_text(text.replace(anchor, inject, 1), encoding="utf-8")


def patch_roonbridge_init(path: Path) -> None:
    text = path.read_text(encoding="utf-8")
    if "DOTNET_GCHeapHardLimit" not in text:
        anchor = 'export ROON_ID_DIR="/musicapps/RoonData"'
        if anchor not in text:
            raise RuntimeError(f"Could not locate ROON_ID_DIR anchor in {path}")
        env_block = (
            anchor
            + "\nexport DOTNET_SYSTEM_GLOBALIZATION_INVARIANT=1"
            + "\n# Cap .NET 8 & glibc heap footprint for 256MB ARMv7 DAC boards (231MB usable RAM, 0 swap):"
            + "\nexport DOTNET_EnableWriteXorExecute=0"
            + "\nexport DOTNET_gcServer=0"
            + "\nexport DOTNET_GCHeapCount=1"
            + "\nexport DOTNET_GCConserveMemory=9"
            + "\nexport DOTNET_GCHeapHardLimit=2000000"
            + "\nexport DOTNET_TieredPGO=0"
            + "\nexport MALLOC_ARENA_MAX=1"
            + "\nexport MALLOC_MMAP_THRESHOLD_=65536"
            + "\nexport MALLOC_TRIM_THRESHOLD_=65536"
        )
        if "export DOTNET_SYSTEM_GLOBALIZATION_INVARIANT=1" in text:
            text = text.replace(anchor + "\nexport DOTNET_SYSTEM_GLOBALIZATION_INVARIANT=1", env_block, 1)
        else:
            text = text.replace(anchor, env_block, 1)

    launch_target = '    nohup "$DAEMON_EXECUTABLE" $DAEMON_OPTIONS >>"$LOGFILE" 2>&1 &'
    if "libraat_memfix.so" not in text:
        if launch_target not in text:
            raise RuntimeError(f"Could not locate DAEMON_EXECUTABLE launch line in {path}")
        launch_replacement = (
            '    _RB_MODE="memfix"\n'
            '    _RB_BLOCK_TEL="0"\n'
            '    if [ -f "/musicapps/celmusper/etc/roonbridge.conf" ]; then\n'
            '        _m=$(sed -n \'s/^[[:space:]]*mode[[:space:]]*=[[:space:]]*\\([a-z0-9_]*\\)[[:space:]]*$/\\1/p\' /musicapps/celmusper/etc/roonbridge.conf | tail -n 1)\n'
            '        [ -n "$_m" ] && _RB_MODE="$_m"\n'
            '        _bt=$(sed -n \'s/^[[:space:]]*block_telemetry[[:space:]]*=[[:space:]]*\\([01]\\)[[:space:]]*$/\\1/p\' /musicapps/celmusper/etc/roonbridge.conf | tail -n 1)\n'
            '        [ -n "$_bt" ] && _RB_BLOCK_TEL="$_bt"\n'
            "    fi\n"
            '    _RB_EXTRA_OPTS=""\n'
            '    if [ "$_RB_BLOCK_TEL" = "1" ]; then\n'
            '        _RB_EXTRA_OPTS="-nopush=1 -devicemapserver=http://127.0.0.1:1/"\n'
            "    fi\n"
            '    if [ "$_RB_MODE" = "memfix_raw_pcm" ] && [ -f "/celmusper/lib/libraat_memfix.so" ]; then\n'
            '        RAAT_DISABLE_WIRE_FLAC=1 LD_PRELOAD="/celmusper/lib/libraat_memfix.so" nohup "$DAEMON_EXECUTABLE" $DAEMON_OPTIONS $_RB_EXTRA_OPTS >>"$LOGFILE" 2>&1 &\n'
            '    elif [ "$_RB_MODE" != "stock" ] && [ -f "/celmusper/lib/libraat_memfix.so" ]; then\n'
            '        LD_PRELOAD="/celmusper/lib/libraat_memfix.so" nohup "$DAEMON_EXECUTABLE" $DAEMON_OPTIONS $_RB_EXTRA_OPTS >>"$LOGFILE" 2>&1 &\n'
            "    else\n"
            '        nohup "$DAEMON_EXECUTABLE" $DAEMON_OPTIONS $_RB_EXTRA_OPTS >>"$LOGFILE" 2>&1 &\n'
            "    fi"
        )
        text = text.replace(launch_target, launch_replacement, 1)

    path.write_text(text, encoding="utf-8")


def patch_musicapps_all_start(path: Path) -> None:
    text = path.read_text(encoding="utf-8")
    text = text.replace(
        "    1) exec /celmusper/sbin/utils/transport_start.sh >&2 ;;",
        "    1) ;; # CMT started independently below",
        1,
    )
    anchor = 'echo "Music applications restoration completed" >&2'
    if anchor not in text:
        raise RuntimeError("Could not locate completion anchor in musicapps_all_start.sh")
    inject = (
        "# ========== CelMusper Transport (independent) ==========\n"
        'CMT=$(get_celmusperos_value "cmt")\n'
        'if [ "$CMT" = "1" ]; then\n'
        "    cel_start cmt\n"
        '    echo "  - CelMusper Transport started" >&2\n'
        "fi\n\n"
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
        "# ========== Squeezelite (LMS / Lyrion) ==========\n"
        'SQUEEZELITE=$(get_celmusperos_value "squeezelite")\n'
        'if [ "$SQUEEZELITE" = "1" ]; then\n'
        "    cel_start squeezelite\n"
        '    echo "  - Squeezelite started" >&2\n'
        "fi\n\n"
        + anchor
    )
    path.write_text(text.replace(anchor, inject, 1), encoding="utf-8")


def patch_install_sh(raw: bytes, rootfs_build: str, ota_build: str) -> bytes:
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
            raise RuntimeError("Could not locate install.sh completed log line")
        text = text.replace(anchor, inject, 1)

    return text.encode("utf-8")


def copy_with_mode(src: Path, dst: Path, mode: int) -> None:
    dst.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(src, dst)
    os.chmod(dst, mode)


def build_variant(
    target_dir: Path,
    stock_squashfs: Path,
    stock_install_sh: Path,
    bins_dir: Path,
    ota_build: str,
    rootfs_build: str,
    version_str: str,
    unsquashfs: str,
    mksquashfs: str,
) -> None:
    target_dir.mkdir(parents=True, exist_ok=True)
    print(f"=== Building {target_dir.name} (OTA={ota_build}, inner={rootfs_build}) ===")

    t0 = time.time()
    with tempfile.TemporaryDirectory(prefix="dac_fw_") as tmp_str:
        work = Path(tmp_str) / "squashfs-root"
        print("  1. Unpacking stock rootfs.squashfs...")
        subprocess.run([unsquashfs, "-no-xattrs", "-d", str(work), str(stock_squashfs)], check=True, stdout=subprocess.DEVNULL)

        print("  2. Applying text patches & overlays...")
        (work / "celmusper/etc.default/build").write_text(f"{rootfs_build}\n", encoding="utf-8")
        (work / "celmusper/etc.default/version").write_text(f"{version_str}\n", encoding="utf-8")

        asset_hash = hashlib.sha256(
            (OVERLAY_DIR / "celmusper/www/assets/custom-r30.js").read_bytes()
            + (OVERLAY_DIR / "celmusper/www/assets/custom-r30.css").read_bytes()
        ).hexdigest()[:8]
        patch_index_html(work / "celmusper/www/index.html", f"{ota_build}-{asset_hash}")
        patch_vue_index_js(work / "celmusper/www/assets/index-Ck-u88Ye.js")
        patch_celmusperos_conf(work / "celmusper/etc.default/celmusperos.conf")
        patch_wired_mtu_sh(work / "celmusper/sbin/utils/wired_mtu.sh")
        patch_celcast_conf(work / "celmusper/etc.default/celcast.conf")
        patch_celcast_volume_mode_set(work / "celmusper/sbin/musicapps/celcast_volume_mode_set.sh")
        patch_celcast_switch(work / "celmusper/sbin/home/celcast_switch.sh")
        patch_staticnetwork_switch(work / "celmusper/sbin/home/staticnetwork_switch.sh")
        patch_staticnetwork_set(work / "celmusper/sbin/system/staticnetwork_set.sh")
        patch_roonbridge_init(work / "etc/init.d/roonbridge")
        default_rb_init = work / "celmusper/etc.default/init.d/roonbridge"
        if default_rb_init.is_file() and not default_rb_init.is_symlink():
            patch_roonbridge_init(default_rb_init)
        patch_musicapps_all_start(work / "celmusper/sbin/utils/musicapps_all_start.sh")

        for bin_name in ("scream", "tune-bridge", "squeezelite"):
            copy_with_mode(bins_dir / bin_name, work / "celmusper/bin" / bin_name, 0o755)
        copy_with_mode(bins_dir / "libraat_memfix.so", work / "celmusper/lib/libraat_memfix.so", 0o755)

        overlay_files = [
            ("etc/init.d/scream", 0o755),
            ("etc/init.d/oaat", 0o755),
            ("etc/init.d/squeezelite", 0o755),
            ("etc/init.d/cmt", 0o755),
            ("celmusper/sbin/utils/rt_audio_tune.sh", 0o755),
            ("celmusper/sbin/home/multiapp_ctl.sh", 0o755),
            ("celmusper/sbin/home/wired_mtu_ctl.sh", 0o755),
            ("celmusper/sbin/home/endpoint_extra_ctl.sh", 0o755),
            ("celmusper/www/assets/custom-r30.js", 0o644),
            ("celmusper/www/assets/custom-r30.css", 0o644),
        ]
        for rel, mode in overlay_files:
            copy_with_mode(OVERLAY_DIR / rel, work / rel, mode)

        busybox = work / "bin/busybox"
        if busybox.is_file():
            os.chmod(busybox, 0o4755)

        tmp_squashfs = target_dir / "_tmp_rootfs.squashfs"
        print("  3. Repacking rootfs.squashfs (gzip, 128K blocks, root:root)...")
        subprocess.run(
            [
                mksquashfs,
                str(work),
                str(tmp_squashfs),
                "-comp", "gzip",
                "-b", "131072",
                "-all-root",
                "-noappend",
                "-no-xattrs",
            ],
            check=True,
            stdout=subprocess.DEVNULL,
        )

    print(f"  Repacked in {time.time() - t0:.1f}s ({tmp_squashfs.stat().st_size / (1024*1024):.1f} MB)")

    sq_sha = sha512_file(tmp_squashfs)
    manifest_bytes = f"{sq_sha}  ./rootfs.squashfs\n".encode("utf-8")
    rootfs_tar_gz = target_dir / "rootfs.tar.gz"
    with tarfile.open(rootfs_tar_gz, "w:gz") as tg:
        tg.add(tmp_squashfs, arcname="./rootfs.squashfs")
        tg.addfile(make_tarinfo("./MANIFEST.sha512", manifest_bytes, 0o644), io.BytesIO(manifest_bytes))
    tmp_squashfs.unlink()

    (target_dir / "rootfs.tar.gz.sha512").write_text(f"{sha512_file(rootfs_tar_gz)}  rootfs.tar.gz\n", encoding="utf-8")

    install_tar_gz = target_dir / "install.tar.gz"
    install_sh_bytes = patch_install_sh(stock_install_sh.read_bytes(), rootfs_build, ota_build)
    with tarfile.open(install_tar_gz, "w:gz") as tg:
        tg.addfile(make_tarinfo("install.sh", install_sh_bytes, 0o755), io.BytesIO(install_sh_bytes))
    (target_dir / "install.tar.gz.sha512").write_text(f"{sha512_file(install_tar_gz)}  install.tar.gz\n", encoding="utf-8")

    (target_dir / "build").write_text(f"{ota_build}\n", encoding="utf-8")
    (target_dir / "version").write_text(f"{version_str}\n", encoding="utf-8")
    (target_dir / "kernel_version").write_text("2\n", encoding="utf-8")
    (target_dir / "musicapps_version").write_text("2\n", encoding="utf-8")

    features = [
        "• Added opt-in Roon Bridge Telemetry & Remote-Push Privacy toggle (-nopush=1, disable DeviceMap) under Roon Bridge settings with live verification badge",
        "• Added Scream, OAAT (Tune Bridge: 32-bit / 768 kHz PCM + Native DSD, bit-perfect hw:0,0 default), and Squeezelite endpoints with Web UI settings",
        "• Added real-time dual-core audio & IRQ isolation (Core 0 Ethernet vs dedicated audio core USB/I2S + ALSA MMAP / mlockall / SCHED_FIFO 85 for OAAT & CelMusper Transport)",
        "• CelMusper Transport now works as a normal independent toggle without forced page redirect",
        "• Fixed Roon Bridge 2.x startup and RAATServer memory exhaustion with selectable Web UI mode (Memory Fix / Uncompressed Raw PCM / Stock)",
        "• Added CelCast Streaming Volume Mode setting (default: Fixed / Bit-Perfect + DSD)",
        "• Added Wired Ethernet MTU setting under System Settings -> Network (safely capped at 1500 on Allwinner sunxi_gmac, clamping stock 4096 on boot to prevent silent >2042B RX DMA corruption)",
        "• Fixed Static/DHCP DNS bug (clears stale static /etc/resolv.conf on switch to DHCP and applies edited DNS live when Static mode is already active)",
        "• Fixed OTA installer 30s CGI timeout on slow links / Windows Docker NAT and Static/DHCP switch starting stopped services",
        "• Easy rollback: check for updates from www.celaudio.com to restore official 5.1.0",
    ]
    note = f"{version_str}\n\n" + "\n".join(features) + "\n"
    for fname in ("releasenote", "releasenote_en", "releasenote_cn"):
        (target_dir / fname).write_text(note, encoding="utf-8")


def main() -> int:
    parser = argparse.ArgumentParser(description="Build custom ARMv7 DAC 5.1.0 OTA firmware from source")
    parser.add_argument("--build", default="2272", help="OTA server build number (default: 2272)")
    parser.add_argument("--variant", choices=["both", "gdac", "dr70"], default="both", help="Which OTA variants to build (default: both)")
    parser.add_argument("--version", default="", help="Display version string")
    parser.add_argument("--stock-dir", default=str(DEFAULT_STOCK_DIR), help="Stock OTA cache directory")
    parser.add_argument("--bins-dir", default=str(DEFAULT_BINS_DIR), help="Compiled armv7hf binaries directory")
    parser.add_argument("--output", default="", help="Output directory (default: dist/dac-custom-build<build>)")
    args = parser.parse_args()

    unsquashfs = shutil.which("unsquashfs")
    mksquashfs = shutil.which("mksquashfs")
    if not unsquashfs or not mksquashfs:
        print("ERROR: unsquashfs and mksquashfs (squashfs-tools) are required. Run via ./build.sh dac (uses Docker automatically).", file=sys.stderr)
        return 1

    bins_dir = Path(args.bins_dir)
    for req_bin in ("scream", "tune-bridge", "squeezelite", "libraat_memfix.so"):
        if not (bins_dir / req_bin).is_file():
            print(f"ERROR: Missing compiled binary {bins_dir / req_bin}. Run ./build_binaries.sh dac first.", file=sys.stderr)
            return 1

    version_str = args.version or f"CelMusperOS@G 5.1.0-custom-public (build {args.build})"
    stock_sq, stock_in = ensure_stock_files(Path(args.stock_dir))
    out_root = Path(args.output) if args.output else (ROOT_DIR / "dist" / f"dac-custom-build{args.build}")

    if args.variant in ("both", "gdac"):
        build_variant(out_root / "firmware" / "GDAC", stock_sq, stock_in, bins_dir, args.build, "2266", version_str, unsquashfs, mksquashfs)
    if args.variant in ("both", "dr70"):
        build_variant(out_root / "firmware" / "DR70", stock_sq, stock_in, bins_dir, args.build, "999", version_str, unsquashfs, mksquashfs)

    print(f"=== DAC Build complete: {out_root / 'firmware'} ===")
    return 0


if __name__ == "__main__":
    sys.exit(main())
