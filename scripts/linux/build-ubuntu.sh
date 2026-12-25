#!/usr/bin/env bash
# Build Ubuntu .deb + AppImage bundles in a local Docker/Colima container.
#
#   ./scripts/linux/build-ubuntu.sh --arch arm64
#   ./scripts/linux/build-ubuntu.sh --arch amd64
#   ./scripts/linux/build-ubuntu.sh --arch all
#
# Outputs: dist-linux/<arch>/bundle/deb/*.deb
#          dist-linux/<arch>/bundle/appimage/*.AppImage
#          dist-linux/<arch>/SHA256SUMS
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
ARCH="all"

usage() {
  sed -n '2,10p' "$0" | sed 's/^# \{0,1\}//'
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --arch)
      [[ $# -ge 2 ]] || { echo "error: --arch needs a value (arm64|amd64|all)" >&2; exit 2; }
      ARCH="$2"
      shift 2
      ;;
    --arch=*)
      ARCH="${1#*=}"
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "error: unknown argument: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

case "$ARCH" in
  arm64|amd64|all) ;;
  *) echo "error: --arch must be arm64, amd64 or all" >&2; exit 2 ;;
esac

# DOCKER_HOST is respected by the docker CLI (use a named Colima profile for
# x86_64 emulation; see scripts/linux/README.md).
if ! command -v docker >/dev/null 2>&1; then
  echo "error: docker is not on PATH (start Colima first)" >&2
  exit 1
fi

hash_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1"
  else
    shasum -a 256 "$1"
  fi
}

build_arch() {
  local arch="$1"
  local platform image dest cid
  case "$arch" in
    arm64) platform="linux/arm64" ;;
    amd64) platform="linux/amd64" ;;
  esac
  image="numtacstudio-ubuntu-builder:${arch}"
  dest="$ROOT/dist-linux/${arch}"

  echo "==> building ${arch} (${platform})"
  docker build --platform "$platform" \
    -f "$ROOT/scripts/linux/Dockerfile" \
    -t "$image" "$ROOT"

  rm -rf "$dest"
  mkdir -p "$dest/bundle/deb" "$dest/bundle/appimage"
  cid="$(docker create --platform "$platform" "$image")"
  tmp="$(mktemp -d "${TMPDIR:-/tmp}/numtac-bundle.XXXXXX")"
  mkdir -p "$tmp/deb" "$tmp/appimage"
  if ! docker cp "$cid:/app/src-tauri/target/release/bundle/deb/." "$tmp/deb/" ||
     ! docker cp "$cid:/app/src-tauri/target/release/bundle/appimage/." "$tmp/appimage/"; then
    docker rm -f "$cid" >/dev/null 2>&1 || true
    rm -rf "$tmp"
    echo "error: could not extract bundles for ${arch}" >&2
    exit 1
  fi
  docker rm -f "$cid" >/dev/null 2>&1 || true

  # Keep only the final package files, not Tauri's intermediate AppDir/deb
  # staging trees.
  find "$tmp/deb" -maxdepth 1 -type f -name '*.deb' -exec cp {} "$dest/bundle/deb/" \;
  find "$tmp/appimage" -maxdepth 1 -type f -name '*.AppImage' -exec cp {} "$dest/bundle/appimage/" \;
  rm -rf "$tmp"

  if ! find "$dest/bundle" -type f \( -name '*.deb' -o -name '*.AppImage' \) | grep -q .; then
    echo "error: no .deb or .AppImage was produced for ${arch}" >&2
    exit 1
  fi

  (cd "$dest" && find . -type f ! -name SHA256SUMS | LC_ALL=C sort | while IFS= read -r file; do
    hash_file "$file"
  done > SHA256SUMS)

  echo "==> ${arch} artifacts"
  find "$dest/bundle" -type f \( -name '*.deb' -o -name '*.AppImage' \) -print
  echo "==> ${arch} checksums: $dest/SHA256SUMS"
}

if [[ "$ARCH" == "all" ]]; then
  build_arch arm64
  build_arch amd64
else
  build_arch "$ARCH"
fi
