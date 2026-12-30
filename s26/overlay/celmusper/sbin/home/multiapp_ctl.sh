#!/bin/bash
#
# multiapp_ctl.sh — Independent Music Service Controller for CelMusperOS 6.0.x-custom
#
# Invoked via POST /api/action?action=/celmusper/sbin/home/multiapp_ctl.sh
# Stdin JSON:
#   {"op":"status"}
#   {"op":"set","service":"celmusper|celcast|roon_server|roon_bridge|tune_server|hqplayer_naa|cmt|upnp_server|scream|oaat","enabled":"1|0"}
#   {"op":"all_off"}
#
# Each service is completely independent: turning one ON never stops others,
# allowing combinations like Roon Server + HQPlayer NAA simultaneously,
# separate Roon Server / Roon Bridge control, or all services OFF.

source "/celmusper/sbin/utils/platform_utils.sh"
source "/celmusper/sbin/utils/json_utils.sh"

JSON_INPUT=$(cat)
OP=$(get_json_value "$JSON_INPUT" "op")
SVC=$(get_json_value "$JSON_INPUT" "service")
ENABLED=$(get_json_value "$JSON_INPUT" "enabled")
[ -z "$OP" ] && OP="status"

is_roon_server_active() {
    cel_is_active roonserver || cel_is_active roonserverram
}

is_celmusper_active() {
    local v
    v=$(get_celmusperos_value "celmusper")
    [ "$v" = "1" ]
}

is_svc_active() {
    case "$1" in
        celmusper)    is_celmusper_active ;;
        celcast)      cel_is_active celcast ;;
        roon_server)  is_roon_server_active ;;
        roon_bridge)  cel_is_active roonbridge ;;
        tune_server)  cel_is_active tuneserver ;;
        hqplayer_naa) cel_is_active networkaudio ;;
        cmt)          cel_is_active cmt ;;
        upnp_server)  cel_is_active minidlna ;;
        scream)       cel_is_active scream ;;
        oaat)         cel_is_active oaat ;;
        *)            return 1 ;;
    esac
}

set_service() {
    local svc="$1" val="$2"
    case "$svc" in
        celmusper)
            # Note: /celmusper/bin/celmusper also serves the port-80 Web UI, so we never
            # kill it. When enabling CelMusper, claim alsaOwner="celmusper" so local
            # playback is unlocked (no E_ENDPOINT_LOCKED), then restore any other
            # co-running services that the stock arbiter may have stopped.
            if [ "$val" = "1" ]; then
                local was_cc=0 was_rs=0 was_rb=0 was_ts=0 was_naa=0 was_cmt=0 was_upnp=0 was_sc=0 was_oa=0
                is_svc_active celcast      && was_cc=1
                is_svc_active roon_server  && was_rs=1
                is_svc_active roon_bridge  && was_rb=1
                is_svc_active tune_server  && was_ts=1
                is_svc_active hqplayer_naa && was_naa=1
                is_svc_active cmt          && was_cmt=1
                is_svc_active upnp_server  && was_upnp=1
                is_svc_active scream       && was_sc=1
                is_svc_active oaat         && was_oa=1

                curl -sf --max-time 15 -X PUT "http://127.0.0.1/api/system/alsa-owner" \
                    -H "Content-Type: application/json" \
                    -d '{"owner":"celmusper"}' >/dev/null 2>&1 || true

                [ "$was_cc" -eq 1 ]   && ! is_svc_active celcast      && set_service celcast 1
                [ "$was_rs" -eq 1 ]   && ! is_svc_active roon_server  && set_service roon_server 1
                [ "$was_rb" -eq 1 ]   && ! is_svc_active roon_bridge  && set_service roon_bridge 1
                [ "$was_ts" -eq 1 ]   && ! is_svc_active tune_server  && set_service tune_server 1
                [ "$was_naa" -eq 1 ]  && ! is_svc_active hqplayer_naa && set_service hqplayer_naa 1
                [ "$was_cmt" -eq 1 ]  && ! is_svc_active cmt          && set_service cmt 1
                [ "$was_upnp" -eq 1 ] && ! is_svc_active upnp_server  && set_service upnp_server 1
                [ "$was_sc" -eq 1 ]   && ! is_svc_active scream       && set_service scream 1
                [ "$was_oa" -eq 1 ]   && ! is_svc_active oaat         && set_service oaat 1
            fi
            set_celmusperos_value "celmusper" "$val"
            ;;
        celcast)
            if [ "$val" = "1" ]; then
                cel_start celcast
                set_celmusperos_value "celcast" "1"
            else
                cel_stop celcast
                set_celmusperos_value "celcast" "0"
            fi
            ;;
        roon_server)
            if [ "$val" = "1" ]; then
                local pos
                pos=$(get_celmusperos_value "roon_server_position")
                if [ "$pos" = "1" ] && [ -x "/celmusper/RoonServer/start.sh" ]; then
                    cel_start roonserverram
                else
                    cel_start roonserver
                fi
                set_celmusperos_value "roon_server" "1"
            else
                cel_stop roonserverram
                cel_stop roonserver
                set_celmusperos_value "roon_server" "0"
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
        tune_server)
            if [ "$val" = "1" ]; then
                if [ ! -x "/musicapps/TuneServer/tune-server" ]; then
                    SET_ERROR_MSG="Tune Server is not installed yet — open Tune Server (>) and click Install"
                    return 2
                fi
                if ! cel_start tuneserver; then
                    SET_ERROR_MSG="Failed to start Tune Server (see /var/log/tuneserver.log)"
                    return 2
                fi
                set_celmusperos_value "tune_server" "1"
            else
                cel_stop tuneserver
                set_celmusperos_value "tune_server" "0"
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
                echo "1" > /run/cmsp_active
            else
                cel_stop cmt
                rm -f /run/cmsp_active
            fi
            ;;
        upnp_server)
            if [ "$val" = "1" ]; then
                cel_start minidlna
                cel_start minidlnaop 2>/dev/null || true
                set_celmusperos_value "upnp_server" "1"
            else
                cel_stop minidlna
                set_celmusperos_value "upnp_server" "0"
            fi
            ;;
        scream)
            if [ "$val" = "1" ]; then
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

emit_status() {
    local ok="$1" msg="$2"
    local cm_act cc_act rs_act rb_act ts_act naa_act cmt_act upnp_act sc_act oa_act
    cm_act=$(bool_json is_svc_active celmusper)
    cc_act=$(bool_json is_svc_active celcast)
    rs_act=$(bool_json is_svc_active roon_server)
    rb_act=$(bool_json is_svc_active roon_bridge)
    ts_act=$(bool_json is_svc_active tune_server)
    naa_act=$(bool_json is_svc_active hqplayer_naa)
    cmt_act=$(bool_json is_svc_active cmt)
    upnp_act=$(bool_json is_svc_active upnp_server)
    sc_act=$(bool_json is_svc_active scream)
    oa_act=$(bool_json is_svc_active oaat)

    local cm_en cc_en rs_en rb_en ts_en naa_en upnp_en sc_en oa_en rs_pos ts_pos
    cm_en=$(conf_bool_json celmusper)
    cc_en=$(conf_bool_json celcast)
    rs_en=$(conf_bool_json roon_server)
    rb_en=$(conf_bool_json roon_bridge)
    ts_en=$(conf_bool_json tune_server)
    naa_en=$(conf_bool_json hqplayer_naa)
    upnp_en=$(conf_bool_json upnp_server)
    sc_en=$(conf_bool_json scream)
    oa_en=$(conf_bool_json oaat)
    rs_pos=$(get_celmusperos_value "roon_server_position")
    [ -z "$rs_pos" ] && rs_pos="0"
    ts_pos=$(get_celmusperos_value "tune_server_position")
    [ "$ts_pos" = "1" ] || ts_pos="0"

    local ts_inst="false" ts_ver="" ts_flv="standard" ts_port="8888"
    if [ -x "/musicapps/TuneServer/tune-server" ]; then
        ts_inst="true"
        ts_ver=$(cat /musicapps/TuneServer/.installed_version 2>/dev/null | tr -d '\r\n"\\' || true)
        ts_flv=$(cat /musicapps/TuneServer/.installed_flavor 2>/dev/null | tr -d '\r\n"\\' || true)
        [ -z "$ts_flv" ] && ts_flv="standard"
    fi
    if [ -f "/musicapps/celmusper/etc/tuneserver.conf" ]; then
        local _p
        _p=$(sed -n 's/^[[:space:]]*port[[:space:]]*=[[:space:]]*\([0-9][0-9]*\)[[:space:]]*$/\1/p' /musicapps/celmusper/etc/tuneserver.conf | tail -n 1)
        [ -n "$_p" ] && ts_port="$_p"
    fi
    if [ "$ts_act" = "true" ]; then
        local _h _lv
        _h=$(curl -sf --max-time 1 "http://127.0.0.1:${ts_port}/api/v1/system/health" 2>/dev/null || true)
        _lv=$(printf '%s' "$_h" | sed -n 's/.*"version"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -1)
        [ -n "$_lv" ] && ts_ver="$_lv"
    fi

    cat <<EOF
{
  "success": ${ok},
  "message": "${msg}",
  "services": {
    "celmusper":    { "active": ${cm_act},   "enabled": ${cm_en} },
    "celcast":      { "active": ${cc_act},   "enabled": ${cc_en} },
    "roon_server":  { "active": ${rs_act},   "enabled": ${rs_en}, "position": "${rs_pos}" },
    "roon_bridge":  { "active": ${rb_act},   "enabled": ${rb_en} },
    "tune_server":  { "active": ${ts_act},   "enabled": ${ts_en}, "installed": ${ts_inst}, "position": "${ts_pos}", "port": "${ts_port}", "version": "${ts_ver}", "flavor": "${ts_flv}" },
    "hqplayer_naa": { "active": ${naa_act},  "enabled": ${naa_en} },
    "cmt":          { "active": ${cmt_act},  "enabled": ${cmt_act} },
    "upnp_server":  { "active": ${upnp_act}, "enabled": ${upnp_en} },
    "scream":       { "active": ${sc_act},   "enabled": ${sc_en} },
    "oaat":         { "active": ${oa_act},   "enabled": ${oa_en} }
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
        SET_ERROR_MSG=""
        if ! set_service "$SVC" "$ENABLED"; then
            emit_status false "${SET_ERROR_MSG:-Unknown service: ${SVC}}"
            exit 0
        fi
        sleep 1
        sync
        emit_status true "Updated ${SVC}=${ENABLED}"
        ;;
    all_off)
        for s in celcast roon_server roon_bridge tune_server hqplayer_naa cmt upnp_server scream oaat celmusper; do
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
