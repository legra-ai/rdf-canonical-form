//! [`Permutations`] — every order of a list.

use super::line::NodeIndex;

/// Every order of a list, one at a time, from the smallest to the largest.
pub(super) struct Permutations {
    items: Vec<NodeIndex>,
    is_first: bool,
}

impl Permutations {
    pub(super) fn new(mut items: Vec<NodeIndex>) -> Self {
        items.sort_unstable();
        Self {
            items,
            is_first: true,
        }
    }

    pub(super) fn next(&mut self) -> Option<&[NodeIndex]> {
        if std::mem::take(&mut self.is_first) {
            return Some(&self.items);
        }
        let pivot = self.items.windows(2).rposition(|pair| pair[0] < pair[1])?;
        let next = self
            .items
            .iter()
            .rposition(|item| *item > self.items[pivot])?;
        self.items.swap(pivot, next);
        self.items[pivot + 1..].reverse();
        Some(&self.items)
    }
}
