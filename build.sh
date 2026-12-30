#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")" && pwd)"
SDK_DIR="/opt/android-sdk"
BUILD_TOOLS="$SDK_DIR/build-tools/35.0.0"
PLATFORM_JAR="$SDK_DIR/platforms/android-35/android.jar"
NDK_DIR="$SDK_DIR/ndk/28.2.13676358"
TOOLCHAIN="$NDK_DIR/toolchains/llvm/prebuilt/linux-x86_64/bin"
OUT_DIR="$ROOT_DIR/build"
APK_UNALIGNED="$OUT_DIR/app-unaligned.apk"
APK_ALIGNED="$OUT_DIR/app-aligned.apk"
APK_OUT="$ROOT_DIR/YTSpeedBoost-v1.0.2-rust.apk"
APK_EMU_UNALIGNED="$OUT_DIR/app-emu-unaligned.apk"
APK_EMU_ALIGNED="$OUT_DIR/app-emu-aligned.apk"
APK_EMU_OUT="$OUT_DIR/YTSpeedBoost-v1.0.2-rust-emu.apk"
KEYSTORE="$HOME/.android/debug.keystore"

export PATH="/opt/cargo/bin:$TOOLCHAIN:$PATH"

echo "=== 1. Running Rust unit tests ==="
(cd "$ROOT_DIR/rust-core" && cargo test)

echo "=== 2. Building Rust native libraries ==="
rm -rf "$OUT_DIR"
mkdir -p "$OUT_DIR/res_compiled" "$OUT_DIR/gen" "$OUT_DIR/classes" "$OUT_DIR/dex" \
         "$OUT_DIR/apk_stage/lib/arm64-v8a" "$OUT_DIR/apk_stage/lib/armeabi-v7a" \
         "$OUT_DIR/apk_emu_stage/lib/x86_64"

export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$TOOLCHAIN/aarch64-linux-android26-clang"
export CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER="$TOOLCHAIN/armv7a-linux-androideabi26-clang"
export CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER="$TOOLCHAIN/x86_64-linux-android26-clang"

(cd "$ROOT_DIR/rust-core" && \
  cargo build --release --target aarch64-linux-android && \
  cargo build --release --target armv7-linux-androideabi && \
  cargo build --release --target x86_64-linux-android)

cp "$ROOT_DIR/rust-core/target/aarch64-linux-android/release/libytspeedboost.so" \
   "$OUT_DIR/apk_stage/lib/arm64-v8a/libytspeedboost.so"
cp "$ROOT_DIR/rust-core/target/armv7-linux-androideabi/release/libytspeedboost.so" \
   "$OUT_DIR/apk_stage/lib/armeabi-v7a/libytspeedboost.so"
cp "$ROOT_DIR/rust-core/target/x86_64-linux-android/release/libytspeedboost.so" \
   "$OUT_DIR/apk_emu_stage/lib/x86_64/libytspeedboost.so"

ls -lh "$OUT_DIR/apk_stage/lib/arm64-v8a/libytspeedboost.so" \
       "$OUT_DIR/apk_stage/lib/armeabi-v7a/libytspeedboost.so" \
       "$OUT_DIR/apk_emu_stage/lib/x86_64/libytspeedboost.so"

echo "=== 3. Compiling Android resources with aapt2 ==="
"$BUILD_TOOLS/aapt2" compile --dir "$ROOT_DIR/android/res" -o "$OUT_DIR/res_compiled.zip"
"$BUILD_TOOLS/aapt2" link \
  -o "$APK_UNALIGNED" \
  -I "$PLATFORM_JAR" \
  --manifest "$ROOT_DIR/android/AndroidManifest.xml" \
  --java "$OUT_DIR/gen" \
  "$OUT_DIR/res_compiled.zip"

echo "=== 4. Compiling Java sources & dexing ==="
mapfile -d '' JAVA_FILES < <(find "$ROOT_DIR/android/src" "$OUT_DIR/gen" -name "*.java" -print0)
javac --release 11 \
  -classpath "$PLATFORM_JAR" \
  -d "$OUT_DIR/classes" \
  "${JAVA_FILES[@]}"

mapfile -d '' CLASS_FILES < <(find "$OUT_DIR/classes" -name "*.class" -print0)
"$BUILD_TOOLS/d8" --release --min-api 26 \
  --lib "$PLATFORM_JAR" \
  --output "$OUT_DIR/dex" \
  "${CLASS_FILES[@]}"

echo "=== 5. Packaging, 16KB-aligning, and signing APKs ==="
cp "$APK_UNALIGNED" "$APK_EMU_UNALIGNED"
cp "$OUT_DIR/dex/classes.dex" "$OUT_DIR/apk_stage/classes.dex"
cp "$OUT_DIR/dex/classes.dex" "$OUT_DIR/apk_emu_stage/classes.dex"

(cd "$OUT_DIR/apk_stage" && zip -q -r -0 "$APK_UNALIGNED" classes.dex lib/arm64-v8a/libytspeedboost.so lib/armeabi-v7a/libytspeedboost.so)
(cd "$OUT_DIR/apk_emu_stage" && zip -q -r -0 "$APK_EMU_UNALIGNED" classes.dex lib/x86_64/libytspeedboost.so)

"$BUILD_TOOLS/zipalign" -f -P 16 4 "$APK_UNALIGNED" "$APK_ALIGNED"
"$BUILD_TOOLS/zipalign" -f -P 16 4 "$APK_EMU_UNALIGNED" "$APK_EMU_ALIGNED"

if [ ! -f "$KEYSTORE" ]; then
  mkdir -p "$(dirname "$KEYSTORE")"
  keytool -genkeypair -v -keystore "$KEYSTORE" -storepass android -alias androiddebugkey \
    -keypass android -keyalg RSA -keysize 2048 -validity 10000 \
    -dname "CN=Android Debug,O=Android,C=US"
fi

"$BUILD_TOOLS/apksigner" sign \
  --ks "$KEYSTORE" --ks-pass pass:android --key-pass pass:android \
  --out "$APK_OUT" "$APK_ALIGNED"

"$BUILD_TOOLS/apksigner" sign \
  --ks "$KEYSTORE" --ks-pass pass:android --key-pass pass:android \
  --out "$APK_EMU_OUT" "$APK_EMU_ALIGNED"

echo "=== 6. Verifying APKs ==="
"$BUILD_TOOLS/zipalign" -c -P 16 4 "$APK_OUT"
"$BUILD_TOOLS/zipalign" -c -P 16 4 "$APK_EMU_OUT"
"$BUILD_TOOLS/apksigner" verify --verbose "$APK_OUT"
"$BUILD_TOOLS/apksigner" verify --verbose "$APK_EMU_OUT"
"$BUILD_TOOLS/aapt2" dump badging "$APK_OUT" | head -n 20
unzip -l "$APK_OUT"
ls -lh "$APK_OUT" "$APK_EMU_OUT"
