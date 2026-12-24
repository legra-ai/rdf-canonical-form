//! [`SubjectTree`] — a top-level subject, ready to be written.

use {
    super::{
        build::Builder,
        collection::Members,
        comment_keys::CommentKeys,
        comments::{NodeComments, Placement},
        node::{Node, NodeId, Property},
        sort::Sorter,
    },
    crate::{
        DocumentOrder, OrderingError, OrderingLimits, entry::Group, key::SortKey,
        labels::LabelScope,
    },
    rdf_structural_model::Subject,
    std::collections::BTreeMap,
};

/// A top-level subject with its statements and, nested in them, the
/// statements of the blank nodes that it refers to, all in document order.
#[derive(Debug)]
pub struct SubjectTree {
    // bounded: by the byte limit of one subject.
    pub(super) nodes: Vec<Node>,
    pub(super) collections: Vec<bool>,
    comments: BTreeMap<NodeId, NodeComments>,
}

impl SubjectTree {
    pub(crate) fn new(
        group: Group,
        order: DocumentOrder,
        limits: OrderingLimits,
    ) -> Result<Self, OrderingError> {
        let Group {
            top,
            triples,
            comments,
        } = group;
        let nodes = Builder::build(top, triples, order);
        let keys = CommentKeys::of(&comments);
        let mut sorter = Sorter::new(nodes, keys, order, limits)?;
        let collections = sorter.sort_values(Members::written(order))?;
        let nodes = sorter.into_document_order();
        let comments = Placement::of(&nodes, comments);
        Ok(Self {
            nodes,
            collections,
            comments,
        })
    }

    /// The place of a top-level blank node among the others.
    pub(crate) fn content_key(
        group: Group,
        order: DocumentOrder,
        limits: OrderingLimits,
    ) -> Result<SortKey, OrderingError> {
        let nodes = Builder::build(group.top, group.triples, order);
        let keys = CommentKeys::of(&group.comments);
        let mut sorter = Sorter::new(nodes, keys, order, limits)?;
        let collections = sorter.sort_values(Members::compared(order))?;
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

    /// The label of a node that is a blank node and that a statement refers to
    /// with [`Value::Label`](crate::Value::Label). Only a top-level subject
    /// can have one.
    #[must_use]
    pub fn label(&self, node: NodeId) -> Option<&str> {
        match self.subject(node) {
            Subject::BlankNode(node) if LabelScope::has(node) => Some(node.label()),
            _ => None,
        }
    }

    /// The properties of a node in document order. A blank node can have
    /// none.
    #[must_use]
    pub fn properties(&self, node: NodeId) -> &[Property] {
        &self.nodes[node.0].properties
    }

    /// The comments of a node, if it has any.
    #[must_use]
    pub fn comments(&self, node: NodeId) -> Option<&NodeComments> {
        self.comments.get(&node)
    }

    /// Whether any node has a comment.
    #[must_use]
    pub fn has_comments(&self) -> bool {
        !self.comments.is_empty()
    }
}
