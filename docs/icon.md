# App icon

## Files

- `app/assets/make_logo.py`: generates the logo. Edit its numbers/colors,
  then `python3 make_logo.py [mi|mdi] > md-interface.svg` (`mi`, the default,
  is the shipped logo: a symmetric M split by an I, Rust orange `#CE422B` on
  dark grey `#262626`; `mdi` adds a gear silhouette, kept as an experiment).
- `app/assets/md-interface.svg`: the logo.
- `app/assets/md-interface.desktop`: launcher entry; links the app id to the
  icon.

## How the desktop finds it (Linux)

The window sets its app id to `md-interface` (`app/src/main.rs`). On Wayland
the desktop looks for `md-interface.desktop` and uses its `Icon=md-interface`,
searched in the icon theme (`hicolor`). Install once per user:

```sh
I=~/.local/share/icons/hicolor
install -Dm644 app/assets/md-interface.svg $I/scalable/apps/md-interface.svg
install -Dm644 app/assets/md-interface.desktop ~/.local/share/applications/md-interface.desktop
for s in 16 24 32 48 64 128 256; do mkdir -p $I/${s}x$s/apps
  rsvg-convert -w $s -h $s app/assets/md-interface.svg -o $I/${s}x$s/apps/md-interface.png; done
gtk-update-icon-cache -f -t $I   # an old cache without the icon hides it from Qt
kbuildsycoca6                    # KDE: reload the app database
```

`Exec=mdi` in the `.desktop` file needs `mdi` on the `PATH`
(`cargo install --path app`) to launch from the menu; the icon doesn't.

## Gotchas

- Keep the SVG to plain shapes (polygons, rects): no `clipPath`,
  `paint-order`, miter tricks. KDE renders icons with Qt's limited SVG
  support and shows **no icon at all** if it fails; some viewers also ignore
  `paint-order` and draw the logo wrong.
- With no `.desktop` match, Wayland shows a generic icon; with a match but an
  unloadable icon, KDE shows nothing.
- KDE: if the title bar shows the icon but the task manager doesn't,
  plasmashell is holding a stale icon lookup: rebuild the cache (above), then
  `systemctl --user restart plasma-plasmashell` (or log out).
- No icon is set for Windows/macOS yet (they need an `.ico` / `.icns` bundled
  with the binary).
