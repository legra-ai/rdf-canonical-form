//! The order of nodes that differ only in their comments.

use {
    super::{node::Node, value::Value},
    crate::{CommentPlace, comment::PlacedComment, row::StatementDigest},
    rdf_structural_model::{BlankNodeId, Subject, Term, Triple},
    std::collections::HashMap,
};

/// Tells nodes with the same content apart by the comments in them, so that
/// their order does not depend on the source.
///
/// A document that is written and read again must give the same keys. So they
/// are made in the order in which comments are written, and leave out what
/// writing may change: whether a comment is at the end of a line or above it.
#[derive(Default)]
pub(super) struct CommentKeys {
    /// The comments of each node itself.
    // bounded: by the nodes of one tree.
    own: HashMap<BlankNodeId<String>, OwnKey>,
}

#[derive(Default)]
struct OwnKey {
    comments: blake3::Hasher,
    /// Whether an empty line follows the comments above the subject. Only a
    /// top-level subject keeps those lines.
    lines: blake3::Hasher,
}

/// Where a comment is in the text of a node.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Section {
    Above,
    /// At this property or value.
    At([u8; 32]),
    End,
}

/// The order of the comments in one section.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Side {
    AboveValue,
    AboveSubject,
    Line,
}

impl CommentKeys {
    pub(super) fn of(comments: &[PlacedComment]) -> Self {
        // bounded: by the byte limit of the top-level subject.
        let mut sorted: Vec<_> = comments
            .iter()
            .filter_map(|it| {
                let (owner, section, side) = Self::section(&it.place)?;
                Some((section, side, it.ordinal(), owner, it))
            })
            .collect();
        sorted.sort_by_key(|(section, side, ordinal, ..)| (*section, *side, *ordinal));
        let mut keys = Self::default();
        for (section, _, _, owner, PlacedComment { place, comment }) in sorted {
            let own = keys.own.entry(owner.clone()).or_default();
            match section {
                Section::Above => own.comments.update(&[0]),
                Section::At(statement) => own.comments.update(&[1]).update(&statement),
                Section::End => own.comments.update(&[2]),
            };
            let text = comment.text();
            own.comments.update(&(text.len() as u64).to_le_bytes());
            own.comments.update(text.as_bytes());
            if matches!(place, CommentPlace::Subject(_)) {
                own.lines.update(&[u8::from(comment.is_detached())]);
            }
        }
        keys
    }

    pub(super) fn is_empty(&self) -> bool {
        self.own.is_empty()
    }

    /// The blank node that the comment is about, and where in it; `None` if
    /// it is not about one.
    fn section(place: &CommentPlace) -> Option<(&BlankNodeId<String>, Section, Side)> {
        let side = match place {
            CommentPlace::PropertyLine(..) | CommentPlace::ValueLine(_) => Side::Line,
            CommentPlace::Subject(_) => Side::AboveSubject,
            CommentPlace::Property(..) | CommentPlace::Value(_) | CommentPlace::End(_) => {
                Side::AboveValue
            }
        };
        let object = match place {
            CommentPlace::Value(triple) | CommentPlace::ValueLine(triple) => Some(triple.object()),
            _ => None,
        };
        // A comment on a blank node as a value belongs to that node here, for
        // it is what tells the node from its siblings.
        if let Some(Term::BlankNode(value)) = object {
            return Some((value, Section::Above, side));
        }
        let Subject::BlankNode(subject) = place.subject() else {
            return None;
        };
        let predicate = match place {
            CommentPlace::Subject(_) => return Some((subject, Section::Above, side)),
            CommentPlace::End(_) => return Some((subject, Section::End, side)),
            CommentPlace::Property(_, predicate) | CommentPlace::PropertyLine(_, predicate) => {
                predicate
            }
            CommentPlace::Value(triple) | CommentPlace::ValueLine(triple) => triple.predicate(),
        };
        // The label of the subject depends on the source.
        let stand_in = Subject::Iri(predicate.clone());
        let object = object.cloned();
        let object = object.unwrap_or_else(|| Term::Iri(predicate.clone()));
        let triple = Triple::new(stand_in, predicate.clone(), object);
        let digest = StatementDigest::of(&triple).into_bytes();
        Some((subject, Section::At(digest), side))
    }

    /// The key of the node at `at`, whose values are in order. `keys` has
    /// those of the nodes after it.
    pub(super) fn key(&self, nodes: &[Node], at: usize, keys: &[[u8; 32]]) -> [u8; 32] {
        let own = match &nodes[at].subject {
            Subject::BlankNode(label) => self.own.get(label),
            _ => None,
        };
        let mut hasher = own.map_or_else(blake3::Hasher::new, |it| it.comments.clone());
        let values = nodes[at].properties.iter().flat_map(|it| &it.values);
        for child in values.filter_map(Value::node) {
            hasher.update(&keys[child.0]);
        }
        if let (0, Some(own)) = (at, own) {
            hasher.update(own.lines.finalize().as_bytes());
        }
        *hasher.finalize().as_bytes()
    }
}
