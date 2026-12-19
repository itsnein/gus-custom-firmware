#!/usr/bin/env bash
# Generic Linux installer for cmsp-alsa-driver (libasound_module_pcm_cmsp.so)
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
DRIVER_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"

SO_PATH="${1:-}"
if [ -z "$SO_PATH" ]; then
    for cand in \
        "$DRIVER_DIR/target/release/libasound_module_pcm_cmsp.so" \
        "$DRIVER_DIR/dist/libasound_module_pcm_cmsp.so"; do
        if [ -f "$cand" ]; then
            SO_PATH="$cand"
            break
        fi
    done
fi

if [ -z "$SO_PATH" ] || [ ! -f "$SO_PATH" ]; then
    echo "ERROR: Built library not found. Run 'cargo build --release' or './build.sh' first." >&2
    exit 1
fi

if [ "$(id -u)" -ne 0 ]; then
    echo "ERROR: Please run as root (e.g. sudo $0)." >&2
    exit 1
fi

# Detect distro ALSA plugin directory (Arch: /usr/lib/alsa-lib, Debian/Ubuntu: /usr/lib/<arch>-linux-gnu/alsa-lib)
detect_alsa_plugin_dir() {
    for d in \
        /usr/lib/x86_64-linux-gnu/alsa-lib \
        /usr/lib/aarch64-linux-gnu/alsa-lib \
        /usr/lib/arm-linux-gnueabihf/alsa-lib \
        /usr/lib64/alsa-lib \
        /usr/lib/alsa-lib; do
        if [ -d "$d" ]; then
            echo "$d"
            return 0
        fi
    done
    local libasound
    libasound="$(ldconfig -p 2>/dev/null | awk '/libasound\.so\.2 /{print $NF; exit}')"
    if [ -n "$libasound" ]; then
        echo "$(dirname "$libasound")/alsa-lib"
        return 0
    fi
    echo "/usr/lib/alsa-lib"
}

PLUGIN_DIR="$(detect_alsa_plugin_dir)"
mkdir -p "$PLUGIN_DIR"
install -m 755 "$SO_PATH" "$PLUGIN_DIR/libasound_module_pcm_cmsp.so"
echo "Installed plugin: $PLUGIN_DIR/libasound_module_pcm_cmsp.so"

if [ ! -f /etc/cmsp-alsa-driver.toml ] && [ -f "$DRIVER_DIR/config/cmsp-alsa-driver.toml.example" ]; then
    install -m 644 "$DRIVER_DIR/config/cmsp-alsa-driver.toml.example" /etc/cmsp-alsa-driver.toml
    echo "Installed default config: /etc/cmsp-alsa-driver.toml"
fi

echo ""
echo "Next steps:"
echo "  1) Enable CelMusper Transport on your DAC endpoint (TCP+UDP port 5700)."
echo "  2) For standard ALSA apps (aplay, MPD, Squeezelite): add config/asound.conf.example to /etc/asound.conf"
echo "  3) For Roon Server (systemd): run 'sudo systemctl edit roonserver' and add:"
echo "       [Service]"
echo "       Environment=\"CMSP_DRIVER_CONFIG=/etc/cmsp-alsa-driver.toml\""
echo "       Environment=\"LD_PRELOAD=$PLUGIN_DIR/libasound_module_pcm_cmsp.so\""
echo "     (If also using oaat-alsa-driver, put cmsp first:"
echo "       Environment=\"LD_PRELOAD=$PLUGIN_DIR/libasound_module_pcm_cmsp.so:$PLUGIN_DIR/libasound_module_pcm_oaat.so\")"
echo "     Then restart Roon Server: sudo systemctl restart roonserver"
