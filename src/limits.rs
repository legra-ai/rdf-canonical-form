//! [`OrderingLimits`] — what may be held in memory outside the sorts.

use std::num::NonZeroUsize;

/// The bounds of the state that the ordering stage keeps in memory. The
/// sorts have a budget of their own, in the sort governor, and spill.
#[derive(Debug, Clone, Copy)]
pub struct OrderingLimits {
    pub(crate) subject_bytes: usize,
    pub(crate) key_bytes: usize,
    pub(crate) depth: usize,
    pub(crate) component_bytes: usize,
    pub(crate) label_work: usize,
}

impl OrderingLimits {
    /// The largest nesting depth that [`Self::with_depth`] accepts.
    pub const MAX_DEPTH: usize = 1024;

    /// The bytes that one top-level subject may take with everything nested
    /// in it. The IRIs of the ontology headers together have the same bound.
    #[must_use]
    pub const fn with_subject_bytes(mut self, bytes: NonZeroUsize) -> Self {
        self.subject_bytes = bytes.get();
        self
    }

    /// The bytes of sort key that ordering the blank nodes of one top-level
    /// subject may take, all keys together. It bounds the work as well.
    #[must_use]
    pub const fn with_key_bytes(mut self, bytes: NonZeroUsize) -> Self {
        self.key_bytes = bytes.get();
        self
    }

    /// How deep blank nodes may nest, at most [`Self::MAX_DEPTH`]. The cells
    /// of one collection count as one level.
    #[must_use]
    pub const fn with_depth(mut self, depth: NonZeroUsize) -> Self {
        self.depth = if depth.get() < Self::MAX_DEPTH {
            depth.get()
        } else {
            Self::MAX_DEPTH
        };
        self
    }

    /// The bytes that the statements of one group of connected blank nodes
    /// may take, if some of them need a label. Two blank nodes are connected
    /// if one statement has both.
    #[must_use]
    pub const fn with_component_bytes(mut self, bytes: NonZeroUsize) -> Self {
        self.component_bytes = bytes.get();
        self
    }

    /// The bytes that may be hashed to find the labels of one group of
    /// connected blank nodes. Almost all graphs need a few times their own
    /// size, but some that are built for it take time without end.
    #[must_use]
    pub const fn with_label_work(mut self, bytes: NonZeroUsize) -> Self {
        self.label_work = bytes.get();
        self
    }
}

impl Default for OrderingLimits {
    fn default() -> Self {
        Self {
            subject_bytes: 64 * 1024 * 1024,
            key_bytes: 256 * 1024 * 1024,
            depth: 512,
            component_bytes: 64 * 1024 * 1024,
            label_work: 512 * 1024 * 1024,
        }
    }
}
