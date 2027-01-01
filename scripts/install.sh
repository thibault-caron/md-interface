#!/bin/sh
# Builds mdi and installs it for this user (Linux), or updates it:
#   scripts/install.sh [cargo options]
# What goes where, and how to remove it: docs/desktop-integration.md
set -eu
cd "$(dirname "$0")/.."

app=~/.local/opt/md-interface
bin=~/.local/bin
data=${XDG_DATA_HOME:-$HOME/.local/share}
entry=$data/applications/md-interface.desktop
icons=$data/icons/hicolor

# Cargo tells where the program is: its options and settings can move it.
built=$(cargo build --release -p md-interface -F speech \
    --message-format=json-render-diagnostics "$@")
program=$(printf '%s\n' "$built" | sed -n 's/.*"executable":"\([^"]*\)".*/\1/p' | tail -n 1)
if [ ! -x "$program" ]; then
    echo "cargo built no program" >&2
    exit 1
fi

# The program and its files. Never emptied first: a `settings.json` there is
# the user's (portable mode). `install` makes a new file, so an mdi that is
# running goes on with the old one.
mkdir -p "$app" "$bin"
install -m755 "$program" "$app/mdi"
cp -r app/assets/dictionaries "$app/"

# The command: a link, replaced if it was a copy.
if [ -d "$bin/mdi" ] && [ ! -L "$bin/mdi" ]; then
    echo "$bin/mdi is a folder: not replaced" >&2
    exit 1
fi
ln -sfn "$app/mdi" "$bin/mdi"

# The menu entry and the icon. An entry changed by hand is kept: it is neither
# the new one nor the one installed last time, of which a copy is kept.
ours=app/assets/md-interface.desktop
if [ -e "$entry" ] && ! cmp -s "$ours" "$entry" && ! cmp -s "$app/md-interface.desktop" "$entry"; then
    echo "Kept your menu entry, which is not ours: $entry"
else
    install -Dm644 "$ours" "$entry"
    install -m644 "$ours" "$app/md-interface.desktop"
fi
install -Dm644 app/assets/md-interface.svg "$icons/scalable/apps/md-interface.svg"

# Desktops keep lists of both: have them read again.
if [ -e "$icons/icon-theme.cache" ] && command -v gtk-update-icon-cache >/dev/null; then
    gtk-update-icon-cache -q -f -t "$icons" || true
fi
if command -v update-desktop-database >/dev/null; then
    update-desktop-database -q "$data/applications" || true
fi
if command -v kbuildsycoca6 >/dev/null; then
    kbuildsycoca6 >/dev/null 2>&1 || true
fi

echo "Installed in $app"
case ":$PATH:" in
    *":$bin:"*) ;;
    *) echo "$bin is not in your PATH: add it to start mdi by its name" ;;
esac
