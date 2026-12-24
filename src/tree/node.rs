//! The parts of a tree: nodes, properties and values.

use {super::value::Value, iri_rfc3987::Iri, rdf_structural_model::Subject};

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
