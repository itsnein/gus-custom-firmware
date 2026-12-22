#!/bin/bash
#
# rt_audio_tune.sh — Topology-Aware Hardware IRQ & Real-Time Audio Thread Isolation
#                    for Gustard ARMv7 DACs (2-core R30/X30/R26II/X26III/DR70/DR80)
#                    AND Gustard S26 (x86_64 streamer when acting as an OAAT/CMSP endpoint)
#
# Partitioning model:
#   Core 0     (mask 0x1):      Ethernet NIC IRQs (eth*/enp*/igc/igb/r8169/dwmac),
#                               MMC/NVMe storage, OS daemons, and endpoint network/mDNS threads.
#   AUDIO_CORE (mask 1<<core):  USB/I2S DAC IRQs (ehci_hcd/xhci_hcd/ohci_hcd/i2s/snd_*) at
#                               SCHED_FIFO 90 + endpoint ALSA MMAP playback thread at SCHED_FIFO 85.
#                               Resolved in priority order:
#                                 1) RT_AUDIO_CPU_CORE env var
#                                 2) model.conf play_cpu_core (e.g. S26 isolcpus Core 10)
#                                 3) highest online core (Core 1 on 2-core R30)
#
# Usage:
#   rt_audio_tune.sh irqs
#   rt_audio_tune.sh cmt  [pid]
#   rt_audio_tune.sh oaat [pid]
#   rt_audio_tune.sh status
#

set -u

source "/celmusper/sbin/utils/config_utils.sh" 2>/dev/null || true

CPU_COUNT=$(nproc 2>/dev/null || grep -c '^processor' /proc/cpuinfo 2>/dev/null || echo 1)
if [ "$CPU_COUNT" -ge 2 ]; then
    DEFAULT_AUDIO_CORE=$((CPU_COUNT - 1))
else
    DEFAULT_AUDIO_CORE=0
fi

MODEL_CORE=""
if type get_model_value >/dev/null 2>&1; then
    MODEL_CORE=$(get_model_value "play_cpu_core" 2>/dev/null || true)
fi

if [ -n "${RT_AUDIO_CPU_CORE:-}" ]; then
    AUDIO_CORE="$RT_AUDIO_CPU_CORE"
elif [ -n "$MODEL_CORE" ] && [ "$MODEL_CORE" != "0" ]; then
    AUDIO_CORE="$MODEL_CORE"
else
    AUDIO_CORE="$DEFAULT_AUDIO_CORE"
fi

case "$AUDIO_CORE" in
    ''|*[!0-9]*) AUDIO_CORE="$DEFAULT_AUDIO_CORE" ;;
esac
if [ "$AUDIO_CORE" -ge "$CPU_COUNT" ]; then
    AUDIO_CORE="$DEFAULT_AUDIO_CORE"
fi

NET_MASK="1"
AUDIO_MASK=$(printf '%x' $((1 << AUDIO_CORE)))

have_cmd() {
    command -v "$1" >/dev/null 2>&1
}

pin_irq_and_kthread() {
    local irq="$1"
    local mask="$2"
    local rt_prio="${3:-}"
    local aff_file="/proc/irq/${irq}/smp_affinity"

    if [ -w "$aff_file" ]; then
        echo "$mask" > "$aff_file" 2>/dev/null || true
    fi

    # Pin and optionally elevate PREEMPT_RT threaded IRQ worker `[irq/<N>-*]`
    local kpid comm
    for p in /proc/[0-9]*; do
        kpid="${p#/proc/}"
        [ -r "$p/comm" ] || continue
        comm=$(cat "$p/comm" 2>/dev/null || true)
        case "$comm" in
            "irq/${irq}-"*)
                have_cmd taskset && taskset -p "0x${mask}" "$kpid" >/dev/null 2>&1 || true
                if [ -n "$rt_prio" ] && have_cmd chrt; then
                    chrt -f -p "$rt_prio" "$kpid" >/dev/null 2>&1 || true
                fi
                ;;
        esac
    done
}

tune_irqs() {
    [ "$CPU_COUNT" -ge 2 ] || return 0
    [ -r /proc/interrupts ] || return 0

    local irq desc
    while IFS= read -r line; do
        case "$line" in
            *[0-9]:*)
                irq="${line%%:*}"
                irq="${irq//[[:space:]]/}"
                case "$irq" in ''|*[!0-9]*) continue ;; esac
                desc="${line#*:}"
                case "$desc" in
                    *ethernet*|*eth[0-9]*|*enp[0-9]*|*igc*|*igb*|*r8169*|*e1000*|*dwmac*|*stmmac*|*gmac*|*sunxi-mmc*|*mmc[0-9]*|*nvme*)
                        pin_irq_and_kthread "$irq" "$NET_MASK" ""
                        ;;
                    *xhci_hcd*|*ehci_hcd*|*ohci_hcd*|*musb*|*sunxi-i2s*|*i2s*|*snd_*)
                        pin_irq_and_kthread "$irq" "$AUDIO_MASK" 90
                        ;;
                esac
                ;;
        esac
    done < /proc/interrupts
}

tune_cmt_threads() {
    local pid="${1:-}"
    [ -n "$pid" ] || pid=$(cat /run/celmusper_transport.pid 2>/dev/null || true)
    [ -n "$pid" ] && [ -d "/proc/$pid/task" ] || return 0
    [ "$CPU_COUNT" -ge 2 ] || return 0

    local tid policy cur_mask
    for tdir in "/proc/$pid/task/"*; do
        tid="${tdir##*/}"
        case "$tid" in ''|*[!0-9]*) continue ;; esac
        policy=""
        if have_cmd chrt; then
            policy=$(chrt -p "$tid" 2>/dev/null || true)
        fi
        cur_mask=""
        if have_cmd taskset; then
            cur_mask=$(taskset -p "$tid" 2>/dev/null | awk '{print tolower($NF)}' || true)
        fi
        case "$policy" in
            *SCHED_FIFO*|*SCHED_RR*)
                have_cmd taskset && taskset -p "0x${AUDIO_MASK}" "$tid" >/dev/null 2>&1 || true
                have_cmd chrt && chrt -f -p 85 "$tid" >/dev/null 2>&1 || true
                ;;
            *)
                # On x86_64 (--no_wait), celmusper-transport pins its audio thread to AUDIO_CORE via --cpu_core
                # while keeping SCHED_OTHER; preserve any thread already pinned exclusively to AUDIO_MASK.
                if [ "$cur_mask" != "$AUDIO_MASK" ]; then
                    have_cmd taskset && taskset -p "0x${NET_MASK}" "$tid" >/dev/null 2>&1 || true
                fi
                ;;
        esac
    done
}

tune_oaat_threads() {
    local pid="${1:-}"
    [ -n "$pid" ] || pid=$(cat /var/run/oaat.pid 2>/dev/null || true)
    [ -n "$pid" ] && [ -d "/proc/$pid/task" ] || return 0
    [ "$CPU_COUNT" -ge 2 ] || return 0

    local tid comm
    for tdir in "/proc/$pid/task/"*; do
        tid="${tdir##*/}"
        case "$tid" in ''|*[!0-9]*) continue ;; esac
        comm=$(cat "$tdir/comm" 2>/dev/null || true)
        case "$comm" in
            oaat-alsa-rt|oaat-alsa-write*)
                have_cmd taskset && taskset -p "0x${AUDIO_MASK}" "$tid" >/dev/null 2>&1 || true
                have_cmd chrt && chrt -f -p 85 "$tid" >/dev/null 2>&1 || true
                ;;
            *)
                have_cmd taskset && taskset -p "0x${NET_MASK}" "$tid" >/dev/null 2>&1 || true
                ;;
        esac
    done
}

print_status() {
    echo "=== RT Audio Isolation Status (CPUs=${CPU_COUNT}, net_core=0 [0x${NET_MASK}], audio_core=${AUDIO_CORE} [0x${AUDIO_MASK}]) ==="
    echo "--- Hardware IRQs ---"
    grep -E 'CPU0|ethernet|eth[0-9]|enp[0-9]|igc|igb|r8169|e1000|dwmac|xhci_hcd|ehci_hcd|ohci_hcd|i2s|snd_' /proc/interrupts 2>/dev/null || true
    for svc in "cmt:/run/celmusper_transport.pid" "oaat:/var/run/oaat.pid"; do
        name="${svc%%:*}"
        pf="${svc#*:}"
        pid=$(cat "$pf" 2>/dev/null || true)
        if [ -n "$pid" ] && [ -d "/proc/$pid" ]; then
            echo "--- ${name} (PID ${pid}) ---"
            grep -E '^(VmRSS|VmLck|Threads):' "/proc/$pid/status" 2>/dev/null || true
            for tdir in "/proc/$pid/task/"*; do
                tid="${tdir##*/}"
                comm=$(cat "$tdir/comm" 2>/dev/null || true)
                aff=$(have_cmd taskset && taskset -p "$tid" 2>/dev/null | awk '{print $NF}' || awk '/^Cpus_allowed_list:/{print "cpu:"$2}' "$tdir/status" 2>/dev/null || echo "?")
                pol=$(have_cmd chrt && chrt -p "$tid" 2>/dev/null | tr '\n' ' ' || echo "?")
                printf "  TID %-6s %-16s mask=%-4s %s\n" "$tid" "$comm" "$aff" "$pol"
            done
        fi
    done
}

case "${1:-irqs}" in
    irqs)
        tune_irqs
        ;;
    cmt)
        tune_irqs
        tune_cmt_threads "${2:-}"
        ;;
    oaat)
        tune_irqs
        tune_oaat_threads "${2:-}"
        ;;
    status)
        print_status
        ;;
    *)
        echo "Usage: $0 {irqs|cmt [pid]|oaat [pid]|status}"
        exit 1
        ;;
esac
exit 0
