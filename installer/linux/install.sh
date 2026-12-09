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
    "$prefix/share/doc/nbtexplorer"

install -m 755 "$script_dir/bin/nbtexplorer" "$prefix/bin/nbtexplorer"
install -m 755 "$script_dir/bin/nbtutil" "$prefix/bin/nbtutil"
install -m 644 "$script_dir/share/applications/nbtexplorer.desktop" \
    "$prefix/share/applications/nbtexplorer.desktop"
install -m 644 "$script_dir/share/icons/hicolor/256x256/apps/nbtexplorer.png" \
    "$prefix/share/icons/hicolor/256x256/apps/nbtexplorer.png"
cp -R "$script_dir/share/doc/nbtexplorer/." "$prefix/share/doc/nbtexplorer/"

echo "Installed NBTExplorer to $prefix"
echo "GUI: $prefix/bin/nbtexplorer"
echo "CLI: $prefix/bin/nbtutil"
