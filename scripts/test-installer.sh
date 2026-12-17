#!/bin/sh
# Exercise the installer with a local release and an isolated home.
set -eu
root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
sandbox=$(mktemp -d)
trap 'rm -rf -- "$sandbox"' EXIT
cd "$sandbox"
mkdir bin home
export PATH="$sandbox/bin:$PATH" HOME="$sandbox/home" RELEASE_DIR="$sandbox"
cat > bin/uname <<'STUB'
#!/bin/sh
case "$1" in
    -s) echo Linux ;;
    -m) echo "$TEST_ARCH" ;;
esac
STUB
cat > bin/curl <<'STUB'
#!/bin/sh
set -eu
while [ "$1" != --output ]; do shift; done
cp "$RELEASE_DIR/${3##*/}" "$2"
STUB
chmod +x bin/*
for arch in x86_64 aarch64; do
    cat > "Stwdiu-$arch.AppImage" <<STUB
#!/bin/sh
case "\$1" in
    --version) echo 'stwdiu 1.0.0' ;;
    --install-desktop)
        [ "\${FAIL_DESKTOP:-}" != 1 ] || exit 1
        echo $arch > "\$HOME/desktop"
        ;;
    *) exit 1 ;;
esac
STUB
done
touch Stwdiu-Windows-x64.zip Stwdiu-Windows-ARM64.zip
sha256sum Stwdiu-x86_64.AppImage Stwdiu-aarch64.AppImage Stwdiu-Windows-*.zip > SHA256SUMS
for arch in x86_64 aarch64; do
    TEST_ARCH=$arch sh "$root/install.sh" v1.0.0
    cmp "$HOME/.local/bin/stwdiu" "Stwdiu-$arch.AppImage"
    test "$(cat "$HOME/desktop")" = "$arch"
done
cp "$HOME/.local/bin/stwdiu" previous
reject() {
    if TEST_ARCH=$1 sh "$root/install.sh" 2>error; then
        echo "Unexpected install success on $1" >&2
        exit 1
    fi
    grep -q "$2" error
    cmp previous "$HOME/.local/bin/stwdiu"
}
reject armv7l 'x86-64 and ARM64'
FAIL_DESKTOP=1 reject x86_64 'Desktop registration failed'
sha256sum Stwdiu-x86_64.AppImage >> SHA256SUMS
reject x86_64 'Duplicate AppImage checksum'
echo corrupt >> Stwdiu-aarch64.AppImage
reject aarch64 'checksum did not match'
sha256sum Stwdiu-x86_64.AppImage > SHA256SUMS
reject aarch64 'Missing checksum'
