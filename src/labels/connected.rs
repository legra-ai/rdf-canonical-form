//! [`Connected`] — tells which statements the labels do not depend on.

use rdf_structural_model::{BlankNodeId, Subject};

/// The top-level subjects with a blank node that has a label, or that is
/// connected to one.
///
/// A blank node without a label is nested in one place, so nothing connects
/// the blank nodes under one top-level subject to others but the nodes with a
/// label. A statement under a subject that is not in this set therefore says
/// nothing about a label.
///
/// This is a Bloom filter: it takes the same memory for every graph, and may
/// have a subject that was not added. The statements of such a subject take
/// more work, and get the same place.
pub(crate) struct Connected {
    // bounded: `WORDS` words.
    bits: Box<[u64]>,
}

impl Connected {
    /// One mebibyte.
    const WORDS: usize = 1 << 17;
    const HASHES: usize = 3;

    pub(super) fn new() -> Self {
        Self {
            bits: vec![0; Self::WORDS].into_boxed_slice(),
        }
    }

    pub(super) fn add(&mut self, subject: &Subject) {
        self.set(Self::subject(subject));
    }

    pub(super) fn add_node(&mut self, node: &BlankNodeId<String>) {
        self.set(Self::node(node));
    }

    pub(super) fn may_have(&self, subject: &Subject) -> bool {
        self.get(Self::subject(subject))
    }

    pub(super) fn may_have_node(&self, node: &BlankNodeId<String>) -> bool {
        self.get(Self::node(node))
    }

    fn subject(subject: &Subject) -> blake3::Hash {
        match subject {
            Subject::Iri(iri) => blake3::hash(iri.as_str().as_bytes()),
            Subject::BlankNode(node) => Self::node(node),
            Subject::Extension(never) => match *never {},
        }
    }

    fn node(node: &BlankNodeId<String>) -> blake3::Hash {
        let mut hasher = blake3::Hasher::new();
        hasher.update(node.scope().as_str().as_bytes());
        // No IRI has a space.
        hasher.update(b" ").update(node.label().as_bytes());
        hasher.finalize()
    }

    /// The word and the bit in it for each part of the hash.
    fn places(hash: &blake3::Hash) -> impl Iterator<Item = (usize, u64)> {
        let (parts, _) = hash.as_bytes().as_chunks::<4>();
        parts.iter().take(Self::HASHES).map(|part| {
            let place = u32::from_le_bytes(*part);
            let word = (place >> 6) as usize % Self::WORDS;
            (word, 1 << (place & 63))
        })
    }

    fn set(&mut self, hash: blake3::Hash) {
        for (word, bit) in Self::places(&hash) {
            self.bits[word] |= bit;
        }
    }

    fn get(&self, hash: blake3::Hash) -> bool {
        Self::places(&hash).all(|(word, bit)| self.bits[word] & bit != 0)
    }
}
