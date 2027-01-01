//! The right-click menus of the tabs and of the text.

use gpui_kit::component::input;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::native_menu::NativeMenu;
use mdi_core::actions::*;
use mdi_markdown_view::actions as view;
use shared::{FileKind, menu};

use super::{opening::Shown, *};

impl MainArea {
    /// The menu of tab `at` of the bar; empty for the guest's.
    pub(crate) fn tab_menu(
        this: &WeakEntity<Self>,
        at: usize,
        popup: PopupMenu,
        cx: &mut App,
    ) -> PopupMenu {
        let read = this.read_with(cx, |this, _| {
            let all = this.all_tabs();
            let which = *all.get(at)?;
            let path = match which {
                Shown::Tab(editor) => {
                    let tab = &this.tabs[this.tab_with(editor)?];
                    Some((tab.document.path.clone(), tab.is_deleted()))
                }
                Shown::Loading(_) => None,
            };
            Some((this.saved_tabs(), all, path, this.has_closed()))
        });
        let Ok(Some((saved, all, path, has_closed))) = read else {
            return popup;
        };
        let close = |label: &'static str, tabs: Vec<Shown>| -> PopupMenuItem {
            let (this, none) = (this.clone(), tabs.is_empty());
            let run = move |window: &mut Window, cx: &mut App| {
                this.update(cx, |this, cx| this.close_all(&tabs, window, cx))
                    .ok();
            };
            menu::item(label, run).disabled(none)
        };
        let mut others = all.clone();
        let one = others.remove(at);
        let popup = popup
            .item(close("Close", vec![one]))
            .item(close("Close Others", others))
            .item(close("Close to the Right", all[at + 1..].to_vec()))
            .item(close("Close Saved", saved))
            .item(close("Close All", all))
            .menu_with_disabled("Reopen Closed Tab", Box::new(ReopenClosedTab), !has_closed);
        let Some((path, deleted)) = path else {
            return popup;
        };
        let popup = menu::copy_path(popup.separator(), &path, None);
        popup.item(menu::reveal_item(&path).disabled(deleted))
    }

    /// Closes the tabs but the active one, asking about those not saved.
    pub fn close_others(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut others = self.all_tabs();
        others.retain(|one| Some(*one) != self.shown());
        self.close_all(&others, window, cx);
    }

    pub fn close_saved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_all(&self.saved_tabs(), window, cx);
    }

    fn saved_tabs(&self) -> Vec<Shown> {
        let saved = self.tabs.iter().filter(|tab| !tab.is_unsaved());
        let saved = saved.map(|tab| Shown::Tab(tab.document.editor.entity_id()));
        saved.collect()
    }

    pub fn close_every_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_all(&self.all_tabs(), window, cx);
    }

    /// The active tab's file.
    pub fn active_path(&self) -> Option<&std::path::Path> {
        Some(&self.tabs.get(self.active)?.document.path)
    }

    /// The menu of the text, in Visual mode. The view has moved its cursor,
    /// and told so by an event: the menu is made after it, once the editor's
    /// cursor, which its items look at, is there too.
    pub(crate) fn visual_menu(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.shown_view().is_none() {
            return;
        }
        cx.stop_propagation();
        let at = event.position;
        cx.defer_in(window, move |this, window, cx| {
            this.show_visual_menu(at, window, cx)
        });
    }

    fn show_visual_menu(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let Some(shown) = &tab.view else {
            return;
        };
        let shown = shown.entity.clone();
        let (link, image);
        (self.menu_block, link, image) = shown.update(cx, |view, _| {
            let block = view.take_right_pressed();
            (block, view.take_right_link(), view.take_right_image())
        });
        let tab = &self.tabs[self.active];
        let shown = shown.read(cx);
        let selected = shown.text_to_copy().is_some();
        // The menu's commands go where the keyboard is.
        let focus = shown.focus_handle(cx);
        let menu = NativeMenu::new();
        let menu = if tab.edits_visual() {
            let menu = self.spelling_items(menu, &tab.document.editor, cx);
            let table = in_table(tab.document.editor.read(cx));
            let menu = edit_items(menu, selected, view::Copy, view::SelectAll);
            markdown_items(menu, table)
        } else {
            menu.menu_with_disabled("Copy", !selected, Box::new(view::Copy))
                .separator()
                .menu("Select All", Box::new(view::SelectAll))
                .separator()
                .menu("Find…", Box::new(Find))
        };
        window.focus(&focus, cx);
        let on_selection = selected && self.menu_block.is_none();
        let menu = read_item(menu, on_selection, window, cx);
        let menu = image_item(link_item(menu, link), image);
        menu.show(position, window, cx);
    }
}

/// The menu of the text in Source.
pub(crate) fn source_menu(
    this: &WeakEntity<MainArea>,
    menu: NativeMenu,
    editor: &Entity<EditorState>,
    parse: &SharedParse,
    kind: FileKind,
    window: &mut Window,
    cx: &mut App,
) -> NativeMenu {
    let menu = match this.upgrade() {
        Some(this) => this.read(cx).spelling_items(menu, editor, cx),
        None => menu,
    };
    let state = editor.read(cx);
    let selected = !state.selected_range().is_empty();
    let cursor = state.selected_range().end;
    let menu = edit_items(menu, selected, input::Copy, input::SelectAll);
    match kind {
        FileKind::Markdown => {
            let menu = markdown_items(menu, in_table(state));
            let menu = read_item(menu, selected, window, cx);
            let parsed = parse.current();
            let link = parsed.and_then(|p| p.link_at(p.text_pos_at(cursor)?));
            link_item(menu, link)
        }
        _ => menu,
    }
}

fn edit_items(
    menu: NativeMenu,
    selected: bool,
    copy: impl Action,
    select_all: impl Action,
) -> NativeMenu {
    menu.menu_with_disabled("Cut", !selected, Box::new(input::Cut))
        .menu_with_disabled("Copy", !selected, Box::new(copy))
        .menu("Paste", Box::new(input::Paste))
        .separator()
        .menu("Select All", Box::new(select_all))
        .separator()
        .menu("Find…", Box::new(Find))
        .menu("Replace…", Box::new(Replace))
}

/// For the link the menu is on, if any.
fn link_item(menu: NativeMenu, link: Option<String>) -> NativeMenu {
    match link {
        Some(link) => menu
            .separator()
            .menu("Copy Link Address", Box::new(CopyText(link.into()))),
        None => menu,
    }
}

/// For the image the menu is on, if any.
fn image_item(menu: NativeMenu, image: Option<String>) -> NativeMenu {
    match image {
        Some(src) => menu
            .separator()
            .menu("Copy Image Address", Box::new(CopyText(src.into()))),
        None => menu,
    }
}

/// Only if the app is built with it: then something listens to its action.
fn read_item(menu: NativeMenu, selection: bool, window: &mut Window, cx: &mut App) -> NativeMenu {
    if !window.is_action_available(&ReadFromHere, cx) {
        return menu;
    }
    let label = match selection {
        true => "Read Selection Aloud",
        false => "Read Aloud from Here",
    };
    menu.separator().menu(label, Box::new(ReadFromHere))
}

/// Whether the cursor's line may be a table's: it is not parsed for a menu.
fn in_table(state: &EditorState) -> bool {
    let rope = state.text();
    let row = rope.offset_to_point(state.selected_range().start).row;
    rope.slice_line(row).chars().any(|c| c == '|')
}

fn markdown_items(menu: NativeMenu, table: bool) -> NativeMenu {
    let format = NativeMenu::new()
        .menu("Bold", Box::new(ToggleBold))
        .menu("Italic", Box::new(ToggleItalic))
        .menu("Strikethrough", Box::new(ToggleStrikethrough))
        .menu("Code", Box::new(ToggleCode))
        .separator()
        .menu("Task", Box::new(ToggleTask))
        .menu("Heading Up", Box::new(HeadingUp))
        .menu("Heading Down", Box::new(HeadingDown));
    let insert = NativeMenu::new()
        .menu("Link…", Box::new(InsertLink))
        .menu("Image…", Box::new(InsertImage))
        .menu("Footnote", Box::new(InsertFootnote))
        .menu("Table of Contents", Box::new(InsertToc))
        .menu("Front Matter Key…", Box::new(AddFrontMatterKey))
        .menu("Template…", Box::new(InsertTemplate));
    let menu = menu
        .separator()
        .submenu("Format", format)
        .submenu("Insert", insert);
    let menu = match table {
        true => menu.submenu(
            "Table",
            NativeMenu::new()
                .menu("Insert Row Above", Box::new(InsertTableRowAbove))
                .menu("Insert Row Below", Box::new(InsertTableRowBelow))
                .menu("Insert Column Left", Box::new(InsertTableColumnLeft))
                .menu("Insert Column Right", Box::new(InsertTableColumnRight))
                .separator()
                .menu("Delete Row", Box::new(DeleteTableRow))
                .menu("Delete Column", Box::new(DeleteTableColumn))
                .separator()
                .menu("Format Table", Box::new(FormatTable)),
        ),
        false => menu,
    };
    menu.separator()
        .menu("Fix All Lint Problems", Box::new(FixAllLint))
}
