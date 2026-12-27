//! [`Entry`] — what the sorts of statements hold.

use {
    crate::{
        Comment, GraphPlace,
        comment::PlacedComment,
        labels::{Mentions, Renames},
        row::{Retained, StatementDigest},
    },
    rdf_structural_model::{BlankNodeId, GraphName, Subject, Triple},
    serde::{Deserialize, Serialize},
};

/// The name of the graph that something is in, or `None` for the default
/// graph. It is boxed because most statements are in the default graph.
pub(crate) type InGraph = Option<Box<Subject>>;

/// The name of a graph, or `None` for the default graph.
pub(crate) fn name_of(graph: GraphName) -> Option<Subject> {
    match graph {
        GraphName::Default => None,
        GraphName::Iri(iri) => Some(Subject::Iri(iri)),
        GraphName::BlankNode(node) => Some(Subject::BlankNode(node)),
        GraphName::Extension(never) => match never {},
    }
}

/// Something in a graph of a dataset.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Entry {
    pub(crate) graph: InGraph,
    pub(crate) item: Item,
}

/// A statement, or a comment that goes where the statements of its subject
/// go, or the graph itself.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[expect(
    clippy::large_enum_variant,
    reason = "almost every entry is a statement"
)]
pub(crate) enum Item {
    Statement(Triple),
    Comment(Box<PlacedComment>),
    /// There is a graph with this name, even if it has no statements.
    Graph,
    GraphComment(GraphPlace, Box<Comment>),
}

impl Entry {
    /// The subject of the statements it goes with. For a graph, its name.
    pub(crate) fn subject(&self) -> &Subject {
        match (&self.item, &self.graph) {
            (Item::Statement(triple), _) => triple.subject(),
            (Item::Comment(comment), _) => comment.place.subject(),
            (Item::Graph | Item::GraphComment(..), Some(name)) => name,
            (Item::Graph | Item::GraphComment(..), None) => {
                unreachable!("only named graphs have entries of their own")
            }
        }
    }

    pub(crate) const fn is_about_graph(&self) -> bool {
        matches!(self.item, Item::Graph | Item::GraphComment(..))
    }

    pub(crate) fn digest(&self) -> StatementDigest {
        match &self.item {
            Item::Statement(triple) => StatementDigest::of_quad(triple, self.graph.as_deref()),
            Item::Comment(comment) => StatementDigest::of_comment(comment.ordinal()),
            Item::Graph => StatementDigest::of_graph(self.subject()),
            Item::GraphComment(_, comment) => {
                StatementDigest::of_comment(comment.position().byte_offset())
            }
        }
    }
}

impl Mentions for Entry {
    fn each_node<'a>(&'a self, see: &mut dyn FnMut(&'a BlankNodeId<String>)) {
        match &self.item {
            Item::Statement(triple) => triple.each_node(see),
            Item::Comment(comment) => comment.place.each_node(see),
            Item::Graph | Item::GraphComment(..) => {}
        }
        if let Some(graph) = &self.graph {
            graph.each_node(see);
        }
    }

    fn rename(self, renames: &Renames) -> Self {
        let graph = self.graph.map(|graph| Box::new(graph.rename(renames)));
        let item = match self.item {
            Item::Statement(triple) => Item::Statement(triple.rename(renames)),
            Item::Comment(comment) => {
                let PlacedComment { place, comment } = *comment;
                let place = place.rename(renames);
                Item::Comment(Box::new(PlacedComment { place, comment }))
            }
            other => other,
        };
        Self { graph, item }
    }
}

impl Retained for Entry {
    fn retained_bytes(&self) -> usize {
        let item = match &self.item {
            Item::Statement(triple) => triple.retained_bytes(),
            Item::Comment(comment) => comment.retained_bytes(),
            Item::Graph => 0,
            Item::GraphComment(_, comment) => comment.bytes(),
        };
        item + self.graph.retained_bytes()
    }
}

impl Retained for InGraph {
    fn retained_bytes(&self) -> usize {
        size_of::<Self>() + self.as_ref().map_or(0, |name| name.retained_bytes())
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
        match entry.item {
            Item::Statement(triple) => self.triples.push(triple),
            Item::Comment(comment) => self.comments.push(*comment),
            Item::Graph | Item::GraphComment(..) => {
                unreachable!("they come before the subjects of the graph")
            }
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
