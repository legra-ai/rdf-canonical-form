//! [`Placing`] — sorts the statements under the top-level subjects.

use {
    crate::{
        OrderingError,
        entry::Entry,
        headers::Headers,
        key::SortKey,
        row::{AncestorRow, PlacedKey, PlacedRow, Retained, Tier},
        session::{Sorted, Sorting},
    },
    rdf_structural_model::Subject,
    sort_governor::SorterHandle,
};

/// Takes statements in any order, and brings them in the order of the
/// document.
pub(crate) struct Placing<'a> {
    headers: &'a Headers,
    placed: Sorting<PlacedKey, PlacedRow>,
}

impl<'a> Placing<'a> {
    pub(crate) async fn open(
        sorter: &SorterHandle,
        headers: &'a Headers,
    ) -> Result<Self, OrderingError> {
        let placed = Sorting::open(sorter, "document order", false).await?;
        Ok(Self { headers, placed })
    }

    /// Place an entry under `top`, or under its own subject.
    pub(crate) async fn push(
        &mut self,
        top: Option<Subject>,
        entry: Entry,
    ) -> Result<(), OrderingError> {
        let digest = entry.digest();
        let row = PlacedRow::new(top, entry);
        let name = row.entry().graph.as_deref();
        let graph = self.headers.graph(name);
        let (tier, top) = if row.entry().is_about_graph() {
            (Tier::Graph, SortKey::default())
        } else {
            self.headers.place(name, row.top())
        };
        let key = PlacedKey {
            graph,
            tier,
            top,
            digest,
        };
        let bytes = size_of::<PlacedKey>()
            + key.graph.retained_bytes()
            + key.top.retained_bytes()
            + row.retained_bytes();
        self.placed.push(key, row, bytes).await
    }

    /// Place `statements`, which are ordered by blank subject as `tops` is.
    pub(crate) async fn merge(
        &mut self,
        mut statements: Sorted<Entry>,
        mut tops: Sorted<AncestorRow>,
    ) -> Result<(), OrderingError> {
        while let Some(entry) = statements.next().await? {
            let row = AncestorRow::find(&mut tops, entry.subject()).await?;
            let top = row.map(|row| row.ancestor.clone());
            self.push(top, entry).await?;
        }
        tops.close().await
    }

    pub(crate) async fn finish(self) -> Result<Sorted<PlacedRow>, OrderingError> {
        self.placed.finish().await
    }
}

impl AncestorRow {
    /// The row of a blank subject that is nested. Both `tops` and the
    /// subjects of successive calls are ordered by blank node.
    pub(crate) async fn find<'a>(
        tops: &'a mut Sorted<Self>,
        subject: &Subject,
    ) -> Result<Option<&'a Self>, OrderingError> {
        let Subject::BlankNode(node) = subject else {
            return Ok(None);
        };
        while tops.peek().await?.is_some_and(|row| row.node < *node) {
            tops.next().await?;
        }
        Ok(tops.peek().await?.filter(|row| row.node == *node))
    }
}
