//! [`BlankNodeLabels`] — which label each blank node gets.

use {
    crate::{
        OrderingError, OrderingLimits,
        boxed::Boxed,
        entry::name_of,
        labels::{LabelRow, LabelScope, LabelledNodes, Labels, Mentions, NodeDigest},
        row::Retained,
        session::{Sorted, Sorting},
        stage::OrderingStage,
    },
    iri_rfc3987::Iri,
    rdf_structural_model::{BlankNodeId, Quad},
    serde::{Deserialize, Serialize},
    sort_governor::SorterHandle,
};

/// Finds the labels that [`LabellingStage`](crate::LabellingStage) gives, and
/// returns them instead of the statements.
///
/// This is for data that is no RDF, but has blank nodes. Say with statements
/// what tells them apart, and put the labels in the data. A label comes from
/// the statements that have the blank node as subject. Others that mention it
/// only connect it, and can change no more than the number after equal
/// labels.
///
/// Data often needs blank nodes that stand for nothing in it, such as one for
/// each fact with three operands. Give these the scope of
/// [`Self::helper_scope`]: they get no label and are not returned.
pub struct BlankNodeLabels {
    labels: Labels,
    nodes: Sorting<NodeDigest, NodeRow>,
}

/// A blank node of the source, with its place in the order of the labels.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct NodeRow {
    digest: NodeDigest,
    node: BlankNodeId<String>,
}

/// A blank node and its label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelledBlankNode {
    /// The blank node, as in the source.
    pub source: BlankNodeId<String>,
    /// The blank node to write for it. Its scope is
    /// [`LabellingStage::scope`](crate::LabellingStage::scope).
    pub labelled: BlankNodeId<String>,
}

impl BlankNodeLabels {
    /// Labels whose sorts are admitted, budgeted and spilled by `sorter`. Of
    /// `limits`, those for connected blank nodes count.
    ///
    /// # Errors
    ///
    /// The errors of the sorts.
    pub async fn open(
        sorter: &SorterHandle,
        limits: OrderingLimits,
    ) -> Result<Self, OrderingError> {
        Ok(Self {
            labels: Labels::open(sorter, limits, LabelledNodes::All).await?,
            nodes: Sorting::open(sorter, "nodes to label", true).await?,
        })
    }

    /// The scope of blank nodes that get no label. If nothing tells two of them
    /// apart, their own labels decide nothing, but those of the blank nodes
    /// that they are connected to.
    #[must_use]
    pub fn helper_scope() -> Iri<String> {
        LabelScope::helpers()
    }

    /// Add a statement. A repeated one, or one without blank nodes, makes no
    /// difference. The blank nodes may have any scope.
    ///
    /// # Errors
    ///
    /// [`Budget::TripleDepth`](crate::Budget::TripleDepth), and the errors of
    /// the sorts.
    pub async fn insert(&mut self, quad: &Quad) -> Result<(), OrderingError> {
        self.insert_noted(quad, "").await
    }

    /// Add a statement that can come in several forms, and say with `note`
    /// which one this is. In all forms it counts as the same statement for the
    /// first part of a label. If two blank nodes have that in common, the notes
    /// can tell them apart. An empty note is the same as [`Self::insert`].
    ///
    /// # Errors
    ///
    /// As those of [`Self::insert`].
    pub async fn insert_noted(&mut self, quad: &Quad, note: &str) -> Result<(), OrderingError> {
        OrderingStage::check_depth(quad.triple())?;
        let graph = name_of(quad.graph().clone()).map(Box::new);
        // bounded: by the terms of one statement.
        let mut nodes = Vec::new();
        quad.triple().each_node(&mut |blank| nodes.push(blank));
        if let Some(graph) = &graph {
            graph.each_node(&mut |blank| nodes.push(blank));
        }
        for blank in nodes.into_iter().filter(|it| !LabelScope::has_helper(it)) {
            let digest = NodeDigest::of(blank);
            let blank = blank.clone();
            let bytes = 2 * size_of::<NodeDigest>() + blank.retained_bytes();
            let row = NodeRow {
                digest,
                node: blank,
            };
            self.nodes.push(digest, row, bytes).await?;
        }
        self.labels.statement(quad.triple(), &graph, note).await
    }

    /// Find the labels.
    ///
    /// # Errors
    ///
    /// [`OrderingError::Budget`] when they take too much memory or work, and
    /// the errors of the sorts.
    pub async fn finish(self) -> Result<LabelledBlankNodes, OrderingError> {
        let sorter = self.labels.sorter().clone();
        let mut nodes = self.nodes.finish().await?;
        let mut again = Sorting::open(&sorter, "labelled nodes", false).await?;
        let mut names = Sorting::open(&sorter, "names of nodes", false).await?;
        while let Some(row) = nodes.next().await? {
            let bytes = row.node.retained_bytes();
            let name = row.node.clone();
            names.push(row.digest, name, bytes).await?;
            let bytes = 2 * size_of::<NodeDigest>() + bytes;
            again.push(row.digest, row, bytes).await?;
        }
        let names = names.finish().await?;
        let labels = Boxed::make(|| self.labels.finish(names)).await?;
        Ok(LabelledBlankNodes {
            nodes: again.finish().await?,
            labels,
        })
    }
}

/// The blank nodes with their labels, each once.
pub struct LabelledBlankNodes {
    /// One row for each label, both in the order of the digests.
    nodes: Sorted<NodeRow>,
    labels: Sorted<LabelRow>,
}

impl LabelledBlankNodes {
    /// The next blank node, in no particular order.
    ///
    /// # Errors
    ///
    /// The errors of the sorts.
    pub async fn next(&mut self) -> Result<Option<LabelledBlankNode>, OrderingError> {
        let (row, label) = (self.nodes.next().await?, self.labels.next().await?);
        debug_assert_eq!(row.is_some(), label.is_some(), "a label for each node");
        let (Some(row), Some(label)) = (row, label) else {
            return Ok(None);
        };
        debug_assert!(label.is_of(row.digest), "the label of this node");
        Ok(Some(LabelledBlankNode {
            source: row.node,
            labelled: Labels::node(label.label),
        }))
    }
}
