//! Comments, and what each of them belongs to.

use {
    crate::{
        labels::{Mentions, Renames},
        row::Retained,
    },
    iri_rfc3987::Iri,
    rdf_structural_model::{BlankNodeId, DocumentPosition, Subject, Triple},
    serde::{Deserialize, Serialize},
    std::num::NonZeroU64,
};

/// One comment of a document, without the marks around it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comment {
    text: String,
    offset: u64,
    line: NonZeroU64,
    is_detached: bool,
}

impl Comment {
    /// A comment that starts at `position`. Its text is all that stands
    /// between the marks, white space included. It `is_detached` if there is
    /// an empty line between the comment and what comes after it.
    #[must_use]
    pub const fn new(text: String, position: DocumentPosition, is_detached: bool) -> Self {
        Self {
            text,
            offset: position.byte_offset(),
            line: position.line(),
            is_detached,
        }
    }

    /// The text between the marks.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Where the comment starts in its source.
    #[must_use]
    pub const fn position(&self) -> DocumentPosition {
        DocumentPosition::new(self.offset, self.line)
    }

    /// Whether an empty line follows.
    #[must_use]
    pub const fn is_detached(&self) -> bool {
        self.is_detached
    }

    /// The memory that the comment takes, inline and on the heap.
    #[must_use]
    pub fn bytes(&self) -> usize {
        size_of::<Self>() + self.text.len()
    }
}

/// What in the graph a comment belongs to. It moves with that when the order
/// changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CommentPlace {
    /// Above everything that is said about a subject.
    Subject(Subject),
    /// Above a property of a subject, with all its values.
    Property(Subject, Iri<String>),
    /// At the end of the line that has a property with several values.
    PropertyLine(Subject, Iri<String>),
    /// Above one value.
    Value(Triple),
    /// At the end of the line of one value.
    ValueLine(Triple),
    /// Below everything that is said about a subject. For a cell of a
    /// collection, below its member.
    End(Subject),
}

impl CommentPlace {
    /// The subject of the statements that the comment is about.
    #[must_use]
    pub const fn subject(&self) -> &Subject {
        match self {
            Self::Subject(subject)
            | Self::Property(subject, _)
            | Self::PropertyLine(subject, _)
            | Self::End(subject) => subject,
            Self::Value(triple) | Self::ValueLine(triple) => triple.subject(),
        }
    }
}

impl Mentions for CommentPlace {
    fn each_node<'a>(&'a self, see: &mut dyn FnMut(&'a BlankNodeId<String>)) {
        match self {
            Self::Value(triple) | Self::ValueLine(triple) => triple.each_node(see),
            _ => self.subject().each_node(see),
        }
    }

    fn rename(self, renames: &Renames) -> Self {
        match self {
            Self::Subject(subject) => Self::Subject(subject.rename(renames)),
            Self::Property(subject, property) => Self::Property(subject.rename(renames), property),
            Self::PropertyLine(subject, property) => {
                Self::PropertyLine(subject.rename(renames), property)
            }
            Self::Value(triple) => Self::Value(triple.rename(renames)),
            Self::ValueLine(triple) => Self::ValueLine(triple.rename(renames)),
            Self::End(subject) => Self::End(subject.rename(renames)),
        }
    }
}

/// Where a comment stands with a named graph of a dataset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GraphPlace {
    /// Above the graph.
    Above,
    /// At the end of the line that opens the graph.
    Line,
    /// Below everything that is in the graph.
    End,
}

/// Where a comment stands in a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocumentPlace {
    /// At the top.
    Start,
    /// Above the declaration of a prefix for this namespace.
    Prefix(String),
    /// At the end of the line that declares a prefix for this namespace.
    PrefixLine(String),
    /// With a part of the graph, or of the default graph of a dataset.
    Graph(Box<CommentPlace>),
    /// With a part of the graph with this name.
    InGraph(Box<Subject>, Box<CommentPlace>),
    /// With the graph with this name itself.
    OfGraph(Box<Subject>, GraphPlace),
    /// Below everything.
    End,
}

/// A comment and its place, as a row of the sorts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct PlacedComment {
    pub(crate) place: CommentPlace,
    pub(crate) comment: Comment,
}

impl PlacedComment {
    /// Two comments of one source never start at the same place.
    pub(crate) const fn ordinal(&self) -> u64 {
        self.comment.offset
    }
}

impl Retained for PlacedComment {
    fn retained_bytes(&self) -> usize {
        let place = match &self.place {
            CommentPlace::Value(triple) | CommentPlace::ValueLine(triple) => {
                triple.retained_bytes()
            }
            CommentPlace::Property(subject, property)
            | CommentPlace::PropertyLine(subject, property) => {
                subject.retained_bytes() + property.as_str().len()
            }
            CommentPlace::Subject(subject) | CommentPlace::End(subject) => subject.retained_bytes(),
        };
        size_of::<Self>() + place + self.comment.text.len()
    }
}
