#!/usr/bin/env bash
# Build the ARM64 phone APK. An explicit emulator build stays under target/.
set -euo pipefail
cd "$(dirname "$0")/.."
abi=${1:-arm64-v8a}
case "$abi" in
    arm64-v8a) destination=dist ;;
    x86_64) destination=target/android ;;
    *) echo "Usage: $0 [arm64-v8a|x86_64]" >&2; exit 2 ;;
esac
export ANDROID_HOME="${ANDROID_HOME:-$HOME/Android/Sdk}"
export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-$ANDROID_HOME/ndk/29.0.14206865}"
if [[ -z "${JAVA_HOME:-}" && -x "$HOME/.local/share/jdks/twome-21/bin/javac" ]]; then
    export JAVA_HOME="$HOME/.local/share/jdks/twome-21"
fi
out="$PWD/target/android"
mkdir -p "$out"

# gpui-mobile main 391d8b5 plus the first-tap keyboard fix in upstream PR 111.
# Rust and Java must come from the same commit. Match Ely's Cargo pins and
# link the platform into Stwdiu instead of packaging a second shared library.
rev=bad09bd69420d4518443cb2a25800c4913d7fb38
sha=7d6b4393fc937dc4abd178ec42281c3b72563bbb9d5a32438a4408cfe0f2a3af
mobile="$out/gpui-mobile"
emoji="example/android/gradle/app/src/main/assets/fonts/NotoColorEmoji.ttf"
input_patch="$PWD/android/gpui-mobile-input.patch"
stamp="$mobile/.twome-input"
version_key="$rev-$(sha256sum "$input_patch" | cut -d' ' -f1)"
if [[ ! -f "$stamp" || ! -f "$mobile/$emoji" || $(cat "$stamp") != "$version_key" ]]; then
    archive="$out/gpui-mobile-$rev.tar.gz"
    if ! echo "$sha  $archive" | sha256sum --check --status 2>/dev/null; then
        curl -fsSL --retry 3 "https://codeload.github.com/itsbalamurali/gpui-mobile/tar.gz/$rev" -o "$archive"
    fi
    echo "$sha  $archive" | sha256sum --check
    rm -rf "$mobile"
    mkdir -p "$mobile"
    tar -xzf "$archive" --strip-components=1 -C "$mobile" \
        "gpui-mobile-$rev"/{src,LICENSE-APACHE,"$emoji"}
    patch --batch -d "$mobile" -p1 < "$input_patch"
    printf '%s\n' "$version_key" > "$stamp"
fi
# The Android backend needs the bitmap emoji font on newer system images.
mkdir -p "$out/assets/fonts" "$out/assets/licenses"
cp "$mobile/$emoji" "$out/assets/fonts/"
cp "$mobile/LICENSE-APACHE" "$out/assets/licenses/gpui-mobile.txt"
mkdir -p "$out/java/dev/gpui/mobile"
cp "$mobile/src/android/java/dev/gpui/mobile/GpuiInputActivity.java" \
   "$mobile/src/android/java/dev/gpui/mobile/GpuiPlatformView.java" \
   "$mobile/src/android/java/dev/gpui/mobile/GpuiPickerActivity.java" \
   "$mobile/src/packages/file_selector/java/dev/gpui/mobile/GpuiFilePicker.java" \
   "$mobile/src/packages/clipboard/java/dev/gpui/mobile/GpuiClipboard.java" \
   "$out/java/dev/gpui/mobile/"

export CARGO_TARGET_DIR="$out/cargo"
# Optimize the native renderer, including text shaping, Markdown and graphics
# dependencies used on every frame. Build a signed release APK when
# TWOME_KEYSTORE is provided; otherwise fall back to a local debug APK.
(cd android && cargo ndk -t "$abi" -P 26 -o "$out/jniLibs" build --release --locked)
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)
mkdir -p "$destination"
if [[ -n "${TWOME_KEYSTORE:-}" ]]; then
    android/gradlew -p android --no-daemon --max-workers=2 -Pabi="$abi" -PtwomeVersion="$version" :app:assembleRelease
    apk="$destination/Stwdiu-Android-$abi.apk"
    cp android/app/build/outputs/apk/release/app-release.apk "$apk"
else
    android/gradlew -p android --no-daemon --max-workers=2 -Pabi="$abi" -PtwomeVersion="$version" :app:assembleDebug
    apk="$destination/Stwdiu-Android-$abi-debug.apk"
    cp android/app/build/outputs/apk/debug/app-debug.apk "$apk"
fi
echo "Built $apk"
