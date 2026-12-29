#!/usr/bin/env bash
# Rebuild Windows x64 portable zip + Android arm64 signed APK with all finished card art bundled.
# Card art & build binaries stay strictly outside Git (release assets only).
set -euo pipefail

REPO_DIR="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="${1:-$(grep -m1 '^version = ' "$REPO_DIR/Cargo.toml" | cut -d'"' -f2)}"
ART_SRC_DIR="${ART_SRC_DIR:-/workspace/fantasy-card-game/art/cards}"
OUT_DIR="${OUT_DIR:-/workspace/fantasy-card-game-builds}"
ART_CACHE="$OUT_DIR/art-cache"
STAGE_ASSETS="$OUT_DIR/stage-assets"

export PATH="$HOME/.cargo/bin:$PATH"
export ANDROID_HOME="${ANDROID_HOME:-/opt/android-sdk}"
export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-/opt/android-sdk/ndk/27.2.12479018}"
BUILD_TOOLS="$ANDROID_HOME/build-tools/34.0.0"
NDK_BIN="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"

mkdir -p "$OUT_DIR" "$ART_CACHE" "$STAGE_ASSETS/cards"

echo "=== [1/4] Syncing & compressing finished card art from $ART_SRC_DIR ==="
python3 - "$ART_SRC_DIR" "$ART_CACHE" "$STAGE_ASSETS/cards" <<'PY'
import os, sys, shutil
from PIL import Image

src_dir, cache_dir, stage_dir = sys.argv[1], sys.argv[2], sys.argv[3]
os.makedirs(cache_dir, exist_ok=True)
if os.path.exists(stage_dir):
    shutil.rmtree(stage_dir)
os.makedirs(stage_dir, exist_ok=True)

converted = 0
reused = 0
if os.path.isdir(src_dir):
    for name in sorted(os.listdir(src_dir)):
        if not (name.endswith(".png") or name.endswith(".webp")):
            continue
        card_id = name.split("-")[0].split(".")[0]
        if not card_id.isdigit():
            continue
        src_path = os.path.join(src_dir, name)
        cache_path = os.path.join(cache_dir, f"{card_id}.webp")
        stage_path = os.path.join(stage_dir, f"{card_id}.webp")
        if os.path.exists(cache_path) and os.path.getmtime(cache_path) >= os.path.getmtime(src_path):
            reused += 1
        else:
            with Image.open(src_path) as im:
                im = im.convert("RGB")
                im = im.resize((375, 525), Image.Resampling.LANCZOS)
                im.save(cache_path, "WEBP", quality=82, method=4)
            converted += 1
        shutil.copy2(cache_path, stage_path)

total = converted + reused
print(f"Art bundled: {total} cards ({converted} newly converted, {reused} cached) -> {stage_dir}")
PY

echo "=== [2/4] Building Windows x64 portable zip ==="
cd "$REPO_DIR"
cargo build -p fcg-client --features gui --release --target x86_64-pc-windows-gnu --bin fantasy-card-game
WIN_STAGE="/tmp/fcg-win-stage-$VERSION"
rm -rf "$WIN_STAGE"
mkdir -p "$WIN_STAGE/data" "$WIN_STAGE/assets/cards"
cp "target/x86_64-pc-windows-gnu/release/fantasy-card-game.exe" "$WIN_STAGE/fantasy-card-game.exe"
x86_64-w64-mingw32-strip "$WIN_STAGE/fantasy-card-game.exe"
cp "$REPO_DIR/LICENSE" "$WIN_STAGE/LICENSE"
cp "$REPO_DIR/data/credits.json" "$REPO_DIR/data/sfx.json" "$WIN_STAGE/data/"
cp -a "$STAGE_ASSETS/cards/." "$WIN_STAGE/assets/cards/"
cat > "$WIN_STAGE/README.txt" <<EOF
Fantasy Card Game v$VERSION — Windows x64 Portable
By Melodium House (https://MelodiumHouse.com) — MIT License

Run fantasy-card-game.exe to play!
Supports Mouse & Keyboard, Xbox/XInput Controllers, and LAN Multiplayer & Trading.
Bundled card art is in assets/cards/ (cards not yet drawn use faction placeholders).
EOF

WIN_ZIP="$OUT_DIR/fantasy-card-game-v$VERSION-windows-x64.zip"
rm -f "$WIN_ZIP"
(cd "$WIN_STAGE" && zip -q -r "$WIN_ZIP" .)
rm -rf "$WIN_STAGE"

echo "=== [3/4] Building Android arm64-v8a signed APK ==="
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$NDK_BIN/aarch64-linux-android34-clang"
export CC_aarch64_linux_android="$NDK_BIN/aarch64-linux-android34-clang"
export CXX_aarch64_linux_android="$NDK_BIN/aarch64-linux-android34-clang++"
export AR_aarch64_linux_android="$NDK_BIN/llvm-ar"
export RANLIB_aarch64_linux_android="$NDK_BIN/llvm-ranlib"

cargo build -p fcg-client --lib --features gui --release --target aarch64-linux-android

APK_STAGE="/tmp/fcg-apk-stage-$VERSION"
rm -rf "$APK_STAGE"
mkdir -p "$APK_STAGE/lib/arm64-v8a"
cp "target/aarch64-linux-android/release/libfcg_client.so" "$APK_STAGE/lib/arm64-v8a/libfcg_client.so"
"$NDK_BIN/llvm-strip" --strip-unneeded "$APK_STAGE/lib/arm64-v8a/libfcg_client.so"

"$BUILD_TOOLS/aapt2" link   -o "$APK_STAGE/unaligned.apk"   -I "$ANDROID_HOME/platforms/android-34/android.jar"   --manifest "$REPO_DIR/android/AndroidManifest.xml"   -A "$STAGE_ASSETS"   --min-sdk-version 26   --target-sdk-version 34

(cd "$APK_STAGE" && zip -q -0 -r unaligned.apk lib/)
"$BUILD_TOOLS/zipalign" -f -p 4 "$APK_STAGE/unaligned.apk" "$APK_STAGE/aligned.apk"

KEYSTORE="$OUT_DIR/debug.keystore"
if [ ! -f "$KEYSTORE" ]; then
  keytool -genkeypair -v     -keystore "$KEYSTORE"     -storepass android     -alias androiddebugkey     -keypass android     -keyalg RSA     -keysize 2048     -validity 10000     -dname "CN=Melodium House Debug,O=Melodium House,C=US" >/dev/null 2>&1
fi

APK_OUT="$OUT_DIR/fantasy-card-game-v$VERSION-android.apk"
"$BUILD_TOOLS/apksigner" sign   --ks "$KEYSTORE"   --ks-pass pass:android   --ks-key-alias androiddebugkey   --key-pass pass:android   --out "$APK_OUT"   "$APK_STAGE/aligned.apk"
rm -rf "$APK_STAGE" "$STAGE_ASSETS"

echo "=== [4/4] Verifying APK & writing SHA256SUMS.txt ==="
"$BUILD_TOOLS/apksigner" verify --verbose "$APK_OUT"
(cd "$OUT_DIR" && sha256sum "fantasy-card-game-v$VERSION-android.apk" "fantasy-card-game-v$VERSION-windows-x64.zip" > SHA256SUMS.txt)
ls -lh "$APK_OUT" "$WIN_ZIP" "$OUT_DIR/SHA256SUMS.txt"
cat "$OUT_DIR/SHA256SUMS.txt"
