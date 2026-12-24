//! The parts of a tree: nodes, properties and values.

use {
    super::encode::KeyEncoder,
    crate::{row::Tagged, text::Utf16Order},
    iri_rfc3987::Iri,
    rdf_structural_model::{Literal, Subject},
    std::{cmp::Ordering, collections::BTreeSet},
};

/// A node of one [`SubjectTree`](super::SubjectTree).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(pub(super) usize);

/// A subject and its statements.
#[derive(Debug)]
pub(super) struct Node {
    pub(super) subject: Subject,
    // bounded: by the byte limit of the top-level subject.
    pub(super) properties: Vec<Property>,
}

/// A property of a node with all its values, in document order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Property {
    pub(super) predicate: Iri<String>,
    // bounded: by the byte limit of the top-level subject.
    pub(super) values: Vec<Value>,
}

impl Property {
    /// The IRI of the property.
    #[must_use]
    pub const fn predicate(&self) -> &Iri<String> {
        &self.predicate
    }

    /// The values, at least one.
    #[must_use]
    pub fn values(&self) -> &[Value] {
        &self.values
    }
}

/// The object of a statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    /// An IRI.
    Iri(Iri<String>),
    /// A literal.
    Literal(Literal<String>),
    /// A blank node, which is written in this place.
    Node(NodeId),
}

impl Value {
    pub(super) fn node(&self) -> Option<NodeId> {
        match self {
            Self::Node(node) => Some(*node),
            _ => None,
        }
    }

    pub(super) fn is_iri(&self, iri: &str) -> bool {
        matches!(self, Self::Iri(value) if value.as_str() == iri)
    }

    /// The text that the order compares first; `None` for a blank node.
    pub(super) fn text(&self) -> Option<&str> {
        match self {
            Self::Iri(iri) => Some(iri.as_str()),
            Self::Literal(literal) => Some(literal.lexical()),
            Self::Node(_) => None,
        }
    }

    /// The order of IRIs and literals, which [`KeyEncoder`] also encodes:
    /// by text; then the literals with a language, by that language; then
    /// the others, by datatype. Blank nodes compare as equal.
    pub(super) fn compare(&self, other: &Self) -> Ordering {
        let (Some(left), Some(right)) = (self.text(), other.text()) else {
            return self.text().is_none().cmp(&other.text().is_none());
        };
        Utf16Order::compare(left, right).then_with(|| {
            let (left, right) = (self.kind(), other.kind());
            left.0.cmp(&right.0).then_with(|| {
                // A language compares as if a closing bracket followed it.
                let end = |kind| if kind == KeyEncoder::TAGGED { "]" } else { "" };
                let (left_end, right_end) = (end(left.0), end(right.0));
                left.1
                    .bytes()
                    .chain(left_end.bytes())
                    .cmp(right.1.bytes().chain(right_end.bytes()))
            })
        })
    }

    /// Keep one of the literals that differ only in the case of their
    /// language, which are one term. The first in order stays.
    pub(super) fn drop_respelled(values: &mut Vec<Self>) {
        let is_tagged = |value: &&Self| value.kind().0 == KeyEncoder::TAGGED;
        if values.iter().filter(is_tagged).nth(1).is_none() {
            return;
        }
        // bounded: by the values themselves.
        let mut kept = BTreeSet::new();
        values.retain(|value| match value {
            Self::Literal(literal) => kept.insert(literal.clone()),
            _ => true,
        });
    }

    /// What tells two values with the same text apart: a marker, and the
    /// language or datatype.
    pub(super) fn kind(&self) -> (u8, &str) {
        match self {
            Self::Literal(literal) => match literal.language() {
                Some(language) => (KeyEncoder::TAGGED, language.as_str()),
                None => (KeyEncoder::TYPED, literal.metadata().datatype().as_str()),
            },
            Self::Iri(_) | Self::Node(_) => (KeyEncoder::RESOURCE, ""),
        }
    }
}
