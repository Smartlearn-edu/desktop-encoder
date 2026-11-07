#!/usr/bin/env bash
set -e

DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" >/dev/null 2>&1 && pwd)"
cd "$DIR"

echo "Configuring MinGW toolchain..."
if [ -d "$HOME/.local/mingw-w64/usr/bin" ]; then
    export PATH="$HOME/.local/mingw-w64/usr/bin:$PATH"
fi

if ! which x86_64-w64-mingw32-gcc > /dev/null 2>&1; then
    echo "Error: x86_64-w64-mingw32-gcc linker not found on PATH."
    exit 1
fi

export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc

echo "Building Windows 64-bit release binary..."
rustup target add x86_64-pc-windows-gnu 2>/dev/null || true
cargo build --release --target x86_64-pc-windows-gnu

OUTPUTDIR="dist"
mkdir -p "$OUTPUTDIR"

SRC_EXE="target/x86_64-pc-windows-gnu/release/securevideo-encoder.exe"
DEST_EXE="$OUTPUTDIR/securevideo-encoder-windows-x64.exe"

echo "Copying to $DEST_EXE..."
cp "$SRC_EXE" "$DEST_EXE"

echo "Stripping debug symbols..."
if which x86_64-w64-mingw32-strip > /dev/null 2>&1; then
    x86_64-w64-mingw32-strip "$DEST_EXE"
fi

echo "Successfully built Windows executable: $DEST_EXE"
ls -lh "$DEST_EXE"
