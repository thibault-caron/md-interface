# Desktop integration

## Files

- `app/assets/make_logo.py`: generates the logo. Edit its numbers/colors,
  then `python3 make_logo.py [mi|mdi] > md-interface.svg` (`mi`, the default,
  is the shipped logo: a symmetric M split by an I, Rust orange `#CE422B` on
  dark grey `#262626`; `mdi` adds a gear silhouette, kept as an experiment).
- `app/assets/md-interface.svg`: the logo.
- `app/assets/md-interface.desktop`: launcher entry; links the app id to the
  icon.
- `app/assets/md-interface.ico`: Windows icon (16 to 256 px, PNG entries),
  made from the SVG (command below).
- `app/assets/mdi.rc` + `app/build.rs`: embed the `.ico` into `mdi.exe`.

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

**Laptops with two GPUs (Intel + NVIDIA):** the app maps both drivers'
libraries (~180 MB more RSS, and the NVIDIA GPU may wake). In the
*installed* copy only (paths vary by distro, and a missing file breaks
rendering), load just Intel/Mesa:

```ini
Exec=env VK_DRIVER_FILES=/usr/share/vulkan/icd.d/intel_icd.json __EGL_VENDOR_LIBRARY_FILENAMES=/usr/share/glvnd/egl_vendor.d/50_mesa.json mdi %F
```

## Windows

`app/build.rs` embeds `md-interface.ico` as icon resource **id 1** (via
`embed-resource`, needs the Windows SDK's `rc.exe`, installed with the MSVC
build tools). Explorer, the taskbar and the title bar all use it: GPUI loads
the window icon with `LoadImageW(module, 1, IMAGE_ICON)`, so keep the id.
Nothing to install.

After changing the SVG, regenerate the `.ico` with any SVG-to-ICO converter,
e.g. ImageMagick (keep the sizes, small ones are used by Explorer/taskbar):

```sh
cd app/assets
magick -background none md-interface.svg \
  -define icon:auto-resize=256,128,64,48,40,32,24,20,16 md-interface.ico
```

Explorer caches icons: if it still shows the old one, run
`ie4uinit.exe -show` or rename the exe.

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
- No icon is set for macOS yet (it needs an `.icns` in an app bundle).
