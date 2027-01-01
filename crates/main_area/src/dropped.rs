//! Images dropped on the text: their paths, as Markdown. The files stay
//! where they are.

use std::path::{Component, Path};

use mdi_markdown::link_targets;

use mdi_core::{Edit, Transaction, TransactionExt as _};

use super::*;

/// What Visual shows (`mdi_markdown_view`'s decoders).
const SHOWN: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "svg"];

fn is_image(path: &Path) -> bool {
    let ext = path.extension().and_then(|ext| ext.to_str());
    ext.is_some_and(|ext| SHOWN.iter().any(|shown| ext.eq_ignore_ascii_case(shown)))
}

impl MainArea {
    /// Whether to show that the text takes what is over it.
    pub(crate) fn drop_shown(&self, cx: &App) -> bool {
        self.dragged.is_some() && cx.has_active_drag()
    }

    /// GPUI's `on_drop` needs the mouse to have been used last, which files
    /// dragged from another window do not count as: after typing, it does
    /// nothing. This and [`catcher`] do without.
    pub(crate) fn files_dragged(
        &mut self,
        event: &DragMoveEvent<ExternalPaths>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = event.dragged_item().downcast_ref::<ExternalPaths>();
        let inside = event.bounds.contains(&event.event.position);
        let taken = paths.filter(|paths| inside && self.takes_drop(paths, cx));
        if self.dragged.as_ref() != taken {
            self.dragged = taken.cloned();
            cx.notify();
        }
    }

    /// Whether the file on screen can take what is dragged over it.
    fn takes_drop(&self, paths: &ExternalPaths, cx: &App) -> bool {
        let tab = self.tabs.get(self.active);
        // Not under an image open over the text.
        let covered = tab.is_some_and(|tab| tab.edits_visual()) && self.visual_view(cx).is_none();
        self.takes_dictation().is_some()
            && !covered
            && paths.paths().iter().any(|path| is_image(path))
    }

    /// In Source, right under the mouse. In Visual, a paragraph after the
    /// block there: it does not show images inside a sentence.
    fn drop_images(&mut self, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        if !self.takes_drop(paths, cx) {
            return;
        }
        let tab = &self.tabs[self.active];
        let (visual, editor) = (tab.edits_visual(), tab.document.editor.clone());
        let view = tab.view.as_ref().map(|view| view.entity.clone());
        let base = tab.document.path.parent().unwrap_or(Path::new(""));
        let images = paths.paths().iter().filter(|path| is_image(path));
        let brackets = crate::lint::wants_brackets(Some(base), cx);
        let images = images.filter_map(|path| markdown(path, base, brackets));
        let images: Vec<_> = images.collect();
        if images.is_empty() {
            return;
        }
        self.end_deletes(cx);
        let mouse = window.mouse_position();
        let state = editor.read(cx);
        let rope = state.text();
        let tx = if visual {
            let Some(view) = &view else {
                return;
            };
            let at = view.read(cx).place_for_block(mouse);
            paragraph(
                &rope.to_string(),
                at.unwrap_or(usize::MAX),
                &images.join("\n\n"),
            )
        } else {
            let at = match state.hit_test(mouse).map(|hit| (hit.area, hit.row)) {
                Some((InputHitArea::Text { offset, .. }, _)) => offset,
                Some((_, Some(row))) => rope.line_start_offset(row),
                _ => state.selected_range().end,
            };
            let row = rope.offset_to_point(at).row;
            let line = rope.slice(rope.line_start_offset(row)..rope.line_end_offset(row));
            let blank = line.to_string().trim().is_empty();
            let text = images.join(if blank { "\n\n" } else { " " });
            let end = at + text.len();
            Transaction::new(vec![Edit::new(at..at, text)]).with_selection(end..end)
        };
        let focus = match view.filter(|_| visual) {
            Some(view) => view.read(cx).focus_handle(cx),
            None => editor.read(cx).focus_handle(cx),
        };
        window.focus(&focus, cx);
        tx.apply(&editor, window, cx);
        self.visual_edited(cx);
    }
}

/// Over the text: gives it the files let go there.
pub(crate) fn catcher(this: WeakEntity<MainArea>) -> impl IntoElement {
    let hitbox = |bounds, window: &mut Window, _: &mut App| {
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    };
    let paint = move |_, hitbox: Hitbox, window: &mut Window, _: &mut App| {
        let left = this.clone();
        window.on_mouse_event(move |event: &FileDropEvent, _, _, cx| {
            if matches!(event, FileDropEvent::Exited) {
                left.update(cx, |this, _| this.dragged = None).ok();
            }
        });
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture {
                return;
            }
            let dropped = this.update(cx, |this, cx| {
                let paths = this.dragged.take().filter(|_| cx.has_active_drag());
                // Not on what is over the text (the help palette...).
                let paths = paths.filter(|_| hitbox.is_hovered_at(event.position, window));
                let dropped = paths.is_some();
                if let Some(paths) = paths {
                    this.drop_images(&paths, window, cx);
                }
                dropped
            });
            if dropped.unwrap_or(false) {
                cx.stop_propagation();
            }
        });
    };
    canvas(hitbox, paint).absolute().inset_0()
}

/// `block` in `text` as a paragraph of its own, after what ends at `at`.
fn paragraph(text: &str, at: usize, block: &str) -> Transaction {
    // The parse it is from can be older than the text.
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    let at = text[..at].trim_end_matches('\n').len();
    let before = if at == 0 { "" } else { "\n\n" };
    let rest = &text[at..];
    let after = match rest.bytes().take_while(|b| *b == b'\n').count() {
        _ if rest.trim_matches('\n').is_empty() => match rest {
            "" => "\n",
            _ => "",
        },
        0 => "\n\n",
        1 => "\n",
        _ => "",
    };
    let end = at + before.len() + block.len();
    let edit = Edit::new(at..at, format!("{before}{block}{after}"));
    Transaction::new(vec![edit]).with_selection(end..end)
}

/// The image at `path` for a file in the folder `base`.
fn markdown(path: &Path, base: &Path, brackets: bool) -> Option<String> {
    let alt = commands::escape_name(path.file_stem()?.to_str()?);
    Some(format!("![{alt}]({})", address(path, base, brackets)?))
}

/// `path` from the folder `base`, or in full if it is on another drive. With
/// `brackets`, one with spaces is `<my file.md>`.
pub(crate) fn address(path: &Path, base: &Path, brackets: bool) -> Option<String> {
    let relative = match path.strip_prefix(base) {
        // As dropped: a folder of images can be a link to another place.
        Ok(inside) => Some(inside.to_path_buf()),
        Err(_) => {
            let [path, base] = [path, base].map(shared::path::canonical);
            shared::path::relative(&path, &base)
        }
    };
    let mut drive = String::new();
    let mut parts = Vec::new();
    for part in relative.as_deref().unwrap_or(path).components() {
        match part {
            Component::Normal(name) => parts.push(escaped(name.to_str()?)),
            Component::ParentDir => parts.push("..".into()),
            Component::Prefix(prefix) => drive = prefix.as_os_str().to_str()?.into(),
            Component::RootDir | Component::CurDir => {}
        }
    }
    let parts = parts.join("/");
    Some(match relative {
        Some(_) if brackets => link_targets::bracketed(&parts).unwrap_or(parts),
        Some(_) => parts,
        None => format!("{}/{parts}", drive_url(&drive)),
    })
}

/// The URL of a drive (`D:`) or of a server's folder (`\\nas\pics`).
fn drive_url(drive: &str) -> String {
    match drive.strip_prefix(r"\\") {
        Some(shared) => {
            let names: Vec<_> = shared.split('\\').map(escaped).collect();
            format!("file://{}", names.join("/"))
        }
        None => format!("file:///{drive}"),
    }
}

/// Without what ends a link's address or means something in a URL.
fn escaped(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        match c.is_ascii_control() || " %<>()#?&:|\"\\".contains(c) {
            true => out.push_str(&format!("%{:02X}", c as u32)),
            false => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{drive_url, is_image, markdown, paragraph};

    #[test]
    fn images_are_told_by_their_extension() {
        assert!(is_image(Path::new("a/b.PNG")) && is_image(Path::new("b.svg")));
        assert!(!is_image(Path::new("a.md")) && !is_image(Path::new("png")));
    }

    #[test]
    fn urls_of_drives() {
        assert_eq!(drive_url("D:"), "file:///D:");
        assert_eq!(drive_url(r"\\nas\my pics"), "file://nas/my%20pics");
    }

    #[cfg(unix)]
    #[test]
    fn addresses_are_relative_to_the_note() {
        let md = |path| markdown(Path::new(path), Path::new("/none/notes"), false).unwrap();
        assert_eq!(md("/none/notes/images/a.png"), "![a](images/a.png)");
        assert_eq!(md("/none/images/a.png"), "![a](../images/a.png)");
        assert_eq!(
            md("/none/notes/été (1) 5%.png"),
            "![été (1) 5%](été%20%281%29%205%25.png)"
        );
        assert_eq!(md("/none/notes/[a]:b.png"), r"![\[a\]:b]([a]%3Ab.png)");
        let md = |path| markdown(Path::new(path), Path::new("/none/notes"), true).unwrap();
        assert_eq!(
            md("/none/notes/été (1) 5%.png"),
            "![été (1) 5%](<été (1) 5%25.png>)"
        );
        assert_eq!(md("/none/images/a.png"), "![a](../images/a.png)");
    }

    #[cfg(windows)]
    #[test]
    fn addresses_on_windows() {
        let md = |path| markdown(Path::new(path), Path::new(r"C:\none\notes"), false).unwrap();
        assert_eq!(md(r"C:\none\notes\images\a.png"), "![a](images/a.png)");
        assert_eq!(md(r"C:\none\my images\a.png"), "![a](../my%20images/a.png)");
        assert_eq!(md(r"D:\pics\a.png"), "![a](file:///D:/pics/a.png)");
        assert_eq!(md(r"\\nas\pics\a.png"), "![a](file://nas/pics/a.png)");
    }

    #[test]
    fn a_paragraph_has_empty_lines_around() {
        let put = |text: &str, at| {
            let tx = paragraph(text, at, "IMG");
            let mut out = text.to_string();
            out.insert_str(tx.edits[0].range.start, &tx.edits[0].text);
            let cursor = tx.selection.unwrap().start;
            assert!(out[..cursor].ends_with("IMG"));
            out
        };
        assert_eq!(put("", 0), "IMG\n");
        assert_eq!(put("a", 1), "a\n\nIMG\n");
        assert_eq!(put("a\n", 2), "a\n\nIMG\n");
        assert_eq!(put("# a\nb\n", 4), "# a\n\nIMG\n\nb\n");
        assert_eq!(put("a\n\nb\n", 2), "a\n\nIMG\n\nb\n");
        assert_eq!(put("a\n", 0), "IMG\n\na\n");
    }
}
