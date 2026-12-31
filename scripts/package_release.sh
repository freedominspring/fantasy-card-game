#!/usr/bin/env bash
# Build from the exact workspace sources and the reviewed, release-sized WebP pack.
set -euo pipefail

REPO_DIR="$(cd "$(dirname "$0")/.." && pwd)"
cd "$REPO_DIR"
VERSION="$(grep -m1 '^version = ' Cargo.toml | cut -d'"' -f2)"
if [[ "${1:-$VERSION}" != "$VERSION" ]] || ! grep -Fq "android:versionName=\"$VERSION\"" android/AndroidManifest.xml; then
    echo "Release, Cargo and Android versions must agree." >&2
    exit 1
fi
# The fixed 0.8.0 APK uses Android versionCode 10. Workflow run numbers increase
# across source version bumps, including multiple builds of the same version.
version_args=()
if [[ -n "${FCG_BUILD_NUMBER:-}" ]]; then
    if [[ ! "$FCG_BUILD_NUMBER" =~ ^[1-9][0-9]{0,8}$ ]]; then
        echo "Expected a positive workflow run number" >&2
        exit 1
    fi
    VERSION="$VERSION-build.$FCG_BUILD_NUMBER"
    version_args=(--replace-version --version-code "$((10 + FCG_BUILD_NUMBER))" --version-name "$VERSION")
fi
ART_SRC_DIR="${ART_SRC_DIR:-$REPO_DIR/art/cards}"
OUT_DIR="${OUT_DIR:-$REPO_DIR/../fantasy-card-game-builds}"
mkdir -p "$OUT_DIR"
OUT_DIR="$(cd "$OUT_DIR" && pwd)"
STAGE="$(mktemp -d "$OUT_DIR/.stage-XXXXXXXX")"
trap 'rm -rf "$STAGE"' EXIT
WIN_STAGE="$STAGE/windows"
APK_STAGE="$STAGE/android"
PREFIX="fantasy-card-game-v$VERSION"
WIN_TARGET="${WIN_TARGET:-${CARGO_TARGET_DIR:-target}}"
ANDROID_TARGET="${ANDROID_TARGET:-${CARGO_TARGET_DIR:-target}}"
export ANDROID_HOME="${ANDROID_HOME:-/opt/android-sdk}"
export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-$ANDROID_HOME/ndk/27.2.12479018}"
BUILD_TOOLS="$ANDROID_HOME/build-tools/34.0.0"
NDK_BIN="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"

echo "Checking all card faces"
node art/check.mjs "$ART_SRC_DIR"
(cd "$ART_SRC_DIR" && sha256sum --check --quiet "$REPO_DIR/art/SHA256SUMS")
mkdir -p "$WIN_STAGE/data" "$WIN_STAGE/assets/cards" "$APK_STAGE/lib/arm64-v8a"
cp "$ART_SRC_DIR"/*.webp "$WIN_STAGE/assets/cards/"
(cd "$WIN_STAGE" && zip -q -0 -r "$STAGE/$PREFIX-cards.zip" assets)

if [[ -n "${WINDOWS_EXE:-}" ]]; then
    # Keep the tested MSVC executable byte-for-byte intact.
    test -s "$WINDOWS_EXE"
    cp "$WINDOWS_EXE" "$WIN_STAGE/fantasy-card-game.exe"
else
    echo "Building Windows x64"
    cargo build --locked -p fcg-client --features gui --release --target x86_64-pc-windows-gnu \
        --target-dir "$WIN_TARGET" --bin fantasy-card-game
    cp "$WIN_TARGET/x86_64-pc-windows-gnu/release/fantasy-card-game.exe" "$WIN_STAGE/"
    x86_64-w64-mingw32-strip "$WIN_STAGE/fantasy-card-game.exe"
fi
cp LICENSE crates/client/ui/OFL-*.txt "$WIN_STAGE/"
mkdir -p "$APK_STAGE/licenses"
cp LICENSE crates/client/ui/OFL-*.txt "$APK_STAGE/licenses/"
cp data/credits.json data/sfx.json "$WIN_STAGE/data/"
cat > "$WIN_STAGE/README.txt" <<EOF
Fantasy Card Game v$VERSION — Windows x64 Portable
By Melodium House (https://MelodiumHouse.com) — MIT License

Extract the whole archive and run fantasy-card-game.exe.
Keep the assets folder beside the executable. It contains all 1,000 cards.
For LAN play or trades, use the same game version on both devices.
EOF
(cd "$WIN_STAGE" && zip -q -r "$STAGE/$PREFIX-windows-x64.zip" .)

echo "Building offline Windows installer"
./scripts/package_windows_setup.sh "$STAGE/$PREFIX-windows-x64.zip" "$STAGE/$PREFIX-windows-setup.zip"
unzip -p "$STAGE/$PREFIX-windows-setup.zip" FantasyCardGame-Setup.exe > "$STAGE/FantasyCardGame-Setup.exe"
test -s "$STAGE/FantasyCardGame-Setup.exe"

echo "Building Android arm64"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$NDK_BIN/aarch64-linux-android34-clang"
export CC_aarch64_linux_android="$NDK_BIN/aarch64-linux-android34-clang"
export CXX_aarch64_linux_android="$NDK_BIN/aarch64-linux-android34-clang++"
export AR_aarch64_linux_android="$NDK_BIN/llvm-ar"
export RANLIB_aarch64_linux_android="$NDK_BIN/llvm-ranlib"
# Oboe uses C++. Link the NDK runtime into our only shared object and fail
# at build time if any native symbol would be missing on the device.
cargo rustc --locked -p fcg-client --features gui --release --target aarch64-linux-android \
    --target-dir "$ANDROID_TARGET" --lib -- \
    -C link-arg=-lc++_static -C link-arg=-lc++abi -C link-arg=-lunwind \
    -C link-arg=-Wl,--no-undefined,-z,max-page-size=16384
cp "$ANDROID_TARGET/aarch64-linux-android/release/libfcg_client.so" "$APK_STAGE/lib/arm64-v8a/"
"$NDK_BIN/llvm-strip" --strip-unneeded "$APK_STAGE/lib/arm64-v8a/libfcg_client.so"
node art/launcher.mjs "$APK_STAGE/res/drawable-xhdpi"
"$BUILD_TOOLS/aapt2" compile --dir "$APK_STAGE/res" -o "$APK_STAGE/resources.zip"
"$BUILD_TOOLS/aapt2" link -o "$APK_STAGE/unaligned.apk" \
    -I "$ANDROID_HOME/platforms/android-34/android.jar" \
    --manifest android/AndroidManifest.xml -A "$WIN_STAGE/assets" \
    "${version_args[@]}" --min-sdk-version 26 --target-sdk-version 34 "$APK_STAGE/resources.zip"
# With Build Tools 34, compress and extract native libraries at install
# time so 16 KiB-page devices do not mmap a 4 KiB-aligned ZIP entry.
(cd "$APK_STAGE" && zip -q -6 -r unaligned.apk lib/ licenses/)
"$BUILD_TOOLS/zipalign" -f -p 4 "$APK_STAGE/unaligned.apk" "$APK_STAGE/aligned.apk"

# For local pre-releases only. Never include the debug key in an upload.
KEYSTORE="$OUT_DIR/debug.keystore"
if [[ ! -f "$KEYSTORE" ]]; then
    keytool -genkeypair -keystore "$KEYSTORE" -storepass android -alias androiddebugkey \
        -keypass android -keyalg RSA -keysize 2048 -validity 10000 \
        -dname "CN=Melodium House Debug,O=Melodium House,C=US"
fi
APK_OUT="$STAGE/$PREFIX-android.apk"
"$BUILD_TOOLS/apksigner" sign --ks "$KEYSTORE" --ks-pass pass:android \
    --ks-key-alias androiddebugkey --key-pass pass:android --out "$APK_OUT" "$APK_STAGE/aligned.apk"
"$BUILD_TOOLS/apksigner" verify --verbose "$APK_OUT"

echo "Verifying packaged card bytes and generating checksums"
python3 - "$STAGE" "$PREFIX" <<'PY'
from pathlib import Path
from sys import argv
from zipfile import ZipFile
stage = Path(argv[1])
files = list((stage / "windows/assets/cards").glob("*.webp"))
for suffix in ("-windows-x64.zip", "-android.apk", "-cards.zip"):
    with ZipFile(stage / (argv[2] + suffix)) as archive:
        for path in files:
            if archive.read("assets/cards/" + path.name) != path.read_bytes():
                raise ValueError(f"Wrong image in {suffix}: {path.name}")
PY
(
    cd "$STAGE"
    files=("$PREFIX-android.apk" "$PREFIX-windows-setup.zip" "$PREFIX-windows-x64.zip" "$PREFIX-cards.zip" FantasyCardGame-Setup.exe)
    sha256sum "${files[@]}" > SHA256SUMS.txt
    mv "${files[@]}" SHA256SUMS.txt "$OUT_DIR/"
)
cat "$OUT_DIR/SHA256SUMS.txt"
