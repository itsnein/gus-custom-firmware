#!/bin/bash
#
# endpoint_extra_ctl.sh — Configuration API for Scream, OAAT, Squeezelite,
# CelCast Volume Mode, and Roon Bridge 1.8 Factory Restore (GDAC 5.1.0)
#
# Invoked via POST /api/action?action=/celmusper/sbin/home/endpoint_extra_ctl.sh

source "/celmusper/sbin/utils/platform_utils.sh"
source "/celmusper/sbin/utils/json_utils.sh"

SCREAM_CONF="/musicapps/celmusper/etc/scream.conf"
OAAT_CONF="/musicapps/celmusper/etc/oaat.conf"
SQUEEZE_CONF="/musicapps/celmusper/etc/squeezelite.conf"
ROONBRIDGE_CONF="/musicapps/celmusper/etc/roonbridge.conf"

JSON_INPUT=$(cat)
OP=$(get_json_value "$JSON_INPUT" "op")
[ -z "$OP" ] && OP="get_config"

json_esc() {
    local s="$1"
    s="${s//\\/\\\\}"
    s="${s//\"/\\\"}"
    s="${s//$'\n'/ }"
    s="${s//$'\r'/}"
    printf '%s' "$s"
}

sanitize_val() {
    printf '%s' "$1" | tr -d '\r\n`$;|'
}

default_device_name() {
    local v m
    v=$(get_model_value "vendor_name" 2>/dev/null)
    m=$(get_model_name 2>/dev/null)
    if [ -n "$v" ] && [ -n "$m" ]; then
        echo "${v} ${m}"
    elif [ -n "$m" ]; then
        echo "$m"
    else
        hostname 2>/dev/null || echo "CelMusperOS"
    fi
}

friendly_card_name() {
    local card="$1"
    local longname name
    longname=$(grep -A1 "^[ ]*${card} \[" /proc/asound/cards 2>/dev/null | tail -1 \
        | sed -nE 's|^[[:space:]]+(.*) at usb-.*|\1|p')
    if [ -n "$longname" ]; then
        name=$(echo "$longname" | awk '{
            n = split($0, t, " ")
            if (n >= 2 && t[1] == t[2]) {
                out = t[2]
                for (i = 3; i <= n; i++) out = out " " t[i]
                print out
            } else {
                print $0
            }
        }')
    fi
    if [ -z "$name" ]; then
        name=$(aplay -l 2>/dev/null | sed -n "s/^card ${card}: [^[]*\[\([^]]*\)\].*/\1/p" | head -1)
    fi
    [ -z "$name" ] && name="Audio Card ${card}"
    printf '%s' "$name"
}

read_scream_conf() {
    sc_device="plughw:0,0"
    sc_mode="multicast"
    sc_group="239.255.77.77"
    sc_port="4010"
    sc_latency="50"
    sc_iface="eth0"
    if [ -f "$SCREAM_CONF" ]; then
        while IFS='=' read -r k v; do
            k="${k%%#*}"; k="${k//[[:space:]]/}"
            [ -z "$k" ] && continue
            v="${v%$'\r'}"
            case "$k" in
                device)  [ -n "$v" ] && sc_device="$v" ;;
                mode)    [ -n "$v" ] && sc_mode="$v" ;;
                group)   [ -n "$v" ] && sc_group="$v" ;;
                port)    [ -n "$v" ] && sc_port="$v" ;;
                latency) [ -n "$v" ] && sc_latency="$v" ;;
                iface)   sc_iface="$v" ;;
            esac
        done < "$SCREAM_CONF"
    fi
}

read_oaat_conf() {
    oa_name="$(default_device_name)"
    oa_device=""
    oa_dsd="1"
    oa_port="9740"
    if [ -f "$OAAT_CONF" ]; then
        while IFS='=' read -r k v; do
            k="${k%%#*}"; k="${k//[[:space:]]/}"
            [ -z "$k" ] && continue
            v="${v%$'\r'}"
            case "$k" in
                name)         [ -n "$v" ] && oa_name="$v" ;;
                audio_device) oa_device="$v" ;;
                dsd)          [ -n "$v" ] && oa_dsd="$v" ;;
                port)         [ -n "$v" ] && oa_port="$v" ;;
            esac
        done < "$OAAT_CONF"
    fi
}

read_squeeze_conf() {
    sq_name="$(default_device_name)"
    sq_device="hw:0,0"
    sq_server=""
    sq_dsd="dop"
    if [ -f "$SQUEEZE_CONF" ]; then
        while IFS='=' read -r k v; do
            k="${k%%#*}"; k="${k//[[:space:]]/}"
            [ -z "$k" ] && continue
            v="${v%$'\r'}"
            case "$k" in
                name)   [ -n "$v" ] && sq_name="$v" ;;
                device) [ -n "$v" ] && sq_device="$v" ;;
                server) sq_server="$v" ;;
                dsd)    [ -n "$v" ] && sq_dsd="$v" ;;
            esac
        done < "$SQUEEZE_CONF"
    fi
}

build_alsa_devices_json() {
    local prefix="$1"
    local items="" first=1 line card dev label id usb_idx=0
    while IFS= read -r line; do
        case "$line" in
            card\ *)
                card=$(echo "$line" | sed -n 's/^card \([0-9][0-9]*\):.*/\1/p')
                dev=$(echo "$line" | sed -n 's/.*device \([0-9][0-9]*\):.*/\1/p')
                if [ -n "$card" ] && [ -n "$dev" ]; then
                    label=$(friendly_card_name "$card")
                    if [ "$card" != "0" ]; then
                        usb_idx=$((usb_idx + 1))
                        label="USB${usb_idx} — ${label}"
                    fi
                    id="${prefix}:${card},${dev}"
                    if [ "$first" -eq 0 ]; then items="${items},"; fi
                    items="${items}{\"id\":\"$(json_esc "$id")\",\"label\":\"$(json_esc "$label")\"}"
                    first=0
                fi
                ;;
        esac
    done < <(aplay -l 2>/dev/null)
    if [ "$first" -eq 1 ]; then
        items="{\"id\":\"${prefix}:0,0\",\"label\":\"Internal DAC\"}"
    fi
    printf '[%s]' "$items"
}

build_oaat_devices_json() {
    local items='{"id":"","label":"Auto (Default Output)"}'
    local in_names=0 line trimmed card_id card_num label usb_idx=0
    if [ -x /celmusper/bin/tune-bridge ]; then
        while IFS= read -r line; do
            case "$line" in
                *"Usable names for --audio-device"*)
                    in_names=1
                    continue
                    ;;
            esac
            if [ "$in_names" -eq 1 ]; then
                trimmed=$(echo "$line" | sed 's/^[[:space:]]*//;s/[[:space:]]*$//')
                [ -z "$trimmed" ] && continue
                card_id=$(echo "$trimmed" | sed -n 's/.*CARD=\([^,:]*\).*/\1/p')
                case "$trimmed" in
                    sysdefault:CARD=*)
                        [ -n "$card_id" ] && trimmed="hw:CARD=${card_id},DEV=0"
                        ;;
                esac
                label="$trimmed"
                if [ -n "$card_id" ]; then
                    card_num=$(grep -E "^[ ]*[0-9]+ \[${card_id}[ ]*\]" /proc/asound/cards 2>/dev/null | awk '{print $1}' | head -1)
                    if [ -n "$card_num" ]; then
                        label=$(friendly_card_name "$card_num")
                        if [ "$card_num" != "0" ]; then
                            usb_idx=$((usb_idx + 1))
                            label="USB${usb_idx} — ${label}"
                        fi
                    fi
                fi
                items="${items},{\"id\":\"$(json_esc "$trimmed")\",\"label\":\"$(json_esc "$label")\"}"
            fi
        done < <(/celmusper/bin/tune-bridge endpoint --list-devices 2>/dev/null)
    fi
    printf '[%s]' "$items"
}

read_roonbridge_conf() {
    rb_mode="memfix"
    rb_block_tel="0"
    if [ -f "$ROONBRIDGE_CONF" ]; then
        while IFS='=' read -r k v; do
            k="${k%%#*}"; k="${k//[[:space:]]/}"
            [ -z "$k" ] && continue
            v="${v%$'\r'}"
            case "$k" in
                mode)
                    case "$v" in
                        memfix|memfix_raw_pcm|stock) rb_mode="$v" ;;
                    esac
                    ;;
                block_telemetry)
                    [ "$v" = "1" ] && rb_block_tel="1" || rb_block_tel="0"
                    ;;
            esac
        done < "$ROONBRIDGE_CONF"
    fi

    rb_running="false"
    rb_raat_seen="false"
    rb_helper_seen="false"
    rb_memfix_loaded="false"
    rb_raw_pcm_active="false"
    rb_tel_blocked_live="false"
    if cel_is_active roonbridge; then
        rb_running="true"
        local cfile pid cmd
        for cfile in /proc/[0-9]*/cmdline; do
            [ -r "$cfile" ] || continue
            cmd=$(tr '\0' ' ' < "$cfile" 2>/dev/null) || continue
            case "$cmd" in
                *"RAATServer"*)
                    rb_raat_seen="true"
                    pid="${cfile#/proc/}"
                    pid="${pid%/cmdline}"
                    if grep -q "libraat_memfix.so" "/proc/${pid}/maps" 2>/dev/null; then
                        rb_memfix_loaded="true"
                        if tr '\0' '\n' < "/proc/${pid}/environ" 2>/dev/null | grep -q "^RAAT_DISABLE_WIRE_FLAC=1$"; then
                            rb_raw_pcm_active="true"
                        fi
                    fi
                    ;;
                *"RoonBridgeHelper"*|*"/RoonBridge/"*)
                    rb_helper_seen="true"
                    case "$cmd" in
                        *"-nopush=1"*)
                            rb_tel_blocked_live="true"
                            ;;
                    esac
                    ;;
            esac
        done
    fi
}

get_celcast_vol_mode() {
    local v
    v=$(get_celcast_value "audio" "disable_softvol" 2>/dev/null)
    if [ "$v" = "true" ] || [ "$v" = "1" ]; then
        echo "fixed"
    else
        echo "software"
    fi
}

emit_config() {
    local ok="$1" msg="$2"
    read_scream_conf
    read_oaat_conf
    read_squeeze_conf
    read_roonbridge_conf
    local plughw_json hw_json oaat_json cc_vol
    plughw_json=$(build_alsa_devices_json "plughw")
    hw_json=$(build_alsa_devices_json "hw")
    oaat_json=$(build_oaat_devices_json)
    cc_vol=$(get_celcast_vol_mode)

    cat <<EOF
{
  "success": ${ok},
  "message": "$(json_esc "$msg")",
  "celcast_volume_mode": "${cc_vol}",
  "roon_bridge": {
    "mode": "$(json_esc "$rb_mode")",
    "block_telemetry": "${rb_block_tel}",
    "running": ${rb_running},
    "memfix_loaded": ${rb_memfix_loaded},
    "raw_pcm_active": ${rb_raw_pcm_active},
    "telemetry_blocked_live": ${rb_tel_blocked_live}
  },
  "scream": {
    "device": "$(json_esc "$sc_device")",
    "mode": "$(json_esc "$sc_mode")",
    "group": "$(json_esc "$sc_group")",
    "port": "$(json_esc "$sc_port")",
    "latency": "$(json_esc "$sc_latency")",
    "iface": "$(json_esc "$sc_iface")"
  },
  "oaat": {
    "name": "$(json_esc "$oa_name")",
    "audio_device": "$(json_esc "$oa_device")",
    "dsd": "$(json_esc "$oa_dsd")",
    "port": "$(json_esc "$oa_port")"
  },
  "squeezelite": {
    "name": "$(json_esc "$sq_name")",
    "device": "$(json_esc "$sq_device")",
    "server": "$(json_esc "$sq_server")",
    "dsd": "$(json_esc "$sq_dsd")"
  },
  "alsa_devices": ${plughw_json},
  "hw_devices": ${hw_json},
  "oaat_devices": ${oaat_json}
}
EOF
}

case "$OP" in
    get_config)
        emit_config true "OK"
        ;;
    save_scream)
        read_scream_conf
        n_device=$(sanitize_val "$(get_json_value "$JSON_INPUT" "device")")
        n_mode=$(sanitize_val "$(get_json_value "$JSON_INPUT" "mode")")
        n_group=$(sanitize_val "$(get_json_value "$JSON_INPUT" "group")")
        n_port=$(sanitize_val "$(get_json_value "$JSON_INPUT" "port")")
        n_latency=$(sanitize_val "$(get_json_value "$JSON_INPUT" "latency")")
        n_iface=$(sanitize_val "$(get_json_value "$JSON_INPUT" "iface")")

        [ -z "$n_device" ] && n_device="$sc_device"
        [ "$n_mode" != "unicast" ] && n_mode="multicast"
        [ -z "$n_group" ] && n_group="$sc_group"
        [ -z "$n_port" ] && n_port="$sc_port"
        [ -z "$n_latency" ] && n_latency="$sc_latency"

        if ! [[ "$n_port" =~ ^[0-9]+$ ]] || [ "$n_port" -lt 1024 ] || [ "$n_port" -gt 65535 ]; then
            emit_config false "Invalid Scream port (must be 1024-65535)"
            exit 0
        fi
        if ! [[ "$n_latency" =~ ^[0-9]+$ ]] || [ "$n_latency" -lt 10 ] || [ "$n_latency" -gt 500 ]; then
            emit_config false "Invalid Scream latency (must be 10-500 ms)"
            exit 0
        fi

        mkdir -p /musicapps/celmusper/etc
        cat > "$SCREAM_CONF" <<EOF
device=${n_device}
mode=${n_mode}
group=${n_group}
port=${n_port}
latency=${n_latency}
iface=${n_iface}
EOF
        sync
        if cel_is_active scream; then
            cel_restart scream
            emit_config true "Scream settings saved and service restarted"
        else
            emit_config true "Scream settings saved"
        fi
        ;;
    save_oaat)
        read_oaat_conf
        n_name=$(sanitize_val "$(get_json_value "$JSON_INPUT" "name")")
        n_device=$(sanitize_val "$(get_json_value "$JSON_INPUT" "audio_device")")
        case "$n_device" in
            sysdefault:CARD=*)
                _c="${n_device#sysdefault:CARD=}"; _c="${_c%%,*}"
                [ -n "$_c" ] && n_device="hw:CARD=${_c},DEV=0"
                ;;
        esac
        n_dsd=$(sanitize_val "$(get_json_value "$JSON_INPUT" "dsd")")
        n_port=$(sanitize_val "$(get_json_value "$JSON_INPUT" "port")")

        [ -z "$n_name" ] && n_name="$(default_device_name)"
        [ "$n_dsd" != "1" ] && n_dsd="0"
        [ -z "$n_port" ] && n_port="$oa_port"

        if ! [[ "$n_port" =~ ^[0-9]+$ ]] || [ "$n_port" -lt 1024 ] || [ "$n_port" -gt 65535 ]; then
            emit_config false "Invalid OAAT port (must be 1024-65535)"
            exit 0
        fi

        mkdir -p /musicapps/celmusper/etc
        cat > "$OAAT_CONF" <<EOF
name=${n_name}
audio_device=${n_device}
dsd=${n_dsd}
port=${n_port}
EOF
        sync
        if cel_is_active oaat; then
            cel_restart oaat
            emit_config true "OAAT settings saved and service restarted"
        else
            emit_config true "OAAT settings saved"
        fi
        ;;
    save_squeezelite)
        read_squeeze_conf
        n_name=$(sanitize_val "$(get_json_value "$JSON_INPUT" "name")")
        n_device=$(sanitize_val "$(get_json_value "$JSON_INPUT" "device")")
        n_server=$(sanitize_val "$(get_json_value "$JSON_INPUT" "server")")
        n_dsd=$(sanitize_val "$(get_json_value "$JSON_INPUT" "dsd")")

        [ -z "$n_name" ] && n_name="$(default_device_name)"
        [ -z "$n_device" ] && n_device="$sq_device"
        case "$n_dsd" in
            dop|u32be|u32le|off) ;;
            *) n_dsd="dop" ;;
        esac

        mkdir -p /musicapps/celmusper/etc
        cat > "$SQUEEZE_CONF" <<EOF
name=${n_name}
device=${n_device}
server=${n_server}
dsd=${n_dsd}
EOF
        sync
        if cel_is_active squeezelite; then
            cel_restart squeezelite
            emit_config true "Squeezelite settings saved and service restarted"
        else
            emit_config true "Squeezelite settings saved"
        fi
        ;;
    save_roon_bridge)
        read_roonbridge_conf
        n_mode=$(sanitize_val "$(get_json_value "$JSON_INPUT" "mode")")
        n_block_tel=$(sanitize_val "$(get_json_value "$JSON_INPUT" "block_telemetry")")
        case "$n_mode" in
            memfix|memfix_raw_pcm|stock) ;;
            *)
                emit_config false "Invalid Roon Bridge mode: ${n_mode}"
                exit 0
                ;;
        esac
        if [ -z "$n_block_tel" ]; then
            n_block_tel="$rb_block_tel"
        fi
        [ "$n_block_tel" = "1" ] || n_block_tel="0"

        mkdir -p /musicapps/celmusper/etc
        cat > "$ROONBRIDGE_CONF" <<EOF
mode=${n_mode}
block_telemetry=${n_block_tel}
EOF
        sync
        if cel_is_active roonbridge; then
            cel_restart roonbridge >/dev/null 2>&1
            for _i in 1 2 3 4 5 6; do
                sleep 1
                read_roonbridge_conf
                if [ "$rb_raat_seen" = "true" ]; then
                    _mode_ok=0
                    if [ "$n_mode" = "memfix_raw_pcm" ] && [ "$rb_memfix_loaded" = "true" ] && [ "$rb_raw_pcm_active" = "true" ]; then
                        _mode_ok=1
                    elif [ "$n_mode" = "memfix" ] && [ "$rb_memfix_loaded" = "true" ] && [ "$rb_raw_pcm_active" = "false" ]; then
                        _mode_ok=1
                    elif [ "$n_mode" = "stock" ] && [ "$rb_memfix_loaded" = "false" ]; then
                        _mode_ok=1
                    fi
                    _tel_ok=0
                    if { [ "$n_block_tel" = "1" ] && [ "$rb_tel_blocked_live" = "true" ]; } || \
                       { [ "$n_block_tel" = "0" ] && [ "$rb_tel_blocked_live" = "false" ]; }; then
                        _tel_ok=1
                    fi
                    if [ "$_mode_ok" -eq 1 ] && [ "$_tel_ok" -eq 1 ]; then
                        break
                    fi
                fi
            done
            emit_config true "Roon Bridge settings saved and service restarted"
        else
            emit_config true "Roon Bridge settings saved (will apply when Roon Bridge starts)"
        fi
        ;;
    *)
        emit_config false "Unknown op: ${OP}"
        ;;
esac
exit 0
