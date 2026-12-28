//! Before a window closes or changes folder: asks about the programs running
//! in its terminal, which end with it. The files come after (`MainArea`).

use gpui_kit::*;
use main_area::MainArea;

use crate::workspace::Workspace;

const END: usize = 0;

impl Workspace {
    /// The programs running in the panels.
    pub(crate) fn running(&self, cx: &App) -> Vec<String> {
        let docks = [&self.left, &self.right, &self.bottom];
        docks.iter().flat_map(|d| d.read(cx).running(cx)).collect()
    }

    /// Runs `then` once the programs running may end and the files have
    /// nothing left to save. Not after "Cancel".
    pub(crate) fn before_leaving(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Window, &mut App) + 'static,
    ) {
        let main = self.main.clone();
        let running = self.running(cx);
        before_ending(&main.clone(), running, window, cx, move |window, cx| {
            main.update(cx, |main, cx| {
                main.before_leaving(window, cx, |_, window, cx| {
                    // Not while the main area, which may go, is in use.
                    window.defer(cx, then);
                })
            });
        });
    }
}

/// Runs `then` if `programs` may end: asks, in the window of `main`, if there
/// are any.
pub(crate) fn before_ending(
    main: &Entity<MainArea>,
    programs: Vec<String>,
    window: &mut Window,
    cx: &mut App,
    then: impl FnOnce(&mut Window, &mut App) + 'static,
) {
    let message = match &programs[..] {
        [] => return then(window, cx),
        [one] => format!("{one} is still running in the terminal. End it?"),
        all => format!(
            "{} programs are still running in terminals. End them?",
            all.len()
        ),
    };
    let detail = match programs.len() {
        1 => "What it is doing will stop.".into(),
        _ => format!("{}\n\nWhat they are doing will stop.", programs.join("\n")),
    };
    let answer = main.update(cx, |main, cx| {
        main.ask(&message, &detail, &["End", "Cancel"], window, cx)
    });
    // `None`: another question is there already.
    let Some(answer) = answer else { return };
    window
        .spawn(cx, async move |cx| {
            if answer.await == Some(END) {
                cx.update(then).ok();
            }
        })
        .detach();
}
