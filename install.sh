#!/bin/sh
set -eu

if [ "${1:-}" = "--help" ]; then
    printf 'Usage: sh install.sh [vVERSION]\nInstall or update to the latest stable Stwdiu release, or select a release tag.\n'
    exit 0
fi

fail() {
    printf 'Stwdiu installer: %s\n' "$*" >&2
    exit 1
}

[ "$#" -le 1 ] || fail 'Usage: sh install.sh [vVERSION]'
case "$(uname -s)-$(uname -m)" in
    Linux-x86_64|Linux-amd64) asset=Stwdiu-x86_64.AppImage ;;
    Linux-aarch64|Linux-arm64) asset=Stwdiu-aarch64.AppImage ;;
    *) fail 'Stwdiu AppImages are available for x86-64 and ARM64 Linux.' ;;
esac
[ "$(id -u)" -ne 0 ] || fail 'Run the installer as your regular user.'

releases=https://github.com/twdoor/stwdiu/releases
release=$releases/latest/download
if [ "$#" -eq 1 ]; then
    case "$1" in
        *[!a-zA-Z0-9.+-]*) fail 'Invalid release tag.' ;;
        v[0-9]*) release=$releases/download/$1 ;;
        *) fail 'Use a release tag such as v0.2.0 or v0.2.0-beta.1.' ;;
    esac
fi

bin_dir=$HOME/.local/bin
target=$bin_dir/stwdiu
mkdir -p -- "$bin_dir"
stage=$(mktemp -d "$bin_dir/.stwdiu-install.XXXXXX")
rollback=false

cleanup() {
    if [ "$rollback" = true ] && [ ! -e "$stage/$asset" ]; then
        if [ -e "$stage/previous" ] || [ -L "$stage/previous" ]; then
            if ! mv -fT -- "$stage/previous" "$target"; then
                printf 'Could not restore the previous installation. Backup kept at %s\n' \
                    "$stage/previous" >&2
                return
            fi
        else
            rm -f -- "$target"
        fi
    fi
    rm -rf -- "$stage"
}

trap cleanup EXIT
trap 'exit 1' HUP INT TERM

download() {
    curl --disable --fail --silent --show-error --location \
        --proto '=https' --proto-redir '=https' --connect-timeout 15 \
        --max-time 300 --retry 2 --max-filesize "$2" --output "$stage/$1" "$release/$1"
}

download SHA256SUMS 16384
download "$asset" 536870912
expected=
while read -r hash filename; do
    if [ "$filename" = "$asset" ]; then
        [ -z "$expected" ] || fail 'Duplicate AppImage checksum.'
        expected=$hash
    fi
done < "$stage/SHA256SUMS"
[ -n "$expected" ] || fail "Missing checksum for $asset."
actual=$(sha256sum -- "$stage/$asset")
[ "$expected" = "${actual%% *}" ] ||
    fail 'The AppImage checksum did not match.'
chmod 755 -- "$stage/$asset"
version=$(APPIMAGE_EXTRACT_AND_RUN=1 "$stage/$asset" --version) ||
    fail 'The downloaded AppImage could not run.'
case "$version" in
    'stwdiu '[0-9]*) ;;
    *) fail 'The downloaded AppImage did not report a Stwdiu version.' ;;
esac
if [ "$#" -eq 1 ] && [ "$1" != "v${version#stwdiu }" ]; then
    fail 'The downloaded AppImage version did not match the requested tag.'
fi

# Serialize replacement and desktop registration across installer invocations.
exec 9<"$bin_dir"
flock 9
action=Installed
if [ -e "$target" ] || [ -L "$target" ]; then
    [ -f "$target" ] || [ -L "$target" ] || fail "$target is not a file."
    ln -P -- "$target" "$stage/previous"
    action=Updated
fi
rollback=true
mv -fT -- "$stage/$asset" "$target"
APPIMAGE_EXTRACT_AND_RUN=1 "$target" --install-desktop || fail 'Desktop registration failed.'
rollback=false

printf '%s %s at %s\n' "$action" "$version" "$target"
case :$PATH: in
    *:"$bin_dir":*) ;;
    *) printf 'Add %s to your PATH to use stwdiu from the terminal.\n' "$bin_dir" ;;
esac
