//! Insert › Link… and Image…: asks for a file; without one, the address is
//! left empty, with the cursor there (`mdi_markdown::commands::insert_link`).

use shared::ui::warn;

use super::{dropped::address, *};

impl MainArea {
    /// The text selected becomes the link's, or the image's alternate text.
    pub(crate) fn insert_link(&mut self, image: bool, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.takes_dictation();
        if target.is_none() || self.picking {
            return;
        }
        self.picking = true;
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Insert".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let chosen = chosen.await;
            this.update_in(cx, |this, window, cx| {
                this.picking = false;
                // Another tab since, or locked: not what it was chosen for.
                if this.takes_dictation() != target {
                    return;
                }
                let path = match chosen {
                    Ok(Ok(paths)) => paths.and_then(|paths| paths.into_iter().next()),
                    Ok(Err(err)) => {
                        warn(format!("Can't ask for a file: {err}"), window, cx);
                        None
                    }
                    Err(_) => None,
                };
                let base = this.active_path().and_then(|path| path.parent());
                let brackets = crate::lint::wants_brackets(base, cx);
                let file = path.as_deref().zip(base).and_then(|(path, base)| {
                    let name = path.file_stem()?.to_str()?;
                    Some((commands::escape_name(name), address(path, base, brackets)?))
                });
                // On an empty line in Visual, not to join those around.
                let alone = commands::insert_link("", 0..0, image, file.clone());
                let new = &alone.edits[0].text;
                let cursor = alone.selection.map_or(new.len(), |at| at.end);
                if this.visual_write_apart(new, cursor, window, cx) {
                    return;
                }
                let insert = |text: &str, at| Some(commands::insert_link(text, at, image, file));
                this.run_command_with(0, insert, window, cx);
            })
            .ok();
        })
        .detach();
    }
}
