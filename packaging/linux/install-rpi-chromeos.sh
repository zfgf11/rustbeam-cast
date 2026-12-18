#!/usr/bin/env bash
set -euo pipefail

# Helper script to install runtime dependencies and check the display/audio
# environment for RustBeam Cast (vectorbeam-client) on Debian, Ubuntu,
# Raspberry Pi OS, and ChromeOS (Crostini Linux).

ARCH="$(uname -m)"
echo "==> Detected architecture: ${ARCH}"

IS_RPI=0
if [[ -r /proc/device-tree/model ]] && grep -qi "raspberry pi" /proc/device-tree/model; then
  IS_RPI=1
  echo "==> Detected Raspberry Pi: $(tr -d '\0' </proc/device-tree/model)"
fi

IS_CROSTINI=0
if [[ -e /dev/.cros_milestone ]] || [[ -n "${SOMMELIER_VERSION:-}" ]] || [[ -f /etc/apt/sources.list.d/cros.list ]]; then
  IS_CROSTINI=1
  echo "==> Detected ChromeOS Crostini Linux environment"
fi

if [[ -r /etc/os-release ]]; then
  # shellcheck disable=SC1091
  source /etc/os-release
  echo "==> OS: ${PRETTY_NAME:-unknown}"
fi

if ! command -v apt-get >/dev/null 2>&1; then
  echo "error: apt-get not found. This script supports Debian/Ubuntu/Raspberry Pi OS/Crostini." >&2
  exit 1
fi

SUDO=""
if [[ "${EUID:-$(id -u)}" -ne 0 ]]; then
  if command -v sudo >/dev/null 2>&1; then
    SUDO="sudo"
  else
    echo "error: sudo is required to install packages when not running as root." >&2
    exit 1
  fi
fi

# Handle the Debian/Ubuntu t64 transition for libasound2.
ALSA_PKG="libasound2"
if apt-cache show libasound2t64 >/dev/null 2>&1; then
  ALSA_PKG="libasound2t64"
fi

PACKAGES=(
  libxkbcommon0
  libwayland-client0
  libwayland-egl1
  libgl1
  libgl1-mesa-dri
  libxrandr2
  libxi6
  "${ALSA_PKG}"
  xdg-desktop-portal
)

if [[ "${IS_RPI}" -eq 1 ]]; then
  PACKAGES+=(pipewire)
fi

echo "==> Installing runtime dependencies: ${PACKAGES[*]}"
${SUDO} apt-get update
${SUDO} apt-get install -y --no-install-recommends "${PACKAGES[@]}"

echo ""
echo "==> Environment checks"

# Check executable location.
if command -v vectorbeam-client >/dev/null 2>&1; then
  echo "  [OK] vectorbeam-client found in PATH: $(command -v vectorbeam-client)"
elif [[ -x "./target/release/vectorbeam-client" ]]; then
  echo "  [OK] vectorbeam-client found at ./target/release/vectorbeam-client"
elif [[ -x "./vectorbeam-client" ]]; then
  echo "  [OK] vectorbeam-client found at ./vectorbeam-client"
else
  echo "  [WARN] vectorbeam-client binary not found in PATH or current directory."
  echo "         Install a .deb/tarball release or run 'cargo build --release'."
fi

# Check Wayland / X11 display environment.
if [[ -n "${WAYLAND_DISPLAY:-}" ]]; then
  echo "  [OK] Wayland display active: WAYLAND_DISPLAY=${WAYLAND_DISPLAY}"
else
  echo "  [INFO] WAYLAND_DISPLAY is not set."
fi

if [[ -n "${DISPLAY:-}" ]]; then
  echo "  [OK] X11 display active: DISPLAY=${DISPLAY}"
else
  echo "  [INFO] DISPLAY is not set."
fi

if [[ -z "${WAYLAND_DISPLAY:-}" && -z "${DISPLAY:-}" ]]; then
  echo "  [WARN] Neither WAYLAND_DISPLAY nor DISPLAY is set. Launch from a graphical session."
fi

# Check DRI GPU acceleration device.
if [[ -d /dev/dri ]]; then
  echo "  [OK] DRI render devices available (/dev/dri)"
else
  echo "  [INFO] /dev/dri not present (software OpenGL fallback may be used)."
fi

# Check audio session hints.
if [[ -n "${PIPEWIRE_REMOTE:-}" ]] || [[ -S "${XDG_RUNTIME_DIR:-/run/user/$(id -u)}/pipewire-0" ]]; then
  echo "  [OK] PipeWire socket detected"
elif [[ -n "${PULSE_SERVER:-}" ]] || [[ -S "${XDG_RUNTIME_DIR:-/run/user/$(id -u)}/pulse/native" ]]; then
  echo "  [OK] PulseAudio socket detected"
else
  echo "  [INFO] No PipeWire/PulseAudio socket detected (ALSA fallback may be used)."
fi

if [[ "${IS_CROSTINI}" -eq 1 ]]; then
  echo ""
  echo "==> ChromeOS Crostini note:"
  echo "    Receiving and LAN discovery run inside the Linux container via Sommelier."
  echo "    Full ChromeOS host screen capture may be unavailable due to container isolation."
fi

echo ""
echo "==> Done."
