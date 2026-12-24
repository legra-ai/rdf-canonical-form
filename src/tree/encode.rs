//! [`KeyEncoder`] — the content of a blank node as a sort key.

use {
    super::{
        content_key::ContentKey,
        node::{Node, NodeId, Property},
        value::Value,
    },
    crate::{DocumentOrder, key::SortKey, vocabulary::RDF_FIRST},
    std::collections::HashSet,
};

/// Encodes the content of blank nodes so that the keys compare as
/// rdf-toolkit's `BNodeComparator` compares the nodes.
///
/// That comparator keeps a list of everything it has compared, and a set of
/// values that equals an earlier one ranks below every other set. A set with
/// a blank node in it never equals another, so only plain sets are
/// remembered here.
///
/// Where the comparator finds two nested blank nodes equal it falls back on
/// the labels of the parser, so its result depends on the source. The key
/// goes on with the rest of the content instead.
pub(super) struct KeyEncoder<'a> {
    nodes: &'a [Node],
    collections: &'a [bool],
    key: SortKey,
    // bounded: parts of the key, whose length is limited.
    seen: HashSet<Vec<u8>>,
    /// Whether the key leaves out something that the nodes say.
    is_lossy: bool,
    limit: usize,
}

/// The key would be longer than the limit.
pub(super) struct KeyTooLong;

impl<'a> KeyEncoder<'a> {
    const ORDER: DocumentOrder = DocumentOrder::RdfToolkit;
    const BLANK: u8 = 0x03;
    const COLLECTION: u8 = 0x01;
    // Markers of a blank node.
    const EMPTY: u8 = 0x00;
    const END: u8 = 0x01;
    const OTHER: u8 = 0x02;
    const PLAIN: u8 = 0x02;
    // Markers of a value with the same text as another.
    pub(super) const RESOURCE: u8 = 0x00;
    // Markers of a set of values.
    const SEEN: u8 = 0x00;
    pub(super) const TAGGED: u8 = 0x01;
    pub(super) const TYPED: u8 = 0x02;

    /// The key of `node`, at most `limit` bytes. `collections` tells which
    /// nodes are collections.
    pub(super) fn encode(
        nodes: &'a [Node],
        collections: &'a [bool],
        node: NodeId,
        order: DocumentOrder,
        limit: usize,
    ) -> Result<SortKey, KeyTooLong> {
        if order == DocumentOrder::Form1 {
            return ContentKey::encode(nodes, node, limit);
        }
        let mut encoder = Self {
            nodes,
            collections,
            key: SortKey::default(),
            seen: HashSet::new(),
            is_lossy: false,
            limit,
        };
        encoder.node(node)?;
        if encoder.is_lossy {
            // Make the order total: append everything, in plain form.
            let left = limit.saturating_sub(encoder.key.len());
            encoder.key.append(&Plain::encode(nodes, node, left)?);
        }
        Ok(encoder.key)
    }

    fn check(&self) -> Result<(), KeyTooLong> {
        if self.key.len() > self.limit {
            Err(KeyTooLong)
        } else {
            Ok(())
        }
    }

    fn node(&mut self, id: NodeId) -> Result<(), KeyTooLong> {
        let node = &self.nodes[id.0];
        if node.properties.is_empty() {
            self.key.marker(Self::EMPTY);
        } else if self.collections[id.0] {
            self.key.marker(Self::COLLECTION);
            self.collection(id)?;
        } else {
            self.key.marker(Self::OTHER);
            for property in &node.properties {
                self.key.marker(Self::PLAIN);
                self.key.text(Self::ORDER, property.predicate.as_str());
                self.set(property)?;
            }
            self.key.marker(Self::END);
        }
        self.check()
    }

    fn collection(&mut self, first: NodeId) -> Result<(), KeyTooLong> {
        let mut next = Some(first);
        while let Some(cell) = next.map(|cell| &self.nodes[cell.0]) {
            let members = cell.values(RDF_FIRST);
            // A type, or a cell without exactly one member, does not show.
            self.is_lossy |= members.len() != 1 || cell.properties.len() != 2;
            for member in members {
                self.value(member)?;
            }
            next = cell.rest();
        }
        self.key.marker(Self::END);
        Ok(())
    }

    fn set(&mut self, property: &Property) -> Result<(), KeyTooLong> {
        let start = self.key.len();
        let mut is_plain = true;
        for value in &property.values {
            is_plain &= value.node().is_none();
            self.value(value)?;
        }
        self.key.marker(Self::END);
        if is_plain && !self.seen.insert(self.key.since(start).to_vec()) {
            self.key.truncate(start);
            self.key.marker(Self::SEEN);
            self.is_lossy = true;
        }
        Ok(())
    }

    fn value(&mut self, value: &Value) -> Result<(), KeyTooLong> {
        match value {
            Value::Node(node) => {
                self.key.marker(Self::BLANK);
                self.node(*node)?;
            }
            _ => Self::plain_value(&mut self.key, value),
        }
        self.check()
    }

    fn plain_value(key: &mut SortKey, value: &Value) {
        key.marker(Self::PLAIN);
        key.text(Self::ORDER, value.text().unwrap_or_default());
        let (marker, kind) = value.kind();
        key.marker(marker);
        key.open_text(Self::ORDER, kind);
        if marker == Self::TAGGED {
            // The comparator sees the language as `Optional[en]`.
            key.open_text(Self::ORDER, "]");
        }
        key.end_text();
    }
}

/// Encodes everything that a node says, without rules for collections or
/// repeated sets. The cells of a collection nest here, so this keeps its own
/// stack.
struct Plain<'a> {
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

impl<'a> Plain<'a> {
    fn encode(nodes: &'a [Node], node: NodeId, limit: usize) -> Result<SortKey, KeyTooLong> {
        let mut plain = Self {
            nodes,
            key: SortKey::default(),
            open: vec![Step::Node(node)],
        };
        while let Some(step) = plain.open.pop() {
            plain.step(step);
            if plain.key.len() > limit {
                return Err(KeyTooLong);
            }
        }
        Ok(plain.key)
    }

    fn step(&mut self, step: Step<'a>) {
        match step {
            Step::Node(node) => {
                let properties = self.nodes[node.0].properties.iter();
                self.open.push(Step::End);
                self.open.extend(properties.rev().map(Step::Property));
            }
            Step::Property(property) => {
                self.key.marker(KeyEncoder::PLAIN);
                self.key
                    .text(KeyEncoder::ORDER, property.predicate.as_str());
                self.open.push(Step::End);
                self.open
                    .extend(property.values.iter().rev().map(Step::Value));
            }
            Step::Value(Value::Node(node)) => {
                self.key.marker(KeyEncoder::BLANK);
                self.open.push(Step::Node(*node));
            }
            Step::Value(value) => KeyEncoder::plain_value(&mut self.key, value),
            Step::End => self.key.marker(KeyEncoder::END),
        }
    }
}
