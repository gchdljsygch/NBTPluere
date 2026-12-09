#!/bin/sh
set -eu

script_dir=$(CDPATH= cd "$(dirname "$0")" && pwd)
prefix=${1:-/usr/local}

case "$prefix" in
    /*) ;;
    *)
        echo "Install prefix must be an absolute path: $prefix" >&2
        exit 2
        ;;
esac

install -d "$prefix/bin" \
    "$prefix/share/applications" \
    "$prefix/share/icons/hicolor/256x256/apps" \
    "$prefix/share/doc/nbtpluere"

install -m 755 "$script_dir/bin/nbtpluere" "$prefix/bin/nbtpluere"
install -m 755 "$script_dir/bin/nbtutil" "$prefix/bin/nbtutil"
install -m 644 "$script_dir/share/applications/nbtpluere.desktop" \
    "$prefix/share/applications/nbtpluere.desktop"
install -m 644 "$script_dir/share/icons/hicolor/256x256/apps/nbtpluere.png" \
    "$prefix/share/icons/hicolor/256x256/apps/nbtpluere.png"
cp -R "$script_dir/share/doc/nbtpluere/." "$prefix/share/doc/nbtpluere/"

echo "Installed NBTPluere to $prefix"
echo "GUI: $prefix/bin/nbtpluere"
echo "CLI: $prefix/bin/nbtutil"
