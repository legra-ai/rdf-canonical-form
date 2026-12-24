//! [`Mentions`] — the blank nodes in a statement, those in triple terms
//! included.

use {
    rdf_structural_model::{BlankNodeId, Subject, Term, Triple},
    serde::{Deserialize, Serialize},
    std::collections::BTreeMap,
};

/// Identifies a blank node of the source in few bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) struct NodeDigest(#[serde(with = "serde_bytes")] [u8; 32]);

impl NodeDigest {
    pub(super) fn of(node: &BlankNodeId<String>) -> Self {
        let mut hasher = blake3::Hasher::new();
        hasher.update(&(node.scope().as_str().len() as u64).to_le_bytes());
        hasher.update(node.scope().as_str().as_bytes());
        hasher.update(node.label().as_bytes());
        Self(*hasher.finalize().as_bytes())
    }

    pub(super) const fn bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

/// The new names of the blank nodes of one statement.
// bounded: by the terms of one statement.
pub(super) type Renames = BTreeMap<NodeDigest, BlankNodeId<String>>;

/// A statement or term that can have blank nodes in it.
pub(crate) trait Mentions {
    /// Call `see` with every blank node, in the order of the terms.
    fn each_node<'a>(&'a self, see: &mut dyn FnMut(&'a BlankNodeId<String>));

    /// Replace the blank nodes that `renames` has.
    fn rename(self, renames: &Renames) -> Self;
}

impl Mentions for Subject {
    fn each_node<'a>(&'a self, see: &mut dyn FnMut(&'a BlankNodeId<String>)) {
        if let Self::BlankNode(node) = self {
            see(node);
        }
    }

    fn rename(self, renames: &Renames) -> Self {
        match self {
            Self::BlankNode(node) => Self::BlankNode(node.rename(renames)),
            other => other,
        }
    }
}

impl Mentions for BlankNodeId<String> {
    fn each_node<'a>(&'a self, see: &mut dyn FnMut(&'a Self)) {
        see(self);
    }

    fn rename(self, renames: &Renames) -> Self {
        let new = renames.get(&NodeDigest::of(&self));
        new.cloned().unwrap_or(self)
    }
}

impl Mentions for Term {
    fn each_node<'a>(&'a self, see: &mut dyn FnMut(&'a BlankNodeId<String>)) {
        match self {
            Self::BlankNode(node) => see(node),
            Self::Triple(nested) => nested.each_node(see),
            Self::Iri(_) | Self::Literal(_) => {}
            Self::Extension(never) => match *never {},
        }
    }

    fn rename(self, renames: &Renames) -> Self {
        match self {
            Self::BlankNode(node) => Self::BlankNode(node.rename(renames)),
            Self::Triple(nested) => Self::triple((*nested).clone().rename(renames)),
            other => other,
        }
    }
}

impl Mentions for Triple {
    fn each_node<'a>(&'a self, see: &mut dyn FnMut(&'a BlankNodeId<String>)) {
        self.subject().each_node(see);
        self.object().each_node(see);
    }

    fn rename(self, renames: &Renames) -> Self {
        let (subject, predicate, object) = self.into_parts();
        Self::new(subject.rename(renames), predicate, object.rename(renames))
    }
}
