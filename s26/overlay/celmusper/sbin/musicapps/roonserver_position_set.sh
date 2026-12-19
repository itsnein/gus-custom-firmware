#!/bin/bash
#
# roonserver_position_set.sh — Live no-reboot Disk <-> RAM switching for Roon Server
#
# Stdin JSON: {"position": "0"|"1"} (0 = Disk, 1 = RAM)
#

source "/celmusper/sbin/utils/platform_utils.sh"
source "/celmusper/sbin/utils/json_utils.sh"

JSON_STRING=$(cat)

if [ -z "${JSON_STRING}" ]; then
    cat <<EOF
{
  "success": false,
  "reboot-required": false,
  "error-code": "E066",
  "message": "Position parameter is required"
}
EOF
    exit 0
fi

POSITION_VALUE=$(get_json_value "${JSON_STRING}" "position")

if [ "${POSITION_VALUE}" != "0" ] && [ "${POSITION_VALUE}" != "1" ]; then
    cat <<EOF
{
  "success": false,
  "reboot-required": false,
  "error-code": "E066",
  "message": "Invalid parameter format"
}
EOF
    exit 0
fi

WAS_RUNNING=0
if cel_is_active roonserver || cel_is_active roonserverram; then
    WAS_RUNNING=1
fi

if [ "${POSITION_VALUE}" = "1" ]; then
    if [ ! -x "/musicapps/RoonServer/start.sh" ]; then
        cat <<EOF
{
  "success": false,
  "reboot-required": false,
  "error-code": "E066",
  "message": "RoonServer not found in /musicapps/RoonServer"
}
EOF
        exit 0
    fi

    if [ ! -x "/celmusper/RoonServer/start.sh" ]; then
        NEED_KB=$(du -sk /musicapps/RoonServer 2>/dev/null | awk '{print $1}')
        FREE_KB=$(df -k / 2>/dev/null | awk 'NR==2 {print $4}')
        [ -z "$NEED_KB" ] && NEED_KB=320000
        [ -z "$FREE_KB" ] && FREE_KB=0
        REQ_KB=$((NEED_KB + 51200))
        if [ "$FREE_KB" -lt "$REQ_KB" ]; then
            cat <<EOF
{
  "success": false,
  "reboot-required": false,
  "error-code": "E066",
  "message": "Not enough free RAM on / (${FREE_KB}KB free, need ${REQ_KB}KB)"
}
EOF
            exit 0
        fi

        if [ "$WAS_RUNNING" -eq 1 ]; then
            cel_stop roonserver
            cel_stop roonserverram
            sleep 1
        fi
        rm -rf /celmusper/RoonServer
        if ! cp -a /musicapps/RoonServer /celmusper/RoonServer; then
            rm -rf /celmusper/RoonServer
            [ "$WAS_RUNNING" -eq 1 ] && cel_start roonserver
            cat <<EOF
{
  "success": false,
  "reboot-required": false,
  "error-code": "E066",
  "message": "Failed to copy RoonServer to RAM"
}
EOF
            exit 0
        fi
    else
        if [ "$WAS_RUNNING" -eq 1 ] && ! cel_is_active roonserverram; then
            cel_stop roonserver
            sleep 1
        fi
    fi

    set_celmusperos_value "roon_server_position" "1"
    if [ "$WAS_RUNNING" -eq 1 ] && ! cel_is_active roonserverram; then
        cel_start roonserverram
    fi
    sync
    cat <<EOF
{
  "success": true,
  "reboot-required": false,
  "error-code": null,
  "message": "Roon Server switched to RAM mode (no reboot required)"
}
EOF
else
    if [ "$WAS_RUNNING" -eq 1 ]; then
        cel_stop roonserverram
        cel_stop roonserver
        sleep 1
    fi
    rm -rf /celmusper/RoonServer
    set_celmusperos_value "roon_server_position" "0"
    if [ "$WAS_RUNNING" -eq 1 ]; then
        cel_start roonserver
    fi
    sync
    cat <<EOF
{
  "success": true,
  "reboot-required": false,
  "error-code": null,
  "message": "Roon Server switched to Disk mode (RAM freed, no reboot required)"
}
EOF
fi

exit 0
