//! Reading aloud (feature `speech`): gives `mdi_speech` the text of the
//! active tab, and shows the status bar's buttons meanwhile.

use futures::StreamExt as _;
use futures::channel::mpsc::unbounded;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::component::{WindowExt as _, notification::Notification};
use gpui_kit::*;
use main_area::{MainArea, Spoken};
use mdi_core::Settings;
use mdi_core::actions::{ReadAloud, StopReading};
use mdi_speech::{Event, Reader};

use crate::keymap::WORKSPACE;

struct Reading {
    reader: Reader,
    paused: bool,
    /// Until the first word.
    starting: bool,
    _events: Task<()>,
}

pub struct Speech {
    main: Entity<MainArea>,
    reading: Option<Reading>,
}

impl Speech {
    pub fn new(main: Entity<MainArea>) -> Self {
        Self {
            main,
            reading: None,
        }
    }

    /// Starts reading the active tab; pauses if it reads already, or goes on.
    pub fn read_or_pause(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(reading) = &mut self.reading {
            reading.paused = !reading.paused;
            reading.reader.pause(reading.paused);
            cx.notify();
            return;
        }
        let spoken = self.main.read(cx).spoken(cx);
        match spoken {
            Some(spoken) if !spoken.texts.is_empty() => self.start(spoken, window, cx),
            Some(_) => warn("No text to read from here", window, cx),
            None => warn("Only Markdown files are read aloud", window, cx),
        }
    }

    fn start(&mut self, spoken: Spoken, window: &mut Window, cx: &mut Context<Self>) {
        let settings = &cx.global::<Settings>().speech;
        let language = spoken.language.or_else(|| settings.language.clone());
        let engines = mdi_speech::engines(&settings.tts, language.as_deref());
        let (tell, mut events) = unbounded();
        let reader = Reader::start(engines, spoken.texts, move |event| {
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
        self.reading = Some(Reading {
            reader,
            paused: false,
            starting: true,
            _events: events,
        });
        cx.notify();
    }

    fn told(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Reading(_) => {
                if let Some(reading) = &mut self.reading {
                    reading.starting = false;
                }
                cx.notify();
            }
            Event::Done => self.stop(cx),
            Event::Failed(why) => {
                self.stop(cx);
                warn(&format!("Can't read aloud: {why}"), window, cx);
            }
        }
    }

    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.reading = None;
        cx.notify();
    }

    #[cfg(all(test, unix))]
    pub fn is_reading(&self) -> bool {
        self.reading.is_some()
    }
}

fn warn(message: &str, window: &mut Window, cx: &mut App) {
    window.push_notification(Notification::warning(message.to_string()), cx);
}

impl Render for Speech {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(reading) = &self.reading else {
            return div().into_any_element();
        };
        let (icon, tooltip) = match reading.paused {
            true => (IconName::Play, "Go on reading"),
            false => (IconName::Pause, "Pause reading"),
        };
        let button = |id, icon| {
            Button::new(id)
                .ghost()
                .xsmall()
                .compact()
                .icon(Icon::new(icon))
        };
        div()
            .flex()
            .items_center()
            .child(
                button("read-pause", icon)
                    .loading(reading.starting && !reading.paused)
                    .tooltip_with_action(tooltip, &ReadAloud, Some(WORKSPACE))
                    .on_click(cx.listener(|this, _, window, cx| this.read_or_pause(window, cx))),
            )
            .child(
                button("read-stop", IconName::Square)
                    .tooltip_with_action("Stop reading", &StopReading, Some(WORKSPACE))
                    .on_click(cx.listener(|this, _, _, cx| this.stop(cx))),
            )
            .into_any_element()
    }
}
