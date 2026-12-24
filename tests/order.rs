//! The order of whole graphs, through the public interface.

mod common;

use {
    common::{Graph, Random, Stage},
    proptest::prelude::*,
    rdf_canonical_form::{Budget, OrderingError, OrderingLimits},
    std::num::NonZeroUsize,
};

const ONTOLOGY: &str = "http://www.w3.org/2002/07/owl#Ontology";
const TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const FIRST: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#first";
const REST: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#rest";
const NIL: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#nil";

#[tokio::test]
async fn ontologies_then_iris_then_blank_nodes() {
    let graph = Graph::parse(&[
        ("_:z", "urn:p", "urn:b"),
        ("urn:a", "urn:p", "urn:x"),
        ("urn:z", TYPE, ONTOLOGY),
        ("urn:y", TYPE, ONTOLOGY),
        ("_:o", TYPE, ONTOLOGY),
        ("_:y", "urn:p", "urn:a"),
    ]);
    let expected = "\
        <urn:y>\n  type <urn:Ontology>\n<urn:z>\n  type \
                    <urn:Ontology>\n<urn:a>\n  <urn:p> <urn:x>\n[]\n  type \
                    <urn:Ontology>\n[]\n  <urn:p> <urn:a>\n[]\n  <urn:p> \
                    <urn:b>\n";
    let stage = Stage::new();
    assert_eq!(stage.order(&graph).await.unwrap(), expected);
}

#[tokio::test]
async fn leading_predicates_and_types_come_first() {
    let rdfs = "http://www.w3.org/2000/01/rdf-schema#";
    let owl = "http://www.w3.org/2002/07/owl#";
    let graph = Graph::parse(&[
        ("urn:a", "http://a.example/p", "\"v"),
        ("urn:a", &format!("{owl}onClass"), "urn:c"),
        ("urn:a", &format!("{owl}onProperty"), "urn:c"),
        ("urn:a", &format!("{rdfs}comment"), "\"c"),
        ("urn:a", &format!("{rdfs}label"), "\"l"),
        ("urn:a", &format!("{owl}sameAs"), "urn:c"),
        ("urn:a", &format!("{rdfs}subPropertyOf"), "urn:c"),
        ("urn:a", &format!("{rdfs}subClassOf"), "urn:c"),
        ("urn:a", TYPE, &format!("{owl}FunctionalProperty")),
        ("urn:a", TYPE, &format!("{owl}ObjectProperty")),
        ("urn:a", TYPE, &format!("{owl}DatatypeProperty")),
        ("urn:a", TYPE, &format!("{owl}NamedIndividual")),
    ]);
    let text = Stage::new().order(&graph).await.unwrap();
    let last_parts: Vec<_> = text
        .lines()
        .skip(1)
        .map(|line| line.rsplit(['#', '/']).next().unwrap())
        .collect();
    assert_eq!(
        last_parts,
        [
            "NamedIndividual>",
            "DatatypeProperty>",
            "ObjectProperty>",
            "FunctionalProperty>",
            "subClassOf> <urn:c>",
            "subPropertyOf> <urn:c>",
            "sameAs> <urn:c>",
            "label> \"l\"",
            "comment> \"c\"",
            "onProperty> <urn:c>",
            "onClass> <urn:c>",
            "p> \"v\"",
        ]
    );
}

#[tokio::test]
async fn values_are_ordered_by_text_then_language_then_datatype() {
    let graph = Graph::parse(&[
        ("urn:a", "urn:p", "\"\u{FFFD}"),
        ("urn:a", "urn:p", "\"\u{10000}"),
        ("urn:a", "urn:p", "\"a"),
        ("urn:a", "urn:p", "\"a@en"),
        ("urn:a", "urn:p", "\"a@en-GB"),
        ("urn:a", "urn:p", "\"a@de"),
        ("urn:a", "urn:p", "\"a^^urn:type"),
        ("urn:a", "urn:p", "\"9^^urn:type"),
        ("urn:a", "urn:p", "\"10^^urn:type"),
        ("urn:a", "urn:p", "_:node"),
        ("urn:a", "urn:p", "urn:i"),
    ]);
    let text = Stage::new().order(&graph).await.unwrap();
    let values: Vec<_> = text.lines().skip(1).map(|line| &line[10..]).collect();
    assert_eq!(
        values,
        [
            "\"10\"^^<urn:type>",
            "\"9\"^^<urn:type>",
            "\"a\"@de",
            // A closing bracket follows the tag when the tags are compared,
            // and it sorts after the hyphen.
            "\"a\"@en-GB",
            "\"a\"@en",
            "\"a\"",
            "\"a\"^^<urn:type>",
            "<urn:i>",
            "\"\u{10000}\"",
            "\"\u{FFFD}\"",
            "[]",
        ]
    );
}

#[tokio::test]
async fn a_repeated_statement_is_kept_once() {
    let graph = Graph::parse(&[
        ("urn:a", "urn:p", "\"a@en"),
        ("urn:a", "urn:p", "\"a@en"),
        ("urn:a", "urn:p", "\"a@fr"),
        ("urn:a", "urn:p", "\"a@EN"),
        ("urn:a", "urn:p", "_:b"),
        ("urn:a", "urn:p", "_:b"),
    ]);
    let expected = "<urn:a>\n  <urn:p> \"a\"@EN\n  <urn:p> \"a\"@fr\n  <urn:p> []\n";
    let stage = Stage::new();
    for graph in [graph.clone(), graph.reversed()] {
        assert_eq!(stage.order(&graph).await.unwrap(), expected);
    }
}

#[tokio::test]
async fn a_shared_blank_node_is_refused_with_its_references() {
    let graph = Graph::parse(&[
        ("urn:a", "urn:p", "_:b"),
        ("urn:c", "urn:q", "_:b"),
        ("_:b", "urn:p", "\"v"),
    ]);
    let error = Stage::new().order(&graph).await.unwrap_err();
    assert_eq!(
        error.to_string(),
        "blank node _:b cannot be written inline: 2 statements refer to it: \
         <urn:a> <urn:p>; <urn:c> <urn:q>"
    );
    assert!(!error.is_budget());
}

#[tokio::test]
async fn cycles_of_blank_nodes_are_refused() {
    let long: Vec<_> = (0..40)
        .map(|n| (format!("_:n{n}"), format!("_:n{}", (n + 1) % 40)))
        .collect();
    let long: Vec<_> = long
        .iter()
        .map(|(from, to)| (from.as_str(), "urn:p", to.as_str()))
        .collect();
    let below = [
        ("_:a", "urn:p", "_:b"),
        ("_:b", "urn:p", "_:a"),
        ("_:b", "urn:q", "_:c"),
        ("_:c", "urn:q", "_:d"),
    ];
    for statements in [
        &[("_:a", "urn:p", "_:a")][..],
        &[("_:a", "urn:p", "_:b"), ("_:b", "urn:p", "_:a")],
        &below,
        &long,
    ] {
        let graph = Graph::parse(statements);
        let error = Stage::new().order(&graph).await.unwrap_err();
        let OrderingError::BlankNodeCycle { node, references } = &error else {
            panic!("{error}");
        };
        assert!(!["c", "d"].contains(&node.label()), "{error}");
        assert_eq!(references.total(), 1);
        assert_eq!(references.kept()[0].property().as_str(), "urn:p");
    }
}

#[tokio::test]
async fn an_iri_and_a_literal_with_one_text_are_refused() {
    let graph = Graph::parse(&[("urn:a", "urn:p", "urn:x"), ("urn:a", "urn:p", "\"urn:x")]);
    let error = Stage::new().order(&graph).await.unwrap_err();
    assert!(
        matches!(&error, OrderingError::IndistinctValues { text, .. }
            if text == "urn:x"),
        "{error}"
    );
}

#[tokio::test]
async fn limits_are_typed_errors() {
    let bytes = |count| NonZeroUsize::new(count).unwrap();
    let nested = Graph::chain(20);
    let wide = Graph::parse(&[
        ("urn:a", "urn:p", "_:b"),
        ("urn:a", "urn:p", "_:c"),
        (
            "_:b",
            "urn:p",
            "\"a long literal that is a long key as well",
        ),
        ("_:c", "urn:p", "\"a long literal that is a long key too"),
    ]);
    let default = OrderingLimits::default;
    let depth = default().with_depth(bytes(8));
    let keys = default().with_key_bytes(bytes(40));
    let subject = default().with_subject_bytes(bytes(200));
    for (graph, limits, name) in [
        (&nested, depth, "Depth"),
        (&wide, keys, "KeyBytes"),
        (&wide, subject, "SubjectBytes"),
    ] {
        let stage = Stage::with(limits, Stage::MEMORY);
        let error = stage.order(graph).await.unwrap_err();
        assert!(error.is_budget());
        let OrderingError::Budget(budget) = error else {
            panic!("{error}");
        };
        let found = match budget {
            Budget::Depth { limit: 8, .. } => "Depth",
            Budget::KeyBytes { limit: 40, .. } => "KeyBytes",
            Budget::SubjectBytes { limit: 200, .. } => "SubjectBytes",
            other => panic!("{other}"),
        };
        assert_eq!(found, name);
    }
}

#[tokio::test]
async fn a_long_collection_is_not_deep() {
    let cells = 3_000;
    let label = |n: usize| format!("_:c{n}");
    let mut statements = vec![("urn:a".to_owned(), "urn:p", label(0))];
    for n in 0..cells {
        let rest = if n + 1 == cells {
            NIL.to_owned()
        } else {
            label(n + 1)
        };
        statements.push((label(n), FIRST, format!("urn:m{n}")));
        statements.push((label(n), REST, rest));
    }
    let statements: Vec<_> = statements
        .iter()
        .map(|(s, p, o)| (s.as_str(), *p, o.as_str()))
        .collect();
    let graph = Graph::parse(&statements);
    let stage = Stage::new();
    let mut ordered = stage.graph(&graph).await.unwrap();
    let tree = ordered.next_subject().await.unwrap().unwrap();
    let value = &tree.properties(tree.top())[0].values()[0];
    let rdf_canonical_form::Value::Node(list) = value else {
        panic!("{value:?}");
    };
    assert_eq!(tree.collection(*list).unwrap().unwrap().len(), cells);
}

#[tokio::test]
async fn a_small_memory_budget_gives_the_same_order() {
    let mut random = Random::new(7);
    let graph = Graph::random(&mut random, 15_000);
    let roomy = Stage::new().order(&graph).await.unwrap();
    let small = Stage::with(OrderingLimits::default(), 16 * 1024 * 1024);
    assert_eq!(small.order(&graph).await.unwrap(), roomy);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(200))]

    /// The order of the statements and the labels make no difference.
    #[test]
    fn the_order_depends_on_the_graph_alone(seed in any::<u64>()) {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let mut random = Random::new(seed);
            let graph = Graph::random(&mut random, 12);
            let stage = Stage::new();
            let expected = stage.order(&graph).await.unwrap();
            for _ in 0..3 {
                let shuffled = graph.shuffled(&mut random);
                assert_eq!(stage.order(&shuffled).await.unwrap(), expected);
            }
        });
    }
}

/// The futures can move between the threads of a runtime.
#[test]
fn futures_are_send() {
    fn is_send(_: impl Send) {}
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _guard = runtime.enter();
    let stage = Stage::new();
    let graph = Graph::parse(&[("urn:a", "urn:p", "urn:b")]);
    is_send(stage.order(&graph));
}
