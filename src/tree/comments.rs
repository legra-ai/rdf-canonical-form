//! The comments of a [`SubjectTree`](super::SubjectTree).

use {
    super::{
        node::{Node, NodeId},
        value::Value,
    },
    crate::{Comment, CommentPlace, comment::PlacedComment, row::StatementDigest},
    rdf_structural_model::{BlankNodeId, Subject, Term, Triple},
    std::collections::{BTreeMap, HashMap},
};

/// The comments of a node and of its own statements. Those of the nodes
/// nested in it are with those nodes.
#[derive(Debug, Default)]
pub struct NodeComments {
    // bounded: all by the byte limit of the top-level subject.
    above: Vec<Comment>,
    end: Vec<Comment>,
    properties: BTreeMap<usize, PropertyComments>,
}

impl NodeComments {
    /// Above the subject.
    #[must_use]
    pub fn above(&self) -> &[Comment] {
        &self.above
    }

    /// Below all properties.
    #[must_use]
    pub fn end(&self) -> &[Comment] {
        &self.end
    }

    /// Those of the property at this place in
    /// [`SubjectTree::properties`](super::SubjectTree::properties).
    #[must_use]
    pub fn property(&self, at: usize) -> Option<&PropertyComments> {
        self.properties.get(&at)
    }
}

/// The comments of a property and its values.
#[derive(Debug, Default)]
pub struct PropertyComments {
    // bounded: all by the byte limit of the top-level subject.
    above: Vec<Comment>,
    line: Vec<Comment>,
    values: BTreeMap<usize, ValueComments>,
}

impl PropertyComments {
    /// Above the property.
    #[must_use]
    pub fn above(&self) -> &[Comment] {
        &self.above
    }

    /// At the end of the line that has the property and all its values.
    #[must_use]
    pub fn line(&self) -> &[Comment] {
        &self.line
    }

    /// Those of the value at this place in
    /// [`Property::values`](super::Property::values).
    #[must_use]
    pub fn value(&self, at: usize) -> Option<&ValueComments> {
        self.values.get(&at)
    }

    /// Whether any value has a comment.
    #[must_use]
    pub fn has_values(&self) -> bool {
        !self.values.is_empty()
    }
}

/// The comments of one value.
#[derive(Debug, Default)]
pub struct ValueComments {
    // bounded: both by the byte limit of the top-level subject.
    pub(super) above: Vec<Comment>,
    pub(super) line: Vec<Comment>,
}

impl ValueComments {
    /// Above the value.
    #[must_use]
    pub fn above(&self) -> &[Comment] {
        &self.above
    }

    /// At the end of the line of the value.
    #[must_use]
    pub fn line(&self) -> &[Comment] {
        &self.line
    }
}

/// Finds the places of comments in a tree that is in order.
pub(super) struct Placement<'a> {
    nodes: &'a [Node],
    // bounded: by the nodes of one tree.
    by_label: HashMap<&'a BlankNodeId<String>, NodeId>,
    /// The places of the values of the properties that have come up.
    // bounded: by the values of one tree.
    values: HashMap<(NodeId, usize), HashMap<Term, usize>>,
}

impl<'a> Placement<'a> {
    /// Every one of `comments` gets a place in the result.
    pub(super) fn of(
        nodes: &'a [Node],
        mut comments: Vec<PlacedComment>,
    ) -> BTreeMap<NodeId, NodeComments> {
        let mut found = BTreeMap::<NodeId, NodeComments>::new();
        if comments.is_empty() {
            return found;
        }
        comments.sort_by_key(PlacedComment::ordinal);
        let mut by_label = HashMap::new();
        for (at, node) in nodes.iter().enumerate() {
            if let Subject::BlankNode(label) = &node.subject {
                by_label.insert(label, NodeId(at));
            }
        }
        let mut this = Self {
            nodes,
            by_label,
            values: HashMap::new(),
        };
        for PlacedComment { place, comment } in comments {
            let node = this.node(place.subject());
            this.list(&mut found, node, &place).push(comment);
        }
        found
    }

    fn node(&self, subject: &Subject) -> NodeId {
        match subject {
            Subject::BlankNode(label) => self.by_label.get(label).copied(),
            _ => None,
        }
        .unwrap_or(NodeId(0))
    }

    /// The list for comments at `place`. A place that the tree does not have
    /// is one that its caller made up; its comments go above the subject.
    fn list<'f>(
        &mut self,
        found: &'f mut BTreeMap<NodeId, NodeComments>,
        node: NodeId,
        place: &CommentPlace,
    ) -> &'f mut Vec<Comment> {
        let comments = found.entry(node).or_default();
        let predicate = match place {
            CommentPlace::Subject(_) => return &mut comments.above,
            CommentPlace::End(_) => return &mut comments.end,
            CommentPlace::Property(_, predicate) | CommentPlace::PropertyLine(_, predicate) => {
                predicate
            }
            CommentPlace::Value(triple) | CommentPlace::ValueLine(triple) => triple.predicate(),
        };
        let mut properties = self.nodes[node.0].properties.iter();
        let Some(property) = properties.position(|it| it.predicate == *predicate) else {
            return &mut comments.above;
        };
        let value = match place {
            CommentPlace::Value(triple) | CommentPlace::ValueLine(triple) => {
                self.value(node, property, triple.object())
            }
            _ => None,
        };
        let comments = comments.properties.entry(property).or_default();
        match (place, value) {
            (CommentPlace::PropertyLine(..), _) => &mut comments.line,
            (CommentPlace::Value(_), Some(at)) => &mut comments.values.entry(at).or_default().above,
            (CommentPlace::ValueLine(_), Some(at)) => {
                &mut comments.values.entry(at).or_default().line
            }
            _ => &mut comments.above,
        }
    }

    fn value(&mut self, node: NodeId, property: usize, object: &Term) -> Option<usize> {
        let nodes = self.nodes;
        let values = self.values.entry((node, property)).or_insert_with(|| {
            let values = nodes[node.0].properties[property].values.iter();
            values
                .enumerate()
                .map(|(at, value)| (value.term(nodes), at))
                .collect()
        });
        values.get(object).copied()
    }
}

impl Value {
    fn term(&self, nodes: &[Node]) -> Term {
        match self {
            Self::Iri(iri) => Term::Iri(iri.clone()),
            Self::Literal(literal) => Term::Literal(literal.clone()),
            Self::Triple(triple) => Term::Triple(triple.clone()),
            Self::Label(label) => Term::BlankNode(label.clone()),
            Self::Node(node) => match nodes[node.0].subject.clone() {
                Subject::Iri(iri) => Term::Iri(iri),
                Subject::BlankNode(label) => Term::BlankNode(label),
                Subject::Extension(never) => match never {},
            },
        }
    }
}

/// Tells nodes with the same content apart by the comments in them, so that
/// their order does not depend on the source.
#[derive(Default)]
pub(super) struct CommentKeys {
    /// The comments of each node itself.
    // bounded: by the nodes of one tree.
    own: HashMap<BlankNodeId<String>, blake3::Hasher>,
}

impl CommentKeys {
    pub(super) fn of(comments: &[PlacedComment]) -> Self {
        // bounded: by the byte limit of the top-level subject.
        let mut sorted: Vec<_> = comments.iter().collect();
        sorted.sort_by_key(|it| it.ordinal());
        let mut keys = Self::default();
        for PlacedComment { place, comment } in sorted {
            keys.add(place, comment.text());
        }
        keys
    }

    pub(super) fn is_empty(&self) -> bool {
        self.own.is_empty()
    }

    fn add(&mut self, place: &CommentPlace, text: &str) {
        let (kind, statement) = match place {
            CommentPlace::Subject(_) => (0, None),
            CommentPlace::Property(_, predicate) => (1, Some((predicate, None))),
            CommentPlace::PropertyLine(_, predicate) => (2, Some((predicate, None))),
            CommentPlace::Value(triple) => (3, Some((triple.predicate(), Some(triple.object())))),
            CommentPlace::ValueLine(triple) => {
                (4, Some((triple.predicate(), Some(triple.object()))))
            }
            CommentPlace::End(_) => (5, None),
        };
        // A comment on a blank node as a value belongs to that node here, for
        // it is what tells the node from its siblings.
        let (owner, statement) = match statement {
            Some((_, Some(Term::BlankNode(value)))) => (value, None),
            _ => match place.subject() {
                Subject::BlankNode(subject) => (subject, statement),
                _ => return,
            },
        };
        let hasher = self.own.entry(owner.clone()).or_default();
        hasher.update(&[kind]);
        if let Some((predicate, object)) = statement {
            // The label of the subject depends on the source.
            let subject = Subject::Iri(predicate.clone());
            let object = object.cloned();
            let object = object.unwrap_or_else(|| Term::Iri(predicate.clone()));
            let triple = Triple::new(subject, predicate.clone(), object);
            hasher.update(&StatementDigest::of(&triple).into_bytes());
        }
        hasher.update(&(text.len() as u64).to_le_bytes());
        hasher.update(text.as_bytes());
    }

    /// The key of the node at `at`, whose values are in order. `keys` has
    /// those of the nodes after it.
    pub(super) fn key(&self, nodes: &[Node], at: usize, keys: &[[u8; 32]]) -> [u8; 32] {
        let mut hasher = match &nodes[at].subject {
            Subject::BlankNode(label) => self.own.get(label).cloned().unwrap_or_default(),
            _ => blake3::Hasher::new(),
        };
        let values = nodes[at].properties.iter().flat_map(|it| &it.values);
        for child in values.filter_map(Value::node) {
            hasher.update(&keys[child.0]);
        }
        *hasher.finalize().as_bytes()
    }
}
