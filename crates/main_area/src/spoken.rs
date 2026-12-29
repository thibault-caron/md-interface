//! What "read aloud" says of the active tab. Reading it is not done here:
//! the app gives it to `mdi_speech`.

use super::*;

/// Texts to say, one after the other.
pub struct Spoken {
    pub texts: Vec<String>,
    /// That of the front matter.
    pub language: Option<String>,
}

impl MainArea {
    /// The selection, else all from the cursor on, or from the top of the
    /// screen if no cursor is shown. `None`: not a markdown tab.
    pub fn spoken(&self, cx: &App) -> Option<Spoken> {
        let tab = self
            .tabs
            .get(self.active)
            .filter(|_| self.guest.is_none())?;
        if tab.document.kind != FileKind::Markdown {
            return None;
        }
        let editor = tab.document.editor.read(cx);
        let view = self.shown_view().map(|view| {
            let view = view.read(cx);
            (view.selected_text(), view.current_offset().unwrap_or(0))
        });
        let texts = match view {
            Some((Some(selected), _)) => {
                let lines = selected.lines().filter(|l| !l.trim().is_empty());
                lines.map(Into::into).collect()
            }
            Some((None, top)) if tab.is_locked() => tab.parse.read(|p| p.spoken(top)),
            None if !editor.selected_range().is_empty() => {
                let selected = editor.text().slice(editor.selected_range()).to_string();
                mdi_markdown::parse(&selected).spoken(0)
            }
            _ => tab.parse.read(|p| p.spoken(editor.cursor())),
        };
        let language = tab.parse.read(|p| p.language());
        Some(Spoken { texts, language })
    }
}
