//! The order and the labels of form 1.

use {
    super::common::{Graph, Random, Stage},
    proptest::prelude::*,
    rdf_canonical_form::{Budget, OrderingError, OrderingLimits},
    rdf_structural_model::{BlankNodeId, Subject, Term, Triple},
    std::{collections::BTreeSet, num::NonZeroUsize},
};

const FIRST: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#first";
const REST: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#rest";
const NIL: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#nil";
const LABEL: &str = "http://www.w3.org/2000/01/rdf-schema#label";

async fn order(graph: &Graph) -> String {
    Stage::new().in_form_1().order(graph).await.unwrap()
}

fn owned(statements: &[(String, String, String)]) -> Graph {
    let statements: Vec<_> = statements
        .iter()
        .map(|(s, p, o)| (s.as_str(), p.as_str(), o.as_str()))
        .collect();
    Graph::parse(&statements)
}

#[tokio::test]
async fn iris_then_literals_then_blank_nodes_by_code_point() {
    let graph = Graph::parse(&[
        ("urn:a", "urn:p", "_:node"),
        ("_:node", LABEL, "\"z"),
        ("_:node", "urn:p", "\"a"),
        ("urn:a", "urn:p", "_:other"),
        ("_:other", "urn:p", "\"a"),
        ("urn:a", "urn:p", "_:shared"),
        ("urn:a", "urn:q", "_:shared"),
        ("_:shared", "urn:p", "\"s"),
        ("urn:a", "urn:p", "\"\u{FFFD}"),
        ("urn:a", "urn:p", "\"\u{10000}"),
        ("urn:a", "urn:p", "\"urn:z"),
        ("urn:a", "urn:p", "\"urn:z@en-GB"),
        ("urn:a", "urn:p", "\"urn:z@en"),
        ("urn:a", "urn:p", "\"urn:z@DE"),
        ("urn:a", "urn:p", "\"urn:z^^urn:type"),
        ("urn:a", "urn:p", "urn:z"),
        ("urn:a", LABEL, "\"label"),
    ]);
    let text = order(&graph).await;
    let label = text
        .lines()
        .find_map(|line| line.strip_prefix("  <urn:q> "));
    let label = label.unwrap();
    assert_eq!(label.len(), 19);
    let expected = format!(
        "<urn:a>\n  <{LABEL}> \"label\"\n  <urn:p> <urn:z>\n  <urn:p> \"urn:z\"\n  \
         <urn:p> \"urn:z\"^^<urn:type>\n  <urn:p> \"urn:z\"@DE\n  <urn:p> \"urn:z\"@en\n  \
         <urn:p> \"urn:z\"@en-GB\n  <urn:p> \"\u{FFFD}\"\n  <urn:p> \"\u{10000}\"\n  \
         <urn:p> {label}\n  <urn:p> []\n    <{LABEL}> \"z\"\n    <urn:p> \"a\"\n  \
         <urn:p> []\n    <urn:p> \"a\"\n  <urn:q> {label}\n{label}\n  <urn:p> \"s\"\n"
    );
    assert_eq!(text, expected);
}

#[tokio::test]
async fn only_a_plain_cell_is_part_of_a_list() {
    let list = |extra: &[(&str, &str, &str)]| {
        let mut statements = vec![
            ("urn:a", "urn:p", "_:1"),
            ("_:1", FIRST, "\"one"),
            ("_:1", REST, "_:2"),
            ("_:2", FIRST, "urn:two"),
            ("_:2", REST, NIL),
        ];
        statements.extend_from_slice(extra);
        Graph::parse(&statements)
    };
    for (extra, members) in [
        (&[][..], Some(2)),
        (&[("_:2", FIRST, "urn:three")], None),
        (&[("_:2", REST, "urn:three")], None),
        (&[("_:1", "urn:q", "urn:three")], None),
        (&[("urn:b", "urn:q", "_:2")], None),
    ] {
        let mut graph = Stage::new().in_form_1().graph(&list(extra)).await.unwrap();
        let tree = graph.next_subject().await.unwrap().unwrap();
        let value = &tree.properties(tree.top())[0].values()[0];
        let rdf_canonical_form::Value::Node(node) = value else {
            panic!("{value:?}");
        };
        let found = tree.collection(*node).map(|it| it.unwrap().len());
        assert_eq!(found, members, "{extra:?}");
    }
}

/// A label says what its node says, and nothing about the rest.
#[tokio::test]
async fn a_change_elsewhere_keeps_the_labels() {
    let statements = [
        ("urn:a", "urn:p", "_:x"),
        ("urn:b", "urn:p", "_:x"),
        ("_:x", "urn:q", "_:y"),
        ("_:y", "urn:q", "_:x"),
        ("_:y", "urn:q", "\"v"),
    ];
    let more = [("urn:c", "urn:p", "_:y"), ("_:z", "urn:p", "_:x")];
    let labels = |text: &str| -> BTreeSet<String> {
        text.lines()
            .filter(|line| line.starts_with("_:"))
            .map(str::to_owned)
            .collect()
    };
    let before = labels(&order(&Graph::parse(&statements)).await);
    // One of the two is nested in the other, until something else uses it.
    assert_eq!(before.len(), 1);
    let after = labels(&order(&Graph::parse(&[&statements[..], &more].concat())).await);
    assert_eq!(after.len(), 2);
    assert!(before.is_subset(&after));
}

#[tokio::test]
async fn nodes_that_say_the_same_are_numbered() {
    // Two pairs of empty nodes, told apart only by what refers to them.
    let graph = Graph::parse(&[
        ("urn:a", "urn:p", "_:x"),
        ("urn:a", "urn:q", "_:x"),
        ("urn:b", "urn:p", "_:y"),
        ("urn:b", "urn:q", "_:y"),
    ]);
    let text = order(&graph).await;
    let labels: BTreeSet<_> = text
        .lines()
        .filter_map(|line| line.split_once("_:"))
        .map(|(_, label)| label)
        .collect();
    let labels: Vec<_> = labels.into_iter().collect();
    assert_eq!(labels.len(), 2);
    assert_eq!(format!("{}-2", labels[0]), labels[1]);
    assert_eq!(order(&graph.reversed()).await, text);
}

#[tokio::test]
async fn limits_on_labels_are_typed_errors() {
    let bytes = |count| NonZeroUsize::new(count).unwrap();
    // Ten nodes that all refer to each other: no way to tell them apart.
    let mut clique = Vec::new();
    for from in 0..10 {
        for to in (0..10).filter(|to| *to != from) {
            clique.push((format!("_:n{from}"), "urn:p".to_owned(), format!("_:n{to}")));
        }
    }
    let graph = owned(&clique);
    let default = OrderingLimits::default;
    let work = default().with_label_work(bytes(1024 * 1024));
    let size = default().with_component_bytes(bytes(1024));
    for (limits, name) in [(work, "LabelWork"), (size, "ComponentBytes")] {
        let stage = Stage::with(limits, Stage::MEMORY).in_form_1();
        let error = stage.order(&graph).await.unwrap_err();
        assert!(error.is_budget());
        let found = match error {
            OrderingError::Budget(Budget::LabelWork { .. }) => "LabelWork",
            OrderingError::Budget(Budget::ComponentBytes { .. }) => "ComponentBytes",
            other => panic!("{other}"),
        };
        assert_eq!(found, name);
    }
}

/// Two long cycles, one with a tail of nested nodes, and a chain.
#[tokio::test]
async fn long_cycles_are_labelled() {
    let mut statements = Vec::new();
    for cycle in 0..2 {
        for n in 0..50 {
            let next = (n + 1) % 50;
            statements.push((
                format!("_:{cycle}-{n}"),
                "urn:p".to_owned(),
                format!("_:{cycle}-{next}"),
            ));
        }
    }
    let nested = ("_:0-7".to_owned(), "urn:q".to_owned(), "_:tail".to_owned());
    statements.push(nested);
    statements.push(("_:tail".into(), "urn:q".into(), "\"end".into()));
    let graph = owned(&statements);
    let text = order(&graph).await;
    let tops = |text: &str| text.lines().filter(|it| it.starts_with("_:")).count();
    assert_eq!(tops(&text), 100);
    assert_eq!(text.matches("[]").count(), 1);
    assert_eq!(order(&graph.reversed()).await, text);
}

/// Many groups in little memory.
#[tokio::test]
async fn labels_spill() {
    let mut statements = Vec::new();
    for n in 0..4_000 {
        let node = format!("_:n{n}");
        for property in ["urn:p", "urn:q"] {
            statements.push((format!("urn:s{n}"), property.to_owned(), node.clone()));
        }
        statements.push((node, "urn:v".to_owned(), format!("\"{}", n % 1_000)));
    }
    let graph = owned(&statements);
    let small = Stage::with(OrderingLimits::default(), 16 * 1024 * 1024).in_form_1();
    assert_eq!(small.order(&graph).await.unwrap(), order(&graph).await);
}

/// A graph dense in shared nodes, cycles, repeated content and triple terms.
fn tangled(random: &mut Random, nodes: usize) -> Graph {
    let names: Vec<_> = (0..nodes)
        .map(|n| format!("_:n{n}"))
        .chain(["urn:a".to_owned(), "urn:b".to_owned()])
        .collect();
    let mut statements = Vec::new();
    for _ in 0..nodes * 2 {
        let subject = names[random.below(names.len())].clone();
        let property = format!("urn:p{}", random.below(2));
        let object = match random.below(4) {
            0 => format!("\"v{}", random.below(2)),
            _ => names[random.below(names.len())].clone(),
        };
        statements.push((subject, property, object));
    }
    let mut graph = owned(&statements);
    for _ in 0..random.below(3) {
        let triple = graph.0[random.below(graph.0.len())].clone();
        let (subject, property, _) = graph.0[random.below(graph.0.len())].clone().into_parts();
        graph
            .0
            .push(Triple::new(subject, property, Term::triple(triple)));
    }
    graph
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    /// The order of the statements and the labels make no difference.
    #[test]
    fn form_1_depends_on_the_graph_alone(seed in any::<u64>(), nodes in 1_usize..9) {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let mut random = Random::new(seed);
            let graph = tangled(&mut random, nodes);
            let expected = order(&graph).await;
            for _ in 0..3 {
                let shuffled = graph.shuffled(&mut random);
                prop_assert_eq!(order(&shuffled).await, expected.clone());
            }
            Ok(())
        })?;
    }
}

#[tokio::test]
async fn the_scope_of_labels_is_reserved() {
    let node = |label: &str| {
        let scope = iri_rfc3987::Iri::parse_owned("urn:rdf-canonical-form:label".to_owned());
        BlankNodeId::try_new(scope.unwrap(), label.to_owned()).unwrap()
    };
    let mut graph = Graph::parse(&[("urn:a", "urn:p", "_:b")]);
    let (_, property, object) = graph.0[0].clone().into_parts();
    graph.0.push(Triple::new(
        Subject::BlankNode(node("c1")),
        property,
        object,
    ));
    let error = Stage::new().in_form_1().order(&graph).await.unwrap_err();
    assert!(matches!(error, OrderingError::ReservedScope { .. }));
}

/// Most statements of a graph have nothing to do with its labels. Those that
/// do are found through lists, cycles and triple terms, however deep.
#[tokio::test]
async fn labels_say_all_that_they_are_connected_to() {
    let mut graph = Graph::parse(&[
        // Reached from below: `_:x` is nested under a nested node.
        ("urn:a", "urn:p", "_:1"),
        ("_:1", "urn:p", "_:2"),
        ("_:1", "urn:q", "\"beside"),
        ("_:2", "urn:p", "_:x"),
        ("urn:b", "urn:p", "_:x"),
        // Reached from above.
        ("_:x", "urn:p", "_:3"),
        ("_:3", "urn:p", "_:4"),
        ("_:4", "urn:p", "\"below"),
        // A cycle with a way in and a way out.
        ("_:5", "urn:p", "_:6"),
        ("_:6", "urn:p", "_:7"),
        ("_:7", "urn:p", "_:6"),
        ("_:7", "urn:p", "_:8"),
        ("_:8", "urn:p", "\"out"),
        ("_:top", "urn:p", "_:5"),
        // The subject of a triple term, which a nested node says.
        ("urn:c", "urn:p", "_:9"),
        ("_:9", "urn:q", "\"says"),
        ("_:10", "urn:p", "\"term"),
        // Not connected to any label.
        ("urn:a", "urn:q", "_:11"),
        ("_:11", "urn:p", "_:12"),
        ("_:12", "urn:p", "\"far"),
        ("_:13", "urn:p", "_:14"),
        ("_:14", "urn:p", "\"away"),
    ]);
    let subject = |at: usize| graph.0[at].subject().clone();
    let property = graph.0[0].predicate().clone();
    let (says, term) = (subject(15), subject(16));
    let nested = Triple::new(term, property.clone(), graph.0[2].object().clone());
    graph
        .0
        .push(Triple::new(says, property, Term::triple(nested)));
    let text = order(&graph).await;
    let labels: Vec<_> = text.lines().filter(|it| it.starts_with("_:")).collect();
    assert_eq!(
        labels,
        [
            "_:cf06218bebce74eef",
            "_:cab0007ba4e77f583",
            "_:c5f0ae122b56c76ab"
        ]
    );
    assert_eq!(order(&graph.reversed()).await, text);
}
