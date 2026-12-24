//! The order of values and blank nodes in form 1.

use {
    super::{
        encode::KeyTooLong,
        node::{Node, NodeId, Property},
        value::Value,
    },
    crate::{DocumentOrder, key::SortKey, row::Tagged},
    rdf_structural_model::{Literal, LiteralFacets, Subject, Term, Triple},
    std::cmp::Ordering,
};

/// Encodes terms so that the keys compare as the terms do: IRIs, literals,
/// triple terms and then blank nodes with a label.
struct TermKey<'a>(&'a mut SortKey);

impl TermKey<'_> {
    const IRI: u8 = 0x02;
    const LABEL: u8 = 0x05;
    const LITERAL: u8 = 0x03;
    const ORDER: DocumentOrder = DocumentOrder::Form1;
    const TRIPLE: u8 = 0x04;

    fn text(&mut self, marker: u8, text: &str) {
        self.0.marker(marker);
        self.0.text(Self::ORDER, text);
    }

    /// By text, language, datatype and base direction. No language comes
    /// first. Two literals that differ in the letter case of the language
    /// alone are neighbours.
    fn literal(&mut self, literal: &Literal<String>) {
        self.text(Self::LITERAL, literal.lexical());
        let language = literal.language().map_or("", |tag| tag.as_str());
        self.0.text(Self::ORDER, &language.to_ascii_lowercase());
        self.0
            .text(Self::ORDER, literal.metadata().datatype().as_str());
        let direction = match literal.metadata().facets() {
            LiteralFacets::Directional { direction, .. } => direction.as_str(),
            _ => "",
        };
        self.0.text(Self::ORDER, direction);
        self.0.text(Self::ORDER, language);
    }

    fn triple(&mut self, triple: &Triple) {
        self.0.marker(Self::TRIPLE);
        match triple.subject() {
            Subject::Iri(iri) => self.text(Self::IRI, iri.as_str()),
            Subject::BlankNode(node) => self.text(Self::LABEL, node.label()),
            Subject::Extension(never) => match *never {},
        }
        self.0.text(Self::ORDER, triple.predicate().as_str());
        match triple.object() {
            Term::Iri(iri) => self.text(Self::IRI, iri.as_str()),
            Term::BlankNode(node) => self.text(Self::LABEL, node.label()),
            Term::Literal(literal) => self.literal(literal),
            Term::Triple(nested) => self.triple(nested),
            Term::Extension(never) => match *never {},
        }
    }

    /// `None` for a nested blank node.
    fn value(&mut self, value: &Value) -> Option<()> {
        match value {
            Value::Iri(iri) => self.text(Self::IRI, iri.as_str()),
            Value::Literal(literal) => self.literal(literal),
            Value::Triple(triple) => self.triple(triple),
            Value::Label(node) => self.text(Self::LABEL, node.label()),
            Value::Node(_) => return None,
        }
        Some(())
    }
}

/// The order of values. Nested blank nodes come last and compare as equal:
/// their content decides.
pub(super) struct ValueOrder;

impl ValueOrder {
    pub(super) fn compare(left: &Value, right: &Value) -> Ordering {
        if let (Value::Iri(left), Value::Iri(right)) = (left, right) {
            return left.as_str().cmp(right.as_str());
        }
        match (Self::key(left), Self::key(right)) {
            (Some(left), Some(right)) => left.cmp(&right),
            (left, right) => left.is_none().cmp(&right.is_none()),
        }
    }

    fn key(value: &Value) -> Option<SortKey> {
        let mut key = SortKey::default();
        TermKey(&mut key).value(value).map(|()| key)
    }
}

/// Encodes everything that a blank node says, in document order. This keeps a
/// stack of its own, because the cells of a list nest.
pub(super) struct ContentKey<'a> {
    nodes: &'a [Node],
    key: SortKey,
    // bounded: by the properties and values of the nodes.
    open: Vec<Step<'a>>,
}

/// What is left to encode.
#[derive(Clone, Copy)]
enum Step<'a> {
    Node(NodeId),
    Property(&'a Property),
    Value(&'a Value),
    End,
}

impl<'a> ContentKey<'a> {
    const END: u8 = 0x01;
    const NODE: u8 = 0x06;
    const PROPERTY: u8 = 0x02;

    /// The key of `node`, at most `limit` bytes.
    pub(super) fn encode(
        nodes: &'a [Node],
        node: NodeId,
        limit: usize,
    ) -> Result<SortKey, KeyTooLong> {
        let mut this = Self {
            nodes,
            key: SortKey::default(),
            open: vec![Step::Node(node)],
        };
        while let Some(step) = this.open.pop() {
            this.step(step);
            if this.key.len() > limit {
                return Err(KeyTooLong);
            }
        }
        Ok(this.key)
    }

    fn step(&mut self, step: Step<'a>) {
        match step {
            Step::Node(node) => {
                let properties = self.nodes[node.0].properties.iter();
                self.open.push(Step::End);
                self.open.extend(properties.rev().map(Step::Property));
            }
            Step::Property(property) => {
                let predicate = property.predicate.as_str();
                self.key.marker(Self::PROPERTY);
                self.key
                    .marker(DocumentOrder::Form1.predicate_rank(predicate));
                self.key.text(DocumentOrder::Form1, predicate);
                self.open.push(Step::End);
                self.open
                    .extend(property.values.iter().rev().map(Step::Value));
            }
            Step::Value(Value::Node(node)) => {
                self.key.marker(Self::NODE);
                self.open.push(Step::Node(*node));
            }
            Step::Value(value) => {
                TermKey(&mut self.key).value(value);
            }
            Step::End => self.key.marker(Self::END),
        }
    }
}
