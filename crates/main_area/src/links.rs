//! Links clicked in Visual: `#heading`, other files, web and mail.

use mdi_markdown::anchor::{file_url_path, percent_decode};

use super::*;

impl MainArea {
    /// Opens a link of the active document: `#heading` scrolls to it, web
    /// and mail links go to the system, and other links are files relative
    /// to the document, opened in a tab (`other.md#heading` also scrolls).
    pub(crate) fn open_link(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        if let Some(anchor) = url.strip_prefix('#') {
            let found = tab.view.as_ref().is_some_and(|p| {
                p.entity
                    .update(cx, |view, _| view.scroll_to_anchor(&percent_decode(anchor)))
            });
            if !found {
                self.error = Some(format!("Nothing to go to for the link {url}").into());
            }
            cx.notify();
            return;
        }
        let scheme = url.split_once(':').map(|(s, _)| s.to_ascii_lowercase());
        match scheme.as_deref() {
            Some("http" | "https" | "mailto") => return cx.open_url(url),
            Some("file") if file_url_path(url).is_some() => {}
            // Not a Windows drive letter (`C:\...`): an unknown kind of link.
            Some(s)
                if s.len() > 1
                    && s.chars()
                        .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c)) =>
            {
                self.error = Some(format!("Can't open this kind of link: {url}").into());
                cx.notify();
                return;
            }
            _ => {}
        }
        let (path, anchor) = match url.split_once('#') {
            Some((path, anchor)) => (path, Some(percent_decode(anchor).into_owned())),
            None => (url, None),
        };
        let path = file_url_path(path).unwrap_or(path.into());
        let base = tab
            .document
            .path
            .parent()
            .unwrap_or(std::path::Path::new("."));
        let target = base.join(&*percent_decode(&path));
        self.open_at(target, anchor.map(opening::Place::Anchor), window, cx);
    }
}
