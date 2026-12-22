#!/bin/sh
# Install the desktop entry and icon for the current user only.
set -eu
cd "$(dirname "$0")/../.."
data=${XDG_DATA_HOME:-"$HOME/.local/share"}
bin=${1:-$(command -v inkterm || true)}
if [ ! -x "$bin" ] || [ ! -f "$bin" ]; then
    echo "Install inkterm first or pass its executable path." >&2
    exit 1
fi
bin=$(realpath "$bin")
case "$bin" in
    *['%"$`\']*) echo "Unsupported character in executable path" >&2; exit 1 ;;
esac
exec_line="\"$bin\" %f"
terminal=true
if command -v kitty >/dev/null 2>&1; then
    exec_line="kitty --class inkterm $exec_line"
    terminal=false
fi
# Per-user entries may take precedence over system applications when the
# desktop has no explicit default. Remember those choices before registration.
default_app() {
    LC_ALL=C gio mime "$1" 2>/dev/null | sed -n '1s/^Default application for .*: //p'
}
defaults=
if command -v gio >/dev/null 2>&1; then
    for mime in $(sed -n 's/^MimeType=//p' packaging/linux/inkterm.desktop | tr ';' ' '); do
        app=$(default_app "$mime")
        if [ -n "$app" ] && [ "$app" != inkterm.desktop ]; then
            defaults="$defaults$mime $app
"
        fi
    done
fi
install -Dm644 assets/inkterm.svg "$data/icons/hicolor/scalable/apps/inkterm.svg"
desktop-file-install --dir="$data/applications" \
    --set-key=Exec --set-value="$exec_line" \
    --set-key=Terminal --set-value="$terminal" \
    packaging/linux/inkterm.desktop
update-desktop-database "$data/applications"
printf '%s' "$defaults" | while read -r mime app; do
    if [ "$(default_app "$mime")" = inkterm.desktop ]; then
        gio mime "$mime" "$app" >/dev/null
    fi
done
