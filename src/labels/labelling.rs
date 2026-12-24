//! [`Labelling`] — collects the blank nodes that need a label.

use {
    super::connected::Connected,
    crate::{
        OrderingError,
        row::{AncestorRow, Retained},
        session::{Sorted, Sorting},
    },
    rdf_structural_model::{BlankNodeId, Subject},
    sort_governor::SorterHandle,
};

/// Takes the nodes in any order, and the subjects that mention them.
pub(crate) struct Labelling {
    nodes: Sorting<BlankNodeId<String>, BlankNodeId<String>>,
    /// The blank subjects of the statements that mention one of `nodes`.
    subjects: Sorting<BlankNodeId<String>, BlankNodeId<String>>,
    /// `None` as long as there are no nodes.
    connected: Option<Connected>,
}

/// The blank nodes that need a label, and what is connected to them.
pub(crate) struct Labelled {
    pub(super) nodes: Sorted<BlankNodeId<String>>,
    pub(super) connected: Connected,
}

impl Labelling {
    pub(crate) async fn open(sorter: &SorterHandle) -> Result<Self, OrderingError> {
        Ok(Self {
            nodes: Sorting::open(sorter, "nodes to label", true).await?,
            subjects: Sorting::open(sorter, "subjects with labels", true).await?,
            connected: None,
        })
    }

    pub(crate) async fn add(&mut self, node: BlankNodeId<String>) -> Result<(), OrderingError> {
        self.connected
            .get_or_insert_with(Connected::new)
            .add_node(&node);
        let bytes = 2 * node.retained_bytes();
        self.nodes.push(node.clone(), node, bytes).await
    }

    /// Say that a statement about `subject` mentions one of the nodes.
    pub(crate) async fn mentioned_under(&mut self, subject: &Subject) -> Result<(), OrderingError> {
        match subject {
            Subject::BlankNode(node) => {
                let bytes = 2 * node.retained_bytes();
                self.subjects.push(node.clone(), node.clone(), bytes).await
            }
            // An IRI connects nothing: the rest of what it says is as far from
            // the label as if another subject said it.
            Subject::Iri(_) => Ok(()),
            Subject::Extension(never) => match *never {},
        }
    }

    /// Look the top-level subjects up in `tops`, which is returned as it was.
    pub(crate) async fn finish(
        self,
        sorter: &SorterHandle,
        mut tops: Sorted<AncestorRow>,
    ) -> Result<(Sorted<AncestorRow>, Option<Labelled>), OrderingError> {
        let Some(mut connected) = self.connected else {
            return Ok((tops, None));
        };
        let mut subjects = self.subjects.finish().await?;
        let mut kept = Sorting::open(sorter, "nodes by subject", false).await?;
        while let Some(row) = tops.next().await? {
            while let Some(subject) = subjects.peek().await?.filter(|it| **it <= row.node) {
                if *subject == row.node {
                    connected.add(&row.ancestor);
                } else {
                    // It is not nested itself.
                    connected.add_node(subject);
                }
                subjects.next().await?;
            }
            let bytes = row.node.retained_bytes() + row.retained_bytes();
            kept.push(row.node.clone(), row, bytes).await?;
        }
        while let Some(subject) = subjects.next().await? {
            connected.add_node(&subject);
        }
        let labelled = Labelled {
            nodes: self.nodes.finish().await?,
            connected,
        };
        Ok((kept.finish().await?, Some(labelled)))
    }
}
