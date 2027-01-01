//! The values the open folder's files have for a front matter key, for the
//! field just opened on it in Visual. Found again each time: it takes ~20 ms
//! for 20,000 files, and nothing is kept.

use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use mdi_markdown::front_matter;

use super::*;

/// Stops when dropped.
pub(crate) struct Finding {
    cancelled: Arc<AtomicBool>,
    _task: Task<()>,
}

impl Drop for Finding {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

impl MainArea {
    pub(crate) fn find_values(
        &mut self,
        key: SharedString,
        view: &Entity<MarkdownView>,
        cx: &mut Context<Self>,
    ) {
        let (folder, open) = (self.folder.clone(), self.open_texts(cx));
        let (cancelled, view) = (Arc::new(AtomicBool::new(false)), view.downgrade());
        let (cancel, wanted) = (cancelled.clone(), key.clone());
        let found = cx.background_spawn(async move {
            let open = open.into_iter();
            let open: HashMap<PathBuf, String> =
                open.map(|(path, text)| (path, text.to_string())).collect();
            let values = |text: &str| front_matter::values(text, &wanted);
            mdi_search::front_values(&folder, &open, &cancel, values)
        });
        let task = cx.spawn(async move |this, cx| {
            let found = found.await;
            view.update(cx, |view, cx| view.set_suggestions(&key, found, cx))
                .ok();
            // Last: this drops the task that runs this code.
            this.update(cx, |this, _| this.finding_values = None).ok();
        });
        self.finding_values = Some(Finding {
            cancelled,
            _task: task,
        });
    }
}
