//! [`DocumentOrder`] — the orders a document can have.

use {
    crate::{text::Utf16Order, vocabulary::LEADING_PREDICATES},
    std::cmp::Ordering,
};

/// The order of the statements in a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentOrder {
    /// The order of rdf-toolkit 2.0. A blank node that cannot be nested in
    /// the one place where it is used is refused, and so are triple terms and
    /// literals with a base direction.
    RdfToolkit,
    /// Canonical form 1. Every graph has an order: a blank node that cannot
    /// be nested gets a label that is derived from its content.
    Form1,
}

impl DocumentOrder {
    /// Compare text by UTF-16 code unit for rdf-toolkit, and by Unicode code
    /// point otherwise.
    pub(crate) fn compare_text(self, left: &str, right: &str) -> Ordering {
        match self {
            Self::RdfToolkit => Utf16Order::compare(left, right),
            // The bytes of UTF-8 sort as the code points do.
            Self::Form1 => left.cmp(right),
        }
    }

    /// The order in which the properties of blank nodes are compared. Form 1
    /// compares them as it writes them, with the leading ones first.
    pub(crate) fn compare_predicates(self, left: &str, right: &str) -> Ordering {
        self.predicate_rank(left)
            .cmp(&self.predicate_rank(right))
            .then_with(|| self.compare_text(left, right))
    }

    pub(crate) fn predicate_rank(self, predicate: &str) -> u8 {
        match self {
            Self::RdfToolkit => 0,
            Self::Form1 => (0..)
                .zip(LEADING_PREDICATES)
                .find_map(|(rank, leading)| (leading == predicate).then_some(rank))
                .unwrap_or(u8::MAX),
        }
    }
}
