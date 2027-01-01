//! Gives freed memory back to the system (glibc keeps it by default).

use std::time::Duration;

use gpui_kit::App;

/// How often memory use is looked at.
const EVERY: Duration = Duration::from_secs(5);
/// Growth that is worth a trim, and what counts as still growing, in bytes.
const PEAK: usize = 32 << 20;
const STEADY: usize = 2 << 20;

/// Makes glibc give big freed blocks (decoded images, file texts) back to
/// the system at once. By default it raises this limit up to 32 MB as such
/// blocks are freed, and then keeps them in each thread's heap: +200 MB
/// after scrolling through 250 images.
pub fn return_big_blocks() {
    // SAFETY: only sets a number, before any other thread starts.
    unsafe { libc::mallopt(libc::M_MMAP_THRESHOLD, 256 * 1024) };
}

/// Small freed blocks (text layouts) stay in the heap whatever that limit
/// is: +300 MB after a font size change in Source on a 1.4 MB file. Gives
/// them back once memory has grown and settled. A trim holds up allocations
/// for ~30 ms on such a heap, hence not while it still grows.
pub fn trim_after_peaks(cx: &App) {
    let executor = cx.background_executor().clone();
    // Now, not at the first look: a file opened at the start has peaked by then.
    let mut peaks = Peaks::default();
    peaks.settled_after_one(private_memory().unwrap_or(0));
    let task = cx.background_executor().spawn(async move {
        loop {
            executor.timer(EVERY).await;
            let Some(used) = private_memory() else { return };
            if peaks.settled_after_one(used) {
                // SAFETY: thread-safe, and touches free memory only.
                unsafe { libc::malloc_trim(0) };
                peaks.trimmed(private_memory().unwrap_or(used));
            }
        }
    });
    task.detach();
}

#[derive(Default)]
struct Peaks {
    /// The least used since the last trim.
    low: Option<usize>,
    last: usize,
}

impl Peaks {
    /// Whether memory, now at `used` bytes, has grown and stopped growing.
    fn settled_after_one(&mut self, used: usize) -> bool {
        let low = self.low.map_or(used, |low| low.min(used));
        let steady = used <= self.last + STEADY;
        (self.low, self.last) = (Some(low), used);
        steady && used >= low + PEAK
    }

    /// What is left is in use: only growth from here counts.
    fn trimmed(&mut self, used: usize) {
        (self.low, self.last) = (Some(used), used);
    }
}

/// Resident bytes that are not shared or files (`/proc/self/statm`).
fn private_memory() -> Option<usize> {
    let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
    let mut pages = statm.split(' ').skip(1).map(|n| n.parse::<usize>());
    let (resident, shared) = (pages.next()?.ok()?, pages.next()?.ok()?);
    // SAFETY: only reads a constant of the system.
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    Some(resident.saturating_sub(shared) * usize::try_from(page).ok()?)
}

#[cfg(test)]
mod tests {
    use super::{Peaks, private_memory};

    #[test]
    fn trims_once_after_each_peak() {
        let mut peaks = Peaks::default();
        let mut at = |mb: usize| peaks.settled_after_one(mb << 20);
        assert!(!at(60), "the start is no peak");
        assert!(!at(80), "too little");
        assert!(!at(300), "still growing");
        assert!(at(300));
        peaks.trimmed(150 << 20);
        let mut at = |mb: usize| peaks.settled_after_one(mb << 20);
        assert!(!at(150) && !at(150), "the rest is in use");
        assert!(!at(70), "freed by itself");
        assert!(!at(110) && at(110), "a peak from the new low");
    }

    #[test]
    fn reads_this_process() {
        assert!(private_memory().unwrap() > 100_000);
    }
}
