//! What the panel does with git: stage, commit, discard, push, pull, fetch.
//! One at a time, off the UI thread.

use super::*;

/// A program that can take long, shown with a button to stop it.
pub(crate) struct Doing {
    pub label: &'static str,
    /// To ask before the window ends it, if that matters.
    pub program: Option<&'static str>,
    pub can_stop: bool,
    pub running: Arc<Running>,
}

/// The panel goes away: so does the program.
impl Drop for Doing {
    fn drop(&mut self) {
        self.running.stop();
    }
}

impl GitPanel {
    /// Begins `work`, that changes files: leaving waits for its end.
    pub(super) fn write<T: Clone + Send + Sync + 'static>(
        &mut self,
        work: impl Future<Output = T> + Send + 'static,
        cx: &mut Context<Self>,
    ) -> Shared<Task<T>> {
        let work = cx.background_spawn(work).shared();
        let ended = work.clone().map(drop);
        cx.emit(Writing(cx.background_spawn(ended).shared()));
        work
    }

    /// Runs `work` off the UI thread, one at a time, then `done` if it went
    /// well. Returns whether it began.
    pub(super) fn run(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        work: impl FnOnce(&Path) -> Result<(), String> + Send + 'static,
        done: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> bool {
        let Some(top) = self.status().map(|status| status.top.clone()) else {
            return false;
        };
        if self.busy {
            return false;
        }
        self.busy = true;
        (self.failed, self.done) = (None, None);
        cx.notify();
        let work = async move { work(&top) };
        // A commit can be stopped: leaving asks instead of waiting.
        let work = match self.committing {
            Some(_) => cx.background_spawn(work).shared(),
            None => self.write(work, cx),
        };
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                this.committing = None;
                match result {
                    Ok(()) => done(this, window, cx),
                    Err(said) => this.failed = Some(said.into()),
                }
                this.follow(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        true
    }

    /// Pushes, pulls or fetches. Files can be staged and committed meanwhile,
    /// but not while pulling, which changes them.
    pub(super) fn act(&mut self, what: Remote, cx: &mut Context<Self>) {
        let Some(shown) = self.status().cloned() else {
            return;
        };
        if self.busy || self.doing.is_some() {
            return;
        }
        let running = Arc::new(Running::default());
        self.busy = what == Remote::Pull;
        (self.failed, self.done) = (None, None);
        self.doing = Some(Doing {
            label: what.going_on(),
            program: match what {
                Remote::Fetch => None, // Nothing is lost.
                Remote::Pull => Some("git pull"),
                Remote::Push => Some("git push"),
            },
            can_stop: true,
            running: running.clone(),
        });
        cx.notify();
        let work = cx.background_spawn({
            let shown = shown.clone();
            async move { remote::act(what, &shown, &running) }
        });
        cx.spawn(async move |this, cx| {
            let mut result = work.await;
            if what == Remote::Pull && result.is_ok() {
                let going_on = this.update(cx, |this, cx| {
                    let doing = this.doing.as_mut()?;
                    // Stopped after git had ended.
                    if doing.running.is_stopped() {
                        return None;
                    }
                    doing.can_stop = false;
                    cx.notify();
                    Some(this.write(async move { remote::join(&shown) }, cx))
                });
                result = match going_on {
                    Err(_) => return,
                    Ok(None) => Err("Stopped".into()),
                    Ok(Some(join)) => join.await,
                };
            }
            this.update(cx, |this, cx| {
                this.doing = None;
                if what == Remote::Pull {
                    this.busy = false;
                }
                match result {
                    Ok(said) => this.done = Some(said.into()),
                    Err(said) => this.failed = Some(said.into()),
                }
                // The branches of the remote moved.
                this.history.read_for = None;
                this.update_history(cx);
                this.follow(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// What is shown as going on.
    pub(super) fn stoppable(&self) -> Option<&Doing> {
        self.doing.as_ref().or(self.committing.as_ref())
    }

    /// Asks the push, pull, fetch or commit to end; it then says so.
    #[doc(hidden)]
    pub fn stop(&self) {
        if let Some(doing) = self.stoppable() {
            doing.running.stop();
        }
    }

    /// For the UI tests, which can't click while it goes on.
    #[doc(hidden)]
    pub fn push(&mut self, cx: &mut Context<Self>) {
        self.act(Remote::Push, cx);
    }

    /// Moves files to the other list.
    pub(super) fn move_over(
        &mut self,
        staged: bool,
        ticked: &Ticked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let list = self.list(staged).iter();
        let changes: Vec<Change> = list.filter(|c| ticked.has(c)).cloned().collect();
        self.run(
            window,
            cx,
            move |top| git::stage(top, &changes, !staged),
            |_, _, _| {},
        );
    }

    /// Asks, then discards changes that are not staged.
    pub(super) fn discard(&mut self, ticked: &Ticked, window: &mut Window, cx: &mut Context<Self>) {
        let list = self.list(false).iter();
        let changes = list.filter(|c| ticked.has(c) && can_discard(c));
        let changes: Vec<Change> = changes.cloned().collect();
        let Some(shown) = self.status().cloned() else {
            return;
        };
        if self.asking || self.busy || changes.is_empty() || window.has_active_prompt() {
            return;
        }
        self.asking = true;
        let new = changes.iter().filter(|c| c.kind == Kind::New).count();
        let question = match &changes[..] {
            [one] if new == 1 => format!("Delete the new file “{}”?", one.name()),
            [one] => format!("Discard the changes to “{}”?", one.name()),
            all if new == all.len() => format!("Delete {new} new files?"),
            all => format!("Discard the changes to {} files?", all.len()),
        };
        let trashed = changes.iter().any(|c| c.kind != Kind::Deleted);
        let mut detail = Vec::new();
        if new > 0 && new < changes.len() {
            detail.push(match new {
                1 => "1 of them is new and will be deleted.".to_string(),
                _ => format!("{new} of them are new and will be deleted."),
            });
        }
        if new < changes.len() {
            detail.push("They go back to what is staged, or else to the last commit.".into());
        }
        if trashed {
            detail.push("What is on disk now goes to the trash.".into());
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            &question,
            Some(&detail.join(" ")),
            &["Discard", "Cancel"],
            cx,
        );
        let to_trash = self.to_trash;
        cx.spawn_in(window, async move |this, cx| {
            let yes = answer.await == Ok(0);
            this.update_in(cx, |this, window, cx| {
                this.asking = false;
                if !yes {
                    return;
                }
                let began = this.run(
                    window,
                    cx,
                    move |_| discard::discard(&shown, &changes, to_trash),
                    move |this, _, _| {
                        let said = match trashed {
                            true => "Discarded: what was on disk is in the trash",
                            false => "Put back",
                        };
                        this.done = Some(said.into());
                    },
                );
                if !began {
                    let said = "Nothing discarded: git was busy. Try again.";
                    this.failed = Some(said.into());
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn can_commit(&self, cx: &App) -> bool {
        let there = !self.list(true).is_empty() || self.only_a_merge();
        !self.busy && there && !self.message(cx).trim().is_empty()
    }

    /// A merge to commit that changes no file, solved with our own text.
    pub(super) fn only_a_merge(&self) -> bool {
        let solved = |status: &Status| {
            let mut unstaged = status.unstaged.iter();
            status.merging && !unstaged.any(|c| c.kind == Kind::Conflict)
        };
        self.list(true).is_empty() && self.status().is_some_and(solved)
    }

    #[doc(hidden)]
    pub fn commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_commit(cx) {
            return;
        }
        let Some(shown) = self.status().cloned() else {
            return;
        };
        let message = self.message(cx);
        let sent = message.clone();
        let running = Arc::new(Running::default());
        self.committing = Some(Doing {
            label: "Committing…",
            program: Some("git commit"),
            can_stop: true,
            running: running.clone(),
        });
        self.run(
            window,
            cx,
            move |_| git::commit(&shown, &message, &running),
            move |this, window, cx| {
                // Hooks can take long: the next message may be begun.
                if this.message(cx) == sent {
                    this.message
                        .update(cx, |field, cx| field.set_value("", window, cx));
                }
            },
        );
    }
}
