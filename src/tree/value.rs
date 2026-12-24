//! [`Value`] — the object of a statement.

use {
    super::{content_key::ValueOrder, encode::KeyEncoder, node::NodeId},
    crate::{DocumentOrder, row::Tagged, text::Utf16Order},
    iri_rfc3987::Iri,
    rdf_structural_model::{BlankNodeId, Literal, Term, Triple},
    std::{cmp::Ordering, collections::HashSet},
};

/// The object of a statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    /// An IRI.
    Iri(Iri<String>),
    /// A literal.
    Literal(Literal<String>),
    /// A triple term. Form 1 alone has them.
    Triple(Box<Triple>),
    /// A blank node that is written by its label. Form 1 alone has them. The
    /// statements about it are those of the subject with this label, if it
    /// has any.
    Label(BlankNodeId<String>),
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
            Self::Triple(_) | Self::Label(_) | Self::Node(_) => None,
        }
    }

    /// The order of rdf-toolkit for IRIs and literals, which [`KeyEncoder`] also encodes:
    /// by text; then the literals with a language, by that language; then
    /// the others, by datatype. Blank nodes compare as equal.
    pub(super) fn compare(&self, other: &Self, order: DocumentOrder) -> Ordering {
        if order == DocumentOrder::Form1 {
            return ValueOrder::compare(self, other);
        }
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

    /// Keep one of the terms that differ only in the case of their
    /// language, which are one term. The first in order stays.
    pub(super) fn drop_respelled(values: &mut Vec<Self>) {
        let is_tagged = |value: &&Self| {
            matches!(value, Self::Triple(_)) || value.kind().0 == KeyEncoder::TAGGED
        };
        if values.iter().filter(is_tagged).nth(1).is_none() {
            return;
        }
        // bounded: by the values themselves.
        let mut kept = HashSet::new();
        values.retain(|value| match value {
            Self::Literal(literal) => kept.insert(Term::Literal(literal.clone())),
            Self::Triple(triple) => kept.insert(Term::Triple(triple.clone())),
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
            _ => (KeyEncoder::RESOURCE, ""),
        }
    }
}
