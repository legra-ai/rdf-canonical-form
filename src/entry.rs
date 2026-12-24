//! [`Entry`] — what the sorts of statements hold.

use {
    crate::{
        comment::PlacedComment,
        labels::{Mentions, Renames},
        row::{Retained, StatementDigest},
    },
    rdf_structural_model::{BlankNodeId, Subject, Triple},
    serde::{Deserialize, Serialize},
};

/// A statement, or a comment that goes where the statements of its subject
/// go.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[expect(
    clippy::large_enum_variant,
    reason = "almost every entry is a statement"
)]
pub(crate) enum Entry {
    Statement(Triple),
    Comment(Box<PlacedComment>),
}

impl Entry {
    pub(crate) const fn subject(&self) -> &Subject {
        match self {
            Self::Statement(triple) => triple.subject(),
            Self::Comment(comment) => comment.place.subject(),
        }
    }

    pub(crate) fn digest(&self) -> StatementDigest {
        match self {
            Self::Statement(triple) => StatementDigest::of(triple),
            Self::Comment(comment) => StatementDigest::of_comment(comment.ordinal()),
        }
    }
}

impl Mentions for Entry {
    fn each_node<'a>(&'a self, see: &mut dyn FnMut(&'a BlankNodeId<String>)) {
        match self {
            Self::Statement(triple) => triple.each_node(see),
            Self::Comment(comment) => comment.place.each_node(see),
        }
    }

    fn rename(self, renames: &Renames) -> Self {
        match self {
            Self::Statement(triple) => Self::Statement(triple.rename(renames)),
            Self::Comment(comment) => {
                let PlacedComment { place, comment } = *comment;
                let place = place.rename(renames);
                Self::Comment(Box::new(PlacedComment { place, comment }))
            }
        }
    }
}

impl Retained for Entry {
    fn retained_bytes(&self) -> usize {
        match self {
            Self::Statement(triple) => triple.retained_bytes(),
            Self::Comment(comment) => comment.retained_bytes(),
        }
    }
}

/// A top-level subject with all statements and comments that go under it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Group {
    pub(crate) top: Subject,
    // bounded: both by the byte limit of one subject.
    pub(crate) triples: Vec<Triple>,
    pub(crate) comments: Vec<PlacedComment>,
}

impl Group {
    pub(crate) const fn new(top: Subject) -> Self {
        Self {
            top,
            triples: Vec::new(),
            comments: Vec::new(),
        }
    }

    pub(crate) fn add(&mut self, entry: Entry) {
        match entry {
            Entry::Statement(triple) => self.triples.push(triple),
            Entry::Comment(comment) => self.comments.push(*comment),
        }
    }
}

impl Retained for Group {
    fn retained_bytes(&self) -> usize {
        let triples = self.triples.iter().map(Retained::retained_bytes);
        let comments = self.comments.iter().map(Retained::retained_bytes);
        self.top.retained_bytes() + triples.sum::<usize>() + comments.sum::<usize>()
    }
}
