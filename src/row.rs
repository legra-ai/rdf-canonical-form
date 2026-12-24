//! The rows of the external sorts.

use {
    crate::{entry::Entry, key::SortKey},
    iri_rfc3987::Iri,
    rdf_structural_model::{
        BlankNodeId, LanguageTag, Literal, LiteralFacets, Subject, Term, Triple,
    },
    serde::{Deserialize, Serialize},
};

/// Identifies a statement among all others, spelling included.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) struct StatementDigest(#[serde(with = "serde_bytes")] [u8; 32]);

impl StatementDigest {
    pub(crate) fn of(triple: &Triple) -> Self {
        let mut hasher = Preimage::default();
        match triple.subject() {
            Subject::Iri(iri) => hasher.part(0, iri.as_str()),
            Subject::BlankNode(node) => hasher.blank(node),
            Subject::Extension(never) => match *never {},
        }
        hasher.part(0, triple.predicate().as_str());
        match triple.object() {
            Term::Iri(iri) => hasher.part(0, iri.as_str()),
            Term::BlankNode(node) => hasher.blank(node),
            Term::Literal(literal) => hasher.literal(literal),
            Term::Triple(nested) => {
                hasher.0.update(&Self::of(nested).0);
            }
            Term::Extension(never) => match *never {},
        }
        Self(*hasher.0.finalize().as_bytes())
    }

    /// Of a comment, which its place in the source identifies.
    pub(crate) fn of_comment(ordinal: u64) -> Self {
        let mut hasher = Preimage::default();
        hasher.part(6, &ordinal.to_string());
        Self(*hasher.0.finalize().as_bytes())
    }

    pub(crate) const fn into_bytes(self) -> [u8; 32] {
        self.0
    }
}

/// The hashed form of a statement: parts with a kind and a length.
#[derive(Default)]
struct Preimage(blake3::Hasher);

impl Preimage {
    fn part(&mut self, kind: u8, text: &str) {
        self.0.update(&[kind]);
        self.0.update(&(text.len() as u64).to_le_bytes());
        self.0.update(text.as_bytes());
    }

    fn blank(&mut self, node: &BlankNodeId<String>) {
        self.part(1, node.scope().as_str());
        self.part(1, node.label());
    }

    fn literal(&mut self, literal: &Literal<String>) {
        self.part(2, literal.lexical());
        self.part(3, literal.metadata().datatype().as_str());
        if let Some(language) = literal.language() {
            self.part(4, language.as_str());
        }
        if let LiteralFacets::Directional { direction, .. } = literal.metadata().facets() {
            self.part(5, direction.as_str());
        }
    }
}

/// Orders statements by subject, the IRIs first, and brings equal
/// statements together.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) struct StatementKey {
    blank_subject: Option<BlankNodeId<String>>,
    digest: StatementDigest,
}

impl StatementKey {
    pub(crate) fn of(entry: &Entry) -> Self {
        let blank_subject = match entry.subject() {
            Subject::BlankNode(node) => Some(node.clone()),
            _ => None,
        };
        Self {
            blank_subject,
            digest: entry.digest(),
        }
    }

    /// The memory that the key of `entry` takes.
    pub(crate) fn bytes(entry: &Entry) -> usize {
        size_of::<Self>() + entry.subject().retained_bytes()
    }
}

/// A mention of a blank node other than as a subject, ordered by that node.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) struct ReferenceRow {
    pub(crate) node: BlankNodeId<String>,
    pub(crate) place: ReferencePlace,
}

/// Where a statement refers to a blank node.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) enum ReferencePlace {
    /// In a triple term, where the node cannot be nested, of a statement with
    /// this subject. These rows come first.
    TripleTerm(Subject),
    /// The object itself.
    Object(Referrer),
}

impl ReferencePlace {
    /// The subject of the statement.
    pub(crate) const fn subject(&self) -> &Subject {
        match self {
            Self::TripleTerm(subject) => subject,
            Self::Object(referrer) => &referrer.subject,
        }
    }
}

/// A statement whose object is a blank node.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) struct Referrer {
    pub(crate) subject: Subject,
    pub(crate) property: Iri<String>,
}

/// How far up the references of a blank node have been followed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct AncestorRow {
    pub(crate) node: BlankNodeId<String>,
    /// The subject of the one statement that refers to the node.
    pub(crate) parent: Subject,
    pub(crate) ancestor: Subject,
    /// Whether nothing refers to the ancestor, or it is an IRI.
    pub(crate) is_top: bool,
}

/// Orders statements by the top-level subject they are written under.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) struct PlacedKey {
    pub(crate) tier: Tier,
    pub(crate) top: SortKey,
    pub(crate) digest: StatementDigest,
}

/// The groups of top-level subjects, in document order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) enum Tier {
    Ontology,
    Iri,
    BlankNode,
}

/// An entry and the top-level subject it is written under.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct PlacedRow {
    /// `None` when it is the subject of the statement itself.
    top: Option<Subject>,
    entry: Entry,
}

impl PlacedRow {
    pub(crate) fn new(top: Option<Subject>, entry: Entry) -> Self {
        Self { top, entry }
    }

    pub(crate) fn top(&self) -> &Subject {
        self.top.as_ref().unwrap_or(self.entry.subject())
    }

    pub(crate) fn into_entry(self) -> Entry {
        self.entry
    }
}

/// The language of a literal, with or without a base direction.
pub(crate) trait Tagged {
    fn language(&self) -> Option<&LanguageTag>;
}

impl Tagged for Literal<String> {
    fn language(&self) -> Option<&LanguageTag> {
        match self.metadata().facets() {
            LiteralFacets::None => None,
            LiteralFacets::Language(language) | LiteralFacets::Directional { language, .. } => {
                Some(language)
            }
        }
    }
}

/// The memory a value takes, inline and on the heap.
pub(crate) trait Retained {
    fn retained_bytes(&self) -> usize;
}

impl Retained for BlankNodeId<String> {
    fn retained_bytes(&self) -> usize {
        size_of::<Self>() + self.scope().as_str().len() + self.label().len()
    }
}

impl Retained for ReferenceRow {
    fn retained_bytes(&self) -> usize {
        let property = match &self.place {
            ReferencePlace::TripleTerm(_) => 0,
            ReferencePlace::Object(referrer) => referrer.property.as_str().len(),
        };
        size_of::<Self>()
            + self.node.retained_bytes()
            + self.place.subject().retained_bytes()
            + property
    }
}

impl Retained for Subject {
    fn retained_bytes(&self) -> usize {
        size_of::<Self>()
            + match self {
                Self::Iri(iri) => iri.as_str().len(),
                Self::BlankNode(node) => node.scope().as_str().len() + node.label().len(),
                Self::Extension(never) => match *never {},
            }
    }
}

impl Retained for Triple {
    fn retained_bytes(&self) -> usize {
        let object = match self.object() {
            Term::Iri(iri) => iri.as_str().len(),
            Term::BlankNode(node) => node.scope().as_str().len() + node.label().len(),
            Term::Literal(literal) => {
                let metadata = literal.metadata();
                literal.lexical().len()
                    + metadata.datatype().as_str().len()
                    + literal.language().map_or(0, |tag| tag.as_str().len())
            }
            Term::Triple(nested) => nested.retained_bytes(),
            Term::Extension(never) => match *never {},
        };
        size_of::<Self>()
            + self.subject().retained_bytes()
            + self.predicate().as_str().len()
            + object
    }
}

impl Retained for PlacedRow {
    fn retained_bytes(&self) -> usize {
        self.entry.retained_bytes() + self.top.as_ref().map_or(0, Retained::retained_bytes)
    }
}

impl Retained for AncestorRow {
    fn retained_bytes(&self) -> usize {
        self.node.retained_bytes() + self.parent.retained_bytes() + self.ancestor.retained_bytes()
    }
}
