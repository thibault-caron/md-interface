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

## Tests: `TestAppContext`

`#[gpui_kit::test] fn t(cx: &mut TestAppContext)` gives a headless app
(needs the `test-support` feature, as a dev-dependency).
`window.press("ctrl-b")`, `window.input("text")` simulate the keyboard;
`cx.run_until_parked()` runs all pending tasks, including background ones
and timers, so debounced work completes deterministically.
