# Rust lessons

Points of the language met while building this project, each with where
it came up.

## The orphan rule, and newtypes

You may implement a trait for a type only if your crate defines the
trait or the type. `main_area` could not write `impl TextSource for
Rope`: the trait is `mdi_markdown`'s, the type `ropey`'s. The fix is a
**newtype**: `struct RopeText(Rope);` is local, so `impl TextSource for
RopeText` is allowed, at no runtime cost.

## `Cow<str>`: borrow when you can, own when you must

`slice(range) -> Cow<'_, str>` lets a `&str` return a borrow (free) and a
rope return a borrow when the range sits in one chunk, or an owned
`String` when it spans several. Callers use it as `&str` (`&*cow` or
deref coercion).

## Accepting `str` in generic code: `?Sized`

`fn reparse(text: &(impl TextSource + ?Sized))` accepts `&str`, whose
type `str` has no size known at compile time. Without `?Sized`, generic
parameters must be `Sized`. Note: `&String` does not auto-deref to `&str`
for a generic parameter (it infers `String`), so implement the trait for
`String` too, or call with `.as_str()`.

## Let chains (edition 2024)

`if let Some(c) = map.get(&k) && c.modified == m { ... }`: several
`let` patterns and conditions in one `if`, no nesting. Needs
`edition = "2024"`.

## `#[cfg]` on array elements

`[KeyBinding::new(..), #[cfg(feature = "git")] KeyBinding::new(..)]`
compiles: elements of array and tuple expressions and call arguments
accept `cfg` attributes. Handy for optional entries in a list.

## Binary search on sorted data: `partition_point`

`v.partition_point(|x| x.start < pos)` returns the first index where the
predicate turns false: O(log n), no `Ordering` boilerplate. Used to find
the block or mark at an offset.

## `Vec::splice` and `insert` move the tail

Replacing items in the middle of a `Vec` with a different number of items
moves every item after them: O(n) `memmove`. Same length: in place.

## Enum and struct sizes

`size_of::<T>()` in a quick test tells the truth. An enum takes the size
of its largest variant plus a tag (often hidden in a niche: `Option<Box<T>>`
is 8 bytes, the null pointer is `None`). An empty `Vec` is still 24 bytes.

## `Mutex` poisoning

If a thread panics while holding a `std::sync::Mutex`, `lock()` returns
`Err` afterwards. For a cache, recover the data instead of panicking:
`lock().unwrap_or_else(|e| e.into_inner())`.

## `Rc<RefCell<T>>` vs `Arc<Mutex<T>>`

`Rc`/`RefCell`: single thread, no atomic operations, borrow checked at
runtime (a second `borrow_mut` panics). `Arc`/`Mutex`: shareable across
threads. GPUI entities are single-threaded, so UI-side shared state is
`Rc<RefCell<_>>`; anything sent to a background task must be `Send`
(`Arc`, owned data, a rope).

## Features: unification and test-only features

Cargo merges the features every package asks of a crate into one build of
it. A feature only tests need goes in `[dev-dependencies]`
(`gpui-kit = { workspace = true, features = ["test-support"] }`); normal
builds don't get it.

## Profiles are per workspace

`[profile.dev]` and `[profile.dev.package."*"]` are read only from the
workspace root. `"*"` means every package that is not a workspace member,
so path dependencies of *another* workspace count as `"*"` there.

## Borrowing through `Deref` of a temporary

`parsed.block(ix)` returns a `BlockRef<'a>` by value; it holds a
`&'a Block` and derefs to `Block`. `parsed.block(ix).and_then(|b|
b.texts().nth(0))` fails (E0515): `b.texts()` goes through `Deref`, which
borrows `b` itself, a value that dies at the end of the closure. Use the
inner reference, whose lifetime is the document's: `b.block.texts()`.
Rule: a view type returned by value lends through `Deref` only for its
own lifetime; expose the inner reference for longer borrows.

## A read API that hides the storage

Making the fields `pub(crate)` and adding accessors (`block(ix)`,
`blocks()`, `block_ix_at(offset)`) before changing a data structure lets
the compiler list every reader ("field is private") and turns the later
storage swap into a change of one module. Return small "view" structs
(`BlockRef { ix, range, block }`) for what the storage will compute
instead of store (here: absolute positions).

## Generic code is compiled in the crate that uses it

`SumTree<Item>` is a generic type: its code is generated (monomorphized)
in the crate that names `Item`, with **that** crate's opt-level. Raising
the opt-level of dependencies (`[profile.dev.package."*"]`) does not speed
up a dependency's generic code used from an unoptimized crate of ours. To
measure what a release build gets, optimize the calling crate too.

## Values that borrow keep the borrow until they are dropped

`cannot assign to self.tree because it is borrowed` (E0506), though the
last use of the borrowing value is above: a type with drop glue (a
`HashSet<&str>`, a tree cursor) holds its borrow until the end of its
scope, because its destructor runs there. End it early with
`drop((cursor, set))`, or compute in a nested block.
