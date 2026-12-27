#!/bin/bash
#
# wired_mtu_ctl.sh — Wired Ethernet MTU controller for CelMusperOS 5.1.0 (GDAC ARMv7)
#
# Invoked via POST /api/action?action=/celmusper/sbin/home/wired_mtu_ctl.sh
# Stdin JSON:
#   {"op":"status"}
#   {"op":"set","mtu":"1500"}

source "/celmusper/sbin/utils/config_utils.sh"
source "/celmusper/sbin/utils/json_utils.sh"

# Capped at 1500: Allwinner T113 sunxi_gmac (v2.5.12) RX DMA drops 2 bytes at offset
# 2042 on any incoming Ethernet frame > 2042 B (IP MTU > 2028), silently corrupting
# jumbo-frame audio/data while hardware rx-checksumming masks the error.
MIN_MTU=1280
MAX_MTU=1500

detect_iface() {
    if [ -d /sys/class/net/eth0 ]; then
        echo "eth0"
        return
    fi
    for d in /sys/class/net/*; do
        local n="${d##*/}"
        [ "$n" = "lo" ] && continue
        echo "$n"
        return
    done
    echo "eth0"
}

IFACE=$(detect_iface)
JSON_INPUT=$(cat)
OP=$(get_json_value "$JSON_INPUT" "op")
NEW_MTU=$(get_json_value "$JSON_INPUT" "mtu")
[ -z "$OP" ] && OP="status"

get_live_mtu() {
    cat "/sys/class/net/${IFACE}/mtu" 2>/dev/null || echo "1500"
}

get_conf_mtu() {
    local v
    v=$(get_celmusperos_value "wired_mtu" 2>/dev/null)
    [ -z "$v" ] && v="1500"
    echo "$v"
}

emit_json() {
    local ok="$1" msg="$2"
    local live conf
    live=$(get_live_mtu)
    conf=$(get_conf_mtu)
    cat <<EOF
{
  "success": ${ok},
  "message": "${msg}",
  "reboot_required": false,
  "iface": "${IFACE}",
  "live_mtu": ${live},
  "configured_mtu": ${conf},
  "min_mtu": ${MIN_MTU},
  "max_mtu": ${MAX_MTU}
}
EOF
}

case "$OP" in
    status)
        emit_json true "OK"
        ;;
    set)
        if ! [[ "$NEW_MTU" =~ ^[0-9]+$ ]] || [ "$NEW_MTU" -lt "$MIN_MTU" ] || [ "$NEW_MTU" -gt "$MAX_MTU" ]; then
            emit_json false "Invalid MTU: must be ${MIN_MTU}-${MAX_MTU}"
            exit 0
        fi
        if ! ip link set dev "$IFACE" mtu "$NEW_MTU" 2>/dev/null; then
            # Some ARM NIC drivers (e.g. Allwinner sunxi-gmac on R30/X30/R26II) return EBUSY
            # when changing MTU while UP — briefly bring the link down, set MTU, bring it back up,
            # and restore the default route if needed.
            OLD_MTU=$(get_live_mtu)
            GW=$(ip route show default dev "$IFACE" 2>/dev/null | awk '{print $3}' | head -1)
            ip link set dev "$IFACE" down 2>/dev/null || true
            if ! ip link set dev "$IFACE" mtu "$NEW_MTU" 2>/dev/null; then
                ip link set dev "$IFACE" mtu "$OLD_MTU" 2>/dev/null || true
                ip link set dev "$IFACE" up 2>/dev/null || true
                [ -n "$GW" ] && ip route replace default via "$GW" dev "$IFACE" 2>/dev/null || true
                emit_json false "Kernel/NIC rejected MTU ${NEW_MTU} on ${IFACE} (kept ${OLD_MTU})"
                exit 0
            fi
            ip link set dev "$IFACE" up 2>/dev/null || true
            [ -n "$GW" ] && ip route replace default via "$GW" dev "$IFACE" 2>/dev/null || true
        fi
        set_celmusperos_value "wired_mtu" "$NEW_MTU"
        sync
        emit_json true "MTU set to ${NEW_MTU} on ${IFACE} (live & saved)"
        ;;
    *)
        emit_json false "Unknown op: ${OP}"
        ;;
esac
exit 0
