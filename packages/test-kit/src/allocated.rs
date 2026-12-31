//! What a test's own thread holds in memory, to prove work that streams
//! never holds it all.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

/// The process's allocator, counting what each thread holds and the most
/// it has held: a test reads its own thread's, whatever runs beside it. A
/// test program names it its `#[global_allocator]`.
pub struct Counted;

thread_local! {
    static HELD: Cell<usize> = const { Cell::new(0) };
    static MOST: Cell<usize> = const { Cell::new(0) };
}

// SAFETY: the system's allocator, with a count beside each call.
unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = HELD.try_with(|held| {
            held.set(held.get() + layout.size());
            let _ = MOST.try_with(|most| most.set(most.get().max(held.get())));
        });
        // SAFETY: as the caller asks of `alloc`.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        let _ = HELD.try_with(|held| held.set(held.get().saturating_sub(layout.size())));
        // SAFETY: as the caller asks of `dealloc`.
        unsafe { System.dealloc(at, layout) }
    }
}

/// The most this thread held past what it held when `run` began.
pub fn most_held(run: impl FnOnce()) -> usize {
    // Without it every count is zero, and any limit would pass.
    let probe = HELD.with(Cell::get);
    let one = std::hint::black_box(Box::new([0u8; 64]));
    assert!(
        HELD.with(Cell::get) > probe,
        "this test program's global allocator isn't `allocated::Counted`"
    );
    drop(one);
    let before = HELD.with(Cell::get);
    MOST.with(|most| most.set(before));
    run();
    MOST.with(Cell::get) - before
}
