//! The keys of the front matters in the open folder, and their values for one,
//! for the field just opened in Visual; and the command that adds a key.
//! Found again each time: it takes ~20 ms
//! for 20,000 files, and nothing is kept.

use std::{
    collections::HashMap,
    hash::Hash,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use mdi_markdown::{commands, front_matter};

use super::*;

impl MainArea {
    pub(crate) fn find_values(
        &mut self,
        key: SharedString,
        view: &Entity<MarkdownView>,
        cx: &mut Context<Self>,
    ) {
        let wanted = key.clone();
        self.find_in_fronts(
            move |text| front_matter::values(text, &wanted),
            move |view, found, cx| view.set_suggestions(&key, found, cx),
            view,
            cx,
        );
    }

    pub(crate) fn find_keys(&mut self, view: &Entity<MarkdownView>, cx: &mut Context<Self>) {
        self.find_in_fronts(
            front_matter::keys,
            |view, found, cx| view.set_key_suggestions(by_key(found), cx),
            view,
            cx,
        );
    }

    /// Gives `show` what `read` finds in the folder's front matters, with the
    /// number of files that have each, unless its field closes first.
    fn find_in_fronts<T: Ord + Hash + Send + 'static>(
        &mut self,
        read: impl Fn(&str) -> Vec<T> + Send + Sync + 'static,
        show: impl FnOnce(&mut MarkdownView, Vec<(T, usize)>, &mut Context<MarkdownView>) + 'static,
        view: &Entity<MarkdownView>,
        cx: &mut Context<Self>,
    ) {
        let (folder, open) = (self.folder.clone(), self.open_texts(cx));
        let cancelled = Arc::new(AtomicBool::new(false));
        let (cancel, closed) = (cancelled.clone(), cancelled.clone());
        let search = Subscription::new(move || cancel.store(true, Ordering::Relaxed));
        view.update(cx, |view, _| view.while_field_open(search));
        let (view, cancel) = (view.downgrade(), cancelled);
        let found = cx.background_spawn(async move {
            let open = open.into_iter();
            let open: HashMap<PathBuf, String> =
                open.map(|(path, text)| (path, text.to_string())).collect();
            mdi_search::front_values(&folder, &open, &cancel, read)
        });
        cx.spawn(async move |_, cx| {
            let found = found.await;
            if !closed.load(Ordering::Relaxed) {
                view.update(cx, |view, cx| show(view, found, cx)).ok();
            }
        })
        .detach();
    }

    /// Visual: opens the field for a new key, in a new front matter if there is
    /// none. Source: an empty line for it.
    pub(crate) fn add_front_matter_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_deletes(cx);
        let Some(tab) = self.markdown_tab() else {
            return;
        };
        let editor = tab.document.editor.clone();
        let (text, cursor) = {
            let state = editor.read(cx);
            (state.text().to_string(), state.cursor())
        };
        let Some(view) = self.visual_view(cx) else {
            match commands::front_matter_line(&text) {
                Ok(tx) => tx.apply(&editor, window, cx),
                Err(why) => shared::ui::warn(why, window, cx),
            }
            return;
        };
        let cursor = match commands::ensure_front_matter(&text, cursor) {
            Ok((tx, cursor)) => {
                tx.apply(&editor, window, cx);
                cursor
            }
            Err(why) => return shared::ui::warn(why, window, cx),
        };
        editor.update(cx, |state, cx| state.set_selected_range(cursor..cursor, cx));
        self.visual_reselect(false, cx);
        // Once the page has the new text and cursor.
        window.defer(cx, move |window, cx| {
            view.update(cx, |view, cx| {
                view.scroll_to_offset(0);
                view.add_key(window, cx);
            });
        });
    }
}

/// Each key once, most used first, and whether it is mostly a list.
fn by_key(found: Vec<((String, Option<bool>), usize)>) -> Vec<(String, usize, bool)> {
    let mut keys: HashMap<String, (usize, usize, usize)> = HashMap::new();
    for ((key, list), files) in found {
        let (all, lists, others) = keys.entry(key).or_default();
        *all += files;
        match list {
            Some(true) => *lists += files,
            Some(false) => *others += files,
            None => {}
        }
    }
    let keys = keys.into_iter();
    let mut keys: Vec<_> = keys
        .map(|(key, (all, lists, others))| (key, all, lists > others))
        .collect();
    keys.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    keys
}

#[cfg(test)]
mod tests {
    use super::by_key;

    #[test]
    fn mostly_a_list() {
        let found = |key: &str, list, files| ((key.to_string(), list), files);
        let keys = by_key(vec![
            found("a", Some(true), 3),
            found("b", Some(false), 3),
            found("a", Some(false), 1),
            found("b", Some(true), 2),
            found("c", None, 4),
        ]);
        let expected = [("b", 5, false), ("a", 4, true), ("c", 4, false)];
        assert_eq!(keys, expected.map(|(k, n, list)| (k.to_string(), n, list)));
    }
}
