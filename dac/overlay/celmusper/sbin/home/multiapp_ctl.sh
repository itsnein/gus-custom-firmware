#!/bin/bash
#
# multiapp_ctl.sh — Independent Music Receiver Controller for CelMusperOS 5.1.0-custom (GDAC)
#
# Invoked via POST /api/action?action=/celmusper/sbin/home/multiapp_ctl.sh
# Stdin JSON:
#   {"op":"status"}
#   {"op":"set","service":"celcast|roon_bridge|hqplayer_naa|cmt|scream|oaat|squeezelite","enabled":"1|0"}
#   {"op":"all_off"}

source "/celmusper/sbin/utils/platform_utils.sh"
source "/celmusper/sbin/utils/json_utils.sh"

JSON_INPUT=$(cat)
OP=$(get_json_value "$JSON_INPUT" "op")
SVC=$(get_json_value "$JSON_INPUT" "service")
ENABLED=$(get_json_value "$JSON_INPUT" "enabled")
[ -z "$OP" ] && OP="status"

is_svc_active() {
    case "$1" in
        celcast)      cel_is_active celcast ;;
        roon_bridge)  cel_is_active roonbridge ;;
        hqplayer_naa) cel_is_active networkaudio ;;
        cmt)          cel_is_active cmt ;;
        scream)       cel_is_active scream ;;
        oaat)         cel_is_active oaat ;;
        squeezelite)  cel_is_active squeezelite ;;
        *)            return 1 ;;
    esac
}

set_service() {
    local svc="$1" val="$2"
    case "$svc" in
        celcast)
            if [ "$val" = "1" ]; then
                cel_start celcast
                set_celmusperos_value "celcast" "1"
            else
                cel_stop celcast
                set_celmusperos_value "celcast" "0"
            fi
            ;;
        roon_bridge)
            if [ "$val" = "1" ]; then
                cel_start roonbridge
                set_celmusperos_value "roon_bridge" "1"
            else
                cel_stop roonbridge
                set_celmusperos_value "roon_bridge" "0"
            fi
            ;;
        hqplayer_naa)
            if [ "$val" = "1" ]; then
                cel_start networkaudio
                cel_start networkaudioop 2>/dev/null || true
                set_celmusperos_value "hqplayer_naa" "1"
            else
                cel_stop networkaudio
                set_celmusperos_value "hqplayer_naa" "0"
            fi
            ;;
        cmt)
            if [ "$val" = "1" ]; then
                cel_start cmt
                set_celmusperos_value "cmt" "1"
            else
                cel_stop cmt
                set_celmusperos_value "cmt" "0"
            fi
            ;;
        scream)
            if [ "$val" = "1" ]; then
                # Scream holds ALSA pcmC0D0p continuously; stop squeezelite to avoid ALSA contention
                if cel_is_active squeezelite; then
                    cel_stop squeezelite
                    set_celmusperos_value "squeezelite" "0"
                fi
                cel_start scream
                set_celmusperos_value "scream" "1"
            else
                cel_stop scream
                set_celmusperos_value "scream" "0"
            fi
            ;;
        oaat)
            if [ "$val" = "1" ]; then
                cel_start oaat
                set_celmusperos_value "oaat" "1"
            else
                cel_stop oaat
                set_celmusperos_value "oaat" "0"
            fi
            ;;
        squeezelite)
            if [ "$val" = "1" ]; then
                # Squeezelite probes ALSA on startup; stop scream if holding pcmC0D0p
                if cel_is_active scream; then
                    cel_stop scream
                    set_celmusperos_value "scream" "0"
                fi
                cel_start squeezelite
                set_celmusperos_value "squeezelite" "1"
            else
                cel_stop squeezelite
                set_celmusperos_value "squeezelite" "0"
            fi
            ;;
        *)
            return 1
            ;;
    esac
    return 0
}

bool_json() {
    if "$@"; then echo "true"; else echo "false"; fi
}

conf_bool_json() {
    local v
    v=$(get_celmusperos_value "$1")
    if [ "$v" = "1" ]; then echo "true"; else echo "false"; fi
}

get_roon_bridge_version() {
    if [ -f /musicapps/RoonBridge/VERSION ]; then
        sed -n '2p' /musicapps/RoonBridge/VERSION 2>/dev/null | tr -d '\r\n"'
    fi
}

emit_status() {
    local ok="$1" msg="$2"
    local cc_act rb_act naa_act cmt_act sc_act oa_act sq_act
    cc_act=$(bool_json is_svc_active celcast)
    rb_act=$(bool_json is_svc_active roon_bridge)
    naa_act=$(bool_json is_svc_active hqplayer_naa)
    cmt_act=$(bool_json is_svc_active cmt)
    sc_act=$(bool_json is_svc_active scream)
    oa_act=$(bool_json is_svc_active oaat)
    sq_act=$(bool_json is_svc_active squeezelite)

    local cc_en rb_en naa_en cmt_en sc_en oa_en sq_en rb_ver
    cc_en=$(conf_bool_json celcast)
    rb_en=$(conf_bool_json roon_bridge)
    naa_en=$(conf_bool_json hqplayer_naa)
    cmt_en=$(conf_bool_json cmt)
    sc_en=$(conf_bool_json scream)
    oa_en=$(conf_bool_json oaat)
    sq_en=$(conf_bool_json squeezelite)
    rb_ver=$(get_roon_bridge_version)

    cat <<EOF
{
  "success": ${ok},
  "message": "${msg}",
  "services": {
    "celcast":      { "active": ${cc_act},  "enabled": ${cc_en} },
    "roon_bridge":  { "active": ${rb_act},  "enabled": ${rb_en}, "version": "${rb_ver}" },
    "hqplayer_naa": { "active": ${naa_act}, "enabled": ${naa_en} },
    "cmt":          { "active": ${cmt_act}, "enabled": ${cmt_en} },
    "scream":       { "active": ${sc_act},  "enabled": ${sc_en} },
    "oaat":         { "active": ${oa_act},  "enabled": ${oa_en} },
    "squeezelite":  { "active": ${sq_act},  "enabled": ${sq_en} }
  }
}
EOF
}

case "$OP" in
    status)
        emit_status true "OK"
        ;;
    set)
        if [ -z "$SVC" ] || { [ "$ENABLED" != "1" ] && [ "$ENABLED" != "0" ]; }; then
            emit_status false "Invalid service or enabled value"
            exit 0
        fi
        if ! set_service "$SVC" "$ENABLED"; then
            emit_status false "Unknown service: ${SVC}"
            exit 0
        fi
        sleep 1
        sync
        emit_status true "Updated ${SVC}=${ENABLED}"
        ;;
    all_off)
        for s in celcast roon_bridge hqplayer_naa cmt scream oaat squeezelite; do
            set_service "$s" "0"
        done
        sleep 1
        sync
        emit_status true "All services stopped"
        ;;
    *)
        emit_status false "Unknown op: ${OP}"
        ;;
esac

exit 0
