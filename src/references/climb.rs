//! [`Table`] — the ancestor of each blank node, as far as it is known.

use {
    crate::{
        OrderingError,
        row::{AncestorRow, Retained},
        session::{Sorted, Sorting},
    },
    rdf_structural_model::{BlankNodeId, Subject},
    sort_governor::SorterHandle,
};

/// One row for each blank node that has one reference, ordered by node.
pub(super) struct Table {
    pub(super) rows: Sorted<AncestorRow>,
    pub(super) counts: Counts,
}

/// The rows of a table, and those whose ancestor is not known to be the end.
#[derive(Default)]
pub(super) struct Counts {
    pub(super) rows: u64,
    pub(super) open: u64,
}

impl Counts {
    pub(super) async fn push(
        &mut self,
        table: &mut Sorting<BlankNodeId<String>, AncestorRow>,
        row: AncestorRow,
    ) -> Result<(), OrderingError> {
        self.rows += 1;
        self.open += u64::from(!row.is_top);
        let bytes = row.retained_bytes() + row.node.retained_bytes();
        table.push(row.node.clone(), row, bytes).await
    }
}

impl Table {
    /// Climb until every ancestor is a top-level subject, or on a cycle.
    pub(super) async fn climb(mut self, sorter: &SorterHandle) -> Result<Self, OrderingError> {
        // Following n references without an end means that some node came up
        // twice: after this many rounds, more than n have been followed.
        for _ in 0..self.counts.rows.bit_width() {
            if self.counts.open == 0 {
                break;
            }
            self = self.round(sorter).await?;
        }
        Ok(self)
    }

    /// One round: look every open ancestor up in the table itself.
    async fn round(mut self, sorter: &SorterHandle) -> Result<Self, OrderingError> {
        let mut next = Sorting::open(sorter, "ancestors", false).await?;
        let mut open = Sorting::open(sorter, "open references", false).await?;
        let mut lookup = Sorting::open(sorter, "lookup", false).await?;
        let mut counts = Counts::default();
        while let Some(row) = self.rows.next().await? {
            let bytes = row.retained_bytes() + row.node.retained_bytes();
            lookup.push(row.node.clone(), row.clone(), bytes).await?;
            match &row.ancestor {
                Subject::BlankNode(ancestor) if !row.is_top => {
                    let bytes = row.retained_bytes() + ancestor.retained_bytes();
                    open.push(ancestor.clone(), row, bytes).await?;
                }
                _ => counts.push(&mut next, row).await?,
            }
        }
        let mut open = open.finish().await?;
        let mut lookup = lookup.finish().await?;
        while let Some(row) = open.next().await? {
            let Subject::BlankNode(ancestor) = &row.ancestor else {
                unreachable!("only open rows are looked up");
            };
            while lookup
                .peek()
                .await?
                .is_some_and(|found| found.node < *ancestor)
            {
                lookup.next().await?;
            }
            let found = lookup.peek().await?.filter(|found| found.node == *ancestor);
            let row = match found {
                Some(found) => AncestorRow {
                    ancestor: found.ancestor.clone(),
                    is_top: found.is_top,
                    ..row
                },
                // The ancestor is not nested itself.
                None => AncestorRow {
                    is_top: true,
                    ..row
                },
            };
            counts.push(&mut next, row).await?;
        }
        lookup.close().await?;
        Ok(Self {
            rows: next.finish().await?,
            counts,
        })
    }
}
