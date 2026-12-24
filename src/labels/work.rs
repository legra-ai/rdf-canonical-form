//! [`Work`] — a bound on what finding labels may cost.

/// Finding the labels takes more work than allowed.
#[derive(Debug)]
pub(super) struct Exhausted;

/// Counts the bytes that are hashed.
pub(super) struct Work {
    left: usize,
}

impl Work {
    pub(super) const fn new(limit: usize) -> Self {
        Self { left: limit }
    }

    pub(super) fn charge(&mut self, bytes: usize) -> Result<(), Exhausted> {
        match self.left.checked_sub(bytes) {
            Some(left) => {
                self.left = left;
                Ok(())
            }
            None => Err(Exhausted),
        }
    }
}
