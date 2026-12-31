# GPUI lessons

How GPUI behaves where its docs are thin, learned by reading its source
(`~/.cargo/registry/src/*/gpui-*/`) while building this app. Versions:
GPUI 0.3 through `gpui-kit` 0.13.

## The model: entities, notify, render

- State lives in **entities** (`Entity<T>`), owned by the app, reached
  through a context (`cx`). Read with `entity.read(cx)`, change with
  `entity.update(cx, |t, cx| ..)`.
- `cx.notify()` marks a view dirty; the window then redraws. A redraw
  calls `render` on **every view reachable from the root**, except views
  marked `.cached()`. So a child view re-renders whenever its parent
  does: it can catch up on shared data in its own `render`.
- Events: `cx.emit(E)` on an entity that implements `EventEmitter<E>`;
  others `cx.subscribe(&entity, ..)`. Keep the returned `Subscription`
  alive, or the subscription ends.

## Effects run before the next frame

`emit`, `notify` and observers are queued as effects and flushed when the
outermost `update` returns, before anything is drawn. So "the editor
changed its text, then emitted an event, and my handler updated derived
data" is complete before the next frame reads that data. We rely on this:
the Source colors are re-parsed in the edit handler, not in the editor.

## Tasks: dropping one cancels it

`cx.spawn(async move |this, cx| ..)` runs on the UI thread between
frames; `cx.background_spawn(async move { .. })` on a thread pool. Both
return a `Task`; **dropping the task cancels it**. Store it in a field
(`Option<Task<()>>`) to keep it running; replace the field to cancel the
old run (debounce for free). In the UI task, the entity may be gone:
hold a `WeakEntity` and `update` returns `Err` then.

## Highlighters are queried every frame

The editor's `InputHighlighter::styles(range)` is called for the visible
lines on each draw, with no caching across frames, and without a `cx`.
So the data it reads must be reachable without a context (an
`Rc<RefCell<_>>` shared with the owner), and the call must be cheap: it
runs on every scroll frame.

## Key bindings and contexts

- A binding with no context (`None`) counts as matching at the deepest
  level, so it beats every context-specific binding. App-wide bindings
  need a context on the root view (`key_context("Workspace")`).
- Deeper contexts win: `ctrl-b` in `MarkdownEditor` (bold) beats
  `ctrl-b` in `Workspace` (toggle dock) when the editor has focus.
- Same depth: the binding added later wins.
- Keys dispatch from the **focused** element up. If the focused element is
  no longer rendered, no binding fires: always move focus somewhere
  visible when hiding a view.

## "Is this action available here?"

`window.bindings_for_action_in(action, focus)` tells whether a *key* is
bound; it says nothing of whether anyone handles the action. To grey
out commands that would do nothing, use
`window.is_action_available(action, cx)`: it walks the focused element's
dispatch path and looks for handlers. To remove an action, register its
handler conditionally (`.when(cond, |d| d.on_action(..))`).

## Lists: `ListState`

GPUI's virtualized `list` keeps item heights in a sum tree. `splice(old
range, new count)` updates only those rows; `reset(count)` forgets all
measured heights (rows are measured again as they come into view). Keep
`splice` for small edits; after `reset`, restore the scroll position by
item index (`logical_scroll_top` / `scroll_to`).

A row never drawn has height 0 in the list, not an estimate. "Up one
screen" by a pixel distance then jumps over every row not measured yet:
scroll up in steps of what is known, and let a frame measure the rest.

## "Hovered" depends on the last input

`hitbox.is_hovered(window)` is always false while the last input was a key,
so that a mouse at rest does not highlight things while you type. Handlers
built on it follow the same rule, among them `on_drop` and `drag_over`.
Files dragged in from another window do not count as mouse input (0.3), so
after typing a drop is lost without an error. `on_drag_move` does not test
the hover: keep what it reports, and take the drop from a raw
`window.on_mouse_event` listener for `MouseUpEvent`, checking the bounds
yourself. Example: `crates/main_area/src/dropped.rs`.

## Center the box, not the text in it

`text_center()` moves the glyphs inside an element that stays as wide as its
parent. What works from the element's bounds can then be wrong: clicks, links,
the background of a selection. GPUI 0.3 even mixes the two origins when it
paints a background up to the end of a line: its width comes out negative, and
nothing is drawn. Centering a box as wide as its text
(`.flex().justify_center()` on the parent) avoids all of it.

## Sizes that follow the text

`px` never changes. `rems` follows the window's rem size: right for the
interface (rows, small widths), so one setting scales it. For a document with
its own text size, write the widths as multiples of that size
(`font_size * 48.`), as CSS does with `em`. Start from the pixels you had
divided by the default size, and nothing moves at the default.

## Tests: `TestAppContext`

`#[gpui_kit::test] fn t(cx: &mut TestAppContext)` gives a headless app
(needs the `test-support` feature, as a dev-dependency).
`window.press("ctrl-b")`, `window.input("text")` simulate the keyboard;
`cx.run_until_parked()` runs all pending tasks, including background ones
and timers, so debounced work completes deterministically.

`simulate_event` sends what has no shortcut (`FileDropEvent`), and
`simulate_path_prompt_response` answers a file dialog.
`window.painted_quads()` gives the rectangles of the last frame, with their
colors: the way to test a highlight
([finding-bugs.md](finding-bugs.md#test-what-the-user-sees)).
