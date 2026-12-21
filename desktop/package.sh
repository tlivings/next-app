#!/bin/sh
set -eu
cd "$(dirname "$0")"
cargo build --locked --release --bin gtd
app=target/Next.app
icons=target/Next.iconset
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$icons"
for size in 16 32 128 256 512; do
    base="$icons/icon_${size}x${size}"
    sips -Z "$size" assets/Next.png --out "$base.png" >/dev/null
    sips -Z "$((size * 2))" assets/Next.png --out "$base@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/Next.icns"
cp target/release/gtd "$app/Contents/MacOS/Next.new"
mv "$app/Contents/MacOS/Next.new" "$app/Contents/MacOS/Next"
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>local.gtd.tasks</string>
<key>CFBundleName</key><string>Next</string>
<key>CFBundleExecutable</key><string>Next</string>
<key>CFBundleIconFile</key><string>Next.icns</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>1</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
codesign --force --sign - "$app"
codesign --verify --strict "$app"
