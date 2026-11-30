#!/bin/sh
# Installs Temper from an unpacked release tarball, for this user by default.
#   ./install.sh               install into ~/.local
#   PREFIX=/usr/local ./install.sh
#   ./install.sh --uninstall   remove it again (the Collection and config are kept)
set -eu

here=$(cd "$(dirname "$0")" && pwd)
prefix=${PREFIX:-$HOME/.local}
id=io.github.shaneanders.Temper
desktop=share/applications/$id.desktop
icon=share/icons/hicolor/scalable/apps/$id.svg
metainfo=share/metainfo/$id.metainfo.xml

if [ "${1:-}" = "--uninstall" ]; then
    rm -f "$prefix/bin/temper" "$prefix/$desktop" "$prefix/$icon" "$prefix/$metainfo"
    echo "Removed Temper from $prefix"
    exit 0
fi

install -Dm755 "$here/bin/temper" "$prefix/bin/temper"
sed "s|^Exec=temper\$|Exec=$prefix/bin/temper|" "$here/$desktop" | install -Dm644 /dev/stdin "$prefix/$desktop"
install -Dm644 "$here/$icon" "$prefix/$icon"
install -Dm644 "$here/$metainfo" "$prefix/$metainfo"

# Refresh an existing icon cache, as `just install` does.
cache_dir=$prefix/share/icons/hicolor
touch "$cache_dir"
if [ -f "$cache_dir/icon-theme.cache" ]; then
    for tool in gtk4-update-icon-cache gtk-update-icon-cache; do
        if command -v "$tool" >/dev/null; then
            "$tool" --quiet --ignore-theme-index --force "$cache_dir"
            break
        fi
    done
fi

echo "Installed $prefix/bin/temper"
