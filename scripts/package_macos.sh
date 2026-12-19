#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

VERSION="${FERRUM_VERSION:-0.1.0}"
VERSION="${VERSION#v}"
if [ "$VERSION" = "main" ] || [ -z "$VERSION" ]; then
    VERSION="0.1.0"
fi
TARGET_TRIPLE="${TARGET_TRIPLE:-}"
if [ -n "$TARGET_TRIPLE" ]; then
    case "$TARGET_TRIPLE" in
        aarch64-*) ARCH="arm64" ;;
        x86_64-*)  ARCH="x86_64" ;;
        *)         ARCH="$TARGET_TRIPLE" ;;
    esac
    BIN_PATH="$ROOT_DIR/target/$TARGET_TRIPLE/release/ferrum-desktop"
    BUILD_CMD=(cargo build --release -p ferrum-desktop --target "$TARGET_TRIPLE")
else
    ARCH="$(uname -m)"
    BIN_PATH="$ROOT_DIR/target/release/ferrum-desktop"
    BUILD_CMD=(cargo build --release -p ferrum-desktop)
fi

DIST_DIR="$ROOT_DIR/dist"
APP_DIR="$DIST_DIR/Ferrum.app"
ICONSET_DIR="$DIST_DIR/Ferrum.iconset"
DMG_STAGE="$DIST_DIR/dmg_stage"

echo "==> Building ferrum-desktop (release) for macOS ($ARCH)..."
"${BUILD_CMD[@]}"

rm -rf "$APP_DIR" "$ICONSET_DIR" "$DMG_STAGE"
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources" "$ICONSET_DIR"

cp "$BIN_PATH" "$APP_DIR/Contents/MacOS/ferrum-desktop"
chmod +x "$APP_DIR/Contents/MacOS/ferrum-desktop"

echo "==> Generating Ferrum.icns app icon..."
python3 - "$ICONSET_DIR/icon_1024x1024.png" <<'PY'
import math, struct, sys, zlib

W = H = 1024
buf = bytearray(W * H * 4)

def blend(x, y, r, g, b, a):
    if x < 0 or x >= W or y < 0 or y >= H or a <= 0:
        return
    idx = (y * W + x) * 4
    inv = 255 - a
    buf[idx]     = (r * a + buf[idx] * inv) // 255
    buf[idx + 1] = (g * a + buf[idx + 1] * inv) // 255
    buf[idx + 2] = (b * a + buf[idx + 2] * inv) // 255
    buf[idx + 3] = min(255, a + (buf[idx + 3] * inv) // 255)

def rounded_rect(x0, y0, x1, y1, rad, col_fn):
    for y in range(max(0, y0), min(H, y1)):
        for x in range(max(0, x0), min(W, x1)):
            dx = max(x0 + rad - x, 0, x - (x1 - 1 - rad))
            dy = max(y0 + rad - y, 0, y - (y1 - 1 - rad))
            dist = math.hypot(dx, dy)
            if dist <= rad + 0.5:
                alpha = int(max(0.0, min(1.0, rad + 0.5 - dist)) * 255)
                r, g, b = col_fn(x, y)
                blend(x, y, r, g, b, alpha)

# Obsidian squircle background
rounded_rect(64, 64, 960, 960, 200, lambda x, y: (
    18 + (x + y) // 160,
    22 + (x + y) // 140,
    34 + (x + y) // 100,
))

# Inner glowing indigo border stroke (subtle ring)
for y in range(64, 960):
    for x in range(64, 960):
        dx = max(64 + 200 - x, 0, x - (959 - 200))
        dy = max(64 + 200 - y, 0, y - (959 - 200))
        d = math.hypot(dx, dy)
        if 194.0 <= d <= 200.0:
            blend(x, y, 105, 114, 255, 140)

# Stylized geometric "F" forged bars (copper top, crisp white spine, indigo middle)
rounded_rect(310, 260, 396, 764, 28, lambda _x, _y: (238, 242, 249))
rounded_rect(310, 260, 720, 352, 28, lambda _x, _y: (232, 138, 92))
rounded_rect(310, 474, 624, 560, 26, lambda _x, _y: (105, 114, 255))

def chunk(tag, data):
    return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

raw = bytearray()
for y in range(H):
    raw.append(0)
    raw.extend(buf[y * W * 4 : (y + 1) * W * 4])

png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", W, H, 8, 6, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(bytes(raw), 6)) + chunk(b"IEND", b"")
with open(sys.argv[1], "wb") as f:
    f.write(png)
PY

SRC_PNG="$ICONSET_DIR/icon_1024x1024.png"
for sz in 16 32 128 256 512; do
    sips -z "$sz" "$sz" "$SRC_PNG" --out "$ICONSET_DIR/icon_${sz}x${sz}.png" >/dev/null
    sz2=$((sz * 2))
    sips -z "$sz2" "$sz2" "$SRC_PNG" --out "$ICONSET_DIR/icon_${sz}x${sz}@2x.png" >/dev/null
done
cp "$SRC_PNG" "$ICONSET_DIR/icon_512x512@2x.png"
rm "$SRC_PNG"

python3 - "$ICONSET_DIR" "$APP_DIR/Contents/Resources/Ferrum.icns" <<'PY'
import os, struct, sys

iconset, out_path = sys.argv[1], sys.argv[2]
mapping = [
    (b"icp4", "icon_16x16.png"),
    (b"icp5", "icon_32x32.png"),
    (b"ic11", "icon_16x16@2x.png"),
    (b"ic12", "icon_32x32@2x.png"),
    (b"ic07", "icon_128x128.png"),
    (b"ic13", "icon_128x128@2x.png"),
    (b"ic08", "icon_256x256.png"),
    (b"ic14", "icon_256x256@2x.png"),
    (b"ic09", "icon_512x512.png"),
    (b"ic10", "icon_512x512@2x.png"),
]
chunks = bytearray()
for tag, fname in mapping:
    with open(os.path.join(iconset, fname), "rb") as f:
        data = f.read()
    chunks.extend(tag)
    chunks.extend(struct.pack(">I", len(data) + 8))
    chunks.extend(data)

header = b"icns" + struct.pack(">I", len(chunks) + 8)
with open(out_path, "wb") as f:
    f.write(header + chunks)
PY
rm -rf "$ICONSET_DIR"

cat > "$APP_DIR/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleDisplayName</key>
    <string>Ferrum</string>
    <key>CFBundleExecutable</key>
    <string>ferrum-desktop</string>
    <key>CFBundleIconFile</key>
    <string>Ferrum</string>
    <key>CFBundleIdentifier</key>
    <string>io.ferrum.desktop</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>Ferrum</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>${VERSION}</string>
    <key>CFBundleVersion</key>
    <string>${VERSION}</string>
    <key>LSMinimumSystemVersion</key>
    <string>12.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key>
    <true/>
</dict>
</plist>
EOF

echo "==> Ad-hoc signing Ferrum.app..."
codesign --force --deep --sign - "$APP_DIR"

ZIP_PATH="$DIST_DIR/Ferrum-macOS-${ARCH}.zip"
DMG_PATH="$DIST_DIR/Ferrum-macOS-${ARCH}.dmg"
rm -f "$ZIP_PATH" "$DMG_PATH"

echo "==> Packaging $ZIP_PATH..."
ditto -c -k --keepParent "$APP_DIR" "$ZIP_PATH"

echo "==> Packaging $DMG_PATH..."
mkdir -p "$DMG_STAGE"
cp -R "$APP_DIR" "$DMG_STAGE/Ferrum.app"
ln -s /Applications "$DMG_STAGE/Applications"
hdiutil create -volname "Ferrum" -srcfolder "$DMG_STAGE" -ov -format UDZO "$DMG_PATH" >/dev/null || {
    sleep 2
    hdiutil create -volname "Ferrum" -srcfolder "$DMG_STAGE" -ov -format UDZO "$DMG_PATH" >/dev/null
}
rm -rf "$DMG_STAGE"

echo ""
echo "Done! Artifacts created:"
ls -lh "$DIST_DIR"
