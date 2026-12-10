//! The counting allocator of this program's unit tests. A program has one global
//! allocator, so the tests that count memory share this one.
//!
//! It counts on the thread that allocates, in numbers that thread alone can read:
//! another test, a GStreamer thread or the test harness itself allocating at the same
//! time changes nothing a test reads. A test takes a [`Tally`] before the part it
//! measures and another after it, and subtracts: [`Tally::since`]. Nothing is counted
//! "off" in between, since only the difference of the two readings is ever looked at.
//!
//! A `realloc` counts as one allocation of the new size (the new block's size, also
//! when it shrinks), and a `dealloc` is not counted at all: the numbers say how much
//! memory the code asked for, not how much it held.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    /// Allocations made on this thread. A `const` cell with no destructor, so reading
    /// and writing it needs no memory (which the allocator could not give while
    /// counting) and works while the thread is ending.
    static ALLOCS: Cell<u64> = const { Cell::new(0) };
    /// Bytes asked for by those allocations.
    static BYTES: Cell<u64> = const { Cell::new(0) };
}

/// The system's allocator, counting.
struct Counting;

fn count(bytes: usize) {
    let _ = ALLOCS.try_with(|n| n.set(n.get() + 1));
    let _ = BYTES.try_with(|n| n.set(n.get() + bytes as u64));
}

// SAFETY: every call is passed on to the system's allocator as it came; counting
// touches only thread-local numbers, which need no memory.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size());
        // SAFETY: as the caller promised for `alloc`.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count(layout.size());
        // SAFETY: as the caller promised for `alloc_zeroed`.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: as the caller promised for `dealloc`.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count(size);
        // SAFETY: as the caller promised for `realloc`.
        unsafe { System.realloc(ptr, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// What this thread has allocated so far, or the difference of two readings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tally {
    pub allocations: u64,
    pub bytes: u64,
}

impl Tally {
    /// This thread's allocations so far.
    pub fn now() -> Self {
        Self {
            allocations: allocations(),
            bytes: BYTES.with(Cell::get),
        }
    }

    /// What was allocated since `before` (a reading of the same thread, taken earlier).
    pub fn since(self, before: Self) -> Self {
        Self {
            allocations: self.allocations - before.allocations,
            bytes: self.bytes - before.bytes,
        }
    }
}

/// How many allocations this thread has made so far.
pub fn allocations() -> u64 {
    ALLOCS.with(Cell::get)
}
