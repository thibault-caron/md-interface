//! Spelling in Source, and in Visual unlocked. Found by the lint's run (`lint.rs`), but
//! kept apart from its problems: a correction is a guess, so the count,
//! `F8`, "fix all" and fix on save leave it out. Corrected from the
//! right-click menu or the one of `Ctrl+.`, or the word is added to the
//! user's. `F7` goes from one to the next.

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Mutex, Weak, mpsc},
    time::Duration,
};

use gpui_kit::base::actions::SelectFirst;
use gpui_kit::component::input::EditorState;
use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::*;
use mdi_core::actions::{AddToDictionary, Correct};
use mdi_core::{Edit, SpellingSettings, Transaction, TransactionExt as _};
use mdi_markdown::Parsed;
use mdi_markdown_view::Misspelled;
use mdi_spell::{Dictionary, Mistake, Speller, UserWords, find, guess, mistakes};

use crate::MainArea;
use crate::problems::Problems;

/// Corrections in the menu.
const SUGGESTIONS: usize = 5;
/// The menu waits this long for them: they take up to 0.2 s in French.
const SUGGEST_TIME: Duration = Duration::from_millis(300);

/// Where the dictionaries and the user's words are; the dictionaries read,
/// shared by the windows. Set by the app; without it, no spelling.
pub struct Spelling {
    /// Searched in order.
    folders: Vec<PathBuf>,
    /// The user's words.
    words: PathBuf,
    loaded: Arc<Loaded>,
}

#[derive(Default)]
struct Loaded {
    /// By `.aff` file. Kept by the open tabs checked with them
    /// ([`Spelled::speller`]): freed with the last one.
    dictionaries: Mutex<HashMap<PathBuf, Weak<Dictionary>>>,
    /// The errors shown, each only once.
    told: Mutex<HashSet<String>>,
}

/// Those of `errors` not shown yet, which now are.
pub(crate) fn to_tell(mut errors: Vec<String>, cx: &App) -> Vec<String> {
    if let Some(spelling) = cx.try_global::<Spelling>() {
        let told = spelling.loaded.told.lock();
        let mut told = told.unwrap_or_else(|e| e.into_inner());
        errors.retain(|e| told.insert(e.clone()));
    }
    errors
}

impl Global for Spelling {}

impl Spelling {
    pub fn new(folders: Vec<PathBuf>, words: PathBuf) -> Self {
        Self {
            folders,
            words,
            loaded: Arc::default(),
        }
    }
}

/// The mistakes of a tab.
#[derive(Default)]
pub(crate) struct Spelled {
    speller: Arc<Speller>,
    /// The last run's.
    mistakes: Vec<Mistake>,
    /// Where they are in the current text; those an edit touched are dropped.
    /// Shared with the view.
    pub(crate) shown: Arc<Problems>,
}

impl Spelled {
    pub(crate) fn new(speller: Arc<Speller>, mistakes: Vec<Mistake>) -> Self {
        Self {
            shown: Arc::new(Problems::new(mistakes.iter().map(|m| m.range.clone()))),
            speller,
            mistakes,
        }
    }

    /// As [`Problems::edit`].
    pub(crate) fn edit(&mut self, start: usize, old_end: usize, new_end: usize) {
        if !self.shown.is_empty() {
            Arc::make_mut(&mut self.shown).edit(start, old_end, new_end);
        }
    }

    /// The words to underline among bytes `range`, where they are now.
    pub(crate) fn within(&self, range: Range<usize>) -> impl Iterator<Item = (Range<usize>, &str)> {
        let shown = self.shown.within(range);
        shown.map(|(range, ix)| (range, &*self.mistakes[ix].word))
    }
}

/// What a run needs, to check a text in the background.
pub(crate) struct Job {
    languages: Vec<String>,
    folders: Vec<PathBuf>,
    words: PathBuf,
    loaded: Arc<Loaded>,
}

/// `None` if spelling is off.
pub(crate) fn job(cx: &App) -> Option<Job> {
    let settings = spelling_settings(cx).filter(|s| s.enabled)?;
    let spelling = cx.try_global::<Spelling>()?;
    Some(Job {
        languages: settings.languages.clone(),
        folders: spelling.folders.clone(),
        words: spelling.words.clone(),
        loaded: spelling.loaded.clone(),
    })
}

impl Job {
    /// The mistakes, and the errors met ([`to_tell`]).
    pub(crate) fn run(self, parsed: &Parsed) -> (Spelled, Vec<String>) {
        // What the text says it is in goes first: nothing to guess.
        let mut languages = parsed.languages();
        // Of one nobody asked for, a missing dictionary is no error.
        let asked = !languages.is_empty() || !self.languages.is_empty();
        if languages.is_empty() {
            languages = guess(parsed, &self.languages);
        }
        let mut errors = vec![];
        let dictionaries = languages.iter();
        let dictionaries = dictionaries.filter_map(|l| self.dictionary(l, &mut errors));
        let dictionaries = dictionaries.collect();
        if !asked {
            errors.clear();
        }
        // Small, and edited by hand too: read each time.
        let user_words = UserWords::load(&self.words).unwrap_or_else(|err| {
            errors.push(format!("{}: {err}", self.words.display()));
            UserWords::default()
        });
        let speller = Speller {
            dictionaries,
            user_words,
        };
        let mistakes = mistakes(parsed, &speller);
        (Spelled::new(Arc::new(speller), mistakes), errors)
    }

    fn dictionary(&self, language: &str, errors: &mut Vec<String>) -> Option<Arc<Dictionary>> {
        let Some(aff) = find(&self.folders, language) else {
            let place = self.folders.first().map_or(String::new(), |folder| {
                let folder = folder.display();
                format!(": put its .aff and .dic files in {folder}")
            });
            errors.push(format!("no dictionary for “{language}”{place}"));
            return None;
        };
        // Held while reading: another run may want the same one. Never
        // locked by the UI thread.
        let loaded = self.loaded.dictionaries.lock();
        let mut loaded = loaded.unwrap_or_else(|e| e.into_inner());
        if let Some(known) = loaded.get(&aff).and_then(Weak::upgrade) {
            return Some(known);
        }
        match Dictionary::load(&aff) {
            Ok(read) => {
                let read = Arc::new(read);
                loaded.insert(aff, Arc::downgrade(&read));
                Some(read)
            }
            Err(err) => {
                errors.push(format!("{}: {err}", aff.display()));
                None
            }
        }
    }
}

pub(crate) fn spelling_settings(cx: &App) -> Option<&SpellingSettings> {
    cx.try_global::<mdi_core::Settings>().map(|s| &s.spelling)
}

/// The `"spelling"` setting.
pub(crate) fn spelling_enabled(cx: &App) -> bool {
    spelling_settings(cx).is_some_and(|s| s.enabled)
}

/// The setting changed: the dictionaries are read again, and what is wrong
/// told again.
pub(crate) fn forget_dictionaries(cx: &mut App) {
    if cx.has_global::<Spelling>() {
        cx.global_mut::<Spelling>().loaded = Arc::default();
    }
}

impl MainArea {
    /// Gives tab `ix`'s view the mistakes to underline: when it has a cursor,
    /// not to read.
    pub(crate) fn update_misspelled(&mut self, ix: usize, cx: &mut Context<Self>) {
        let tab = &mut self.tabs[ix];
        let edits = tab.edits_visual();
        let Some(view) = &mut tab.view else {
            return;
        };
        let shown = &tab.lint.spelled.shown;
        let wanted = match edits && !shown.is_empty() {
            // They are in a newer text: until its parse, it keeps those it has.
            true if !tab.parse.is_current() => return,
            true => Some((shown.clone(), tab.parse.version())),
            false => None,
        };
        let same = match (&view.misspelled, &wanted) {
            (Some((a, of)), Some((b, version))) => Arc::ptr_eq(a, b) && of == version,
            (a, b) => a.is_none() && b.is_none(),
        };
        if same {
            return;
        }
        view.misspelled = wanted.clone();
        let misspelled = wanted.map(|(shown, version)| Misspelled {
            within: Rc::new(move |range| shown.within(range).map(|(range, _)| range).collect()),
            version,
        });
        view.entity
            .update(cx, |view, cx| view.set_misspelled(misspelled, cx));
    }

    /// Puts the corrections of the word at the cursor first in `menu`.
    pub(crate) fn spelling_items(
        &self,
        menu: NativeMenu,
        editor: &Entity<EditorState>,
        cx: &App,
    ) -> NativeMenu {
        let Some(tab) = self.tab_of(editor) else {
            return menu;
        };
        let spelled = &self.tabs[tab].lint.spelled;
        let cursor = editor.read(cx).selected_range().end;
        match spelled.within(cursor..cursor).next() {
            Some((range, word)) => {
                let guesses = guesses(spelled, editor, &range, word, cx);
                corrections(menu, &range, word, guesses).separator()
            }
            None => menu,
        }
    }

    /// The misspelled word the cursor is in or beside.
    pub(crate) fn misspelled_at_cursor(&self, cx: &App) -> Option<(Range<usize>, &str)> {
        let tab = self.tabs.get(self.active)?;
        let cursor = tab.document.editor.read(cx).selected_range().end;
        tab.lint.spelled.within(cursor..cursor).next()
    }

    /// Offers corrections under the misspelled word at the cursor, the first
    /// one chosen: `Enter` is enough. Nothing chosen without any, not to add
    /// the word to the dictionary by mistake.
    pub(crate) fn show_corrections(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((range, word)) = self.misspelled_at_cursor(cx) else {
            return;
        };
        let tab = &self.tabs[self.active];
        let editor = &tab.document.editor;
        let under = match self.visual_view(cx) {
            Some(view) => view.read(cx).cursor_bounds(),
            None => editor.read(cx).range_to_bounds(&range),
        };
        // Scrolled out of view: where the mouse is.
        let at = under.map_or(window.mouse_position(), |b| b.bottom_left());
        let guesses = guesses(&tab.lint.spelled, editor, &range, word, cx);
        let choose = !guesses.is_empty();
        let menu = corrections(NativeMenu::new(), &range, word, guesses);
        self.choose_first = choose && cfg!(target_os = "linux");
        menu.show(at, window, cx);
        cx.notify();
    }

    /// Selects the next misspelled word after the cursor (`!forward`: the one
    /// before), wrapping around. Tells why if there is none.
    pub(crate) fn go_to_misspelled(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.visual_selection_to_editor(cx);
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let editor = tab.document.editor.clone();
        let from = editor.read(cx).selected_range();
        let shown = &tab.lint.spelled.shown;
        // One the cursor is right before is not passed yet.
        let mut near = shown.within(from.clone()).map(|(word, _)| word);
        let here = near.find(|word| forward && from.is_empty() && word.start == from.start);
        drop(near);
        let Some(word) = here.or_else(|| shown.next(from.start, forward)) else {
            let why = match tab.lint.fresh {
                _ if !spelling_enabled(cx) => "Spelling is off in the settings",
                false => "Still checking the spelling",
                true if tab.lint.spelled.speller.dictionaries.is_empty() => {
                    "No dictionary for this file's language"
                }
                true => "No spelling mistakes",
            };
            return shared::ui::note(why, window, cx);
        };
        if self.visual_view(cx).is_none() {
            self.reveal(word.start, window, cx);
        }
        editor.update(cx, |state, cx| state.set_selected_range(word, cx));
        self.visual_edited(cx);
    }

    /// Replaces a word, from the menu, if it is still there.
    pub(crate) fn correct(
        &mut self,
        Correct { range, word, guess }: &Correct,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.active_editor() else {
            return;
        };
        let text = editor.read(cx).text();
        if !reads(text, range, word) {
            return;
        }
        let end = range.start + guess.len();
        Transaction::new(vec![Edit::new(range.clone(), guess.to_string())])
            .with_selection(end..end)
            .apply(editor, window, cx);
        self.visual_reselect(false, cx);
    }

    /// The misspelled word at the cursor is right from now on, in every text.
    pub(crate) fn add_word_at_cursor(&mut self, cx: &mut Context<Self>) {
        let word = self.misspelled_at_cursor(cx);
        let Some(word) = word.map(|(_, word)| word.to_string()) else {
            return;
        };
        // Tells every window ([`Self::spelling_changed`]).
        let path = cx.global_mut::<Spelling>().words.clone();
        let added = UserWords::load(&path).and_then(|mut words| words.add(&word, &path));
        if let Err(err) = added {
            self.error = Some(format!("{}: {err}", path.display()).into());
            cx.notify();
        }
    }

    /// Checks every tab again: a word was added.
    pub(crate) fn spelling_changed(&mut self, cx: &mut Context<Self>) {
        for ix in 0..self.tabs.len() {
            self.schedule_lint(ix, false, cx);
        }
    }
}

/// Chooses the first item of the menu that has the keyboard, once drawn.
pub(crate) fn choose_first() -> impl IntoElement {
    canvas(
        |_, window, cx| {
            window.defer(cx, |window, cx| {
                window.dispatch_action(Box::new(SelectFirst), cx);
            });
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_0()
}

/// The corrections for `word`, at `range` of the text.
fn guesses(
    spelled: &Spelled,
    editor: &Entity<EditorState>,
    range: &Range<usize>,
    word: &str,
    cx: &App,
) -> Vec<String> {
    // Not with markup in it (`**b**old`), which a correction would drop.
    match reads(editor.read(cx).text(), range, word) {
        true => suggest(spelled.speller.clone(), word.to_string()),
        false => vec![],
    }
}

fn corrections(
    menu: NativeMenu,
    range: &Range<usize>,
    word: &str,
    guesses: Vec<String>,
) -> NativeMenu {
    let word = SharedString::from(word.to_string());
    let add = || Box::new(AddToDictionary);
    let menu = match guesses.is_empty() {
        true => menu.menu_with_disabled("No Suggestions", true, add()),
        false => guesses.into_iter().fold(menu, |menu, guess| {
            let correct = Correct {
                range: range.clone(),
                word: word.clone(),
                guess: guess.clone().into(),
            };
            menu.menu(guess, Box::new(correct))
        }),
    };
    menu.separator().menu("Add to Dictionary", add())
}

/// Whether `range` is still `word` in `text`, which may have changed: a place
/// past its end or inside a character would panic.
fn reads(text: &gpui_kit::component::input::Rope, range: &Range<usize>, word: &str) -> bool {
    text.try_slice(range.clone()).is_ok_and(|it| it == word)
}

/// The best corrections; none if they take too long. On another thread, as
/// the menu is being made and can't be changed later.
fn suggest(speller: Arc<Speller>, word: String) -> Vec<String> {
    let (send, guesses) = mpsc::channel();
    std::thread::spawn(move || send.send(speller.suggest(&word)).ok());
    let mut guesses = guesses.recv_timeout(SUGGEST_TIME).unwrap_or_default();
    guesses.truncate(SUGGESTIONS);
    guesses
}

#[cfg(test)]
mod tests {
    use super::{Dictionary, Job};
    use std::sync::Arc;

    #[test]
    fn dictionaries_are_shared_then_freed() {
        let folder = std::env::temp_dir().join(format!("mdi-dictionaries-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for name in ["en_US.aff", "en_US.dic"] {
            std::fs::write(folder.join(name), "1\nhello\n").unwrap();
        }
        let job = Job {
            languages: vec![],
            folders: vec![folder.clone()],
            words: folder.join("words.txt"),
            loaded: Default::default(),
        };
        let get = |language| -> Arc<Dictionary> { job.dictionary(language, &mut vec![]).unwrap() };
        // Two tabs, one dictionary, however it is asked for.
        let (a, b) = (get("en"), get("en-US"));
        assert!(Arc::ptr_eq(&a, &b));
        let kept = Arc::downgrade(&a);
        drop((a, b));
        assert!(kept.upgrade().is_none());
        get("en");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
