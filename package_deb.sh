#!/usr/bin/env bash
set -e

DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" >/dev/null 2>&1 && pwd)"
cd "$DIR"

echo "Building release binary..."
cargo build --release

VERSION="0.1.0"
ARCH="amd64"
PKGNAME="securevideo-encoder"
BUILDROOT="target/deb-build/${PKGNAME}_${VERSION}_${ARCH}"
OUTPUTDIR="dist"

rm -rf "$BUILDROOT"
mkdir -p "$BUILDROOT/DEBIAN"
mkdir -p "$BUILDROOT/usr/bin"
mkdir -p "$BUILDROOT/usr/share/applications"
mkdir -p "$BUILDROOT/usr/share/icons/hicolor/scalable/apps"
mkdir -p "$OUTPUTDIR"

echo "Installing binary..."
cp "target/release/securevideo-encoder" "$BUILDROOT/usr/bin/securevideo-encoder"
strip "$BUILDROOT/usr/bin/securevideo-encoder"
chmod 755 "$BUILDROOT/usr/bin/securevideo-encoder"

echo "Installing desktop entry..."
cat << 'EOF' > "$BUILDROOT/usr/share/applications/securevideo-encoder.desktop"
[Desktop Entry]
Name=SecureVideo Encoder
Comment=Desktop video transcode and AES-128 packaging companion for Moodle
Exec=securevideo-encoder %U
Icon=securevideo-encoder
Terminal=false
Type=Application
Categories=AudioVideo;Video;AudioVideoEditing;
Keywords=video;moodle;hls;encrypt;encoder;
EOF
chmod 644 "$BUILDROOT/usr/share/applications/securevideo-encoder.desktop"

echo "Installing icon..."
if [ -f "../smartvideo/pix/icon.svg" ]; then
    cp "../smartvideo/pix/icon.svg" "$BUILDROOT/usr/share/icons/hicolor/scalable/apps/securevideo-encoder.svg"
else
    cat << 'EOF' > "$BUILDROOT/usr/share/icons/hicolor/scalable/apps/securevideo-encoder.svg"
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="64" height="64" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
  <rect x="2" y="2" width="20" height="20" rx="4" ry="4" fill="#3b82f6" stroke="#2563eb"/>
  <polygon points="10 8 16 12 10 16 10 8" fill="#ffffff" stroke="#ffffff"/>
  <rect x="15" y="14" width="7" height="8" rx="1.5" ry="1.5" fill="#f59e0b" stroke="#d97706"/>
  <path d="M16.5 14v-2a2 2 0 0 1 4 0v2" stroke="#d97706"/>
</svg>
EOF
fi
chmod 644 "$BUILDROOT/usr/share/icons/hicolor/scalable/apps/securevideo-encoder.svg"

echo "Creating DEBIAN/control..."
cat << EOF > "$BUILDROOT/DEBIAN/control"
Package: $PKGNAME
Version: $VERSION
Section: utils
Priority: optional
Architecture: $ARCH
Depends: ffmpeg
Maintainer: Mohammad Nabil <mohammad@smartlearn.education>
Homepage: https://github.com/mohammad-nabil/desktop-encoder
Description: SecureVideo Desktop Encoder for Moodle
 Standalone desktop companion tool to pre-transcode, segment, and AES-128
 encrypt videos locally on the administrator or creator PC, outputting
 self-contained ZIP packages ready for instant Moodle import.
EOF

echo "Packaging with dpkg-deb..."
DEB_PATH="$OUTPUTDIR/${PKGNAME}_${VERSION}_${ARCH}.deb"
dpkg-deb --build --root-owner-group "$BUILDROOT" "$DEB_PATH"

echo "Successfully built deb package: $DEB_PATH"
ls -lh "$DEB_PATH"
