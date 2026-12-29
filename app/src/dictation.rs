//! Dictation (feature `speech`): the microphone's button in the status bar,
//! and what `mdi_speech` hears put in the file.

use futures::StreamExt as _;
use futures::channel::mpsc::unbounded;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _};
use gpui_kit::*;
use main_area::MainArea;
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

struct Dictating {
    listener: Listener,
    state: State,
    /// The file it started in.
    editor: EntityId,
    _events: Task<()>,
}

pub struct Dictation {
    main: Entity<MainArea>,
    dictating: Option<Dictating>,
    _other_file: Subscription,
}

impl Dictation {
    pub fn new(main: Entity<MainArea>, cx: &mut Context<Self>) -> Self {
        // Another file, or this one locked or closed, turns it off.
        let other_file = cx.observe(&main, |this, main, cx| {
            let file = main.read(cx).takes_dictation();
            if this
                .dictating
                .as_ref()
                .is_some_and(|d| file != Some(d.editor))
            {
                this.finish(cx);
            }
        });
        Self {
            main,
            dictating: None,
            _other_file: other_file,
        }
    }

    /// Turns the microphone on, or off.
    pub fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dictating.is_some() {
            return self.finish(cx);
        }
        let Some(editor) = self.main.read(cx).takes_dictation() else {
            return warn("Dictation needs a Markdown file, not locked", window, cx);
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
            editor,
            _events: events,
        });
        cx.notify();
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
                let editor = dictating.editor;
                self.main.update(cx, |main, cx| {
                    main.insert_dictated(editor, &text, window, cx)
                });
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
    pub fn pretend(&mut self, cx: &mut Context<Self>) {
        self.dictating = Some(Dictating {
            listener: Listener::deaf(),
            state: State::Listening,
            editor: self.main.read(cx).takes_dictation().unwrap(),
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
        let button = Button::new("dictate").ghost().xsmall().compact();
        let button = match listening {
            true => button
                .icon(icon.text_color(cx.theme().danger_foreground))
                .bg(cx.theme().danger),
            false => button.icon(icon).loading(true),
        };
        let tooltip = match dictating.state {
            State::Writing => "Writing the end",
            _ => "Stop dictating",
        };
        button
            .tooltip_with_action(tooltip, &Dictate, Some(WORKSPACE))
            .on_click(cx.listener(|this, _, window, cx| this.toggle(window, cx)))
            .into_any_element()
    }
}
