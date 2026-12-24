//! [`SubjectTree`] — a top-level subject, ready to be written.

use {
    super::{
        build::Builder,
        collection::Members,
        node::{Node, NodeId, Property},
        sort::Sorter,
    },
    crate::{OrderingError, OrderingLimits, key::SortKey},
    rdf_structural_model::{Subject, Triple},
};

/// A top-level subject with its statements and, nested in them, the
/// statements of the blank nodes that it refers to, all in document order.
#[derive(Debug)]
pub struct SubjectTree {
    // bounded: by the byte limit of one subject.
    pub(super) nodes: Vec<Node>,
    pub(super) collections: Vec<bool>,
}

impl SubjectTree {
    pub(crate) fn new(
        top: Subject,
        triples: Vec<Triple>,
        limits: OrderingLimits,
    ) -> Result<Self, OrderingError> {
        let mut sorter = Sorter::new(Builder::build(top, triples), limits)?;
        let collections = sorter.sort_values(Members::Resources)?;
        Ok(Self {
            nodes: sorter.into_document_order(),
            collections,
        })
    }

    /// The place of a top-level blank node among the others.
    pub(crate) fn content_key(
        top: &Subject,
        triples: Vec<Triple>,
        limits: OrderingLimits,
    ) -> Result<SortKey, OrderingError> {
        let nodes = Builder::build(top.clone(), triples);
        let mut sorter = Sorter::new(nodes, limits)?;
        let collections = sorter.sort_values(Members::Any)?;
        sorter.key(&collections)
    }

    /// The top-level subject itself.
    #[must_use]
    pub const fn top(&self) -> NodeId {
        NodeId(0)
    }

    /// The IRI or blank node of a node.
    #[must_use]
    pub fn subject(&self, node: NodeId) -> &Subject {
        &self.nodes[node.0].subject
    }

    /// The properties of a node in document order. A blank node can have
    /// none.
    #[must_use]
    pub fn properties(&self, node: NodeId) -> &[Property] {
        &self.nodes[node.0].properties
    }
}
