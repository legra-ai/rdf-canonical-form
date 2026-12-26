//! [`LabellingStage`] — labels for all blank nodes, for formats of lines.

use {
    crate::{
        Comment, CommentPlace, OrderingError, OrderingLimits,
        boxed::Boxed,
        comment::PlacedComment,
        entry::{Entry, InGraph, Item, name_of},
        labels::{LabelScope, LabelledNodes, Mentions, Renaming, Waiting},
        row::Retained,
        session::Sorting,
        stage::OrderingStage,
    },
    iri_rfc3987::Iri,
    rdf_structural_model::{BlankNodeId, GraphName, Quad, Subject},
    sort_governor::SorterHandle,
};

/// A part of a document: a statement, or a comment with its graph and place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    /// A statement.
    Statement(Quad),
    /// A comment.
    Comment(GraphName, CommentPlace, Comment),
}

impl Part {
    fn entry(self) -> Entry {
        let (graph, item) = match self {
            Self::Statement(quad) => {
                let (triple, graph) = quad.into_parts();
                (graph, Item::Statement(triple))
            }
            Self::Comment(graph, place, comment) => {
                let comment = PlacedComment { place, comment };
                (graph, Item::Comment(Box::new(comment)))
            }
        };
        let graph = name_of(graph).map(Box::new);
        Entry { graph, item }
    }

    fn of(Entry { graph, item }: Entry) -> Option<Self> {
        let graph = Self::graph(graph);
        match item {
            Item::Statement(triple) => Some(Self::Statement(Quad::new(triple, graph))),
            Item::Comment(comment) => {
                let PlacedComment { place, comment } = *comment;
                Some(Self::Comment(graph, place, comment))
            }
            // Nothing puts them in.
            Item::Graph | Item::GraphComment(..) => None,
        }
    }

    fn graph(graph: InGraph) -> GraphName {
        match graph.map(|name| *name) {
            None => GraphName::Default,
            Some(Subject::Iri(iri)) => GraphName::Iri(iri),
            Some(Subject::BlankNode(node)) => GraphName::BlankNode(node),
            Some(Subject::Extension(never)) => match never {},
        }
    }
}

/// Gives every blank node of a dataset a label of form 1.
///
/// This is for N-Triples and N-Quads, which write every blank node by its
/// label. [`OrderingStage`] labels only those that cannot be nested. The
/// labels say what the node says, as they do there, so a change of one
/// statement does not number the others anew. They depend on the dataset
/// alone, and not on the order of the statements, the labels in the source or
/// the comments. Only if nothing in the dataset tells two blank nodes apart,
/// the one whose label comes first in the source stays the first.
///
/// What has no blank node comes back at once, so a large document without
/// them passes through without being sorted. The order of the statements is
/// left to the caller.
pub struct LabellingStage {
    sorter: SorterHandle,
    limits: OrderingLimits,
    waiting: Option<Box<Labels>>,
}

struct Labels {
    waiting: Waiting,
    nodes: Sorting<BlankNodeId<String>, BlankNodeId<String>>,
}

impl LabellingStage {
    /// A stage whose sorts are admitted, budgeted and spilled by `sorter`.
    /// Of `limits`, those for connected blank nodes count.
    #[must_use]
    pub const fn new(sorter: SorterHandle, limits: OrderingLimits) -> Self {
        Self {
            sorter,
            limits,
            waiting: None,
        }
    }

    /// The scope of the blank nodes that have a label. A writer can keep the
    /// labels of this scope as they are.
    #[must_use]
    pub fn scope() -> Iri<String> {
        LabelScope::iri()
    }

    /// Add a part. It is returned if it has no blank node. If not, it comes
    /// from [`LabelledDataset::next`], and a repeated statement comes once.
    /// Comments are told apart by their position alone, as in
    /// [`OrderingStage::comment`]: no two may start at the same one.
    ///
    /// # Errors
    ///
    /// [`OrderingError::ReservedScope`] for a blank node whose scope this
    /// crate uses itself, [`Budget::TripleDepth`](crate::Budget::TripleDepth),
    /// and the errors of the sorts.
    pub async fn insert(&mut self, part: Part) -> Result<Option<Part>, OrderingError> {
        let entry = part.entry();
        OrderingStage::check(&entry)?;
        // bounded: by the terms of one statement.
        let mut nodes = Vec::new();
        entry.each_node(&mut |node| nodes.push(node.clone()));
        if nodes.is_empty() {
            return Ok(Part::of(entry));
        }
        let labels = if let Some(labels) = &mut self.waiting {
            labels
        } else {
            let labels = Box::pin(Labels::open(&self.sorter, self.limits)).await?;
            self.waiting.insert(Box::new(labels))
        };
        if matches!(entry.item, Item::Statement(_)) {
            for node in nodes {
                let bytes = 2 * node.retained_bytes();
                labels.nodes.push(node.clone(), node, bytes).await?;
            }
        }
        labels.waiting.push(entry).await?;
        Ok(None)
    }

    /// Find the labels.
    ///
    /// # Errors
    ///
    /// [`OrderingError::Budget`] when they take too much memory or work, and
    /// the errors of the sorts.
    pub async fn finish(self) -> Result<LabelledDataset, OrderingError> {
        let Some(labels) = self.waiting else {
            return Ok(LabelledDataset(None));
        };
        let Labels { waiting, nodes } = *labels;
        let nodes = nodes.finish().await?;
        let (renaming, labels) = Boxed::make(|| waiting.finish(nodes)).await?;
        labels.close().await?;
        Ok(LabelledDataset(Some(renaming)))
    }
}

impl Labels {
    async fn open(sorter: &SorterHandle, limits: OrderingLimits) -> Result<Self, OrderingError> {
        Ok(Self {
            waiting: Waiting::open(sorter, limits, LabelledNodes::All).await?,
            nodes: Sorting::open(sorter, "nodes to label", true).await?,
        })
    }
}

/// The parts with blank nodes, which have their labels now.
pub struct LabelledDataset(Option<Renaming>);

impl LabelledDataset {
    /// The next part, in no particular order.
    ///
    /// A comment on a blank node that no statement has keeps that node as it
    /// is in the source.
    ///
    /// # Errors
    ///
    /// The errors of the sorts.
    pub async fn next(&mut self) -> Result<Option<Part>, OrderingError> {
        let Some(renaming) = &mut self.0 else {
            return Ok(None);
        };
        Ok(renaming.next().await?.and_then(Part::of))
    }
}
