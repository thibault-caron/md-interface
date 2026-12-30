//! Dictation (feature `speech`): the microphone's button in the status bar,
//! and what `mdi_speech` hears put where the workspace tells.

use futures::StreamExt as _;
use futures::channel::mpsc::unbounded;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _};
use gpui_kit::*;
use mdi_core::Settings;
use mdi_core::actions::Dictate;
use mdi_speech::{Dictated, Engine, Listener};

use crate::folder::warn;
use crate::keymap::WORKSPACE;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    /// The microphone is not on yet.
    Starting,
    Listening,
    /// It is off; the end is still to be written.
    Writing,
}

type Put = dyn Fn(&str, &mut Window, &mut App);

/// Where the text goes: a file, a terminal.
pub struct Target {
    /// Still on screen, and takes text.
    pub shown: Box<dyn Fn(&App) -> bool>,
    /// The end of what was said comes once it may not be.
    pub put: Box<Put>,
}

struct Dictating {
    listener: Listener,
    state: State,
    target: Target,
    _events: Task<()>,
}

#[derive(Default)]
pub struct Dictation {
    dictating: Option<Dictating>,
}

impl Dictation {
    /// Turns the microphone on, to write in `target`, or off.
    pub fn toggle(&mut self, target: Option<Target>, window: &mut Window, cx: &mut Context<Self>) {
        if self.dictating.is_some() {
            return self.stop(cx);
        }
        let Some(target) = target else {
            let where_ = "Dictation needs a terminal, or a Markdown file that is not locked";
            return warn(where_, window, cx);
        };
        let Some(command) = &cx.global::<Settings>().speech.stt else {
            let how = "Set the command that writes what you say: \"speech\": { \"stt\": \"...\" }";
            return warn(how, window, cx);
        };
        let engine = Engine::command(command, shared::process::vars_of_app());
        let (tell, mut events) = unbounded();
        let listener = Listener::start(engine, move |event| {
            tell.unbounded_send(event).ok();
        });
        let events = cx.spawn_in(window, async move |this, cx| {
            while let Some(event) = events.next().await {
                let told = this.update_in(cx, |this, window, cx| this.told(event, window, cx));
                if told.is_err() {
                    break;
                }
            }
        });
        self.dictating = Some(Dictating {
            listener,
            state: State::Starting,
            target,
            _events: events,
        });
        cx.notify();
    }

    /// Turns it off if its place is not shown any more.
    pub fn check(&mut self, cx: &mut Context<Self>) {
        if self
            .dictating
            .as_ref()
            .is_some_and(|d| !(d.target.shown)(cx))
        {
            self.finish(cx);
        }
    }

    /// Stops listening; again while the end is written: drops that, as the
    /// command may never answer.
    fn stop(&mut self, cx: &mut Context<Self>) {
        let writing = |d: &Dictating| d.state == State::Writing;
        if self.dictating.as_ref().is_some_and(writing) {
            self.dictating = None;
            return cx.notify();
        }
        self.finish(cx);
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        if let Some(dictating) = &mut self.dictating
            && dictating.state != State::Writing
        {
            dictating.listener.finish();
            dictating.state = State::Writing;
            cx.notify();
        }
    }

    pub(crate) fn told(&mut self, event: Dictated, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dictating) = &mut self.dictating else {
            return;
        };
        match event {
            Dictated::Listening => {
                if dictating.state == State::Starting {
                    dictating.state = State::Listening;
                }
            }
            Dictated::Text(text) => {
                let corrections = &cx.global::<Settings>().speech.corrections;
                let text = mdi_speech::corrected(&text, corrections);
                (dictating.target.put)(&text, window, cx);
            }
            Dictated::Done => self.dictating = None,
            Dictated::Failed(why) => {
                self.dictating = None;
                warn(format!("Can't dictate: {why}"), window, cx);
            }
        }
        cx.notify();
    }

    #[cfg(test)]
    pub fn state(&self) -> Option<State> {
        self.dictating.as_ref().map(|d| d.state)
    }

    /// As [`Self::toggle`], without the microphone.
    #[cfg(test)]
    pub fn pretend(&mut self, target: Target) {
        self.dictating = Some(Dictating {
            listener: Listener::deaf(),
            state: State::Listening,
            target,
            _events: Task::ready(()),
        });
    }
}

impl Render for Dictation {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(dictating) = &self.dictating else {
            return div().into_any_element();
        };
        let listening = dictating.state == State::Listening;
        let icon = Icon::new(IconName::Mic);
        let button = Button::new("dictate")
            .debug_selector(|| "dictate".into())
            .ghost()
            .xsmall()
            .compact();
        let button = match listening {
            true => button
                .icon(icon.text_color(cx.theme().danger_foreground))
                .bg(cx.theme().danger),
            // Not `loading`: it could not be pressed.
            false => button.child(Spinner::new().xsmall()),
        };
        let tooltip = match dictating.state {
            State::Writing => "Writing the end; again to cancel",
            _ => "Stop dictating",
        };
        button
            .tooltip_with_action(tooltip, &Dictate, Some(WORKSPACE))
            .on_click(cx.listener(|this, _, _, cx| this.stop(cx)))
            .into_any_element()
    }
}
