//! Links clicked in the Preview: `#heading`, other files, web and mail.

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
            let found = tab.preview.as_ref().is_some_and(|p| {
                p.view
                    .update(cx, |view, _| view.scroll_to_anchor(&percent_decode(anchor)))
            });
            if !found {
                self.error = Some(format!("No heading for the link {url}").into());
            }
            cx.notify();
            return;
        }
        let scheme = url.split_once(':').map(|(s, _)| s.to_ascii_lowercase());
        match scheme.as_deref() {
            Some("http" | "https" | "mailto") => return cx.open_url(url),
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
            Some((path, anchor)) => (path, Some(percent_decode(anchor))),
            None => (url, None),
        };
        let base = tab
            .document
            .path
            .parent()
            .unwrap_or(std::path::Path::new("."));
        let target = base.join(percent_decode(path));
        if !target.is_file() {
            self.error = Some(format!("Link target not found: {}", target.display()).into());
            cx.notify();
            return;
        }
        self.open(target, window, cx);
        if let Some(anchor) = anchor
            && self
                .tabs
                .get(self.active)
                .is_some_and(|t| t.mode == ViewMode::Preview)
        {
            let view = self.preview(self.active, window, cx);
            view.update(cx, |view, _| view.scroll_to_anchor(&anchor));
        }
    }
}

/// Decodes `%XX` escapes (e.g. `my%20notes.md`); leaves bad ones as is.
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%'
            && let (Some(Some(hi)), Some(Some(lo))) = (
                bytes.get(i + 1).map(|&b| hex(b)),
                bytes.get(i + 2).map(|&b| hex(b)),
            )
        {
            out.push((hi * 16 + lo) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

#[cfg(test)]
mod tests {
    use super::percent_decode;

    #[test]
    fn decodes_percent_escapes() {
        assert_eq!(
            percent_decode("my%20notes.md"),
            "my%20notes.md".replace("%20", " ")
        );
        assert_eq!(percent_decode("caf%C3%A9"), "café");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz%4"), "%zz%4");
    }
}
