//! The rows of the external sorts.

use {
    crate::key::SortKey,
    iri_rfc3987::Iri,
    rdf_structural_model::{
        BlankNodeId, LanguageTag, Literal, LiteralFacets, Subject, Term, Triple,
    },
    serde::{Deserialize, Serialize},
};

/// Identifies a statement among all others, spelling included.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) struct StatementDigest([u8; 32]);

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
    pub(crate) fn of(triple: &Triple) -> Self {
        let blank_subject = match triple.subject() {
            Subject::BlankNode(node) => Some(node.clone()),
            _ => None,
        };
        Self {
            blank_subject,
            digest: StatementDigest::of(triple),
        }
    }
}

/// A statement whose object is a blank node, ordered by that node.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) struct ReferenceRow {
    pub(crate) node: BlankNodeId<String>,
    pub(crate) subject: Subject,
    pub(crate) property: Iri<String>,
}

/// How far up the references of a blank node have been followed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct AncestorRow {
    pub(crate) node: BlankNodeId<String>,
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

/// A statement and the top-level subject it is written under.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct PlacedRow {
    /// `None` when it is the subject of the statement itself.
    top: Option<Subject>,
    triple: Triple,
}

impl PlacedRow {
    pub(crate) fn new(top: Option<Subject>, triple: Triple) -> Self {
        Self { top, triple }
    }

    pub(crate) fn top(&self) -> &Subject {
        self.top.as_ref().unwrap_or(self.triple.subject())
    }

    pub(crate) fn into_triple(self) -> Triple {
        self.triple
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
        self.triple.retained_bytes() + self.top.as_ref().map_or(0, Retained::retained_bytes)
    }
}
