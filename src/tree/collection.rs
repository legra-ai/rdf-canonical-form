//! Which blank nodes are RDF collections.

use {
    super::{
        node::{Node, NodeId},
        subject::SubjectTree,
        value::Value,
    },
    crate::{
        DocumentOrder,
        vocabulary::{RDF_FIRST, RDF_NIL, RDF_REST, RDF_TYPE},
    },
};

/// What counts as a collection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Members {
    /// Any term. Top-level blank nodes compare with this.
    Any,
    /// IRIs and blank nodes only, because `rdf:parseType="Collection"` has
    /// no place for a literal. Everything nested is ordered and written with
    /// this.
    Resources,
    /// Any term, but every cell has one member and nothing else. Form 1
    /// writes all other cells as the blank nodes that they are.
    Exact,
}

impl Members {
    /// What is written as a collection.
    pub(super) const fn written(order: DocumentOrder) -> Self {
        match order {
            DocumentOrder::RdfToolkit => Self::Resources,
            DocumentOrder::Form1 => Self::Exact,
        }
    }

    /// What is compared as a collection when it is a top-level subject.
    pub(super) const fn compared(order: DocumentOrder) -> Self {
        match order {
            DocumentOrder::RdfToolkit => Self::Any,
            DocumentOrder::Form1 => Self::Exact,
        }
    }

    /// For each node, whether it is a collection.
    pub(super) fn collections(self, nodes: &[Node]) -> Vec<bool> {
        let mut found = vec![false; nodes.len()];
        for (at, node) in nodes.iter().enumerate().rev() {
            found[at] = self.is_collection(node, &found);
        }
        found
    }

    /// Whether `node` has a single `rdf:rest`, a collection or `rdf:nil`, and
    /// otherwise only `rdf:first` and `rdf:type`. `found` holds the answer
    /// for the nodes nested in it.
    fn is_collection(self, node: &Node, found: &[bool]) -> bool {
        let known = node
            .properties
            .iter()
            .all(|property| matches!(property.predicate.as_str(), RDF_FIRST | RDF_REST | RDF_TYPE));
        let members = node.values(RDF_FIRST);
        let is_accepted = match self {
            Self::Any => true,
            Self::Resources => !members.iter().any(|it| matches!(it, Value::Literal(_))),
            Self::Exact => members.len() == 1 && node.values(RDF_TYPE).is_empty(),
        };
        known
            && is_accepted
            && match node.values(RDF_REST) {
                [Value::Node(rest)] => found[rest.0],
                [rest] => rest.is_iri(RDF_NIL),
                _ => false,
            }
    }
}

impl Node {
    pub(super) fn values(&self, predicate: &str) -> &[Value] {
        self.properties
            .iter()
            .find(|property| property.predicate.as_str() == predicate)
            .map_or(&[], |property| &property.values)
    }

    /// The next cell of a collection.
    pub(super) fn rest(&self) -> Option<NodeId> {
        self.values(RDF_REST).first().and_then(Value::node)
    }
}

/// What a collection says that `rdf:parseType="Collection"` cannot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CollectionLoss {
    /// A cell with no `rdf:first`, or with several.
    #[error("a cell of the collection has {count} values of rdf:first")]
    Members {
        /// The number of `rdf:first` values.
        count: usize,
    },
    /// A cell with an explicit type.
    #[error("a cell of the collection has an rdf:type")]
    Type,
}

impl SubjectTree {
    /// The members of the collection that starts at `node`, or `None` when
    /// `node` is not a collection. In the order of rdf-toolkit a collection
    /// with a literal does not count as one, because
    /// `rdf:parseType="Collection"` has no place for it.
    ///
    /// # Errors
    ///
    /// [`CollectionLoss`] when the members are not all that the cells say. In
    /// form 1 they always are.
    #[must_use]
    pub fn collection(&self, node: NodeId) -> Option<Result<Vec<&Value>, CollectionLoss>> {
        self.collections[node.0].then(|| self.members(node))
    }

    fn members(&self, first: NodeId) -> Result<Vec<&Value>, CollectionLoss> {
        // bounded: one per cell, by the byte limit of the subject.
        let mut members = Vec::new();
        let mut next = Some(first);
        while let Some(cell) = next.map(|cell| &self.nodes[cell.0]) {
            if !cell.values(RDF_TYPE).is_empty() {
                return Err(CollectionLoss::Type);
            }
            let [member] = cell.values(RDF_FIRST) else {
                let count = cell.values(RDF_FIRST).len();
                return Err(CollectionLoss::Members { count });
            };
            members.push(member);
            next = cell.rest();
        }
        Ok(members)
    }
}
