#!/bin/bash
#
# endpoint_extra_ctl.sh — Configuration API for Scream and OAAT (tune-bridge) endpoints
#
# Invoked via POST /api/action?action=/celmusper/sbin/home/endpoint_extra_ctl.sh
# Stdin JSON:
#   {"op":"get_config"}
#   {"op":"save_scream","device":"hw:0,0","mode":"multicast","group":"239.255.77.77","port":"4010","latency":"50","iface":"eno1"}
#   {"op":"save_oaat","name":"Gustard S26","audio_device":"hw:CARD=Output,DEV=0","dsd":"0","port":"9740"}
#   {"op":"get_roon_drivers"}
#   {"op":"save_roon_drivers","oaat_driver":"1|0","oaat_fec":"0|16|8|4","oaat_max_bits":"24|32","cmsp_driver":"1|0","raat_flac":"1|0","block_telemetry":"0|1"}

source "/celmusper/sbin/utils/platform_utils.sh"
source "/celmusper/sbin/utils/json_utils.sh"

SCREAM_CONF="/musicapps/celmusper/etc/scream.conf"
OAAT_CONF="/musicapps/celmusper/etc/oaat.conf"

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

read_scream_conf() {
    sc_device="plughw:0,0"
    sc_mode="multicast"
    sc_group="239.255.77.77"
    sc_port="4010"
    sc_latency="50"
    sc_iface="eno1"
    if [ -f "$SCREAM_CONF" ]; then
        while IFS='=' read -r k v; do
            k="${k%%#*}"
            k="${k//[[:space:]]/}"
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
    oa_name="Gustard S26"
    oa_device=""
    oa_dsd="1"
    oa_port="9740"
    if [ -f "$OAAT_CONF" ]; then
        while IFS='=' read -r k v; do
            k="${k%%#*}"
            k="${k//[[:space:]]/}"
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

read_roon_drivers_state() {
    rd_oaat_en=$(get_celmusperos_value "roon_oaat_driver")
    rd_oaat_fec=$(get_celmusperos_value "roon_oaat_fec")
    rd_oaat_bits=$(get_celmusperos_value "roon_oaat_max_bits")
    rd_cmsp_en=$(get_celmusperos_value "roon_cmsp_driver")
    rd_raat_flac=$(get_celmusperos_value "roon_raat_flac")
    rd_block_tel=$(get_celmusperos_value "roon_block_telemetry")
    [ "$rd_oaat_en" != "0" ] && rd_oaat_en="1"
    case "$rd_oaat_fec" in 0|16|8|4) ;; *) rd_oaat_fec="0" ;; esac
    case "$rd_oaat_bits" in 24|32) ;; *) rd_oaat_bits="32" ;; esac
    [ "$rd_cmsp_en" != "0" ] && rd_cmsp_en="1"
    [ "$rd_raat_flac" != "0" ] && rd_raat_flac="1"
    [ "$rd_block_tel" = "1" ] || rd_block_tel="0"

    rd_roon_running="false"
    if cel_is_active roonserver || cel_is_active roonserverram; then
        rd_roon_running="true"
    fi
    rd_rb_running="false"
    if cel_is_active roonbridge; then
        rd_rb_running="true"
    fi

    rd_oaat_loaded="false"
    rd_oaat_fec_live=""
    rd_oaat_bits_live=""
    rd_cmsp_loaded="false"
    rd_raat_flac_disabled="false"
    rd_tel_blocked_live="false"
    rd_rb_tel_blocked_live="false"
    if [ "$rd_roon_running" = "true" ] || [ "$rd_rb_running" = "true" ]; then
        local cfile pid cmd env_f env_b
        for cfile in /proc/[0-9]*/cmdline; do
            [ -r "$cfile" ] || continue
            cmd=$(tr '\0' ' ' < "$cfile" 2>/dev/null) || continue
            case "$cmd" in
                *"/RoonServer/"*)
                    pid="${cfile#/proc/}"
                    pid="${pid%/cmdline}"
                    if grep -q "libasound_module_pcm_oaat.so" "/proc/${pid}/maps" 2>/dev/null; then
                        rd_oaat_loaded="true"
                        if [ -r "/proc/${pid}/environ" ]; then
                            env_f=$(tr '\0' '\n' < "/proc/${pid}/environ" 2>/dev/null | sed -n 's/^OAAT_FEC_GROUP_SIZE=//p' | tail -n 1)
                            env_b=$(tr '\0' '\n' < "/proc/${pid}/environ" 2>/dev/null | sed -n 's/^OAAT_MAX_PCM_BITS=//p' | tail -n 1)
                            [ -n "$env_f" ] && rd_oaat_fec_live="$env_f"
                            [ -n "$env_b" ] && rd_oaat_bits_live="$env_b"
                        fi
                    fi
                    if grep -q "libasound_module_pcm_cmsp.so" "/proc/${pid}/maps" 2>/dev/null; then
                        rd_cmsp_loaded="true"
                    fi
                    case "$cmd" in
                        *"-bit:roon.broker.raat_flac=false"*)
                            rd_raat_flac_disabled="true"
                            ;;
                    esac
                    case "$cmd" in
                        *"-nopush=1"*)
                            rd_tel_blocked_live="true"
                            ;;
                    esac
                    ;;
                *"RoonBridgeHelper"*|*"/RoonBridge/"*)
                    case "$cmd" in
                        *"-nopush=1"*)
                            rd_rb_tel_blocked_live="true"
                            ;;
                    esac
                    ;;
            esac
        done
    fi
}

emit_roon_drivers() {
    local ok="$1" msg="$2"
    read_roon_drivers_state
    cat <<EOF
{
  "success": ${ok},
  "message": "$(json_esc "$msg")",
  "roon_drivers": {
    "oaat_enabled": "${rd_oaat_en}",
    "oaat_fec": "${rd_oaat_fec}",
    "oaat_max_bits": "${rd_oaat_bits}",
    "oaat_fec_live": "$(json_esc "$rd_oaat_fec_live")",
    "oaat_max_bits_live": "$(json_esc "$rd_oaat_bits_live")",
    "cmsp_enabled": "${rd_cmsp_en}",
    "raat_flac_enabled": "${rd_raat_flac}",
    "block_telemetry": "${rd_block_tel}",
    "roon_running": ${rd_roon_running},
    "roon_bridge_running": ${rd_rb_running},
    "oaat_loaded": ${rd_oaat_loaded},
    "cmsp_loaded": ${rd_cmsp_loaded},
    "raat_flac_disabled_live": ${rd_raat_flac_disabled},
    "telemetry_blocked_live": ${rd_tel_blocked_live},
    "roon_bridge_telemetry_blocked_live": ${rd_rb_tel_blocked_live}
  }
}
EOF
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

build_alsa_devices_json() {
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
                    id="plughw:${card},${dev}"
                    if [ "$first" -eq 0 ]; then items="${items},"; fi
                    items="${items}{\"id\":\"$(json_esc "$id")\",\"label\":\"$(json_esc "$label")\"}"
                    first=0
                fi
                ;;
        esac
    done < <(aplay -l 2>/dev/null)
    if [ "$first" -eq 1 ]; then
        items='{"id":"plughw:0,0","label":"Gustard Digital Output"}'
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

emit_config() {
    local ok="$1" msg="$2"
    read_scream_conf
    read_oaat_conf
    local alsa_json oaat_json
    alsa_json=$(build_alsa_devices_json)
    oaat_json=$(build_oaat_devices_json)

    cat <<EOF
{
  "success": ${ok},
  "message": "$(json_esc "$msg")",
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
  "alsa_devices": ${alsa_json},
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

        [ -z "$n_name" ] && n_name="Gustard S26"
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
    get_roon_drivers)
        emit_roon_drivers true "OK"
        ;;
    save_roon_drivers)
        n_oaat=$(sanitize_val "$(get_json_value "$JSON_INPUT" "oaat_driver")")
        n_oaat_fec=$(sanitize_val "$(get_json_value "$JSON_INPUT" "oaat_fec")")
        n_oaat_bits=$(sanitize_val "$(get_json_value "$JSON_INPUT" "oaat_max_bits")")
        n_cmsp=$(sanitize_val "$(get_json_value "$JSON_INPUT" "cmsp_driver")")
        n_raat_flac=$(sanitize_val "$(get_json_value "$JSON_INPUT" "raat_flac")")
        n_block_tel=$(sanitize_val "$(get_json_value "$JSON_INPUT" "block_telemetry")")
        [ "$n_oaat" != "0" ] && n_oaat="1"
        if [ -z "$n_oaat_fec" ]; then
            n_oaat_fec=$(get_celmusperos_value "roon_oaat_fec")
        fi
        case "$n_oaat_fec" in 0|16|8|4) ;; *) n_oaat_fec="0" ;; esac
        if [ -z "$n_oaat_bits" ]; then
            n_oaat_bits=$(get_celmusperos_value "roon_oaat_max_bits")
        fi
        case "$n_oaat_bits" in 24|32) ;; *) n_oaat_bits="32" ;; esac
        [ "$n_cmsp" != "0" ] && n_cmsp="1"
        if [ -z "$n_raat_flac" ]; then
            n_raat_flac=$(get_celmusperos_value "roon_raat_flac")
        fi
        [ "$n_raat_flac" != "0" ] && n_raat_flac="1"
        if [ -z "$n_block_tel" ]; then
            n_block_tel=$(get_celmusperos_value "roon_block_telemetry")
        fi
        [ "$n_block_tel" = "1" ] || n_block_tel="0"

        set_celmusperos_value "roon_oaat_driver" "$n_oaat"
        set_celmusperos_value "roon_oaat_fec" "$n_oaat_fec"
        set_celmusperos_value "roon_oaat_max_bits" "$n_oaat_bits"
        set_celmusperos_value "roon_cmsp_driver" "$n_cmsp"
        set_celmusperos_value "roon_raat_flac" "$n_raat_flac"
        set_celmusperos_value "roon_block_telemetry" "$n_block_tel"
        # Keep custom /musicapps/celmusper/etc/oaat_driver.toml synced if present
        if [ -f /musicapps/celmusper/etc/oaat_driver.toml ]; then
            if grep -q '^[[:space:]]*fec_group_size[[:space:]]*=' /musicapps/celmusper/etc/oaat_driver.toml; then
                sed -i "s/^[[:space:]]*fec_group_size[[:space:]]*=.*/fec_group_size = ${n_oaat_fec}/" /musicapps/celmusper/etc/oaat_driver.toml
            else
                printf '\nfec_group_size = %s\n' "$n_oaat_fec" >> /musicapps/celmusper/etc/oaat_driver.toml
            fi
            if grep -q '^[[:space:]]*max_pcm_bits[[:space:]]*=' /musicapps/celmusper/etc/oaat_driver.toml; then
                sed -i "s/^[[:space:]]*max_pcm_bits[[:space:]]*=.*/max_pcm_bits = ${n_oaat_bits}/" /musicapps/celmusper/etc/oaat_driver.toml
            else
                printf 'max_pcm_bits = %s\n' "$n_oaat_bits" >> /musicapps/celmusper/etc/oaat_driver.toml
            fi
        fi
        sync

        restarted_parts=""
        if cel_is_active roonserverram; then
            cel_restart roonserverram >/dev/null 2>&1
            restarted_parts="Roon Server (RAM mode)"
        elif cel_is_active roonserver; then
            cel_restart roonserver >/dev/null 2>&1
            restarted_parts="Roon Server"
        fi
        if cel_is_active roonbridge; then
            cel_restart roonbridge >/dev/null 2>&1
            restarted_parts="${restarted_parts:+${restarted_parts} & }Roon Bridge"
        fi

        if [ -n "$restarted_parts" ]; then
            for _i in 1 2 3 4 5 6; do
                sleep 1
                read_roon_drivers_state
                _ok=1
                if [ "$rd_roon_running" = "true" ]; then
                    { { [ "$n_oaat" = "1" ] && [ "$rd_oaat_loaded" = "true" ]; } || { [ "$n_oaat" = "0" ] && [ "$rd_oaat_loaded" = "false" ]; }; } || _ok=0
                    if [ "$n_oaat" = "1" ]; then
                        { [ "$rd_oaat_fec_live" = "$n_oaat_fec" ] && [ "$rd_oaat_bits_live" = "$n_oaat_bits" ]; } || _ok=0
                    fi
                    { { [ "$n_cmsp" = "1" ] && [ "$rd_cmsp_loaded" = "true" ]; } || { [ "$n_cmsp" = "0" ] && [ "$rd_cmsp_loaded" = "false" ]; }; } || _ok=0
                    { { [ "$n_raat_flac" = "0" ] && [ "$rd_raat_flac_disabled" = "true" ]; } || { [ "$n_raat_flac" = "1" ] && [ "$rd_raat_flac_disabled" = "false" ]; }; } || _ok=0
                    { { [ "$n_block_tel" = "1" ] && [ "$rd_tel_blocked_live" = "true" ]; } || { [ "$n_block_tel" = "0" ] && [ "$rd_tel_blocked_live" = "false" ]; }; } || _ok=0
                fi
                if [ "$rd_rb_running" = "true" ]; then
                    { { [ "$n_block_tel" = "1" ] && [ "$rd_rb_tel_blocked_live" = "true" ]; } || { [ "$n_block_tel" = "0" ] && [ "$rd_rb_tel_blocked_live" = "false" ]; }; } || _ok=0
                fi
                [ "$_ok" -eq 1 ] && break
            done
            emit_roon_drivers true "Saved and restarted ${restarted_parts}"
        else
            emit_roon_drivers true "Saved (will apply when Roon starts)"
        fi
        ;;
    *)
        emit_config false "Unknown op: ${OP}"
        ;;
esac
exit 0
