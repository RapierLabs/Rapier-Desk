#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
cd "${REPO_ROOT}"

VERSION="$(sed -nE 's/^version[[:space:]]*=[[:space:]]*"([^"]+)"/\1/p' "${REPO_ROOT}/Cargo.toml" | head -n 1)"
if [[ -z "${VERSION}" ]]; then
  echo "error: failed to read workspace version from Cargo.toml" >&2
  exit 1
fi

ARCH="$(uname -m)"
DIST_DIR="${REPO_ROOT}/dist"
APP_NAME="Rapier Desk"
APP_DIR="${DIST_DIR}/${APP_NAME}.app"
CONTENTS_DIR="${APP_DIR}/Contents"
MACOS_DIR="${CONTENTS_DIR}/MacOS"
FRAMEWORKS_DIR="${CONTENTS_DIR}/Frameworks"
RESOURCES_DIR="${CONTENTS_DIR}/Resources"
DMG_NAME="Rapier-Desk-${VERSION}-macos-${ARCH}.dmg"
DMG_PATH="${DIST_DIR}/${DMG_NAME}"
SHA_PATH="${DMG_PATH}.sha256"

echo "==> Building Rapier Desk v${VERSION} (${ARCH}) in release mode..."
cargo build --release -p rapier-desk

echo "==> Assembling ${APP_DIR}..."
rm -rf "${APP_DIR}" "${DMG_PATH}" "${SHA_PATH}"
mkdir -p "${MACOS_DIR}" "${FRAMEWORKS_DIR}" "${RESOURCES_DIR}"

BIN_PATH="${MACOS_DIR}/rapier-desk"
cp "${REPO_ROOT}/target/release/rapier-desk" "${BIN_PATH}"
chmod +x "${BIN_PATH}"

echo "==> Normalizing LC_RPATH entries..."
HAS_FRAMEWORKS_RPATH=0
while IFS= read -r rp; do
  [[ -z "${rp}" ]] && continue
  if [[ "${rp}" == "@executable_path/../Frameworks" ]]; then
    HAS_FRAMEWORKS_RPATH=1
  elif [[ "${rp}" != @* ]]; then
    echo "    removing build-machine rpath: ${rp}"
    install_name_tool -delete_rpath "${rp}" "${BIN_PATH}"
  fi
done < <(otool -l "${BIN_PATH}" | awk '
  $1 == "cmd" && $2 == "LC_RPATH" { in_rpath = 1; next }
  in_rpath && $1 == "path" {
    sub(/^[[:space:]]*path[[:space:]]+/, "")
    sub(/ \(offset [0-9]+\)$/, "")
    print
    in_rpath = 0
  }
')

if [[ "${HAS_FRAMEWORKS_RPATH}" -eq 0 ]]; then
  echo "    adding rpath: @executable_path/../Frameworks"
  install_name_tool -add_rpath "@executable_path/../Frameworks" "${BIN_PATH}"
fi

echo "==> Bundling SFIT CTP macOS frameworks..."
ditto "${REPO_ROOT}/vendor/macos/thosttraderapi_se.framework" "${FRAMEWORKS_DIR}/thosttraderapi_se.framework"
ditto "${REPO_ROOT}/vendor/macos/thostmduserapi_se.framework" "${FRAMEWORKS_DIR}/thostmduserapi_se.framework"

echo "==> Bundling AppIcon.icns..."
ICON_TMP_DIR=""
if command -v rsvg-convert >/dev/null 2>&1 && [[ -f "${REPO_ROOT}/assets/icon.svg" ]]; then
  ICON_TMP_DIR="$(mktemp -d)"
  ICONSET_DIR="${ICON_TMP_DIR}/AppIcon.iconset"
  mkdir -p "${ICONSET_DIR}"
  rsvg-convert -w 16 -h 16 "${REPO_ROOT}/assets/icon.svg" -o "${ICONSET_DIR}/icon_16x16.png"
  rsvg-convert -w 32 -h 32 "${REPO_ROOT}/assets/icon.svg" -o "${ICONSET_DIR}/icon_16x16@2x.png"
  rsvg-convert -w 32 -h 32 "${REPO_ROOT}/assets/icon.svg" -o "${ICONSET_DIR}/icon_32x32.png"
  rsvg-convert -w 64 -h 64 "${REPO_ROOT}/assets/icon.svg" -o "${ICONSET_DIR}/icon_32x32@2x.png"
  rsvg-convert -w 128 -h 128 "${REPO_ROOT}/assets/icon.svg" -o "${ICONSET_DIR}/icon_128x128.png"
  rsvg-convert -w 256 -h 256 "${REPO_ROOT}/assets/icon.svg" -o "${ICONSET_DIR}/icon_128x128@2x.png"
  rsvg-convert -w 256 -h 256 "${REPO_ROOT}/assets/icon.svg" -o "${ICONSET_DIR}/icon_256x256.png"
  rsvg-convert -w 512 -h 512 "${REPO_ROOT}/assets/icon.svg" -o "${ICONSET_DIR}/icon_256x256@2x.png"
  rsvg-convert -w 512 -h 512 "${REPO_ROOT}/assets/icon.svg" -o "${ICONSET_DIR}/icon_512x512.png"
  rsvg-convert -w 1024 -h 1024 "${REPO_ROOT}/assets/icon.svg" -o "${ICONSET_DIR}/icon_512x512@2x.png"
  iconutil -c icns "${ICONSET_DIR}" -o "${RESOURCES_DIR}/AppIcon.icns"
  rm -rf "${ICON_TMP_DIR}"
elif [[ -f "${REPO_ROOT}/assets/AppIcon.icns" ]]; then
  cp "${REPO_ROOT}/assets/AppIcon.icns" "${RESOURCES_DIR}/AppIcon.icns"
else
  echo "error: neither rsvg-convert+assets/icon.svg nor assets/AppIcon.icns is available" >&2
  exit 1
fi
if [[ ! -s "${RESOURCES_DIR}/AppIcon.icns" ]]; then
  echo "error: failed to bundle ${RESOURCES_DIR}/AppIcon.icns" >&2
  exit 1
fi

if [[ "${GITHUB_ACTIONS:-false}" != "true" && "${CI:-false}" != "true" ]]; then
  LOCAL_BROKER_XML="${RAPIER_LOCAL_BROKER_XML:-${REPO_ROOT}/assets/broker.xml}"
  if [[ -f "${LOCAL_BROKER_XML}" ]]; then
    echo "==> Bundling local broker.xml into Contents/Resources/broker.xml..."
    cp "${LOCAL_BROKER_XML}" "${RESOURCES_DIR}/broker.xml"
  else
    echo "==> No local broker.xml found at ${LOCAL_BROKER_XML}; skipping."
  fi
fi

echo "==> Writing Info.plist..."
cat > "${CONTENTS_DIR}/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key>
  <string>${APP_NAME}</string>
  <key>CFBundleDisplayName</key>
  <string>${APP_NAME}</string>
  <key>CFBundleIdentifier</key>
  <string>com.rapierlab.rapier-desk</string>
  <key>CFBundleExecutable</key>
  <string>rapier-desk</string>
  <key>CFBundleIconFile</key>
  <string>AppIcon</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>${VERSION}</string>
  <key>CFBundleVersion</key>
  <string>${VERSION}</string>
  <key>LSMinimumSystemVersion</key>
  <string>13.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key>
  <true/>
</dict>
</plist>
EOF

echo "==> Ad-hoc signing ${APP_DIR}..."
codesign --force --deep --sign - "${APP_DIR}"

echo "==> Verifying signature and RPATH..."
codesign --verify --deep --strict "${APP_DIR}"
RPATHS="$(otool -l "${BIN_PATH}" | awk '
  $1 == "cmd" && $2 == "LC_RPATH" { in_rpath = 1; next }
  in_rpath && $1 == "path" {
    sub(/^[[:space:]]*path[[:space:]]+/, "")
    sub(/ \(offset [0-9]+\)$/, "")
    print
    in_rpath = 0
  }
')"
echo "${RPATHS}" | grep -Fx "@executable_path/../Frameworks" >/dev/null
if echo "${RPATHS}" | grep -q "^/Users/"; then
  echo "error: binary still contains a /Users/ LC_RPATH:" >&2
  echo "${RPATHS}" >&2
  exit 1
fi
if echo "${RPATHS}" | grep -q "^${REPO_ROOT}"; then
  echo "error: binary still contains a workspace LC_RPATH:" >&2
  echo "${RPATHS}" >&2
  exit 1
fi

echo "==> Creating DMG installer ${DMG_PATH}..."
STAGE_DIR="$(mktemp -d)"
trap 'rm -rf "${STAGE_DIR}"' EXIT
ditto "${APP_DIR}" "${STAGE_DIR}/${APP_NAME}.app"
ln -s /Applications "${STAGE_DIR}/Applications"

hdiutil create \
  -volname "${APP_NAME} ${VERSION}" \
  -srcfolder "${STAGE_DIR}" \
  -ov \
  -format UDZO \
  "${DMG_PATH}"

echo "==> Generating SHA-256 checksum..."
(cd "${DIST_DIR}" && shasum -a 256 "${DMG_NAME}" > "${DMG_NAME}.sha256")

echo "==> Done!"
ls -lh "${APP_DIR}" "${DMG_PATH}" "${SHA_PATH}"
cat "${SHA_PATH}"
