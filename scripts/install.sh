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

cargo build --release -p md-interface -F speech "$@"

# The program and its files. Never emptied first: a `settings.json` there is
# the user's (portable mode). `install` makes a new file, so an mdi that is
# running goes on with the old one.
mkdir -p "$app" "$bin"
install -m755 "${CARGO_TARGET_DIR:-target}/release/mdi" "$app/mdi"
cp -r app/assets/dictionaries "$app/"

# The command: a link, replaced if it was a copy.
if [ -d "$bin/mdi" ] && [ ! -L "$bin/mdi" ]; then
    echo "$bin/mdi is a folder: not replaced" >&2
    exit 1
fi
ln -sfn "$app/mdi" "$bin/mdi"

# The menu entry (one changed by hand is kept) and the icon.
if [ -e "$entry" ] && ! cmp -s app/assets/md-interface.desktop "$entry"; then
    echo "Kept your menu entry, which is not ours: $entry"
else
    install -Dm644 app/assets/md-interface.desktop "$entry"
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
