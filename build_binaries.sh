#!/usr/bin/env bash
set -euo pipefail

# Build open-source endpoint binaries from pinned upstream Git sources using Docker Buildx.
# Output directories:
#   build/bins/s26/{scream,tune-bridge,libasound_module_pcm_oaat.so,libasound_module_pcm_cmsp.so,libfix_stream0_dsd.so} (x86_64 Linux)
#   build/bins/dac/{scream,squeezelite,tune-bridge,libraat_memfix.so}                                                  (armv7hf Linux)

ROOT_DIR="$(cd "$(dirname "$0")" && pwd)"
TARGET="${1:-all}"

build_s26() {
    local out_dir="${ROOT_DIR}/build/bins/s26"
    mkdir -p "${out_dir}"
    echo "=== Building S26 (x86_64) open-source endpoint binaries from source ==="
    docker buildx build \
        --platform linux/amd64 \
        --file "${ROOT_DIR}/docker/Dockerfile.s26-bins" \
        --target export \
        --output "type=local,dest=${out_dir}" \
        "${ROOT_DIR}"
    chmod 755 \
        "${out_dir}/scream" \
        "${out_dir}/tune-bridge" \
        "${out_dir}/libasound_module_pcm_oaat.so" \
        "${out_dir}/libasound_module_pcm_cmsp.so" \
        "${out_dir}/libfix_stream0_dsd.so" \
        "${out_dir}/libstdc++.so.6"
    echo "=== S26 binaries ready in ${out_dir} ==="
    ls -lh "${out_dir}"
}

build_dac() {
    local out_dir="${ROOT_DIR}/build/bins/dac"
    mkdir -p "${out_dir}"
    echo "=== Cross-compiling DAC (armv7hf) open-source endpoint binaries from source ==="
    docker buildx build \
        --platform linux/amd64 \
        --file "${ROOT_DIR}/docker/Dockerfile.dac-bins" \
        --target export \
        --output "type=local,dest=${out_dir}" \
        "${ROOT_DIR}"
    chmod 755 "${out_dir}/scream" "${out_dir}/squeezelite" "${out_dir}/tune-bridge" "${out_dir}/libraat_memfix.so"
    echo "=== DAC binaries ready in ${out_dir} ==="
    ls -lh "${out_dir}"
}

case "${TARGET}" in
    s26) build_s26 ;;
    dac) build_dac ;;
    all)
        build_s26
        build_dac
        ;;
    *)
        echo "Usage: $0 [s26|dac|all]" >&2
        exit 1
        ;;
esac
