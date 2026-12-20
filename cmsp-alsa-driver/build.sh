#!/usr/bin/env bash
# Build standalone Linux libasound_module_pcm_cmsp.so via Docker Buildx (no host Rust toolchain needed).
#
# Usage:
#   ./build.sh              # builds linux/amd64 -> dist/libasound_module_pcm_cmsp.so
#   ./build.sh linux/arm64  # builds linux/arm64 -> dist/libasound_module_pcm_cmsp.so
set -euo pipefail

DIR="$(cd "$(dirname "$0")" && pwd)"
PLATFORM="${1:-linux/amd64}"
OUT_DIR="${DIR}/dist"

mkdir -p "${OUT_DIR}"
echo "=== Building libasound_module_pcm_cmsp.so for ${PLATFORM} ==="
docker buildx build \
    --platform "${PLATFORM}" \
    --file "${DIR}/Dockerfile" \
    --target export \
    --output "type=local,dest=${OUT_DIR}" \
    "${DIR}"

chmod 755 "${OUT_DIR}/libasound_module_pcm_cmsp.so"
echo "=== Built standalone driver ==="
ls -lh "${OUT_DIR}/libasound_module_pcm_cmsp.so"
