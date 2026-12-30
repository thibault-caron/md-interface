//! Reading aloud (feature `speech`): gives `mdi_speech` the text of the
//! active tab, and shows the status bar's buttons meanwhile.

use futures::StreamExt as _;
use futures::channel::mpsc::unbounded;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Icon, Sizable as _};
use gpui_kit::*;
use main_area::{MainArea, Spoken};
use mdi_core::Settings;
use mdi_core::actions::{ReadAloud, ReadNext, ReadPrevious, StopReading};
use mdi_speech::{Event, Reader};

use crate::folder::warn;
use crate::keymap::WORKSPACE;

struct Reading {
    reader: Reader,
    paused: bool,
    /// The text being read, or gone to.
    at: usize,
    count: usize,
    /// Until its first word.
    starting: bool,
    _events: Task<()>,
}

pub struct Speech {
    main: Entity<MainArea>,
    reading: Option<Reading>,
    _tab_closed: Subscription,
}

impl Speech {
    pub fn new(main: Entity<MainArea>, cx: &mut Context<Self>) -> Self {
        let tab_closed = cx.observe(&main, |this, main, cx| {
            if this.reading.is_some() && !main.read(cx).is_reading() {
                this.stop(cx);
            }
        });
        Self {
            main,
            reading: None,
            _tab_closed: tab_closed,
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
        self.start_or_warn(spoken, window, cx);
    }

    /// From the menu of the text: what was read stops.
    pub fn read_from_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop(cx);
        let spoken = self.main.read(cx).spoken_from_menu(cx);
        self.start_or_warn(spoken, window, cx);
    }

    fn start_or_warn(
        &mut self,
        spoken: Option<Spoken>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match spoken {
            Some(spoken) if spoken.first < spoken.texts.len() => self.start(spoken, window, cx),
            Some(_) => warn("No text to read from here", window, cx),
            None => warn("Only Markdown files are read aloud", window, cx),
        }
    }

    fn start(&mut self, spoken: Spoken, window: &mut Window, cx: &mut Context<Self>) {
        let settings = &cx.global::<Settings>().speech;
        let language = spoken.language.or_else(|| settings.language.clone());
        let engines = mdi_speech::engines(
            &settings.tts,
            language.as_deref(),
            shared::process::vars_of_app(),
        );
        self.main
            .update(cx, |main, cx| main.set_reading(Some(spoken.places), cx));
        let (tell, mut events) = unbounded();
        let (at, count) = (spoken.first, spoken.texts.len());
        let reader = Reader::start(engines, spoken.texts, at, move |event| {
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
            at,
            count,
            starting: true,
            _events: events,
        });
        cx.notify();
    }

    fn told(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Reading(ix) => {
                let Some(reading) = &mut self.reading else {
                    return;
                };
                if reading.starting && ix != reading.at {
                    return; // Told just before another was gone to.
                }
                (reading.at, reading.starting) = (ix, false);
                self.main
                    .update(cx, |main, cx| main.reads(ix, false, window, cx));
                cx.notify();
            }
            Event::Done => self.stop(cx),
            Event::Failed(why) => {
                self.stop(cx);
                warn(format!("Can't read aloud: {why}"), window, cx);
            }
        }
    }

    /// Goes to the next text or the one before; the first one starts again.
    pub fn skip(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(reading) = &mut self.reading else {
            return;
        };
        let to = match forward {
            true if reading.at + 1 < reading.count => reading.at + 1,
            true => return,
            false => reading.at.saturating_sub(1),
        };
        reading.at = to;
        reading.starting = true;
        reading.reader.go_to(to);
        self.main
            .update(cx, |main, cx| main.reads(to, true, window, cx));
        cx.notify();
    }

    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.reading = None;
        self.main.update(cx, |main, cx| main.set_reading(None, cx));
        cx.notify();
    }

    /// The index of the text being read.
    #[cfg(all(test, unix))]
    pub fn at(&self) -> Option<usize> {
        self.reading.as_ref().map(|r| r.at)
    }

    #[cfg(all(test, unix))]
    pub fn is_reading(&self) -> bool {
        self.reading.is_some()
    }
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
                button("read-previous", IconName::ChevronsLeft)
                    .tooltip_with_action("Previous paragraph", &ReadPrevious, Some(WORKSPACE))
                    .on_click(cx.listener(|this, _, window, cx| this.skip(false, window, cx))),
            )
            .child(
                button("read-pause", icon)
                    .loading(reading.starting && !reading.paused)
                    .tooltip_with_action(tooltip, &ReadAloud, Some(WORKSPACE))
                    .on_click(cx.listener(|this, _, window, cx| this.read_or_pause(window, cx))),
            )
            .child(
                button("read-next", IconName::ChevronsRight)
                    .disabled(reading.at + 1 >= reading.count)
                    .tooltip_with_action("Next paragraph", &ReadNext, Some(WORKSPACE))
                    .on_click(cx.listener(|this, _, window, cx| this.skip(true, window, cx))),
            )
            .child(
                button("read-stop", IconName::Square)
                    .tooltip_with_action("Stop reading", &StopReading, Some(WORKSPACE))
                    .on_click(cx.listener(|this, _, _, cx| this.stop(cx))),
            )
            .into_any_element()
    }
}
