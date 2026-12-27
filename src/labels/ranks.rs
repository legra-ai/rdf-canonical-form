//! [`Ranks`] — decides between blank nodes that nothing tells apart.

use {super::line::NodeIndex, std::cmp::Ordering};

/// The nodes that get a label have the lowest numbers, in the order of their
/// labels in the source. Each has its number as its rank. If the source has
/// the labels that this crate made, that order is the one that stays.
///
/// The number of any other node says nothing. Its rank is the lowest one of
/// the labelled nodes that are nested in it.
pub(super) struct Ranks {
    labelled: usize,
    // bounded: one entry per blank node of the component.
    ranks: Vec<NodeIndex>,
}

impl Ranks {
    pub(super) fn new(labelled: usize, nodes: usize) -> Self {
        Self {
            labelled,
            ranks: (0..nodes).collect(),
        }
    }

    /// Say that `node` is nested in `parent`, after all that is nested in
    /// `node`.
    pub(super) fn nest(&mut self, node: NodeIndex, parent: NodeIndex) {
        if parent >= self.labelled {
            self.ranks[parent] = self.ranks[parent].min(self.ranks[node]);
        }
    }

    pub(super) fn get(&self, node: NodeIndex) -> NodeIndex {
        self.ranks[node]
    }

    /// Compare two ways through the same graph, by the labelled nodes that
    /// they come to first.
    pub(super) fn compare(&self, left: &[NodeIndex], right: &[NodeIndex]) -> Ordering {
        self.labelled_on(left).cmp(self.labelled_on(right))
    }

    /// A position as text. Nodes that are nested in different places come in
    /// the order of these texts. If there are nodes without a label, this has
    /// to be the order of the positions as well: such a node has its rank from
    /// what is nested in it. Without them, the order of the plain numbers is
    /// the one that all labels so far were made with.
    pub(super) fn write(&self, position: usize) -> String {
        if self.labelled == self.ranks.len() {
            position.to_string()
        } else {
            format!("{position:020}")
        }
    }

    fn labelled_on(&self, nodes: &[NodeIndex]) -> impl Iterator<Item = NodeIndex> {
        let ranks = nodes.iter().map(|node| self.ranks[*node]);
        ranks.filter(|rank| *rank < self.labelled)
    }
}
