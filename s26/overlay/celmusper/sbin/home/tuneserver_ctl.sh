#!/bin/bash
#
# tuneserver_ctl.sh — Native Tune Server Lifecycle, Config, Backup & DB Controller
#
# Invoked via POST /api/action?action=/celmusper/sbin/home/tuneserver_ctl.sh
# Operations:
#   {"op":"status"}
#   {"op":"job_status"}
#   {"op":"check_update"}
#   {"op":"install","flavor":"standard|diretta","version":"latest|<ver>","offline_file":"","auto_start":"0|1"}
#   {"op":"uninstall"}
#   {"op":"save_config","position":"0|1","flavor":"standard|diretta","port":"8888","data_dir":"...","backup_dir":"...","backup_keep":"7","music_dirs":"...","telemetry":"0|1","audio_mlock":"0|1","audio_rt_priority":"80","log_level":"info"}
#   {"op":"init_db","backup_first":"1|0","keep_artwork":"0|1"}
#   {"op":"backup_now","include_artwork":"0|1"}
#   {"op":"restore_backup","filename":"tune-backup-....tar.gz"}
#   {"op":"delete_backup","filename":"tune-backup-....tar.gz"}
#   {"op":"scan","full":"0|1"}
#   {"op":"logs"}

source "/celmusper/sbin/utils/platform_utils.sh"
source "/celmusper/sbin/utils/json_utils.sh"

DISK_DIR="/musicapps/TuneServer"
RAM_DIR="/tmp/TuneServer"
CONF_DEFAULT="/celmusper/etc.default/tuneserver.conf"
CONF_USER="/musicapps/celmusper/etc/tuneserver.conf"
LOGFILE="/var/log/tuneserver.log"
JOB_STATUS="/tmp/tuneserver_job.status"
JOB_LOCK="/tmp/tuneserver_job.lock"
API_RELEASES="https://mozaiklabs.fr/api/tune/releases?per_page=15"
DOWNLOAD_BASE="https://download.tune.audio"

json_esc() {
    local s="$1"
    s="${s//\\/\\\\}"
    s="${s//\"/\\\"}"
    s="${s//$'\t'/\\t}"
    s="${s//$'\r'/}"
    s="${s//$'\n'/\\n}"
    printf '%s' "$s"
}

sanitize_val() {
    printf '%s' "$1" | tr -d '\r\n`$;|&<>'"'"'"'
}

get_default_data_disk() {
    local d=""
    if type get_celmusper_data_disk >/dev/null 2>&1; then
        d=$(get_celmusper_data_disk 2>/dev/null || true)
    fi
    [ -n "$d" ] && [ -d "$d" ] && { echo "$d"; return 0; }
    if [ -d /mnt/localdisk/disk0 ]; then
        echo "/mnt/localdisk/disk0"
    else
        echo "/musicapps"
    fi
}

validate_safe_dir() {
    local p="$1"
    # Normalize trailing slashes (except root)
    while [ "${#p}" -gt 1 ] && [ "${p%/}" != "$p" ]; do
        p="${p%/}"
    done
    [ -n "$p" ] || return 1
    case "$p" in
        *..*|*" "*|*"	"*|*$'\n'*|*$'\r'*|*'`'*|*'$'*|*';'*|*'|'*|*'&'*)
            return 1 ;;
    esac
    case "$p" in
        /mnt/localdisk/*/*)
            # Must be at least /mnt/localdisk/<disk>/<subdir>
            local rest="${p#/mnt/localdisk/}"
            local disk="${rest%%/*}"
            local sub="${rest#*/}"
            [ -n "$disk" ] && [ -n "$sub" ] && [ "$sub" != "$rest" ] && return 0
            return 1
            ;;
        /mnt/*/*)
            local rest="${p#/mnt/}"
            local mnt="${rest%%/*}"
            local sub="${rest#*/}"
            [ "$mnt" = "localdisk" ] && return 1
            [ -n "$mnt" ] && [ -n "$sub" ] && [ "$sub" != "$rest" ] && return 0
            return 1
            ;;
        /musicapps/*)
            local sub="${p#/musicapps/}"
            [ -n "$sub" ] || return 1
            case "$sub" in
                TuneServer|TuneServer/*|TuneServer.*|celmusper|celmusper/*|Roon*|model|model/*)
                    return 1 ;;
            esac
            return 0
            ;;
        *)
            return 1
            ;;
    esac
}

load_conf() {
    local def_disk
    def_disk=$(get_default_data_disk)

    ts_flavor="standard"
    ts_port="8888"
    ts_data_dir="${def_disk}/TuneData"
    ts_backup_dir="${def_disk}/TuneBackups"
    ts_backup_keep="7"
    ts_music_dirs=""
    ts_telemetry="0"
    ts_auto_update="0"
    ts_audio_mlock="1"
    ts_audio_rt_priority="80"
    ts_log_level="info"

    local f k v
    for f in "$CONF_DEFAULT" "$CONF_USER"; do
        [ -f "$f" ] || continue
        while IFS='=' read -r k v; do
            k="${k%%#*}"
            k="${k//[[:space:]]/}"
            [ -z "$k" ] && continue
            v="${v%$'\r'}"
            case "$k" in
                flavor)            [ -n "$v" ] && ts_flavor="$v" ;;
                port)              [ -n "$v" ] && ts_port="$v" ;;
                data_dir)          [ -n "$v" ] && ts_data_dir="$v" ;;
                backup_dir)        [ -n "$v" ] && ts_backup_dir="$v" ;;
                backup_keep)       [ -n "$v" ] && ts_backup_keep="$v" ;;
                music_dirs)        ts_music_dirs="$v" ;;
                telemetry)         [ -n "$v" ] && ts_telemetry="$v" ;;
                auto_update)       [ -n "$v" ] && ts_auto_update="$v" ;;
                audio_mlock)       [ -n "$v" ] && ts_audio_mlock="$v" ;;
                audio_rt_priority) [ -n "$v" ] && ts_audio_rt_priority="$v" ;;
                log_level)         [ -n "$v" ] && ts_log_level="$v" ;;
            esac
        done < "$f"
    done

    ts_position=$(get_celmusperos_value "tune_server_position" 2>/dev/null || echo "0")
    [ "$ts_position" = "1" ] || ts_position="0"
}

save_conf_file() {
    mkdir -p /musicapps/celmusper/etc
    cat > "$CONF_USER" <<EOF
flavor=${ts_flavor}
port=${ts_port}
data_dir=${ts_data_dir}
backup_dir=${ts_backup_dir}
backup_keep=${ts_backup_keep}
music_dirs=${ts_music_dirs}
telemetry=${ts_telemetry}
auto_update=${ts_auto_update}
audio_mlock=${ts_audio_mlock}
audio_rt_priority=${ts_audio_rt_priority}
log_level=${ts_log_level}
EOF
    sync
}

write_job_status() {
    local j_op="$1" j_state="$2" j_pct="$3" j_step="$4" j_msg="$5"
    local now
    now=$(date -u '+%Y-%m-%dT%H:%M:%SZ' 2>/dev/null || date)
    cat > "${JOB_STATUS}.tmp" <<EOF
{
  "op": "$(json_esc "$j_op")",
  "state": "$(json_esc "$j_state")",
  "percent": ${j_pct},
  "step": "$(json_esc "$j_step")",
  "message": "$(json_esc "$j_msg")",
  "updated_at": "$(json_esc "$now")"
}
EOF
    mv -f "${JOB_STATUS}.tmp" "$JOB_STATUS"
}

is_job_running() {
    if [ -f "$JOB_LOCK" ]; then
        local jpid
        jpid=$(cat "$JOB_LOCK" 2>/dev/null || true)
        if [ -n "$jpid" ] && [[ "$jpid" =~ ^[0-9]+$ ]] && kill -0 "$jpid" 2>/dev/null; then
            return 0
        fi
        rm -f "$JOB_LOCK"
    fi
    return 1
}

detect_running_info() {
    ts_running="false"
    ts_pid=""
    ts_exec_mode="stopped"
    ts_health="stopped"

    if [ -f /var/run/tuneserver.pid ]; then
        local p
        p=$(cat /var/run/tuneserver.pid 2>/dev/null || true)
        if [ -n "$p" ] && [[ "$p" =~ ^[0-9]+$ ]] && kill -0 "$p" 2>/dev/null; then
            local cmd
            cmd=$(tr '\0' ' ' < "/proc/${p}/cmdline" 2>/dev/null || true)
            case "$cmd" in
                *tune-server*)
                    ts_running="true"
                    ts_pid="$p"
                    ;;
            esac
        fi
    fi

    if [ "$ts_running" != "true" ]; then
        local cfile p cmd
        for cfile in /proc/[0-9]*/cmdline; do
            [ -r "$cfile" ] || continue
            cmd=$(tr '\0' ' ' < "$cfile" 2>/dev/null || true)
            case "$cmd" in
                */TuneServer/tune-server*)
                    p="${cfile#/proc/}"
                    p="${p%/cmdline}"
                    if kill -0 "$p" 2>/dev/null; then
                        ts_running="true"
                        ts_pid="$p"
                        break
                    fi
                    ;;
            esac
        done
    fi

    if [ "$ts_running" = "true" ] && [ -n "$ts_pid" ]; then
        local exe
        exe=$(readlink "/proc/${ts_pid}/exe" 2>/dev/null || true)
        case "$exe" in
            /tmp/TuneServer/*) ts_exec_mode="ram" ;;
            *)                 ts_exec_mode="disk" ;;
        esac
        local _h _live_ver
        _h=$(curl -sf --max-time 1 "http://127.0.0.1:${ts_port}/api/v1/system/health" 2>/dev/null || true)
        if [ -n "$_h" ]; then
            ts_health="ok"
            _live_ver=$(printf '%s' "$_h" | sed -n 's/.*"version"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -1)
            [ -n "$_live_ver" ] && ts_inst_ver="$_live_ver"
        elif curl -sf --max-time 1 "http://127.0.0.1:${ts_port}/" >/dev/null 2>&1; then
            ts_health="ok"
        else
            ts_health="starting"
        fi
    fi
}

detect_installed_info() {
    ts_installed="false"
    ts_inst_ver=""
    ts_inst_flavor=""
    if [ -x "${DISK_DIR}/tune-server" ]; then
        ts_installed="true"
        ts_inst_ver=$(cat "${DISK_DIR}/.installed_version" 2>/dev/null | tr -d '\r\n' || true)
        if [ -z "$ts_inst_ver" ] && [ -f "${DISK_DIR}/web/version.json" ]; then
            ts_inst_ver=$(sed -n 's/.*"version"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' "${DISK_DIR}/web/version.json" | head -1)
        fi
        ts_inst_flavor=$(cat "${DISK_DIR}/.installed_flavor" 2>/dev/null | tr -d '\r\n' || true)
        [ -z "$ts_inst_flavor" ] && ts_inst_flavor="standard"
    fi
}

df_free_mb() {
    local target="$1"
    local p="$target"
    while [ ! -d "$p" ] && [ "$p" != "/" ]; do
        p=$(dirname "$p")
    done
    local kb
    kb=$(df -Pk "$p" 2>/dev/null | awk 'NR==2 {print $4}')
    [[ "$kb" =~ ^[0-9]+$ ]] || kb=0
    echo $((kb / 1024))
}

file_size_kb() {
    local f="$1"
    if [ -f "$f" ]; then
        local b
        b=$(wc -c < "$f" 2>/dev/null || echo 0)
        [[ "$b" =~ ^[0-9]+$ ]] || b=0
        echo $(((b + 1023) / 1024))
    else
        echo 0
    fi
}

dir_size_kb() {
    local d="$1"
    if [ -d "$d" ]; then
        local kb
        kb=$(du -sk "$d" 2>/dev/null | awk '{print $1}')
        [[ "$kb" =~ ^[0-9]+$ ]] || kb=0
        echo "$kb"
    else
        echo 0
    fi
}

list_storage_mounts_json() {
    local items="" first=1 d free_mb
    for d in /mnt/localdisk/* /mnt/usb*; do
        [ -d "$d" ] || continue
        free_mb=$(df_free_mb "$d")
        if [ "$first" -eq 0 ]; then items="${items},"; fi
        items="${items}{\"path\":\"$(json_esc "$d")\",\"free_mb\":${free_mb}}"
        first=0
    done
    printf '[%s]' "$items"
}

list_offline_archives_json() {
    local def_disk items="" first=1 f bn sz_mb
    def_disk=$(get_default_data_disk)
    for f in "${def_disk}"/tune-server-*.tar.gz; do
        [ -f "$f" ] || continue
        bn=$(basename "$f")
        sz_mb=$(( ($(wc -c < "$f" 2>/dev/null || echo 0) + 1048575) / 1048576 ))
        if [ "$first" -eq 0 ]; then items="${items},"; fi
        items="${items}{\"filename\":\"$(json_esc "$bn")\",\"size_mb\":${sz_mb}}"
        first=0
    done
    printf '[%s]' "$items"
}

list_backups_json() {
    local items="" first=1 f bn sz_kb mtime
    if [ -d "$ts_backup_dir" ]; then
        while IFS= read -r f; do
            [ -f "$f" ] || continue
            bn=$(basename "$f")
            sz_kb=$(file_size_kb "$f")
            mtime=$(date -r "$f" '+%Y-%m-%d %H:%M' 2>/dev/null || stat -c '%y' "$f" 2>/dev/null | cut -d. -f1 || echo "")
            if [ "$first" -eq 0 ]; then items="${items},"; fi
            items="${items}{\"filename\":\"$(json_esc "$bn")\",\"size_kb\":${sz_kb},\"mtime\":\"$(json_esc "$mtime")\"}"
            first=0
        done < <(ls -1t "${ts_backup_dir}"/tune-backup-*.tar.gz 2>/dev/null || true)
    fi
    printf '[%s]' "$items"
}

emit_job_json() {
    if [ -f "$JOB_STATUS" ]; then
        cat "$JOB_STATUS"
    else
        echo '{"op":"","state":"idle","percent":0,"step":"","message":"","updated_at":""}'
    fi
}

emit_status() {
    local ok="$1" msg="$2"
    load_conf
    detect_installed_info
    detect_running_info

    local db_exists="false" db_kb=0 wal_kb=0 art_kb=0
    if [ -f "${ts_data_dir}/tune.db" ]; then
        db_exists="true"
        db_kb=$(file_size_kb "${ts_data_dir}/tune.db")
        wal_kb=$(file_size_kb "${ts_data_dir}/tune.db-wal")
    fi
    art_kb=$(dir_size_kb "${ts_data_dir}/artwork")

    local data_free_mb bkp_free_mb ma_free_mb tmp_free_mb
    data_free_mb=$(df_free_mb "$ts_data_dir")
    bkp_free_mb=$(df_free_mb "$ts_backup_dir")
    ma_free_mb=$(df_free_mb "/musicapps")
    tmp_free_mb=$(df_free_mb "/tmp")

    local mounts_json offline_json backups_json job_json job_active="false"
    mounts_json=$(list_storage_mounts_json)
    offline_json=$(list_offline_archives_json)
    backups_json=$(list_backups_json)
    job_json=$(emit_job_json)
    is_job_running && job_active="true"

    cat <<EOF
{
  "success": ${ok},
  "message": "$(json_esc "$msg")",
  "installed": ${ts_installed},
  "running": ${ts_running},
  "pid": "$(json_esc "$ts_pid")",
  "exec_mode": "$(json_esc "$ts_exec_mode")",
  "health": "$(json_esc "$ts_health")",
  "installed_version": "$(json_esc "$ts_inst_ver")",
  "installed_flavor": "$(json_esc "$ts_inst_flavor")",
  "config": {
    "position": "$(json_esc "$ts_position")",
    "flavor": "$(json_esc "$ts_flavor")",
    "port": "$(json_esc "$ts_port")",
    "data_dir": "$(json_esc "$ts_data_dir")",
    "backup_dir": "$(json_esc "$ts_backup_dir")",
    "backup_keep": "$(json_esc "$ts_backup_keep")",
    "music_dirs": "$(json_esc "$ts_music_dirs")",
    "telemetry": "$(json_esc "$ts_telemetry")",
    "auto_update": "$(json_esc "$ts_auto_update")",
    "audio_mlock": "$(json_esc "$ts_audio_mlock")",
    "audio_rt_priority": "$(json_esc "$ts_audio_rt_priority")",
    "log_level": "$(json_esc "$ts_log_level")"
  },
  "db": {
    "exists": ${db_exists},
    "size_kb": ${db_kb},
    "wal_size_kb": ${wal_kb},
    "artwork_size_kb": ${art_kb},
    "data_free_mb": ${data_free_mb},
    "backup_free_mb": ${bkp_free_mb},
    "musicapps_free_mb": ${ma_free_mb},
    "tmp_free_mb": ${tmp_free_mb}
  },
  "storage_mounts": ${mounts_json},
  "offline_archives": ${offline_json},
  "backups": ${backups_json},
  "job_active": ${job_active},
  "job": ${job_json}
}
EOF
}

fetch_latest_release() {
    # Outputs two lines: version (without leading v) and published_at
    local resp
    resp=$(curl -fsSL --max-time 12 --retry 2 "$API_RELEASES" 2>/dev/null) || return 1
    if command -v python3 >/dev/null 2>&1; then
        printf '%s' "$resp" | python3 -c '
import json, sys
data = json.load(sys.stdin)
if not isinstance(data, list) or not data:
    sys.exit(1)
pick = None
for rel in data:
    if not rel.get("draft") and not rel.get("prerelease") and rel.get("tag_name"):
        pick = rel
        break
if pick is None:
    for rel in data:
        if not rel.get("draft") and rel.get("tag_name"):
            pick = rel
            break
if not pick:
    sys.exit(1)
tag = str(pick.get("tag_name", "")).lstrip("v")
pub = str(pick.get("published_at", ""))
print(tag)
print(pub)
' 2>/dev/null && return 0
    fi
    # Pure awk fallback (matching official install-tune-server.sh)
    local ver
    ver=$(printf '%s' "$resp" \
        | grep -oE '"(tag_name|draft|prerelease)"[[:space:]]*:[[:space:]]*("[^"]*"|true|false)' \
        | awk -F: '
            function keep() { if (tag != "" && !excl) { print tag; found = 1; exit } }
            /^"tag_name"/ { keep(); tag = $0; sub(/^[^:]*:[[:space:]]*"v?/, "", tag); sub(/"$/, "", tag); excl = 0; next }
            /true/ { excl = 1 }
            END { if (!found) keep() }')
    [ -n "$ver" ] || return 1
    printf '%s\n\n' "$ver"
}

perform_consistent_backup() {
    local bkp_file="$1" include_art="$2"
    mkdir -p "$ts_backup_dir"
    local work_dir="${ts_backup_dir}/.work.$$"
    rm -rf "$work_dir"
    mkdir -p "$work_dir"

    if [ ! -f "${ts_data_dir}/tune.db" ]; then
        rm -rf "$work_dir"
        return 2
    fi

    if command -v sqlite3 >/dev/null 2>&1; then
        if ! sqlite3 "${ts_data_dir}/tune.db" ".timeout 10000" ".backup '${work_dir}/tune.db'" 2>/dev/null; then
            rm -rf "$work_dir"
            return 3
        fi
        local chk
        chk=$(sqlite3 "${work_dir}/tune.db" "PRAGMA quick_check;" 2>/dev/null | head -1)
        if [ "$chk" != "ok" ]; then
            rm -rf "$work_dir"
            return 4
        fi
    else
        local was_run=0
        cel_is_active tuneserver && was_run=1
        [ "$was_run" -eq 1 ] && cel_stop tuneserver
        cp -a "${ts_data_dir}/tune.db" "${work_dir}/tune.db" || {
            [ "$was_run" -eq 1 ] && cel_start tuneserver
            rm -rf "$work_dir"
            return 3
        }
        [ "$was_run" -eq 1 ] && cel_start tuneserver
    fi

    [ -f "$CONF_USER" ] && cp -a "$CONF_USER" "${work_dir}/tuneserver.conf"

    detect_installed_info
    local now
    now=$(date -u '+%Y-%m-%dT%H:%M:%SZ' 2>/dev/null || date)
    cat > "${work_dir}/metadata.json" <<EOF
{
  "created_at": "$(json_esc "$now")",
  "tune_version": "$(json_esc "$ts_inst_ver")",
  "tune_flavor": "$(json_esc "$ts_inst_flavor")",
  "data_dir": "$(json_esc "$ts_data_dir")",
  "include_artwork": $([ "$include_art" = "1" ] && echo "true" || echo "false")
}
EOF

    local tar_args=(-C "$work_dir" tune.db metadata.json)
    [ -f "${work_dir}/tuneserver.conf" ] && tar_args+=(tuneserver.conf)
    if [ "$include_art" = "1" ]; then
        [ -d "${ts_data_dir}/artwork" ] && tar_args+=(-C "$ts_data_dir" artwork)
        [ -d "${ts_data_dir}/plugins_data" ] && tar_args+=(-C "$ts_data_dir" plugins_data)
    fi

    if ! tar -czf "${bkp_file}.tmp" "${tar_args[@]}" 2>/dev/null; then
        rm -rf "$work_dir" "${bkp_file}.tmp"
        return 5
    fi
    mv -f "${bkp_file}.tmp" "$bkp_file"
    rm -rf "$work_dir"
    sync

    # Prune backups beyond backup_keep
    local keep="${ts_backup_keep:-7}"
    if [[ "$keep" =~ ^[0-9]+$ ]] && [ "$keep" -ge 1 ]; then
        local idx=0 f
        while IFS= read -r f; do
            idx=$((idx + 1))
            if [ "$idx" -gt "$keep" ]; then
                rm -f "$f"
            fi
        done < <(ls -1t "${ts_backup_dir}"/tune-backup-*.tar.gz 2>/dev/null || true)
    fi
    return 0
}

# ==========================================================================
# Background Workers (invoked detached so /api/action returns in <0.2s)
# ==========================================================================

worker_install() {
    exec </dev/null >/dev/null 2>&1
    local req_flavor="$1" req_ver="$2" offline_file="$3" auto_start="$4"
    echo $$ > "$JOB_LOCK"
    trap 'rm -f "$JOB_LOCK" /tmp/tuneserver_dl.tar.gz /tmp/tuneserver_sums.txt; rm -rf /musicapps/TuneServer.stage /musicapps/TuneServer.new' EXIT

    load_conf
    [ "$req_flavor" = "diretta" ] || req_flavor="standard"

    local tarball="/tmp/tuneserver_dl.tar.gz"
    local resolved_ver=""
    local archive_name=""

    if [ -n "$offline_file" ]; then
        write_job_status "install" "running" 15 "Locating offline archive" "Preparing local archive ${offline_file}..."
        local def_disk
        def_disk=$(get_default_data_disk)
        local src="${def_disk}/${offline_file}"
        if [ ! -f "$src" ]; then
            write_job_status "install" "error" 15 "Offline archive missing" "File not found: ${src}"
            exit 1
        fi
        tarball="$src"
        case "$offline_file" in
            *diretta*) req_flavor="diretta" ;;
        esac
        resolved_ver=$(echo "$offline_file" | sed -nE 's/.*tune-server-v([0-9]+\.[0-9]+\.[0-9]+[^-]*(-rc[0-9.]+)?).*/\1/p')
        write_job_status "install" "running" 45 "Extracting offline archive" "Extracting ${offline_file}..."
    else
        write_job_status "install" "running" 8 "Checking latest release" "Querying Tune Server release metadata..."
        if [ -z "$req_ver" ] || [ "$req_ver" = "latest" ]; then
            local rel_out
            if ! rel_out=$(fetch_latest_release); then
                write_job_status "install" "error" 8 "Release lookup failed" "Could not reach mozaiklabs.fr/api/tune/releases. Check S26 internet/DNS or place a tune-server-*.tar.gz file in disk0 for offline install."
                exit 1
            fi
            resolved_ver=$(printf '%s\n' "$rel_out" | sed -n '1p')
        else
            resolved_ver="${req_ver#v}"
        fi

        if ! [[ "$resolved_ver" =~ ^[0-9]+\.[0-9]+\.[0-9]+[A-Za-z0-9._-]*$ ]]; then
            write_job_status "install" "error" 10 "Invalid version" "Could not parse valid Tune Server version: ${resolved_ver}"
            exit 1
        fi

        write_job_status "install" "running" 14 "Fetching checksums" "Downloading SHA256SUMS for v${resolved_ver}..."
        local sums_file="/tmp/tuneserver_sums.txt"
        if ! curl -fsSL --max-time 20 --retry 3 --retry-delay 2 -o "$sums_file" "${DOWNLOAD_BASE}/${resolved_ver}/SHA256SUMS"; then
            write_job_status "install" "error" 14 "Checksum download failed" "Could not download ${DOWNLOAD_BASE}/${resolved_ver}/SHA256SUMS"
            exit 1
        fi

        if [ "$req_flavor" = "diretta" ]; then
            archive_name=$(awk -v pfx="tune-server-v${resolved_ver}-diretta-linux-x64-glibc" '
                { f=$2; sub(/^.*\//, "", f); if (index(f, pfx) == 1 && f ~ /\.tar\.gz$/) { print f; exit } }
            ' "$sums_file")
            if [ -z "$archive_name" ]; then
                write_job_status "install" "error" 16 "Diretta build not found" "No Diretta linux-x64 archive listed in SHA256SUMS for v${resolved_ver}"
                exit 1
            fi
        else
            archive_name="tune-server-v${resolved_ver}-linux-x86_64.tar.gz"
        fi

        local expected_sha
        expected_sha=$(awk -v n="$archive_name" '{ f=$2; sub(/^.*\//, "", f); if (f == n) { print $1; exit } }' "$sums_file")
        if ! [[ "$expected_sha" =~ ^[0-9a-f]{64}$ ]]; then
            write_job_status "install" "error" 18 "Checksum entry missing" "${archive_name} not found in SHA256SUMS"
            exit 1
        fi

        local tmp_free ma_free
        tmp_free=$(df_free_mb "/tmp")
        ma_free=$(df_free_mb "/musicapps")
        if [ "$tmp_free" -lt 180 ]; then
            write_job_status "install" "error" 20 "Insufficient /tmp RAM" "Need at least 180 MB free in /tmp for download (have ${tmp_free} MB)"
            exit 1
        fi
        if [ "$ma_free" -lt 450 ]; then
            write_job_status "install" "error" 20 "Insufficient /musicapps space" "Need at least 450 MB free on /musicapps (have ${ma_free} MB)"
            exit 1
        fi

        write_job_status "install" "running" 25 "Downloading Tune Server" "Downloading ${archive_name} (~90 MB)..."
        rm -f "$tarball"
        if ! curl -fL --max-time 600 --retry 3 --retry-delay 2 -sS -o "$tarball" "${DOWNLOAD_BASE}/${resolved_ver}/${archive_name}"; then
            write_job_status "install" "error" 25 "Download failed" "Failed to download ${DOWNLOAD_BASE}/${resolved_ver}/${archive_name}"
            exit 1
        fi

        write_job_status "install" "running" 55 "Verifying SHA-256" "Verifying archive integrity against official SHA256SUMS..."
        local actual_sha
        actual_sha=$(sha256sum "$tarball" 2>/dev/null | awk '{print $1}')
        if [ "$actual_sha" != "$expected_sha" ]; then
            write_job_status "install" "error" 55 "Checksum mismatch" "SHA-256 verification failed for ${archive_name} (corrupted download)"
            exit 1
        fi
    fi

    write_job_status "install" "running" 65 "Extracting archive" "Extracting Tune Server into /musicapps/TuneServer.stage..."
    rm -rf /musicapps/TuneServer.stage /musicapps/TuneServer.new
    mkdir -p /musicapps/TuneServer.stage
    if ! tar -xzf "$tarball" -C /musicapps/TuneServer.stage 2>/dev/null; then
        write_job_status "install" "error" 65 "Extraction failed" "tar failed while extracting Tune Server archive"
        exit 1
    fi

    if [ -f /musicapps/TuneServer.stage/tune-server ]; then
        mv /musicapps/TuneServer.stage /musicapps/TuneServer.new
    else
        local found_bin
        found_bin=$(find /musicapps/TuneServer.stage -maxdepth 2 -name tune-server -type f | head -1)
        if [ -z "$found_bin" ]; then
            write_job_status "install" "error" 70 "Invalid archive" "Archive does not contain tune-server binary"
            exit 1
        fi
        mv "$(dirname "$found_bin")" /musicapps/TuneServer.new
        rm -rf /musicapps/TuneServer.stage
    fi

    chmod +x /musicapps/TuneServer.new/tune-server 2>/dev/null || true
    for helper in airplay-daemon librespot fpcalc; do
        [ -f "/musicapps/TuneServer.new/${helper}" ] && chmod +x "/musicapps/TuneServer.new/${helper}" 2>/dev/null || true
    done

    write_job_status "install" "running" 78 "Checking dependencies" "Verifying shared libraries with ldd..."
    if command -v ldd >/dev/null 2>&1; then
        local ldd_out missing_libs
        if [ -d /celmusper/lib/tune ]; then
            ldd_out=$(LD_LIBRARY_PATH="/celmusper/lib/tune${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" ldd /musicapps/TuneServer.new/tune-server 2>&1 || true)
        else
            ldd_out=$(ldd /musicapps/TuneServer.new/tune-server 2>&1 || true)
        fi
        missing_libs=$(printf '%s\n' "$ldd_out" | grep -i "not found" | sed 's/^[[:space:]]*//' | head -n 4 | tr '\n' '; ' | sed 's/; $//')
        if [ -n "$missing_libs" ]; then
            write_job_status "install" "error" 78 "Missing libraries" "tune-server requires missing shared libraries: ${missing_libs}"
            exit 1
        fi
    fi

    if [ -z "$resolved_ver" ] && [ -f /musicapps/TuneServer.new/web/version.json ]; then
        resolved_ver=$(sed -n 's/.*"version"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' /musicapps/TuneServer.new/web/version.json | head -1)
    fi
    [ -z "$resolved_ver" ] && resolved_ver="custom"
    printf '%s\n' "$resolved_ver" > /musicapps/TuneServer.new/.installed_version
    printf '%s\n' "$req_flavor" > /musicapps/TuneServer.new/.installed_flavor

    write_job_status "install" "running" 85 "Installing atomically" "Swapping /musicapps/TuneServer..."
    local was_running=0
    if cel_is_active tuneserver; then
        was_running=1
        cel_stop tuneserver
    fi

    rm -rf "${DISK_DIR}.prev"
    if [ -d "$DISK_DIR" ]; then
        mv "$DISK_DIR" "${DISK_DIR}.prev"
    fi
    mv /musicapps/TuneServer.new "$DISK_DIR"
    # Invalidate stale RAM copy so next start re-stages the new version
    rm -rf "$RAM_DIR"

    ts_flavor="$req_flavor"
    save_conf_file
    sync

    if [ "$was_running" -eq 1 ] || [ "$auto_start" = "1" ]; then
        write_job_status "install" "running" 92 "Starting Tune Server" "Starting Tune Server v${resolved_ver} (${req_flavor})..."
        if cel_start tuneserver; then
            set_celmusperos_value "tune_server" "1"
            sync
            write_job_status "install" "done" 100 "Completed" "Installed and started Tune Server v${resolved_ver} (${req_flavor})"
        else
            # Automatic rollback if previous install existed
            if [ -d "${DISK_DIR}.prev" ]; then
                rm -rf "${DISK_DIR}.failed"
                mv "$DISK_DIR" "${DISK_DIR}.failed"
                mv "${DISK_DIR}.prev" "$DISK_DIR"
                rm -rf "$RAM_DIR"
                [ "$was_running" -eq 1 ] && cel_start tuneserver || true
                write_job_status "install" "error" 95 "Rolled back" "Tune Server v${resolved_ver} failed to start — rolled back to previous version (see /var/log/tuneserver.log)"
            else
                write_job_status "install" "error" 95 "Start failed" "Installed v${resolved_ver}, but service failed to start (see /var/log/tuneserver.log)"
            fi
            exit 1
        fi
    else
        write_job_status "install" "done" 100 "Completed" "Installed Tune Server v${resolved_ver} (${req_flavor}). Toggle Tune Server ON to start."
    fi
}

worker_backup() {
    exec </dev/null >/dev/null 2>&1
    local include_art="$1"
    echo $$ > "$JOB_LOCK"
    trap 'rm -f "$JOB_LOCK"' EXIT

    load_conf
    write_job_status "backup" "running" 20 "Snapshotting database" "Creating consistent online SQLite snapshot..."
    local ts bkp_name bkp_path
    ts=$(date '+%Y%m%d-%H%M%S')
    bkp_name="tune-backup-${ts}.tar.gz"
    bkp_path="${ts_backup_dir}/${bkp_name}"

    perform_consistent_backup "$bkp_path" "$include_art"
    local rc=$?
    case "$rc" in
        0)
            local sz_kb
            sz_kb=$(file_size_kb "$bkp_path")
            write_job_status "backup" "done" 100 "Backup complete" "Created ${bkp_name} (${sz_kb} KB)"
            ;;
        2)
            write_job_status "backup" "error" 20 "No database" "No tune.db found at ${ts_data_dir}/tune.db yet"
            ;;
        4)
            write_job_status "backup" "error" 60 "Integrity check failed" "SQLite quick_check failed on snapshot"
            ;;
        *)
            write_job_status "backup" "error" 50 "Backup failed" "Failed to create backup archive (code ${rc})"
            ;;
    esac
}

worker_restore() {
    exec </dev/null >/dev/null 2>&1
    local filename="$1"
    echo $$ > "$JOB_LOCK"
    trap 'rm -f "$JOB_LOCK"; rm -rf /tmp/tuneserver_restore.$$' EXIT

    load_conf
    local bkp_path="${ts_backup_dir}/${filename}"
    if [ ! -f "$bkp_path" ]; then
        write_job_status "restore" "error" 10 "Backup missing" "Backup file not found: ${filename}"
        exit 1
    fi

    write_job_status "restore" "running" 15 "Validating archive" "Inspecting ${filename}..."
    local listing has_db=0 line
    listing=$(tar -tzf "$bkp_path" 2>/dev/null) || {
        write_job_status "restore" "error" 15 "Corrupt archive" "Could not read ${filename}"
        exit 1
    }
    while IFS= read -r line; do
        case "$line" in
            /*|*../*|*/..|..)
                write_job_status "restore" "error" 15 "Unsafe archive" "Archive contains unsafe path: ${line}"
                exit 1
                ;;
            tune.db|./tune.db)
                has_db=1
                ;;
        esac
    done <<< "$listing"

    if [ "$has_db" -ne 1 ]; then
        write_job_status "restore" "error" 15 "Invalid backup" "Archive does not contain tune.db"
        exit 1
    fi

    local work="/tmp/tuneserver_restore.$$"
    mkdir -p "$work"
    write_job_status "restore" "running" 35 "Extracting backup" "Extracting database from ${filename}..."
    if ! tar -xzf "$bkp_path" -C "$work" 2>/dev/null; then
        write_job_status "restore" "error" 35 "Extraction failed" "Failed to extract ${filename}"
        exit 1
    fi

    if command -v sqlite3 >/dev/null 2>&1; then
        local chk
        chk=$(sqlite3 "${work}/tune.db" "PRAGMA quick_check;" 2>/dev/null | head -1)
        if [ "$chk" != "ok" ]; then
            write_job_status "restore" "error" 45 "Database corrupt" "tune.db inside ${filename} failed SQLite integrity check"
            exit 1
        fi
    fi

    write_job_status "restore" "running" 55 "Stopping Tune Server" "Stopping Tune Server cleanly..."
    local was_running=0
    if cel_is_active tuneserver; then
        was_running=1
        cel_stop tuneserver
    fi

    mkdir -p "$ts_data_dir"
    if [ -f "${ts_data_dir}/tune.db" ]; then
        write_job_status "restore" "running" 68 "Saving safety copy" "Saving pre-restore safety backup..."
        local safety_ts
        safety_ts=$(date '+%Y%m%d-%H%M%S')
        perform_consistent_backup "${ts_backup_dir}/tune-backup-${safety_ts}-pre-restore.tar.gz" "0" || true
    fi

    write_job_status "restore" "running" 80 "Restoring files" "Restoring tune.db into ${ts_data_dir}..."
    rm -f "${ts_data_dir}/tune.db" "${ts_data_dir}/tune.db-wal" "${ts_data_dir}/tune.db-shm"
    cp -a "${work}/tune.db" "${ts_data_dir}/tune.db"

    if [ -d "${work}/artwork" ]; then
        rm -rf "${ts_data_dir}/artwork"
        mv "${work}/artwork" "${ts_data_dir}/artwork"
    fi
    if [ -d "${work}/plugins_data" ]; then
        rm -rf "${ts_data_dir}/plugins_data"
        mv "${work}/plugins_data" "${ts_data_dir}/plugins_data"
    fi
    sync

    if [ "$was_running" -eq 1 ]; then
        write_job_status "restore" "running" 92 "Restarting Tune Server" "Restarting Tune Server with restored database..."
        if cel_start tuneserver; then
            write_job_status "restore" "done" 100 "Restore complete" "Restored ${filename} and restarted Tune Server"
        else
            write_job_status "restore" "error" 95 "Start failed" "Restored ${filename}, but Tune Server failed to restart (see /var/log/tuneserver.log)"
            exit 1
        fi
    else
        write_job_status "restore" "done" 100 "Restore complete" "Restored ${filename} into ${ts_data_dir}"
    fi
}

# Internal detached worker dispatch (CLI args, no stdin JSON)
case "${1:-}" in
    _worker_install)
        worker_install "$2" "$3" "$4" "$5"
        exit 0
        ;;
    _worker_backup)
        worker_backup "$2"
        exit 0
        ;;
    _worker_restore)
        worker_restore "$2"
        exit 0
        ;;
esac

# ==========================================================================
# CGI JSON Request Dispatch
# ==========================================================================

JSON_INPUT=$(cat)
OP=$(get_json_value "$JSON_INPUT" "op")
[ -z "$OP" ] && OP="status"

case "$OP" in
    status)
        emit_status true "OK"
        ;;
    job_status)
        load_conf
        detect_installed_info
        detect_running_info
        job_json=$(emit_job_json)
        job_active="false"
        is_job_running && job_active="true"
        cat <<EOF
{
  "success": true,
  "installed": ${ts_installed},
  "running": ${ts_running},
  "exec_mode": "$(json_esc "$ts_exec_mode")",
  "health": "$(json_esc "$ts_health")",
  "installed_version": "$(json_esc "$ts_inst_ver")",
  "installed_flavor": "$(json_esc "$ts_inst_flavor")",
  "job_active": ${job_active},
  "job": ${job_json}
}
EOF
        ;;
    check_update)
        load_conf
        detect_installed_info
        if ! rel_out=$(fetch_latest_release); then
            cat <<EOF
{
  "success": false,
  "message": "Could not reach mozaiklabs.fr/api/tune/releases (check internet/DNS)",
  "installed_version": "$(json_esc "$ts_inst_ver")",
  "latest_version": "",
  "published_at": "",
  "update_available": false
}
EOF
            exit 0
        fi
        latest_ver=$(printf '%s\n' "$rel_out" | sed -n '1p')
        pub_at=$(printf '%s\n' "$rel_out" | sed -n '2p')
        upd_avail="false"
        if [ -n "$latest_ver" ] && [ "$latest_ver" != "$ts_inst_ver" ]; then
            upd_avail="true"
        fi
        cat <<EOF
{
  "success": true,
  "message": "$(json_esc "Latest release: v${latest_ver}")",
  "installed_version": "$(json_esc "$ts_inst_ver")",
  "latest_version": "$(json_esc "$latest_ver")",
  "published_at": "$(json_esc "$pub_at")",
  "update_available": ${upd_avail}
}
EOF
        ;;
    install)
        if is_job_running; then
            emit_status false "Another Tune Server job is already running"
            exit 0
        fi
        load_conf
        n_flavor=$(sanitize_val "$(get_json_value "$JSON_INPUT" "flavor")")
        n_ver=$(sanitize_val "$(get_json_value "$JSON_INPUT" "version")")
        n_offline=$(sanitize_val "$(get_json_value "$JSON_INPUT" "offline_file")")
        n_autostart=$(sanitize_val "$(get_json_value "$JSON_INPUT" "auto_start")")

        [ -z "$n_flavor" ] && n_flavor="$ts_flavor"
        [ "$n_flavor" = "diretta" ] || n_flavor="standard"
        [ "$n_autostart" = "1" ] || n_autostart="0"

        if [ -n "$n_offline" ]; then
            if ! [[ "$n_offline" =~ ^tune-server-[A-Za-z0-9._-]+\.tar\.gz$ ]]; then
                emit_status false "Invalid offline archive filename"
                exit 0
            fi
        fi

        write_job_status "install" "running" 2 "Starting" "Launching Tune Server installer..."
        nohup /bin/bash /celmusper/sbin/home/tuneserver_ctl.sh _worker_install "$n_flavor" "$n_ver" "$n_offline" "$n_autostart" </dev/null >/dev/null 2>&1 &
        sleep 0.2
        emit_status true "Tune Server installation started in background"
        ;;
    uninstall)
        if is_job_running; then
            emit_status false "Wait for active background job to finish before uninstalling"
            exit 0
        fi
        cel_stop tuneserver
        set_celmusperos_value "tune_server" "0"
        rm -rf "$DISK_DIR" "${DISK_DIR}.prev" "${DISK_DIR}.failed" "$RAM_DIR"
        sync
        emit_status true "Tune Server binaries removed (TuneData and TuneBackups preserved)"
        ;;
    save_config)
        if is_job_running; then
            emit_status false "Wait for active background job to finish before changing settings"
            exit 0
        fi
        load_conf
        old_pos="$ts_position"

        n_pos=$(sanitize_val "$(get_json_value "$JSON_INPUT" "position")")
        n_flavor=$(sanitize_val "$(get_json_value "$JSON_INPUT" "flavor")")
        n_port=$(sanitize_val "$(get_json_value "$JSON_INPUT" "port")")
        n_data_dir=$(sanitize_val "$(get_json_value "$JSON_INPUT" "data_dir")")
        n_backup_dir=$(sanitize_val "$(get_json_value "$JSON_INPUT" "backup_dir")")
        n_keep=$(sanitize_val "$(get_json_value "$JSON_INPUT" "backup_keep")")
        n_music_dirs=$(sanitize_val "$(get_json_value "$JSON_INPUT" "music_dirs")")
        n_tel=$(sanitize_val "$(get_json_value "$JSON_INPUT" "telemetry")")
        n_mlock=$(sanitize_val "$(get_json_value "$JSON_INPUT" "audio_mlock")")
        n_rt=$(sanitize_val "$(get_json_value "$JSON_INPUT" "audio_rt_priority")")
        n_log=$(sanitize_val "$(get_json_value "$JSON_INPUT" "log_level")")

        [ "$n_pos" = "1" ] || n_pos="0"
        [ "$n_flavor" = "diretta" ] || n_flavor="standard"
        [ -z "$n_port" ] && n_port="$ts_port"
        [ -z "$n_data_dir" ] && n_data_dir="$ts_data_dir"
        [ -z "$n_backup_dir" ] && n_backup_dir="$ts_backup_dir"
        [ -z "$n_keep" ] && n_keep="$ts_backup_keep"
        [ "$n_tel" = "1" ] || n_tel="0"
        [ "$n_mlock" = "0" ] || n_mlock="1"
        [ -z "$n_rt" ] && n_rt="$ts_audio_rt_priority"
        case "$n_log" in
            error|warn|info|debug) ;;
            *) n_log="info" ;;
        esac

        if ! [[ "$n_port" =~ ^[0-9]+$ ]] || [ "$n_port" -lt 1024 ] || [ "$n_port" -gt 65535 ]; then
            emit_status false "Invalid port (must be 1024-65535)"
            exit 0
        fi
        if ! [[ "$n_keep" =~ ^[0-9]+$ ]] || [ "$n_keep" -lt 1 ] || [ "$n_keep" -gt 100 ]; then
            emit_status false "Invalid backup retention (must be 1-100)"
            exit 0
        fi
        if ! [[ "$n_rt" =~ ^[0-9]+$ ]] || [ "$n_rt" -gt 95 ]; then
            emit_status false "Invalid audio RT priority (must be 0-95)"
            exit 0
        fi
        if ! validate_safe_dir "$n_data_dir"; then
            emit_status false "Invalid Data Directory (must be a dedicated subfolder under /mnt/<disk>/... or /musicapps/...)"
            exit 0
        fi
        if ! validate_safe_dir "$n_backup_dir"; then
            emit_status false "Invalid Backup Directory (must be a dedicated subfolder under /mnt/<disk>/... or /musicapps/...)"
            exit 0
        fi

        if [ "$n_pos" = "1" ] && [ -x "${DISK_DIR}/tune-server" ]; then
            need_kb=$(du -sk "$DISK_DIR" 2>/dev/null | awk '{print $1}')
            free_kb=$(df -Pk /tmp 2>/dev/null | awk 'NR==2 {print $4}')
            [[ "$need_kb" =~ ^[0-9]+$ ]] || need_kb=280000
            [[ "$free_kb" =~ ^[0-9]+$ ]] || free_kb=0
            if [ "$free_kb" -lt $((need_kb + 102400)) ]; then
                emit_status false "Not enough free RAM in /tmp (${free_kb}KB free, need $((need_kb + 102400))KB)"
                exit 0
            fi
        fi

        ts_position="$n_pos"
        ts_flavor="$n_flavor"
        ts_port="$n_port"
        ts_data_dir="$n_data_dir"
        ts_backup_dir="$n_backup_dir"
        ts_backup_keep="$n_keep"
        ts_music_dirs="$n_music_dirs"
        ts_telemetry="$n_tel"
        ts_audio_mlock="$n_mlock"
        ts_audio_rt_priority="$n_rt"
        ts_log_level="$n_log"

        mkdir -p "$ts_data_dir" "$ts_backup_dir" 2>/dev/null || true
        save_conf_file
        set_celmusperos_value "tune_server_position" "$ts_position"
        sync

        was_running=0
        cel_is_active tuneserver && was_running=1

        if [ "$was_running" -eq 1 ]; then
            cel_stop tuneserver
            [ "$ts_position" = "0" ] && rm -rf "$RAM_DIR"
            sleep 1
            if cel_start tuneserver; then
                if [ "$ts_position" != "$old_pos" ]; then
                    mode_txt=$([ "$ts_position" = "1" ] && echo "RAM (/tmp/TuneServer)" || echo "Disk (/musicapps/TuneServer)")
                    emit_status true "Saved, switched to ${mode_txt}, and restarted Tune Server"
                else
                    emit_status true "Tune Server settings saved and restarted"
                fi
            else
                emit_status false "Settings saved, but Tune Server failed to restart (see /var/log/tuneserver.log)"
            fi
        else
            [ "$ts_position" = "0" ] && rm -rf "$RAM_DIR"
            emit_status true "Tune Server settings saved"
        fi
        ;;
    init_db)
        if is_job_running; then
            emit_status false "Wait for active background job to finish before resetting database"
            exit 0
        fi
        load_conf
        if ! validate_safe_dir "$ts_data_dir"; then
            emit_status false "Refusing to reset unsafe Data Directory: ${ts_data_dir}"
            exit 0
        fi
        bkp_first=$(sanitize_val "$(get_json_value "$JSON_INPUT" "backup_first")")
        keep_art=$(sanitize_val "$(get_json_value "$JSON_INPUT" "keep_artwork")")
        [ "$bkp_first" = "0" ] || bkp_first="1"
        [ "$keep_art" = "1" ] || keep_art="0"

        pre_bkp_note=""
        if [ "$bkp_first" = "1" ] && [ -f "${ts_data_dir}/tune.db" ]; then
            ts=$(date '+%Y%m%d-%H%M%S')
            pre_name="tune-backup-${ts}-pre-reset.tar.gz"
            if perform_consistent_backup "${ts_backup_dir}/${pre_name}" "0"; then
                pre_bkp_note=" (saved pre-reset backup ${pre_name})"
            else
                emit_status false "Pre-reset backup failed — database was NOT modified"
                exit 0
            fi
        fi

        was_running=0
        if cel_is_active tuneserver; then
            was_running=1
            cel_stop tuneserver
        fi

        rm -f "${ts_data_dir}/tune.db" "${ts_data_dir}/tune.db-wal" "${ts_data_dir}/tune.db-shm"
        if [ "$keep_art" != "1" ]; then
            rm -rf "${ts_data_dir}/artwork"
            mkdir -p "${ts_data_dir}/artwork"
        fi
        sync

        if [ "$was_running" -eq 1 ]; then
            cel_start tuneserver
            emit_status true "Tune Server database reset and restarted${pre_bkp_note}"
        else
            emit_status true "Tune Server database cleared${pre_bkp_note}"
        fi
        ;;
    backup_now)
        if is_job_running; then
            emit_status false "Another Tune Server job is already running"
            exit 0
        fi
        load_conf
        if [ ! -f "${ts_data_dir}/tune.db" ]; then
            emit_status false "No tune.db found at ${ts_data_dir}/tune.db yet — start Tune Server first"
            exit 0
        fi
        inc_art=$(sanitize_val "$(get_json_value "$JSON_INPUT" "include_artwork")")
        [ "$inc_art" = "1" ] || inc_art="0"

        write_job_status "backup" "running" 5 "Starting backup" "Starting consistent SQLite backup..."
        nohup /bin/bash /celmusper/sbin/home/tuneserver_ctl.sh _worker_backup "$inc_art" </dev/null >/dev/null 2>&1 &
        sleep 0.2
        emit_status true "Backup started in background"
        ;;
    restore_backup)
        if is_job_running; then
            emit_status false "Another Tune Server job is already running"
            exit 0
        fi
        load_conf
        n_file=$(sanitize_val "$(get_json_value "$JSON_INPUT" "filename")")
        if ! [[ "$n_file" =~ ^tune-backup-[A-Za-z0-9._-]+\.tar\.gz$ ]]; then
            emit_status false "Invalid backup filename"
            exit 0
        fi
        if [ ! -f "${ts_backup_dir}/${n_file}" ]; then
            emit_status false "Backup file not found: ${n_file}"
            exit 0
        fi

        write_job_status "restore" "running" 5 "Starting restore" "Starting restore of ${n_file}..."
        nohup /bin/bash /celmusper/sbin/home/tuneserver_ctl.sh _worker_restore "$n_file" </dev/null >/dev/null 2>&1 &
        sleep 0.2
        emit_status true "Restore started in background"
        ;;
    delete_backup)
        load_conf
        n_file=$(sanitize_val "$(get_json_value "$JSON_INPUT" "filename")")
        if ! [[ "$n_file" =~ ^tune-backup-[A-Za-z0-9._-]+\.tar\.gz$ ]]; then
            emit_status false "Invalid backup filename"
            exit 0
        fi
        if [ -f "${ts_backup_dir}/${n_file}" ]; then
            rm -f "${ts_backup_dir}/${n_file}"
            sync
            emit_status true "Deleted backup ${n_file}"
        else
            emit_status false "Backup file not found: ${n_file}"
        fi
        ;;
    scan)
        load_conf
        if ! cel_is_active tuneserver; then
            emit_status false "Tune Server is not running"
            exit 0
        fi
        n_full=$(sanitize_val "$(get_json_value "$JSON_INPUT" "full")")
        scan_url="http://127.0.0.1:${ts_port}/api/v1/system/scan"
        [ "$n_full" = "1" ] && scan_url="${scan_url}?full=true"
        if curl -sf --max-time 6 -X POST "$scan_url" >/dev/null 2>&1; then
            emit_status true "Library scan triggered"
        else
            emit_status false "Tune Server scan endpoint did not respond (server may still be starting)"
        fi
        ;;
    logs)
        log_txt=""
        if [ -f "$LOGFILE" ]; then
            log_txt=$(tail -n 120 "$LOGFILE" 2>/dev/null || true)
        fi
        cat <<EOF
{
  "success": true,
  "logs": "$(json_esc "$log_txt")"
}
EOF
        ;;
    *)
        emit_status false "Unknown op: ${OP}"
        ;;
esac

exit 0
