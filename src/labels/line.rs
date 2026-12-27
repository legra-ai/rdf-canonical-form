//! [`Line`] — a statement as a line of canonical N-Quads, with its blank
//! nodes left open.

use {
    rdf_structural_model::{BlankNodeId, Literal, LiteralFacets, Subject, Term, Triple},
    std::{
        collections::{BTreeMap, BTreeSet},
        fmt::Write as _,
    },
};

/// A blank node of a component, by number.
pub(super) type NodeIndex = usize;

/// The numbers of the blank nodes of a component.
#[derive(Default)]
pub(super) struct NodeNumbers {
    // bounded: by the byte limit of one component.
    numbers: BTreeMap<BlankNodeId<String>, NodeIndex>,
}

impl NodeNumbers {
    pub(super) fn number(&mut self, node: &BlankNodeId<String>) -> NodeIndex {
        if let Some(number) = self.numbers.get(node) {
            return *number;
        }
        let number = self.numbers.len();
        self.numbers.insert(node.clone(), number);
        number
    }

    pub(super) fn get(&self, node: &BlankNodeId<String>) -> Option<NodeIndex> {
        self.numbers.get(node).copied()
    }

    pub(super) fn len(&self) -> usize {
        self.numbers.len()
    }
}

/// A piece of a line.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    Text(String),
    Node(NodeIndex),
}

/// Where a blank node stands in a statement: `s`, `o` or `g`, and in a triple
/// term `os` or `oo`, and so on.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Mention {
    pub(super) node: NodeIndex,
    pub(super) position: String,
}

/// One statement. Its literals have their language in lower case, because two
/// tags that differ in letter case alone are the same.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Line {
    // bounded: by the terms of one statement.
    parts: Vec<Part>,
    predicate: String,
    mentions: Vec<Mention>,
}

impl Line {
    /// A statement in the graph with this name, or in the default graph.
    pub(super) fn of(triple: &Triple, graph: Option<&Subject>, numbers: &mut NodeNumbers) -> Self {
        let mut builder = Builder::new(numbers);
        builder.triple(triple, "");
        if let Some(graph) = graph {
            builder.text(" ");
            builder.subject(graph, "g");
        }
        builder.finish(triple)
    }

    /// Says that there is a graph with this name, and nothing in it.
    pub(super) fn of_empty_graph(node: NodeIndex) -> Self {
        Self {
            parts: vec![Part::Text("GRAPH ".to_owned()), Part::Node(node)],
            predicate: String::new(),
            mentions: vec![Mention {
                node,
                position: "g".to_owned(),
            }],
        }
    }

    /// Says that a blank node is a helper, as if that were a statement about it.
    pub(super) fn of_helper(node: NodeIndex) -> Self {
        Self {
            parts: vec![Part::Node(node), Part::Text(" HELPER".to_owned())],
            predicate: "HELPER".to_owned(),
            mentions: vec![Mention {
                node,
                position: "s".to_owned(),
            }],
        }
    }

    /// The line with the text that `known` has for a blank node in its place.
    pub(super) fn replace(self, known: impl Fn(NodeIndex) -> Option<String>) -> Self {
        let parts = self.parts.into_iter().map(|part| match part {
            Part::Node(node) => known(node).map_or(part, Part::Text),
            text @ Part::Text(_) => text,
        });
        let mentions = self.mentions.into_iter();
        Self {
            parts: parts.collect(),
            predicate: self.predicate,
            mentions: mentions.filter(|it| known(it.node).is_none()).collect(),
        }
    }

    /// The line of a statement with these notes. They count as a part of the
    /// property, so that all that looks at a line sees them.
    pub(super) fn with_notes(mut self, notes: &BTreeSet<String>) -> Self {
        let mut text = String::from(" NOTES");
        for note in notes {
            let _ = write!(text, " {}", blake3::hash(note.as_bytes()));
        }
        self.predicate.push_str(&text);
        self.parts.push(Part::Text(text));
        self
    }

    /// The line for `count` lines that are equal.
    pub(super) fn times(mut self, count: usize) -> Self {
        if count > 1 {
            self.parts.push(Part::Text(format!(" * {count}")));
        }
        self
    }

    /// The line, with `name` for each blank node.
    pub(super) fn render(&self, mut name: impl FnMut(NodeIndex, &mut String)) -> String {
        let mut line = String::new();
        for part in &self.parts {
            match part {
                Part::Text(text) => line.push_str(text),
                Part::Node(node) => {
                    line.push_str("_:");
                    name(*node, &mut line);
                }
            }
        }
        line.push_str(" .\n");
        line
    }

    /// The property, as an IRI in angle brackets.
    pub(super) fn predicate(&self) -> &str {
        &self.predicate
    }

    pub(super) fn mentions(&self) -> &[Mention] {
        &self.mentions
    }

    /// The subject, if it is a blank node.
    pub(super) fn subject(&self) -> Option<NodeIndex> {
        match self.parts.first() {
            Some(Part::Node(node)) => Some(*node),
            _ => None,
        }
    }

    /// The graph, if a blank node is its name.
    pub(super) fn graph(&self) -> Option<NodeIndex> {
        let last = self.mentions.last()?;
        (last.position == "g").then_some(last.node)
    }

    /// The blank nodes in the object, and the graph.
    pub(super) fn objects(&self) -> impl Iterator<Item = NodeIndex> {
        let in_object = self.mentions.iter().filter(|it| it.position != "s");
        in_object.map(|mention| mention.node)
    }
}

struct Builder<'a> {
    numbers: &'a mut NodeNumbers,
    parts: Vec<Part>,
    mentions: Vec<Mention>,
}

impl<'a> Builder<'a> {
    const XSD_STRING: &'static str = "http://www.w3.org/2001/XMLSchema#string";

    fn new(numbers: &'a mut NodeNumbers) -> Self {
        Self {
            numbers,
            parts: Vec::new(),
            mentions: Vec::new(),
        }
    }

    fn finish(self, triple: &Triple) -> Line {
        Line {
            parts: self.parts,
            predicate: format!("<{}>", triple.predicate()),
            mentions: self.mentions,
        }
    }

    fn text(&mut self, text: &str) {
        match self.parts.last_mut() {
            Some(Part::Text(last)) => last.push_str(text),
            _ => self.parts.push(Part::Text(text.to_owned())),
        }
    }

    fn triple(&mut self, triple: &Triple, path: &str) {
        self.subject(triple.subject(), &format!("{path}s"));
        self.text(&format!(" <{}> ", triple.predicate()));
        let position = format!("{path}o");
        match triple.object() {
            Term::Iri(iri) => self.text(&format!("<{iri}>")),
            Term::BlankNode(node) => self.node(node, &position),
            Term::Literal(literal) => self.literal(literal),
            Term::Triple(nested) => {
                self.text("<<( ");
                self.triple(nested, &position);
                self.text(" )>>");
            }
            Term::Extension(never) => match *never {},
        }
    }

    fn subject(&mut self, subject: &Subject, position: &str) {
        match subject {
            Subject::Iri(iri) => self.text(&format!("<{iri}>")),
            Subject::BlankNode(node) => self.node(node, position),
            Subject::Extension(never) => match *never {},
        }
    }

    fn node(&mut self, node: &BlankNodeId<String>, position: &str) {
        let node = self.numbers.number(node);
        self.parts.push(Part::Node(node));
        self.mentions.push(Mention {
            node,
            position: position.to_owned(),
        });
    }

    fn literal(&mut self, literal: &Literal<String>) {
        let mut text = String::from("\"");
        for character in literal.lexical().chars() {
            match character {
                '\u{8}' => text.push_str("\\b"),
                '\t' => text.push_str("\\t"),
                '\n' => text.push_str("\\n"),
                '\u{C}' => text.push_str("\\f"),
                '\r' => text.push_str("\\r"),
                '"' => text.push_str("\\\""),
                '\\' => text.push_str("\\\\"),
                '\0'..='\u{1F}' | '\u{7F}' => {
                    let _ = write!(text, "\\u{:04X}", u32::from(character));
                }
                _ => text.push(character),
            }
        }
        text.push('"');
        let datatype = literal.metadata().datatype().as_str();
        match literal.metadata().facets() {
            LiteralFacets::None if datatype == Self::XSD_STRING => {}
            LiteralFacets::None => {
                let _ = write!(text, "^^<{datatype}>");
            }
            LiteralFacets::Language(tag) => {
                let _ = write!(text, "@{}", tag.as_str().to_ascii_lowercase());
            }
            LiteralFacets::Directional {
                language,
                direction,
            } => {
                let language = language.as_str().to_ascii_lowercase();
                let _ = write!(text, "@{language}--{}", direction.as_str());
            }
        }
        self.text(&text);
    }
}
