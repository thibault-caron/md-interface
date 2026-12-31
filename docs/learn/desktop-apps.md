# Desktop app lessons

What a desktop program meets outside its own code, mostly on Linux.

## Child processes inherit your environment

A variable set for your own process (here, to keep unused graphics drivers
from loading) reaches every program you start, and those they start. An
e-book viewer opened from our file tree ran without showing its window.
Give each `Command` the environment the app was started with, in one shared
function that all the code uses (`open_with_system` in
`crates/shared/src/process.rs`).

## Freed memory does not always go back to the system

glibc keeps freed memory in per-thread heaps to reuse it. After a peak in
several threads (decoding images), the process can hold hundreds of MB that
nothing uses: 370 MB here, 156 MB once fixed. Two calls help
(`app/src/memory.rs`): `mallopt(M_MMAP_THRESHOLD, ..)` gives big blocks their own
mapping, returned as soon as they are freed, and `malloc_trim(0)` returns the
rest. Trim when things settle, not after each release: it has a cost. Before looking for a leak, check whether the memory is only kept.

## A path is not the file

Between reading a file and saving it, someone can rename it, delete its
folder, or change it. Decide each case: we write where the file is now if
the name is known to have changed, and ask if the content did. When you
compare two paths, resolve links and spelling first (`canonicalize`), or one
file opens in two tabs.

## Leave a way on when a system service is missing

File dialogs on Linux come from a portal that may not be installed. If a
dialog fails or is cancelled, let the command do something useful: ours for a
link inserts a blank one to fill in.
