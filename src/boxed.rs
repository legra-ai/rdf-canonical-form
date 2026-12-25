//! [`Boxed`] — keeps large futures off the stack.

use std::pin::Pin;

/// Makes a future on the heap.
///
/// Without optimisation, every copy that a function makes of a large future
/// takes room in its stack frame for as long as the function runs. Here the
/// copies are in the frame of [`Boxed::make`], which is gone before the future
/// runs. The main thread of a Windows program has a stack of 1 MiB.
pub(crate) struct Boxed;

impl Boxed {
    #[inline(never)]
    pub(crate) fn make<F: Future>(make: impl FnOnce() -> F) -> Pin<Box<F>> {
        Box::pin(make())
    }
}
