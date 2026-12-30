#!/usr/bin/env bash
set -euo pipefail

# Unified clean-from-source custom OTA firmware builder.
#
# Usage:
#   ./build.sh s26  [--zip] [--no-verify] [--skip-bins] [--stock-dir PATH]
#   ./build.sh dac  [--zip] [--no-verify] [--skip-bins] [--stock-dir PATH]
#   ./build.sh all  [--zip] [--no-verify] [--skip-bins]
#
# Steps performed:
#   1. Compile open-source audio endpoints (Scream, OAAT Tune Bridge, Squeezelite)
#      from pinned upstream Git commits inside Docker.
#   2. Download official stock OTA (if not already cached) and verify pinned SHA-512.
#   3. Apply surgical text patches + overlay scripts/UI and package ready-to-serve OTA.
#   4. Generate a byte-for-byte HTML diff report (diff_report.html) against stock.
#   5. Bundle rebuild scripts + source/ into the output folder (and optionally a .zip).

ROOT_DIR="$(cd "$(dirname "$0")" && pwd)"
S26_BUILD="228201"
DAC_BUILD="2272"

if [ $# -lt 1 ]; then
    echo "Usage: $0 <s26|dac|all> [--zip] [--no-verify] [--skip-bins] [--stock-dir PATH]" >&2
    exit 1
fi

TARGET="$1"
shift

MAKE_ZIP=0
DO_VERIFY=1
SKIP_BINS=0
STOCK_DIR=""

while [ $# -gt 0 ]; do
    case "$1" in
        --zip) MAKE_ZIP=1 ;;
        --no-verify) DO_VERIFY=0 ;;
        --skip-bins) SKIP_BINS=1 ;;
        --stock-dir)
            shift
            STOCK_DIR="${1:-}"
            ;;
        *)
            echo "Unknown option: $1" >&2
            exit 1
            ;;
    esac
    shift
done

ensure_squashfs_image() {
    if ! docker image inspect gus-fw-squashfs:bookworm >/dev/null 2>&1; then
        echo "=== Building helper Docker image (squashfs-tools + python3) ==="
        docker build -t gus-fw-squashfs:bookworm -f "${ROOT_DIR}/docker/Dockerfile.squashfs" "${ROOT_DIR}"
    fi
}

bundle_sources() {
    local target="$1"
    local out_dir="$2"
    local src_dir="${out_dir}/source"
    rm -rf "${src_dir}"
    mkdir -p "${src_dir}/docker"

    cp "${ROOT_DIR}/LICENSE" "${ROOT_DIR}/THIRD_PARTY_LICENSES.md" "${ROOT_DIR}/build.sh" "${ROOT_DIR}/build_binaries.sh" "${ROOT_DIR}/ota_server.py" "${src_dir}/"
    chmod +x "${src_dir}/build.sh" "${src_dir}/build_binaries.sh" "${src_dir}/ota_server.py"

    if [ "${target}" = "s26" ]; then
        cp "${ROOT_DIR}/build_s26_ota.py" "${ROOT_DIR}/verify_s26.py" "${src_dir}/"
        cp "${ROOT_DIR}/docker/Dockerfile.s26-bins" "${src_dir}/docker/"
        cp -R "${ROOT_DIR}/s26" "${src_dir}/s26"
        mkdir -p "${src_dir}/cmsp-alsa-driver"
        cp "${ROOT_DIR}/cmsp-alsa-driver/Cargo.toml" "${ROOT_DIR}/cmsp-alsa-driver/Cargo.lock" "${ROOT_DIR}/cmsp-alsa-driver/README.md" "${src_dir}/cmsp-alsa-driver/"
        cp -R "${ROOT_DIR}/cmsp-alsa-driver/src" "${src_dir}/cmsp-alsa-driver/src"
        cp -R "${ROOT_DIR}/cmsp-alsa-driver/tests" "${src_dir}/cmsp-alsa-driver/tests"
    else
        cp "${ROOT_DIR}/build_dac_ota.py" "${ROOT_DIR}/verify_dac.py" "${src_dir}/"
        cp "${ROOT_DIR}/docker/Dockerfile.dac-bins" "${ROOT_DIR}/docker/Dockerfile.squashfs" "${src_dir}/docker/"
        cp -R "${ROOT_DIR}/dac" "${src_dir}/dac"
    fi
}

package_zip() {
    local out_dir="$1"
    local zip_path="${out_dir}.zip"
    rm -f "${zip_path}"
    echo "=== Creating ZIP archive: ${zip_path} ==="
    (cd "$(dirname "${out_dir}")" && zip -rq "$(basename "${zip_path}")" "$(basename "${out_dir}")")
    ls -lh "${zip_path}"
}

build_s26() {
    local out_dir="${ROOT_DIR}/dist/s26-custom-build${S26_BUILD}"
    local stock_arg="${STOCK_DIR:-${ROOT_DIR}/cache/stock_s26_2282}"

    if [ "${SKIP_BINS}" -eq 0 ]; then
        "${ROOT_DIR}/build_binaries.sh" s26
    fi

    rm -rf "${out_dir}"
    python3 "${ROOT_DIR}/build_s26_ota.py" \
        --build "${S26_BUILD}" \
        --stock-dir "${stock_arg}" \
        --bins-dir "${ROOT_DIR}/build/bins/s26" \
        --output "${out_dir}"

    cp "${ROOT_DIR}/s26/README.md" "${ROOT_DIR}/s26/docker-compose.yml" "${ROOT_DIR}/ota_server.py" "${ROOT_DIR}/THIRD_PARTY_LICENSES.md" "${out_dir}/"

    if [ "${DO_VERIFY}" -eq 1 ]; then
        python3 "${ROOT_DIR}/verify_s26.py" \
            --stock-dir "${stock_arg}" \
            --custom-dir "${out_dir}/firmware/S26" \
            --html-out "${out_dir}/diff_report.html"
    fi

    bundle_sources s26 "${out_dir}"
    [ "${MAKE_ZIP}" -eq 1 ] && package_zip "${out_dir}"
    echo "=== S26 release ready: ${out_dir} ==="
}

build_dac() {
    local out_dir="${ROOT_DIR}/dist/dac-custom-build${DAC_BUILD}"
    local stock_dir="${STOCK_DIR:-${ROOT_DIR}/cache/stock_dac_2267}"
    mkdir -p "${stock_dir}"

    if [ "${SKIP_BINS}" -eq 0 ]; then
        "${ROOT_DIR}/build_binaries.sh" dac
    fi

    rm -rf "${out_dir}"
    mkdir -p "${out_dir}"

    # Use native squashfs-tools only on Linux (macOS APFS is case-insensitive, so always use Docker on macOS)
    if [ "$(uname -s)" = "Linux" ] && command -v mksquashfs >/dev/null 2>&1 && command -v unsquashfs >/dev/null 2>&1; then
        python3 "${ROOT_DIR}/build_dac_ota.py" \
            --build "${DAC_BUILD}" \
            --stock-dir "${stock_dir}" \
            --bins-dir "${ROOT_DIR}/build/bins/dac" \
            --output "${out_dir}"

        if [ "${DO_VERIFY}" -eq 1 ]; then
            python3 "${ROOT_DIR}/verify_dac.py" \
                --stock-dir "${stock_dir}" \
                --custom-dir "${out_dir}/firmware/GDAC" \
                --html-out "${out_dir}/diff_report.html"
        fi
    else
        ensure_squashfs_image
        local stock_abs
        stock_abs="$(cd "${stock_dir}" && pwd)"
        docker run --rm \
            -v "${ROOT_DIR}:/work" \
            -v "${stock_abs}:/stock" \
            gus-fw-squashfs:bookworm \
            python3 /work/build_dac_ota.py \
                --build "${DAC_BUILD}" \
                --stock-dir /stock \
                --bins-dir /work/build/bins/dac \
                --output "/work/dist/dac-custom-build${DAC_BUILD}"

        if [ "${DO_VERIFY}" -eq 1 ]; then
            docker run --rm \
                -v "${ROOT_DIR}:/work" \
                -v "${stock_abs}:/stock" \
                gus-fw-squashfs:bookworm \
                python3 /work/verify_dac.py \
                    --stock-dir /stock \
                    --custom-dir "/work/dist/dac-custom-build${DAC_BUILD}/firmware/GDAC" \
                    --html-out "/work/dist/dac-custom-build${DAC_BUILD}/diff_report.html"
        fi
    fi

    cp "${ROOT_DIR}/dac/README.md" "${ROOT_DIR}/dac/docker-compose.yml" "${ROOT_DIR}/ota_server.py" "${ROOT_DIR}/THIRD_PARTY_LICENSES.md" "${out_dir}/"
    bundle_sources dac "${out_dir}"
    [ "${MAKE_ZIP}" -eq 1 ] && package_zip "${out_dir}"
    echo "=== DAC release ready: ${out_dir} ==="
}

case "${TARGET}" in
    s26) build_s26 ;;
    dac) build_dac ;;
    all)
        build_s26
        build_dac
        ;;
    *)
        echo "Unknown target: ${TARGET} (expected s26, dac, or all)" >&2
        exit 1
        ;;
esac
