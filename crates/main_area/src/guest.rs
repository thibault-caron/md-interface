//! A view of another crate (a diff) shown in place of the active tab, with
//! a tab of its own after the others. One at a time; it goes as soon as a
//! file is shown.

use gpui_kit::*;

use crate::MainArea;

pub(crate) struct Guest {
    pub title: SharedString,
    pub view: AnyView,
    focus: FocusHandle,
}

impl Guest {
    fn has_keyboard(&self, window: &Window, cx: &App) -> bool {
        let inside = |focused| self.focus == focused || self.focus.contains(&focused, window);
        window.focused(cx).is_some_and(inside)
    }
}

impl MainArea {
    /// Shows `view`, with the keyboard, instead of the one before.
    pub fn show_guest(
        &mut self,
        title: SharedString,
        view: AnyView,
        focus: FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&focus, cx);
        self.guest = Some(Guest { title, view, focus });
        cx.notify();
    }

    /// Back to the active tab, which gets the keyboard if the guest or its tab
    /// had it.
    /// False if there was none.
    pub(crate) fn leave_guest(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // Its tab may have it, which goes too.
        let had_keyboard = self.has_keyboard(window, cx);
        if self.guest.take().is_none() {
            return false;
        }
        if had_keyboard {
            self.focus_active(window, cx);
        }
        cx.notify();
        true
    }

    pub(crate) fn focus_guest(&self, window: &mut Window, cx: &mut App) -> bool {
        if let Some(guest) = &self.guest {
            window.focus(&guest.focus, cx);
        }
        self.guest.is_some()
    }

    pub(crate) fn guest_has_keyboard(&self, window: &Window, cx: &App) -> bool {
        let mut guest = self.guest.iter();
        guest.any(|guest| guest.has_keyboard(window, cx))
    }

    /// For the UI tests.
    #[doc(hidden)]
    pub fn guest_title(&self) -> Option<SharedString> {
        self.guest.as_ref().map(|guest| guest.title.clone())
    }
}
