#!/bin/bash
#
# wired_mtu_ctl.sh — Wired Ethernet MTU viewer & configurator for CelMusperOS 6.0.0-custom
#
# Invoked via POST /api/action?action=/celmusper/sbin/home/wired_mtu_ctl.sh
# Stdin JSON:
#   {"op":"status"}
#   {"op":"set","mtu":"1500"}

source "/celmusper/sbin/utils/platform_utils.sh"
source "/celmusper/sbin/utils/json_utils.sh"

JSON_INPUT=$(cat)
OP=$(get_json_value "$JSON_INPUT" "op")
REQ_MTU=$(get_json_value "$JSON_INPUT" "mtu")
[ -z "$OP" ] && OP="status"

detect_wired_iface() {
    local d name
    for d in /sys/class/net/*; do
        [ -d "$d" ] || continue
        name=$(basename "$d")
        [ "$name" = "lo" ] && continue
        [ -d "$d/wireless" ] && continue
        if [ -f "$d/type" ] && [ "$(cat "$d/type" 2>/dev/null)" = "1" ]; then
            echo "$name"
            return 0
        fi
    done
    echo "eno1"
}

IFACE=$(detect_wired_iface)
MIN_MTU=1280
HW_MAX=$(cat "/sys/class/net/${IFACE}/max_mtu" 2>/dev/null || echo "9000")
case "$HW_MAX" in
    ''|*[!0-9]*) HW_MAX=9000 ;;
esac
[ "$HW_MAX" -gt 9000 ] && HW_MAX=9000
[ "$HW_MAX" -lt 1500 ] && HW_MAX=1500

emit_status() {
    local ok="$1" msg="$2" reboot_req="${3:-false}"
    local live_mtu conf_mtu
    live_mtu=$(cat "/sys/class/net/${IFACE}/mtu" 2>/dev/null || echo "1500")
    conf_mtu=$(get_celmusperos_value "wired_mtu")
    [ -z "$conf_mtu" ] && conf_mtu="$live_mtu"

    cat <<EOF
{
  "success": ${ok},
  "message": "${msg}",
  "reboot_required": ${reboot_req},
  "iface": "${IFACE}",
  "live_mtu": ${live_mtu},
  "configured_mtu": ${conf_mtu},
  "min_mtu": ${MIN_MTU},
  "max_mtu": ${HW_MAX}
}
EOF
}

case "$OP" in
    status)
        emit_status true "OK" false
        ;;
    set)
        case "$REQ_MTU" in
            ''|*[!0-9]*)
                emit_status false "Invalid MTU: must be an integer (${MIN_MTU}-${HW_MAX})" false
                exit 0
                ;;
        esac
        if [ "$REQ_MTU" -lt "$MIN_MTU" ] || [ "$REQ_MTU" -gt "$HW_MAX" ]; then
            emit_status false "MTU out of range (${MIN_MTU}-${HW_MAX})" false
            exit 0
        fi

        set_celmusperos_value "wired_mtu" "$REQ_MTU"
        sync

        if ip link set dev "$IFACE" mtu "$REQ_MTU" >/dev/null 2>&1; then
            emit_status true "MTU set to ${REQ_MTU} on ${IFACE} (live & saved)" false
        else
            emit_status true "Saved wired_mtu=${REQ_MTU} (driver requires reboot to apply)" true
        fi
        ;;
    *)
        emit_status false "Unknown op: ${OP}" false
        ;;
esac

exit 0
