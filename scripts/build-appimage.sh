#!/bin/sh
set -eu

if [ "$#" -ne 4 ]; then
    printf 'Usage: %s BINARY APPIMAGETOOL RUNTIME OUTPUT_DIRECTORY\n' "$0" >&2
    exit 2
fi

binary=$1
appimagetool=$2
runtime=$3
output=$4
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
appdir=$stage/Stwdiu.AppDir
architecture() {
    case "$(LC_ALL=C file -Lb -- "$1")" in
        "ELF 64-bit LSB "*x86-64*) echo x86_64 ;;
        "ELF 64-bit LSB "*aarch64*) echo aarch64 ;;
        *) echo "Unsupported Linux executable: $1" >&2; exit 1 ;;
    esac
}
arch=$(architecture "$binary")
if [ "$arch" != "$(architecture "$runtime")" ]; then
    echo "The AppImage runtime must match the $arch executable." >&2
    exit 1
fi
asset=Stwdiu-$arch.AppImage

install -Dm755 "$binary" "$appdir/usr/bin/stwdiu"
install -Dm755 "$root/packaging/AppRun" "$appdir/AppRun"
install -Dm644 "$root/packaging/org.twdoor.twome.desktop" "$appdir/org.twdoor.twome.desktop"
install -Dm644 "$root/stwdiu_colored.svg" "$appdir/org.twdoor.twome.svg"
ln -s org.twdoor.twome.svg "$appdir/.DirIcon"

# Keep bundled libraries scoped to the AppImage with a relative runpath.
dependencies=$(ldd "$binary")
for library in libxkbcommon.so.0 libxkbcommon-x11.so.0 libxcb-xkb.so.1; do
    source=$(printf '%s\n' "$dependencies" | awk -v name="$library" '$1 == name { print $3; exit }')
    if [ ! -f "$source" ]; then
        printf 'Could not find %s for the AppImage.\n' "$library" >&2
        exit 1
    fi
    install -Dm644 "$source" "$appdir/usr/lib/$library"
    patchelf --set-rpath "\$ORIGIN" "$appdir/usr/lib/$library"
done
patchelf --set-rpath "\$ORIGIN/../lib" "$appdir/usr/bin/stwdiu"
desktop-file-validate "$appdir/org.twdoor.twome.desktop"

mkdir -p -- "$output"
ARCH=$arch APPIMAGE_EXTRACT_AND_RUN=1 "$appimagetool" --no-appstream \
    --runtime-file "$runtime" "$appdir" "$output/$asset"
(cd -- "$output" && sha256sum "$asset" > SHA256SUMS)
