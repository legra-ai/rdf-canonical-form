//! Cuts cycles of blank nodes: every node on one gets a label.

use {
    super::climb::{Counts, Table},
    crate::{
        OrderingError,
        row::{AncestorRow, Retained},
        session::Sorting,
    },
    rdf_structural_model::{BlankNodeId, Subject},
    sort_governor::SorterHandle,
};

impl Table {
    /// Move the nodes on cycles to `labelled`, and start the other open rows
    /// again at their parents. Returns how many nodes were moved.
    ///
    /// The table has been climbed as far as it goes, so the ancestors of the
    /// open rows are the nodes on cycles.
    pub(super) async fn cut(
        mut self,
        sorter: &SorterHandle,
        labelled: &mut Sorting<BlankNodeId<String>, BlankNodeId<String>>,
    ) -> Result<(Self, u64), OrderingError> {
        let mut cycles = Sorting::open(sorter, "nodes on cycles", true).await?;
        let mut kept = Sorting::open(sorter, "climbed", false).await?;
        while let Some(row) = self.rows.next().await? {
            if let (false, Subject::BlankNode(node)) = (row.is_top, &row.ancestor) {
                let bytes = 2 * node.retained_bytes();
                cycles.push(node.clone(), node.clone(), bytes).await?;
            }
            let bytes = row.retained_bytes() + row.node.retained_bytes();
            kept.push(row.node.clone(), row, bytes).await?;
        }
        let mut cycles = cycles.finish().await?;
        let mut kept = kept.finish().await?;
        let mut table = Sorting::open(sorter, "parents after the cut", false).await?;
        let mut counts = Counts::default();
        let mut moved = 0;
        while let Some(row) = kept.next().await? {
            // Both are ordered by node, and every node on a cycle has a row.
            if cycles.peek().await?.is_some_and(|node| *node == row.node) {
                cycles.next().await?;
                moved += 1;
                let bytes = 2 * row.node.retained_bytes();
                labelled.push(row.node.clone(), row.node, bytes).await?;
                continue;
            }
            let row = if row.is_top {
                row
            } else {
                AncestorRow {
                    ancestor: row.parent.clone(),
                    is_top: matches!(row.parent, Subject::Iri(_)),
                    ..row
                }
            };
            counts.push(&mut table, row).await?;
        }
        let rows = table.finish().await?;
        Ok((Self { rows, counts }, moved))
    }
}
