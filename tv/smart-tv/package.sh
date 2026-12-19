#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
COMMON_DIR="${SCRIPT_DIR}/common"
DIST_DIR="${SCRIPT_DIR}/dist"
WEBOS_STAGE="${DIST_DIR}/webos"
TIZEN_STAGE="${DIST_DIR}/tizen"

rm -rf "${WEBOS_STAGE}" "${TIZEN_STAGE}"
mkdir -p "${WEBOS_STAGE}" "${TIZEN_STAGE}"

# Stage LG webOS app
cp -R "${COMMON_DIR}/." "${WEBOS_STAGE}/"
cp "${SCRIPT_DIR}/webos/appinfo.json" "${WEBOS_STAGE}/appinfo.json"

# Stage Samsung Tizen app
cp -R "${COMMON_DIR}/." "${TIZEN_STAGE}/"
cp "${SCRIPT_DIR}/tizen/config.xml" "${TIZEN_STAGE}/config.xml"

echo "Staged webOS app at: ${WEBOS_STAGE}"
echo "Staged Tizen app at: ${TIZEN_STAGE}"

# Package LG webOS (.ipk via ares-package, else zip fallback)
if command -v ares-package >/dev/null 2>&1; then
  echo "Packaging webOS app with ares-package..."
  ares-package "${WEBOS_STAGE}" -o "${DIST_DIR}"
else
  WEBOS_ZIP="${DIST_DIR}/rustbeam-webos-1.0.0.zip"
  echo "ares-package not found; creating fallback archive: ${WEBOS_ZIP}"
  (cd "${WEBOS_STAGE}" && zip -rq "${WEBOS_ZIP}" .)
fi

# Package Samsung Tizen (.wgt via tizen CLI, else zip fallback)
if command -v tizen >/dev/null 2>&1; then
  echo "Packaging Tizen app with tizen CLI..."
  tizen package -t wgt -o "${DIST_DIR}" -- "${TIZEN_STAGE}"
else
  TIZEN_ZIP="${DIST_DIR}/rustbeam-tizen-1.0.0.zip"
  echo "tizen CLI not found; creating fallback archive: ${TIZEN_ZIP}"
  (cd "${TIZEN_STAGE}" && zip -rq "${TIZEN_ZIP}" .)
fi

echo "Done. Artifacts in ${DIST_DIR}:"
ls -lh "${DIST_DIR}"
