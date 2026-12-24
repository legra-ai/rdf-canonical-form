//! Compares the sort keys with a direct port of rdf-toolkit's comparators.
//!
//! Ported from `BNodeComparator`, `TurtlePredicateObjectMapComparator`,
//! `TurtleObjectListComparator` and `ValueComparator` of rdf-toolkit,
//! copyright (c) 2015 Enterprise Data Management Council, MIT licence.

use {
    super::{
        build::Builder,
        collection::Members,
        comment_keys::CommentKeys,
        encode::KeyEncoder,
        node::{Node, NodeId},
        sort::Sorter,
        value::Value,
    },
    crate::{
        DocumentOrder, OrderingLimits,
        vocabulary::{RDF_FIRST, RDF_NIL, RDF_REST, RDF_TYPE},
    },
    iri_rfc3987::Iri,
    proptest::prelude::*,
    rdf_structural_model::{BlankNodeId, LanguageTag, Literal, Subject, Term, Triple},
    std::cmp::Ordering,
};

/// What the comparator finds. When it falls back on the labels of the
/// parser, the content does not decide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Found {
    Content(Ordering),
    Labels,
}

const ORDER: DocumentOrder = DocumentOrder::RdfToolkit;

const EQUAL: Found = Found::Content(Ordering::Equal);

/// The comparator with its list of what it has seen.
struct Oracle<'a> {
    nodes: &'a [Node],
    collections: &'a [bool],
    excluded: Vec<Vec<Value>>,
}

impl Oracle<'_> {
    fn nodes(&mut self, left: NodeId, right: NodeId) -> Found {
        let (a, b) = (&self.nodes[left.0], &self.nodes[right.0]);
        match (a.properties.is_empty(), b.properties.is_empty()) {
            (true, true) => return EQUAL,
            (true, false) => return Found::Content(Ordering::Less),
            (false, true) => return Found::Content(Ordering::Greater),
            (false, false) => {}
        }
        match (self.collections[left.0], self.collections[right.0]) {
            (true, false) => Found::Content(Ordering::Less),
            (false, true) => Found::Content(Ordering::Greater),
            (true, true) => {
                let (a, b) = (self.members(left), self.members(right));
                self.lists(&a, &b)
            }
            (false, false) => self.maps(left, right),
        }
    }

    fn maps(&mut self, left: NodeId, right: NodeId) -> Found {
        let (a, b) = (&self.nodes[left.0], &self.nodes[right.0]);
        let mut pairs = (a.properties.iter(), b.properties.iter());
        loop {
            match (pairs.0.next(), pairs.1.next()) {
                (None, None) => return EQUAL,
                (None, Some(_)) => return Found::Content(Ordering::Less),
                (Some(_), None) => return Found::Content(Ordering::Greater),
                (Some(a), Some(b)) => {
                    let units = |iri: &Iri<String>| iri.as_str().encode_utf16().collect::<Vec<_>>();
                    let order = units(&a.predicate).cmp(&units(&b.predicate));
                    if order != Ordering::Equal {
                        return Found::Content(order);
                    }
                    let found = self.sets(&a.values, &b.values);
                    if found != EQUAL {
                        return found;
                    }
                }
            }
        }
    }

    fn sets(&mut self, left: &[Value], right: &[Value]) -> Found {
        match (self.is_excluded(left), self.is_excluded(right)) {
            (true, true) => EQUAL,
            (true, false) => Found::Content(Ordering::Less),
            (false, true) => Found::Content(Ordering::Greater),
            (false, false) => {
                self.excluded.push(left.to_vec());
                self.excluded.push(right.to_vec());
                self.lists(left, right)
            }
        }
    }

    fn lists(&mut self, left: &[Value], right: &[Value]) -> Found {
        for (a, b) in left.iter().zip(right) {
            let found = match (a, b) {
                (Value::Node(a), Value::Node(b)) => match self.nodes(*a, *b) {
                    EQUAL => Found::Labels,
                    other => other,
                },
                (Value::Node(_), _) => Found::Content(Ordering::Greater),
                (_, Value::Node(_)) => Found::Content(Ordering::Less),
                _ => Found::Content(Self::plain(a, b)),
            };
            if found != EQUAL {
                return found;
            }
        }
        Found::Content(left.len().cmp(&right.len()))
    }

    /// `ComparisonUtils.compareSimpleValue`.
    fn plain(left: &Value, right: &Value) -> Ordering {
        let units = |text: &str| text.encode_utf16().collect::<Vec<_>>();
        let text = |value: &Value| units(value.text().unwrap());
        let (Value::Literal(a), Value::Literal(b)) = (left, right) else {
            return text(left).cmp(&text(right));
        };
        let language = |literal: &Literal<String>| {
            use crate::row::Tagged;
            literal
                .language()
                .map(|it| format!("Optional[{}]", it.as_str()))
        };
        let by_language = match (language(a), language(b)) {
            (Some(a), Some(b)) => units(&a).cmp(&units(&b)),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        };
        let datatype = |literal: &Literal<String>| units(literal.metadata().datatype().as_str());
        text(left)
            .cmp(&text(right))
            .then(by_language)
            .then(datatype(a).cmp(&datatype(b)))
    }

    /// Whether an equal set was seen. Two different blank nodes are never
    /// equal as members of a set.
    fn is_excluded(&self, set: &[Value]) -> bool {
        self.excluded.iter().any(|seen| {
            seen.len() == set.len()
                && seen.iter().zip(set).all(|(a, b)| {
                    a.node().is_none() && b.node().is_none() && Self::plain(a, b) == Ordering::Equal
                })
        })
    }

    fn members(&self, node: NodeId) -> Vec<Value> {
        let mut members = Vec::new();
        let mut next = Some(node);
        while let Some(cell) = next.map(|cell| &self.nodes[cell.0]) {
            members.extend_from_slice(cell.values(RDF_FIRST));
            next = cell.rest();
        }
        members
    }
}

/// A blank node to be, as the generator makes it.
#[derive(Debug, Clone)]
enum Shape {
    Node(Vec<(u8, Shape)>),
    List(Vec<Shape>),
    Iri(u8),
    Text(u8, Option<&'static str>),
    Number(u8),
}

fn shape() -> impl Strategy<Value = Shape> {
    let leaf = prop_oneof![
        3 => (0_u8..3).prop_map(Shape::Iri),
        2 => (0_u8..3, prop_oneof![
            Just(None), Just(Some("en")), Just(Some("en-GB")), Just(Some("de"))
        ]).prop_map(|(text, language)| Shape::Text(text, language)),
        1 => (0_u8..3).prop_map(Shape::Number),
    ];
    leaf.prop_recursive(4, 40, 5, |inner| {
        prop_oneof![
            3 => prop::collection::vec((0_u8..4, inner.clone()), 0..5)
                .prop_map(Shape::Node),
            1 => prop::collection::vec(inner, 0..4).prop_map(Shape::List),
        ]
    })
}

/// Turns shapes into statements.
#[derive(Default)]
struct Statements {
    triples: Vec<Triple>,
    next: usize,
}

impl Statements {
    fn iri(text: &str) -> Iri<String> {
        Iri::parse_owned(text.to_owned()).unwrap()
    }

    fn blank(&mut self) -> BlankNodeId<String> {
        self.next += 1;
        let label = format!("b{}", self.next);
        BlankNodeId::try_new(Self::iri("urn:scope"), label).unwrap()
    }

    fn add(&mut self, node: &BlankNodeId<String>, predicate: &str, to: Term) {
        let subject = Subject::BlankNode(node.clone());
        self.triples
            .push(Triple::new(subject, Self::iri(predicate), to));
    }

    fn term(&mut self, shape: &Shape) -> Term {
        match shape {
            Shape::Node(properties) => {
                let node = self.blank();
                for (property, value) in properties {
                    let value = self.term(value);
                    let predicate = match property {
                        0 => RDF_TYPE.to_owned(),
                        n => format!("urn:p{n}"),
                    };
                    self.add(&node, &predicate, value);
                }
                Term::BlankNode(node)
            }
            Shape::List(members) => {
                let mut rest = Term::Iri(Self::iri(RDF_NIL));
                for member in members.iter().rev() {
                    let cell = self.blank();
                    let member = self.term(member);
                    self.add(&cell, RDF_FIRST, member);
                    self.add(&cell, RDF_REST, rest);
                    rest = Term::BlankNode(cell);
                }
                rest
            }
            Shape::Iri(n) => Term::Iri(Self::iri(&format!("urn:i{n}"))),
            Shape::Text(n, language) => {
                // The supplementary character sorts before the other one.
                let text = ["\u{10000}", "\u{FFFD}", "t"][usize::from(*n)];
                Term::Literal(match language {
                    None => Literal::string(text),
                    Some(tag) => Literal::language_tagged(
                        text,
                        LanguageTag::try_new((*tag).to_owned()).unwrap(),
                    ),
                })
            }
            Shape::Number(n) => Term::Literal(
                Literal::typed(["t", "1", "2"][usize::from(*n)], Self::iri("urn:number")).unwrap(),
            ),
        }
    }
}

fn agrees(left: &Shape, right: &Shape, members: Members) -> Option<Found> {
    let mut statements = Statements::default();
    let top = statements.blank();
    for (predicate, shape) in [("urn:left", left), ("urn:right", right)] {
        let value = statements.term(shape);
        statements.add(&top, predicate, value);
    }
    let top = Subject::BlankNode(top);
    let nodes = Builder::build(top, statements.triples, ORDER);
    let mut sorter = Sorter::new(
        nodes,
        CommentKeys::default(),
        ORDER,
        OrderingLimits::default(),
    )
    .unwrap();
    let collections = sorter.sort_values(members).unwrap();
    let nodes = sorter.into_nodes();
    let node = |at: usize| nodes[0].properties[at].values[0].node();
    let (left, right) = (node(0)?, node(1)?);
    let mut oracle = Oracle {
        nodes: &nodes,
        collections: &collections,
        excluded: Vec::new(),
    };
    let found = oracle.nodes(left, right);
    let key = |node| {
        KeyEncoder::encode(&nodes, &collections, node, ORDER, usize::MAX)
            .unwrap_or_else(|_| unreachable!("there is no limit"))
    };
    let order = key(left).cmp(&key(right));
    match found {
        // Equal for the comparator: the key may tell the nodes apart by what
        // the comparator does not look at.
        EQUAL | Found::Labels => {}
        Found::Content(expected) => assert_eq!(order, expected),
    }
    Some(found)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    #[test]
    fn keys_order_nodes_as_the_comparator_does(
        left in shape(),
        right in shape(),
    ) {
        for members in [Members::Any, Members::Resources] {
            agrees(&left, &right, members);
        }
    }
}

/// `p1 "t"` twice in the left node: the second set equals the first one and
/// ranks below everything, so the left node comes first although "t" would
/// come after the IRI.
#[test]
fn a_repeated_set_of_values_ranks_lowest() {
    let node = |last: Shape| Shape::Node(vec![(1, Shape::Text(2, None)), (2, last)]);
    let repeated = node(Shape::Text(2, None));
    let other = node(Shape::Text(0, None));
    let found = agrees(&repeated, &other, Members::Any);
    assert_eq!(found, Some(Found::Content(Ordering::Less)));
}

/// The comparator does not look past two nested nodes with equal content.
#[test]
fn equal_nested_nodes_leave_the_decision_to_labels() {
    let node = |last: u8| {
        let nested = Shape::Node(vec![(1, Shape::Iri(1))]);
        Shape::Node(vec![(1, nested), (2, Shape::Iri(last))])
    };
    let found = agrees(&node(1), &node(2), Members::Any);
    assert_eq!(found, Some(Found::Labels));
}
