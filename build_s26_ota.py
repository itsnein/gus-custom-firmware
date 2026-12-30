#!/usr/bin/env python3
"""
build_s26_ota.py — Clean-from-Source S26 6.0.2 Custom OTA Firmware Builder

Automatically downloads and SHA-512-verifies the official stock 6.0.2 (build 2282)
OTA package (unless already cached in --stock-dir), stream-repacks rootfs.tar.xz
in memory (preserving 100% of original Linux UIDs, GIDs, permissions, symlinks,
hardlinks, and device nodes), and outputs a ready-to-serve custom OTA package
with 1-click official rollback (inner build 2281 < stock 2282).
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
DEFAULT_STOCK_DIR = ROOT_DIR / "cache" / "stock_s26_2282"
DEFAULT_BINS_DIR = ROOT_DIR / "build" / "bins" / "s26"
OVERLAY_DIR = ROOT_DIR / "s26" / "overlay"

OFFICIAL_BASE = "http://www.celaudio.com/firmware/S26"
PINNED_STOCK_SHA512 = {
    "rootfs.tar.gz": "4cb6ea13b0ae9322232d86f983a8d8b859c6a7f4c1064c8fb1fc5934085bde0f968bc14114b12198e58ef42f002a46fa68819095433fc660eeb798bdcb2e0e78",
    "install.tar.gz": "1fe32f004228ea433c75e9a2f0d1d837ed751ace1b9f454f2c82403303389e97eb2289144cf2fc423cc7b8e50c09db87e8a908a758a4dbddbd13fe87f68d72f4",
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
                "Official firmware may have been updated upstream; supply cached stock 2282 via --stock-dir."
            )

    print("  Verified official stock 6.0.2 (build 2282) SHA-512 checksums.")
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


def patch_index_html(raw: bytes, asset_ver: str) -> bytes:
    html = raw.decode("utf-8")
    entry_target = '<script type="module" crossorigin src="/assets/index-DemzIvNT.js"></script>'
    if entry_target not in html:
        raise RuntimeError("Could not locate index-DemzIvNT.js script tag in vue6/index.html")
    entry_replacement = (
        '    <script type="importmap">\n'
        '      {\n'
        '        "imports": {\n'
        f'          "/assets/index-DemzIvNT.js": "/assets/index-DemzIvNT.js?v={asset_ver}",\n'
        f'          "/assets/AppSettings-Bc26p0Jy.js": "/assets/AppSettings-Bc26p0Jy.js?v={asset_ver}"\n'
        '        }\n'
        '      }\n'
        '    </script>\n'
        f'    <script type="module" crossorigin src="/assets/index-DemzIvNT.js?v={asset_ver}"></script>'
    )
    html = html.replace(entry_target, entry_replacement, 1)
    if "custom-multiapp.js" not in html:
        inject = (
            f'    <link rel="stylesheet" href="/assets/custom-multiapp.css?v={asset_ver}">\n'
            f'    <script defer src="/assets/custom-multiapp.js?v={asset_ver}"></script>\n'
            "  </head>"
        )
        if "</head>" not in html:
            raise RuntimeError("Could not locate </head> in vue6/index.html")
        html = html.replace("</head>", inject, 1)
    return html.encode("utf-8")


def patch_vue_index_js(raw: bytes, asset_ver: str) -> bytes:
    """Allow opening /celmusperos/apps/* (including /celmusperos/apps/tune) and /player/*
    regardless of alsaOwner, and cache-bust AppSettings."""
    text = raw.decode("utf-8")
    route_target = 'path:"apps/:app(celmusper|celcast|roon)"'
    if route_target not in text:
        raise RuntimeError("Could not locate CelmusperosAppSettings route in vue6 index.js")
    text = text.replace(route_target, 'path:"apps/:app(celmusper|celcast|roon|tune)"', 1)
    target = '"CelmusperosAppSettings"===e.name&&e.params.app!==a.alsaOwner'
    if target not in text:
        raise RuntimeError("Could not locate CelmusperosAppSettings guard in vue6 index.js")
    text = text.replace(target, "false", 1)
    lock_target = 'a.isLocked&&e.path.startsWith("/player")'
    if lock_target in text:
        text = text.replace(lock_target, "false", 1)
    app_settings_target = '"./AppSettings-Bc26p0Jy.js"'
    if app_settings_target not in text:
        raise RuntimeError("Could not locate AppSettings-Bc26p0Jy.js import in vue6 index.js")
    text = text.replace(
        app_settings_target,
        f'"./AppSettings-Bc26p0Jy.js?v={asset_ver}"',
        1,
    )
    return text.encode("utf-8")


def patch_vue_appsettings_js(raw: bytes) -> bytes:
    """Allow AppSettings to render regardless of alsaOwner and host dedicated /celmusperos/apps/tune."""
    text = raw.decode("utf-8")
    target = "h=s(()=>b.alsaOwner===A.value)"
    if target not in text:
        raise RuntimeError("Could not locate alsaOwner guard in AppSettings.js")
    text = text.replace(target, "h=s(()=>!0)", 1)

    mount_target = '"CelmusperosAppSettings"!==g.name||"celmusper"===A.value||S.error||_.value||await k.replace("/celmusperos")'
    if mount_target not in text:
        raise RuntimeError("Could not locate AppSettings mount redirect guard in AppSettings.js")
    text = text.replace(
        mount_target,
        '"CelmusperosAppSettings"!==g.name||"celmusper"===A.value||"tune"===A.value||S.error||_.value||await k.replace("/celmusperos")',
        1,
    )

    render_target = '"celmusper"===A.value?(l(),m(n,{key:0})):(l(),o("div",y,['
    if render_target not in text:
        raise RuntimeError("Could not locate AppSettings render branch in AppSettings.js")
    text = text.replace(
        render_target,
        '"celmusper"===A.value?(l(),m(n,{key:0})):"tune"===A.value?(l(),o("div",y,[])):(l(),o("div",y,[',
        1,
    )
    return text.encode("utf-8")


def patch_celmusperos_conf_default(raw: bytes) -> bytes:
    """Default Roon Bridge to Disk mode and add Tune Server, Scream, OAAT, Roon-driver & privacy toggles."""
    text = raw.decode("utf-8")
    text = text.replace("roon_bridge_position=1", "roon_bridge_position=0", 1)
    anchor = "hqplayer_naa=1"
    if anchor in text and "scream=" not in text:
        text = text.replace(
            anchor,
            anchor
            + "\n\n# Tune Server native music server (0=off, 1=on; position: 0=Disk, 1=RAM /tmp)\ntune_server=0\ntune_server_position=0"
            + "\n\n# Scream ALSA receiver (0=off, 1=on)\nscream=0"
            + "\n\n# OAAT / Tune Bridge endpoint (0=off, 1=on)\noaat=0"
            + "\n\n# Virtual ALSA host drivers loaded with Roon Server (0=off, 1=on)\nroon_oaat_driver=1\nroon_oaat_fec=0\nroon_oaat_max_bits=32\nroon_cmsp_driver=1"
            + "\n\n# RAAT wire FLAC compression for remote endpoints (1=FLAC default, 0=Uncompressed Raw PCM)\nroon_raat_flac=1"
            + "\n\n# Block Roon telemetry, DeviceMap, Sentry & remote push backchannel (0=stock, 1=blocked)\nroon_block_telemetry=0",
            1,
        )
    return text.encode("utf-8")


def patch_musicapps_all_start(raw: bytes) -> bytes:
    """Reconcile any stock single-owner service restored by celmusper 6.0.1 endpoint_restore
    against celmusperos.conf, and auto-start Tune Server, Scream, and OAAT on boot if enabled."""
    text = raw.decode("utf-8")

    pre_anchor = "# ========== Roon Bridge =========="
    if pre_anchor not in text:
        raise RuntimeError("Could not locate Roon Bridge anchor in musicapps_all_start.sh")
    reconcile = (
        "# ========== Reconcile 6.0.1 boot endpoint_restore against celmusperos.conf ==========\n"
        'if [ "$(get_celmusperos_value "celcast")" = "0" ] && cel_is_active celcast; then\n'
        "    cel_stop celcast\n"
        '    echo "  - CelCast stopped (disabled in celmusperos.conf)" >&2\n'
        "fi\n"
        '_rs_cfg=$(get_celmusperos_value "roon_server")\n'
        '_rs_pos=$(get_celmusperos_value "roon_server_position")\n'
        'if [ "$_rs_cfg" = "0" ]; then\n'
        "    cel_is_active roonserver && cel_stop roonserver\n"
        "    cel_is_active roonserverram && cel_stop roonserverram\n"
        'elif [ "$_rs_cfg" = "1" ]; then\n'
        '    if [ "$_rs_pos" = "1" ]; then\n'
        "        cel_is_active roonserver && cel_stop roonserver\n"
        "    else\n"
        "        cel_is_active roonserverram && cel_stop roonserverram\n"
        "    fi\n"
        "fi\n"
        "unset _rs_cfg _rs_pos\n"
        'if [ "$(get_celmusperos_value "roon_bridge")" = "0" ] && cel_is_active roonbridge; then\n'
        "    cel_stop roonbridge\n"
        "fi\n"
        'if [ "$(get_celmusperos_value "upnp_server")" = "0" ] && cel_is_active minidlna; then\n'
        "    cel_stop minidlna\n"
        "fi\n"
        'if [ "$(get_celmusperos_value "hqplayer_naa")" = "0" ] && cel_is_active networkaudio; then\n'
        "    cel_stop networkaudio\n"
        "fi\n\n"
        + pre_anchor
    )
    text = text.replace(pre_anchor, reconcile, 1)

    anchor = 'echo "Music applications restoration completed" >&2'
    if anchor not in text:
        raise RuntimeError("Could not locate completion anchor in musicapps_all_start.sh")
    inject = (
        "# ========== Tune Server (native Rust server) ==========\n"
        'TUNE_SERVER=$(get_celmusperos_value "tune_server")\n'
        'if [ "$TUNE_SERVER" = "1" ] && [ -x "/musicapps/TuneServer/tune-server" ]; then\n'
        "    cel_start tuneserver\n"
        '    echo "  - Tune Server started" >&2\n'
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
        + anchor
    )
    return text.replace(anchor, inject, 1).encode("utf-8")


def patch_celmusper_stop(raw: bytes) -> bytes:
    """Ensure Tune Server (SQLite WAL flush), Scream, and OAAT stop cleanly on shutdown/reboot."""
    text = raw.decode("utf-8")
    anchor = "cel_stop minidlna"
    if anchor not in text:
        raise RuntimeError("Could not locate cel_stop minidlna anchor in celmusper_stop.sh")
    inject = (
        anchor
        + "\ncel_stop tuneserver"
        + "\ncel_stop scream"
        + "\ncel_stop oaat"
    )
    return text.replace(anchor, inject, 1).encode("utf-8")


def patch_staticnetwork_switch(raw: bytes) -> bytes:
    """Fix remaining stock Static/DHCP switch bugs (stock 6.0.1 fixed celcast, not minidlna or DNS):
    1. Only restart minidlna on IP change if it was actually running.
    2. Tag static nameserver with '# <iface>' and clear /etc/resolv.conf when switching
       back to DHCP so stale static DNS entries never stay pinned at line 1 until reboot."""
    text = raw.decode("utf-8")

    static_dns_old = '            echo "nameserver ${dns}" > /etc/resolv.conf'
    static_dns_new = '            echo "nameserver ${dns} # ${iface}" > /etc/resolv.conf'
    if static_dns_old not in text:
        raise RuntimeError("Could not locate static resolv.conf write in S26 staticnetwork_switch.sh")
    text = text.replace(static_dns_old, static_dns_new, 1)

    dhcp_clear_old = "            rm -f /run/net_ready\n            net_state_set \"$iface\" dhcp || exit 1"
    dhcp_clear_new = "            rm -f /run/net_ready\n            : > /etc/resolv.conf\n            net_state_set \"$iface\" dhcp || exit 1"
    if dhcp_clear_old not in text:
        raise RuntimeError("Could not locate DHCP reset block in S26 staticnetwork_switch.sh")
    text = text.replace(dhcp_clear_old, dhcp_clear_new, 1)

    old_block_1 = (
        "            cel_stop minidlna >/dev/null 2>&1\n"
        "            sleep 1\n"
        "            cel_start minidlna >/dev/null 2>&1"
    )
    new_block_1 = (
        "            if cel_is_active minidlna; then cel_stop minidlna >/dev/null 2>&1; sleep 1; cel_start minidlna >/dev/null 2>&1; fi"
    )
    old_block_2 = (
        "                cel_stop minidlna >/dev/null 2>&1\n"
        "                sleep 1\n"
        "                cel_start minidlna >/dev/null 2>&1"
    )
    new_block_2 = (
        "                if cel_is_active minidlna; then cel_stop minidlna >/dev/null 2>&1; sleep 1; cel_start minidlna >/dev/null 2>&1; fi"
    )
    if old_block_1 not in text or old_block_2 not in text:
        raise RuntimeError("Could not locate minidlna restart blocks in S26 staticnetwork_switch.sh")
    return text.replace(old_block_1, new_block_1, 1).replace(old_block_2, new_block_2, 1).encode("utf-8")


def patch_staticnetwork_set(raw: bytes) -> bytes:
    """Apply updated DNS (and changed IP/gateway) immediately when Static Network is already active."""
    text = raw.decode("utf-8")
    anchor = 'set_celmusperos_value "dns" "${DNS}"'
    if anchor not in text:
        raise RuntimeError("Could not locate dns save anchor in S26 staticnetwork_set.sh")
    inject = (
        anchor
        + "\n\n"
        + "# If Static Network is already active, apply updated DNS (and changed IP/gateway) live\n"
        + "if [ -f /celmusper/sbin/utils/network_state.sh ]; then\n"
        + "    . /celmusper/sbin/utils/network_state.sh\n"
        + '    if [ "$(net_state_mode 2>/dev/null)" = "static" ]; then\n'
        + "        _st_if=$(net_state_iface 2>/dev/null)\n"
        + '        if [ -n "$_st_if" ]; then\n'
        + '            echo "nameserver ${DNS} # ${_st_if}" > /etc/resolv.conf\n'
        + "            cat > /etc/network/interfaces <<EOF2\n"
        + "auto lo\n"
        + "iface lo inet loopback\n\n"
        + "auto ${_st_if}\n"
        + "iface ${_st_if} inet static\n"
        + "  address ${IP_ADDRESS}\n"
        + "  netmask ${SUBNET_MASK:-255.255.255.0}\n"
        + "  gateway ${GATEWAY}\n"
        + "  pre-up /etc/network/nfs_check\n"
        + "EOF2\n"
        + "            _cur_cidr=$(ip -4 -o addr show dev \"$_st_if\" scope global 2>/dev/null | awk '{print $4; exit}')\n"
        + "            _cur_gw=$(ip -4 route show default dev \"$_st_if\" 2>/dev/null | awk '{print $3; exit}')\n"
        + '            if [ "$_cur_cidr" != "${IP_ADDRESS}/${NETMASK:-24}" ] || [ "$_cur_gw" != "${GATEWAY}" ]; then\n'
        + "                (\n"
        + "                    (\n"
        + "                        exec </dev/null >/dev/null 2>&1\n"
        + "                        sleep 1\n"
        + '                        ip addr flush dev "$_st_if"\n'
        + '                        ip addr add "${IP_ADDRESS}/${NETMASK:-24}" dev "$_st_if"\n'
        + '                        ip link set "$_st_if" up\n'
        + '                        ip route replace default via "${GATEWAY}" dev "$_st_if"\n'
        + "                    ) &\n"
        + "                ) &\n"
        + "            fi\n"
        + "        fi\n"
        + "    fi\n"
        + "fi"
    )
    return text.replace(anchor, inject, 1).encode("utf-8")


def patch_celmusper_start(raw: bytes) -> bytes:
    """Wait briefly for celmusper 6.0.1 boot endpoint_restore to settle, then run
    musicapps_all_start.sh so all independent persisted toggles survive reboot cleanly."""
    text = raw.decode("utf-8")
    target = "# /celmusper/sbin/utils/musicapps_all_start.sh"
    if target not in text:
        raise RuntimeError("Could not locate commented musicapps_all_start.sh in celmusper_start.sh")
    replacement = (
        "# Wait briefly for celmusper 6.0.1 daemon + boot endpoint_restore to settle\n"
        "# before reconciling all independent services from celmusperos.conf.\n"
        "_er_i=0\n"
        "_er_settled=0\n"
        'while [ "$_er_i" -lt 30 ]; do\n'
        '    _ao=$(curl -sf --max-time 1 "http://127.0.0.1/api/system/alsa-owner" 2>/dev/null || true)\n'
        '    if printf \'%s\' "$_ao" | grep -Eq \'"switching"[[:space:]]*:[[:space:]]*false\'; then\n'
        '        _er_settled=$((_er_settled + 1))\n'
        '        [ "$_er_settled" -ge 2 ] && break\n'
        "    else\n"
        "        _er_settled=0\n"
        "    fi\n"
        "    sleep 0.5\n"
        "    _er_i=$((_er_i + 1))\n"
        "done\n"
        "unset _er_i _er_settled _ao\n"
        "/celmusper/sbin/utils/musicapps_all_start.sh"
    )
    return text.replace(target, replacement, 1).encode("utf-8")


def patch_s26_cmt_script(raw: bytes) -> bytes:
    """Apply RT audio endpoint IRQ & thread isolation (Core 0 network vs play_cpu_core audio)
    to S26 6.0.1 CMT scripts (which use stock --celmusperos + cmt.conf for mmap/mlockall/cpu_core).
    Do NOT wrap launch in taskset 0x1: celmusper-transport v1.3.15 validates sched_getaffinity
    against play_cpu_core at startup; rt_audio_tune.sh cmt isolates threads cleanly post-launch."""
    text = raw.decode("utf-8")

    launch_init = '    "$TRANSPORT_BIN" "${ARGS[@]}" > "$LOGFILE" 2>&1 < /dev/null\n    return $?'
    launch_start = '"$TRANSPORT_BIN" "${ARGS[@]}" > /var/log/celmusper-transport.log 2>&1 < /dev/null'
    if launch_init in text:
        repl = (
            '    [ -x /celmusper/sbin/utils/rt_audio_tune.sh ] && /celmusper/sbin/utils/rt_audio_tune.sh irqs >/dev/null 2>&1 || true\n'
            '    "$TRANSPORT_BIN" "${ARGS[@]}" > "$LOGFILE" 2>&1 < /dev/null\n'
            '    _cmt_rc=$?\n'
            '    if [ "$_cmt_rc" -eq 0 ] && [ -x /celmusper/sbin/utils/rt_audio_tune.sh ]; then\n'
            '        for _cmt_i in 1 2 3 4 5; do [ -f "$PIDFILE" ] && break; sleep 0.04; done\n'
            '        _cmt_pid=$(cat "$PIDFILE" 2>/dev/null || true)\n'
            '        [ -n "$_cmt_pid" ] && /celmusper/sbin/utils/rt_audio_tune.sh cmt "$_cmt_pid" >/dev/null 2>&1 || true\n'
            '    fi\n'
            '    return $_cmt_rc'
        )
        text = text.replace(launch_init, repl, 1)
    elif launch_start in text:
        repl = (
            '[ -x /celmusper/sbin/utils/rt_audio_tune.sh ] && /celmusper/sbin/utils/rt_audio_tune.sh irqs >/dev/null 2>&1 || true\n'
            + launch_start
        )
        text = text.replace(launch_start, repl, 1)
        pid_anchor = '[ -f "$PIDFILE" ] && TRANSPORT_PID=$(cat "$PIDFILE" 2>/dev/null)'
        if pid_anchor not in text:
            raise RuntimeError("Could not locate TRANSPORT_PID anchor in S26 transport/start.sh")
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
    """Conditionally load CMSP v2 and/or OAAT virtual ALSA host drivers, optional RAAT raw PCM flag,
    and optional telemetry/remote-push blocking CLI flags into Roon Server."""
    text = raw.decode("utf-8")
    anchor = "export DOTNET_SYSTEM_GLOBALIZATION_INVARIANT=1"
    if anchor not in text:
        raise RuntimeError("Could not locate DOTNET_SYSTEM_GLOBALIZATION_INVARIANT anchor in Roon init script")
    inject = (
        anchor
        + "\n\n"
        + '_ROON_EXTRA_ARGS=""\n'
        + "# Virtual ALSA host drivers, RAAT wire format, and privacy flags for Roon Server (celmusperos.conf)\n"
        + 'if [ "$1" = start ] || [ "$1" = restart ]; then\n'
        + "    _roon_drv_flag() {\n"
        + '        _k="$1"\n'
        + '        _def="${2:-1}"\n'
        + '        _v=""\n'
        + "        for _f in /musicapps/celmusper/etc/celmusperos.conf /celmusper/etc.default/celmusperos.conf; do\n"
        + '            if [ -f "$_f" ]; then\n'
        + '                _v=$(sed -n "s/^[[:space:]]*${_k}[[:space:]]*=[[:space:]]*\\([01]\\)[[:space:]]*$/\\1/p" "$_f" | tail -n 1)\n'
        + '                [ -n "$_v" ] && break\n'
        + "            fi\n"
        + "        done\n"
        + '        echo "${_v:-$_def}"\n'
        + "    }\n"
        + "    _roon_drv_val() {\n"
        + '        _k="$1"\n'
        + '        _def="$2"\n'
        + '        _v=""\n'
        + "        for _f in /musicapps/celmusper/etc/celmusperos.conf /celmusper/etc.default/celmusperos.conf; do\n"
        + '            if [ -f "$_f" ]; then\n'
        + '                _v=$(sed -n "s/^[[:space:]]*${_k}[[:space:]]*=[[:space:]]*\\([0-9][0-9]*\\)[[:space:]]*$/\\1/p" "$_f" | tail -n 1)\n'
        + '                [ -n "$_v" ] && break\n'
        + "            fi\n"
        + "        done\n"
        + '        echo "${_v:-$_def}"\n'
        + "    }\n"
        + "    _EN_OAAT=$(_roon_drv_flag roon_oaat_driver 1)\n"
        + "    _OAAT_FEC=$(_roon_drv_val roon_oaat_fec 0)\n"
        + '    case "$_OAAT_FEC" in 0|16|8|4) ;; *) _OAAT_FEC=0 ;; esac\n'
        + "    _OAAT_BITS=$(_roon_drv_val roon_oaat_max_bits 32)\n"
        + '    case "$_OAAT_BITS" in 24|32) ;; *) _OAAT_BITS=32 ;; esac\n'
        + "    _EN_CMSP=$(_roon_drv_flag roon_cmsp_driver 1)\n"
        + "    _EN_RAAT_FLAC=$(_roon_drv_flag roon_raat_flac 1)\n"
        + "    _EN_BLOCK_TEL=$(_roon_drv_flag roon_block_telemetry 0)\n"
        + '    if [ "$_EN_RAAT_FLAC" = "0" ]; then\n'
        + '        _ROON_EXTRA_ARGS="${_ROON_EXTRA_ARGS:+${_ROON_EXTRA_ARGS} }-bit:roon.broker.raat_flac=false"\n'
        + "    fi\n"
        + '    if [ "$_EN_BLOCK_TEL" = "1" ]; then\n'
        + '        _ROON_EXTRA_ARGS="${_ROON_EXTRA_ARGS:+${_ROON_EXTRA_ARGS} }-nopush=1 -bit:roon.broker.appliance.sentry.dsn=null -devicemapserver=http://127.0.0.1:1/ -eventservice=http://127.0.0.1:1/"\n'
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
        + '        export OAAT_FEC_GROUP_SIZE="$_OAAT_FEC"\n'
        + '        export OAAT_MAX_PCM_BITS="$_OAAT_BITS"\n'
        + '        _CUSTOM_RAAT_PRELOAD="${_CUSTOM_RAAT_PRELOAD:+${_CUSTOM_RAAT_PRELOAD}:}/usr/lib/alsa-lib/libasound_module_pcm_oaat.so"\n'
        + "    fi\n"
        + '    [ -n "$_CUSTOM_RAAT_PRELOAD" ] && export LD_PRELOAD="${_CUSTOM_RAAT_PRELOAD}${LD_PRELOAD:+:$LD_PRELOAD}"\n'
        + "    unset _CUSTOM_RAAT_PRELOAD _EN_OAAT _OAAT_FEC _OAAT_BITS _EN_CMSP _EN_RAAT_FLAC _EN_BLOCK_TEL\n"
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


def patch_s26_roonbridge_init(raw: bytes) -> bytes:
    """Optionally pass Roon telemetry/remote-push blocking CLI flags to S26 RoonBridge."""
    text = raw.decode("utf-8")
    launch_target = '    nohup "$DAEMON_EXECUTABLE" $DAEMON_OPTIONS >>"$LOGFILE" 2>&1 &'
    if launch_target not in text:
        raise RuntimeError("Could not locate DAEMON_EXECUTABLE launch line in S26 roonbridge init script")
    launch_replacement = (
        '    _RB_EXTRA_OPTS=""\n'
        '    _RB_BT=""\n'
        "    for _f in /musicapps/celmusper/etc/celmusperos.conf /celmusper/etc.default/celmusperos.conf; do\n"
        '        if [ -f "$_f" ]; then\n'
        "            _RB_BT=$(sed -n 's/^[[:space:]]*roon_block_telemetry[[:space:]]*=[[:space:]]*\\([01]\\)[[:space:]]*$/\\1/p' \"$_f\" | tail -n 1)\n"
        '            [ -n "$_RB_BT" ] && break\n'
        "        fi\n"
        "    done\n"
        '    if [ "$_RB_BT" = "1" ]; then\n'
        '        _RB_EXTRA_OPTS="-nopush=1 -devicemapserver=http://127.0.0.1:1/"\n'
        "    fi\n"
        '    nohup "$DAEMON_EXECUTABLE" $DAEMON_OPTIONS $_RB_EXTRA_OPTS >>"$LOGFILE" 2>&1 &'
    )
    return text.replace(launch_target, launch_replacement, 1).encode("utf-8")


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
    matched = set()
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
                matched.add(norm)
                replaced_count += 1
            elif norm in transform_funcs and member.isfile():
                raw = tin.extractfile(member).read()
                new_data = transform_funcs[norm](raw)
                tout.addfile(make_tarinfo(member.name, new_data, member.mode), io.BytesIO(new_data))
                matched.add(norm)
                replaced_count += 1
            else:
                if member.isfile():
                    tout.addfile(member, tin.extractfile(member))
                else:
                    tout.addfile(member)

        expected = set(replacements) | set(transform_funcs)
        unmatched = sorted(expected - matched)
        if unmatched:
            raise RuntimeError(f"Stock rootfs did not contain expected patch target(s): {unmatched}")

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
    parser = argparse.ArgumentParser(description="Build custom S26 6.0.2 OTA firmware from source")
    parser.add_argument("--build", default="228201", help="OTA server build number (default: 228201)")
    parser.add_argument(
        "--rootfs-build",
        default="2281",
        help="Inner rootfs build number (default: 2281, < stock 2282 for 1-click official rollback)",
    )
    parser.add_argument("--version", default="", help="Display version string")
    parser.add_argument("--stock-dir", default=str(DEFAULT_STOCK_DIR), help="Stock OTA cache directory")
    parser.add_argument("--bins-dir", default=str(DEFAULT_BINS_DIR), help="Compiled x86_64 binaries directory")
    parser.add_argument("--output", default="", help="Output directory (default: dist/s26-custom-build<build>)")
    args = parser.parse_args()

    version_str = args.version or f"CelMusperOS@S 6.0.2-custom-public (build {args.build})"
    bins_dir = Path(args.bins_dir)
    for req_bin in (
        "scream",
        "tune-bridge",
        "libasound_module_pcm_oaat.so",
        "libasound_module_pcm_cmsp.so",
        "libstdc++.so.6",
    ):
        if not (bins_dir / req_bin).is_file():
            print(f"ERROR: Missing compiled binary {bins_dir / req_bin}. Run ./build_binaries.sh s26 first.", file=sys.stderr)
            return 1

    stock_rootfs_xz, stock_install_sh = ensure_stock_files(Path(args.stock_dir))

    out_root = Path(args.output) if args.output else (ROOT_DIR / "dist" / f"s26-custom-build{args.build}")
    s26_dir = out_root / "firmware" / "S26"
    s26_dir.mkdir(parents=True, exist_ok=True)

    print("=== Building S26 Custom OTA (6.0.2) ===")
    print(f"  OTA Build:    {args.build}")
    print(f"  Rootfs Build: {args.rootfs_build}")
    print(f"  Version:      {version_str}")
    print(f"  Output dir:   {s26_dir}")

    asset_hash = hashlib.sha256(
        (OVERLAY_DIR / "celmusper/share/celmusper/vue6/assets/custom-multiapp.js").read_bytes()
        + (OVERLAY_DIR / "celmusper/share/celmusper/vue6/assets/custom-multiapp.css").read_bytes()
    ).hexdigest()[:8]
    asset_ver = f"{args.build}-{asset_hash}"

    replacements = {
        "./celmusper/etc.default/build": (f"{args.rootfs_build}\n".encode("utf-8"), 0o644),
        "./celmusper/etc.default/version": (f"{version_str}\n".encode("utf-8"), 0o644),
        "./celmusper/sbin/musicapps/roonserver_position_set.sh": (
            (OVERLAY_DIR / "celmusper/sbin/musicapps/roonserver_position_set.sh").read_bytes(),
            0o755,
        ),
    }
    transforms = {
        "./celmusper/share/celmusper/vue6/index.html": lambda raw: patch_index_html(raw, asset_ver),
        "./celmusper/share/celmusper/vue6/assets/index-DemzIvNT.js": lambda raw: patch_vue_index_js(raw, asset_ver),
        "./celmusper/share/celmusper/vue6/assets/AppSettings-Bc26p0Jy.js": patch_vue_appsettings_js,
        "./celmusper/etc.default/celmusperos.conf": patch_celmusperos_conf_default,
        "./celmusper/sbin/utils/musicapps_all_start.sh": patch_musicapps_all_start,
        "./celmusper/sbin/home/staticnetwork_switch.sh": patch_staticnetwork_switch,
        "./celmusper/sbin/system/staticnetwork_set.sh": patch_staticnetwork_set,
        "./celmusper/sbin/startup/celmusper_start.sh": patch_celmusper_start,
        "./celmusper/sbin/startup/celmusper_stop.sh": patch_celmusper_stop,
        "./etc/init.d/cmt": patch_s26_cmt_script,
        "./celmusper/etc.default/init.d/cmt": patch_s26_cmt_script,
        "./celmusper/sbin/transport/start.sh": patch_s26_cmt_script,
        "./etc/init.d/roonserver": patch_roonserver_init,
        "./etc/init.d/roonserverram": patch_roonserver_init,
        "./celmusper/etc.default/init.d/roonserver": patch_roonserver_init,
        "./celmusper/etc.default/init.d/roonserverram": patch_roonserver_init,
        "./etc/init.d/roonbridge": patch_s26_roonbridge_init,
        "./celmusper/etc.default/init.d/roonbridge": patch_s26_roonbridge_init,
    }
    additions = [
        ("./celmusper/bin/scream", (bins_dir / "scream").read_bytes(), 0o755),
        ("./celmusper/bin/tune-bridge", (bins_dir / "tune-bridge").read_bytes(), 0o755),
        ("./celmusper/lib/tune/libstdc++.so.6", (bins_dir / "libstdc++.so.6").read_bytes(), 0o755),
        ("./usr/lib/alsa-lib/libasound_module_pcm_oaat.so", (bins_dir / "libasound_module_pcm_oaat.so").read_bytes(), 0o755),
        ("./usr/lib/alsa-lib/libasound_module_pcm_cmsp.so", (bins_dir / "libasound_module_pcm_cmsp.so").read_bytes(), 0o755),
        ("./celmusper/etc.default/oaat_driver.toml", (OVERLAY_DIR / "celmusper/etc.default/oaat_driver.toml").read_bytes(), 0o644),
        ("./celmusper/etc.default/cmsp_driver.toml", (OVERLAY_DIR / "celmusper/etc.default/cmsp_driver.toml").read_bytes(), 0o644),
        ("./celmusper/etc.default/tuneserver.conf", (OVERLAY_DIR / "celmusper/etc.default/tuneserver.conf").read_bytes(), 0o644),
        ("./etc/alsa/conf.d/99-oaat-cmsp.conf", (OVERLAY_DIR / "etc/alsa/conf.d/99-oaat-cmsp.conf").read_bytes(), 0o644),
        ("./etc/init.d/scream", (OVERLAY_DIR / "etc/init.d/scream").read_bytes(), 0o755),
        ("./etc/init.d/oaat", (OVERLAY_DIR / "etc/init.d/oaat").read_bytes(), 0o755),
        ("./etc/init.d/tuneserver", (OVERLAY_DIR / "etc/init.d/tuneserver").read_bytes(), 0o755),
        ("./celmusper/sbin/utils/rt_audio_tune.sh", (OVERLAY_DIR / "celmusper/sbin/utils/rt_audio_tune.sh").read_bytes(), 0o755),
        ("./celmusper/sbin/home/multiapp_ctl.sh", (OVERLAY_DIR / "celmusper/sbin/home/multiapp_ctl.sh").read_bytes(), 0o755),
        ("./celmusper/sbin/home/tuneserver_ctl.sh", (OVERLAY_DIR / "celmusper/sbin/home/tuneserver_ctl.sh").read_bytes(), 0o755),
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
    (s26_dir / "ota_version").write_text(f"{version_str}\n", encoding="utf-8")
    (s26_dir / "kernel_version").write_text("3\n", encoding="utf-8")
    (s26_dir / "musicapps_version").write_text("3\n", encoding="utf-8")

    features = [
        "• Rebased onto official CelMusperOS@S 6.0.2 (build 2282): includes official OTA 30s timeout fix, hardened A/B slot commit verification, plus all 6.0.1 fixes (native DSD USB stream0 fix, production Qobuz Connect, CelCast Fixed/Software volume mode, USB DAC hot-plug fixes, non-repeating shuffle, folder-aware album splitting & genre filtering, and NAS auto-reconnect)",
        "• Added native Tune Server support (NO Docker): on-device SHA-256 verified Install/Update (Standard & Diretta editions + offline tarball install), live Disk <-> RAM (/tmp) switching, live running version detection (:8888 health API), configurable TuneData & TuneBackups, online SQLite Backup/Restore, DB Reset, Rescan & Web UI (:8888)",
        "• Added opt-in Roon Telemetry & Remote-Push Privacy toggle (-nopush=1, disable Sentry, DeviceMap & 60s event analytics) for both Roon Server and Roon Bridge",
        "• Built-in Roon Server virtual ALSA host drivers for remote OAAT (with Web UI FEC overhead 0%/6.25%/12.5%/25% & Max PCM 24/32-bit controls) and CMSP v2 endpoints + Web UI toggle for Uncompressed Raw PCM RAAT streaming",
        "• Added real-time core-affinity & IRQ isolation (Core 0 NIC vs dedicated audio core) for S26 OAAT & CelMusper Transport endpoints",
        "• Separate independent toggles for all 10 services (including Tune Server, Scream, and OAAT with bit-perfect hw:0,0 default)",
        "• Bundled open-source Scream (ALSA) and OAAT (Tune Bridge v0.2.9) with inline Web UI configuration",
        "• Live no-reboot Roon Server Disk <-> RAM switching",
        "• Direct access to service settings pages regardless of active app",
        "• Enabled services automatically persist and restart cleanly after reboot (synchronized with 6.0.x boot endpoint_restore + graceful shutdown WAL flush)",
        "• Added Wired Ethernet MTU configuration under Network settings",
        "• Default Roon Bridge to Disk mode so updates survive reboots",
        "• Fixed Static/DHCP DNS bug (clears stale static /etc/resolv.conf on switch to DHCP, applies edited DNS live when Static mode is active, and leaves stopped UPnP Server off)",
        "• Keeps 30s CGI timeout guard in install.sh for seamless upgrades from 6.0.0-custom / 6.0.1-custom",
        "• Easy rollback: check for updates from www.celaudio.com to restore official 6.0.2 (build 2282)",
    ]
    note = f"{version_str}\n\n" + "\n".join(features) + "\n"
    for fname in ("releasenote", "releasenote_en", "releasenote_cn"):
        (s26_dir / fname).write_text(note, encoding="utf-8")

    print(f"=== Build complete: {s26_dir} ===")
    return 0


if __name__ == "__main__":
    sys.exit(main())
