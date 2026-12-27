//! Labels for all blank nodes of a dataset.

use {
    super::{
        common::{Graph, Random},
        datasets::{Dataset, comment},
    },
    proptest::prelude::*,
    rdf_canonical_form::{BlankNodeLabels, CommentPlace, LabellingStage, OrderingLimits, Part},
    rdf_structural_model::{BlankNodeId, GraphName, Quad, Subject, Term, Triple},
    sort_governor::{SorterConfig, SorterHandle, StaticPressure},
    std::{
        collections::{BTreeMap, BTreeSet},
        sync::Arc,
    },
};

fn sorter() -> SorterHandle {
    SorterHandle::spawn(
        SorterConfig::default(),
        32,
        Arc::new(StaticPressure::new(64 * 1024 * 1024, 0)),
        std::env::temp_dir(),
    )
}

/// The quads with the labels that [`BlankNodeLabels`] returns, and how many it
/// returned.
pub async fn with_labels(quads: &[Quad]) -> (Vec<Quad>, usize) {
    with_noted_labels(quads, |_| None).await
}

/// The same, with notes. A quad for which `note` has a text is a statement in
/// the default graph with that note.
pub async fn with_noted_labels(
    quads: &[Quad],
    note: impl Fn(&GraphName) -> Option<&str>,
) -> (Vec<Quad>, usize) {
    let mut stage = BlankNodeLabels::open(&sorter(), OrderingLimits::default())
        .await
        .unwrap();
    for quad in quads {
        if let Some(note) = note(quad.graph()) {
            let quad = Quad::new(quad.triple().clone(), GraphName::Default);
            stage.insert_noted(&quad, note).await.unwrap();
        } else {
            stage.insert(quad).await.unwrap();
        }
    }
    let mut labelled = stage.finish().await.unwrap();
    let mut labels = BTreeMap::new();
    let mut count = 0;
    while let Some(node) = labelled.next().await.unwrap() {
        assert_eq!(node.labelled.scope(), &LabellingStage::scope());
        labels.insert(node.source, node.labelled);
        count += 1;
    }
    // A helper node has no label.
    let rename = &mut |node: &BlankNodeId<String>| labels.get(node).unwrap_or(node).clone();
    (renamed(quads, rename), count)
}

struct Labelled(Vec<Part>);

impl Labelled {
    async fn of(parts: impl IntoIterator<Item = Part>) -> Self {
        let mut stage = LabellingStage::new(sorter(), OrderingLimits::default());
        let mut done = Vec::new();
        for part in parts {
            done.extend(stage.insert(part).await.unwrap());
        }
        let mut rest = stage.finish().await.unwrap();
        while let Some(part) = rest.next().await.unwrap() {
            done.push(part);
        }
        Self(done)
    }

    async fn of_dataset(dataset: &Dataset) -> Self {
        Self::of(dataset.quads.iter().cloned().map(Part::Statement)).await
    }

    /// The distinct statements, in order.
    fn lines(&self) -> BTreeSet<String> {
        let parts = self.0.iter();
        parts
            .filter_map(|part| match part {
                Part::Statement(quad) => Some(line(quad)),
                Part::Comment(..) => None,
            })
            .collect()
    }

    fn quads(&self) -> Vec<Quad> {
        let parts = self.0.iter();
        parts
            .filter_map(|part| match part {
                Part::Statement(quad) => Some(quad.clone()),
                Part::Comment(..) => None,
            })
            .collect()
    }
}

fn line(quad: &Quad) -> String {
    let triple = quad.triple();
    let subject = object_of(triple.subject());
    let graph = match quad.graph() {
        GraphName::Default => String::new(),
        GraphName::Iri(iri) => format!(" <{iri}>"),
        GraphName::BlankNode(node) => format!(" _:{}", node.label()),
        GraphName::Extension(never) => match *never {},
    };
    let (subject, object) = (term(&subject), term(triple.object()));
    format!("{subject} <{}> {object}{graph}", triple.predicate())
}

fn object_of(subject: &Subject) -> Term {
    match subject.clone() {
        Subject::Iri(iri) => Term::Iri(iri),
        Subject::BlankNode(node) => Term::BlankNode(node),
        Subject::Extension(never) => match never {},
    }
}

fn term(term: &Term) -> String {
    match term {
        Term::Iri(iri) => format!("<{iri}>"),
        Term::BlankNode(node) => format!("_:{}", node.label()),
        Term::Literal(literal) => format!("{:?}", literal.lexical()),
        Term::Triple(nested) => {
            let quad = Quad::new((**nested).clone(), GraphName::Default);
            format!("<<( {} )>>", line(&quad))
        }
        Term::Extension(never) => match *never {},
    }
}

/// The same quads as if they were read from a document.
fn as_source(quads: &[Quad]) -> Vec<Quad> {
    renamed(quads, &mut |node| {
        BlankNodeId::try_new(Graph::iri("urn:again"), node.label().to_owned()).unwrap()
    })
}

pub fn renamed(
    quads: &[Quad],
    rename: &mut dyn FnMut(&BlankNodeId<String>) -> BlankNodeId<String>,
) -> Vec<Quad> {
    let quads = quads.iter().cloned().map(|quad| {
        let (triple, graph) = quad.into_parts();
        let triple = Graph::renamed(triple, rename);
        let graph = match graph {
            GraphName::BlankNode(node) => GraphName::BlankNode(rename(&node)),
            other => other,
        };
        Quad::new(triple, graph)
    });
    quads.collect()
}

/// The scope of the labels is no exception: nothing is renamed in place.
#[tokio::test]
async fn labels_can_be_labelled_again() {
    let dataset = Dataset::parse(&[
        ("", "_:x", "urn:q", "_:y"),
        ("", "_:z", "urn:q", "_:y"),
        ("", "_:y", "urn:q", "urn:1"),
        ("", "urn:a", "urn:q", "urn:1"),
    ]);
    let (once, count) = with_labels(&dataset.quads).await;
    assert_eq!(count, 3);
    assert_eq!(with_labels(&once).await, (once, 3));
}

#[tokio::test]
async fn what_has_no_blank_node_passes_through() {
    let dataset = Dataset::parse(&[
        ("urn:g", "urn:a", "urn:p", "urn:b"),
        ("", "urn:a", "urn:p", "_:x"),
        ("", "_:x", "urn:q", "_:y"),
        ("", "_:x", "urn:q", "_:y"),
    ]);
    let labelled = Labelled::of_dataset(&dataset).await;
    assert_eq!(labelled.0[0], Part::Statement(dataset.quads[0].clone()));
    assert_eq!(labelled.0.len(), 3);
    let again = as_source(&labelled.quads());
    let again = Labelled::of(again.into_iter().map(Part::Statement)).await;
    assert_eq!(again.lines(), labelled.lines());
}

/// The label follows from what the node says, so another statement does not
/// change the labels of the other nodes.
#[tokio::test]
async fn a_change_stays_small() {
    let mut dataset = Dataset::parse(&[
        ("", "urn:a", "urn:p", "_:x"),
        ("", "_:x", "urn:q", "urn:1"),
        ("", "urn:b", "urn:p", "_:y"),
        ("", "_:y", "urn:q", "urn:2"),
    ]);
    let before = Labelled::of_dataset(&dataset).await.lines();
    let more = Dataset::parse(&[("", "_:y", "urn:q", "urn:3")]);
    dataset.quads.extend(more.quads);
    let after = Labelled::of_dataset(&dataset).await.lines();
    assert_eq!(before.intersection(&after).count(), 2);
}

/// Two dozen nodes that nothing tells apart: under one node, in a chain below
/// it, as subjects that nothing refers to, and beside nodes in a cycle.
#[tokio::test]
async fn equal_nodes_take_no_time() {
    let mut statements = vec![
        ("", "_:c0".to_owned(), "urn:next", "_:c1".to_owned()),
        ("", "_:c1".to_owned(), "urn:next", "_:c0".to_owned()),
        ("", "urn:a".to_owned(), "urn:p", "_:hub".to_owned()),
        ("", "urn:b".to_owned(), "urn:p", "_:hub".to_owned()),
    ];
    for n in 0..24 {
        statements.push(("", "_:hub".into(), "urn:has", format!("_:child{n}")));
        statements.push(("", format!("_:child{n}"), "urn:p", format!("_:leaf{n}")));
        statements.push(("", format!("_:leaf{n}"), "urn:p", "urn:1".into()));
        statements.push(("", format!("_:root{n}"), "urn:about", "_:hub".into()));
        statements.push(("", format!("_:c{}", n % 2), "urn:has", format!("_:of{n}")));
    }
    let statements: Vec<_> = statements
        .iter()
        .map(|(g, s, p, o)| (*g, s.as_str(), *p, o.as_str()))
        .collect();
    let dataset = Dataset::parse(&statements);
    let expected = Labelled::of_dataset(&dataset).await.lines();
    assert_eq!(expected.len(), statements.len());
    let random = &mut Random::new(5);
    for _ in 0..5 {
        let shuffled = dataset.shuffled(random);
        let labelled = Labelled::of_dataset(&shuffled).await;
        assert_eq!(labelled.lines(), expected);
    }
}

/// A node that several statements refer to, and others that say the same but
/// are used once. What refers to the first is not what refers to the others.
#[tokio::test]
async fn a_shared_node_differs_from_equal_nodes() {
    let below = |prefix: &str| {
        // The node `x` is shared, and the others are not.
        let nodes = [("h", "x", "y", "x"), ("i", "z", "x", "w")];
        let statements = nodes.map(|(subject, one, two, three)| {
            let names = [subject, one, two, three].map(|name| format!("_:{prefix}{name}"));
            let object = |at: usize, property| ("", names[0].clone(), property, names[at].clone());
            [object(1, "urn:1"), object(2, "urn:2"), object(3, "urn:3")]
        });
        statements.concat()
    };
    let parse = |statements: Vec<(&'static str, String, &'static str, String)>| {
        let statements: Vec<_> = statements
            .iter()
            .map(|(g, s, p, o)| (*g, s.as_str(), *p, o.as_str()))
            .collect();
        Dataset::parse(&statements)
    };
    let mut nested = below("");
    nested
        .extend(["h", "i"].map(|name| ("", format!("_:top{name}"), "urn:4", format!("_:{name}"))));
    let mut beside_a_cycle = below("");
    for (one, other) in [("c", "d"), ("d", "c")] {
        beside_a_cycle.push(("", format!("_:{one}"), "urn:4", format!("_:{other}")));
        beside_a_cycle.push(("", format!("_:{one}"), "urn:5", "_:e".into()));
    }
    beside_a_cycle.push(("", "_:x".into(), "urn:5", "urn:a".into()));
    for name in ["y", "z", "w"] {
        beside_a_cycle.push(("", format!("_:{name}"), "urn:5", "urn:a".into()));
    }
    beside_a_cycle.push(("", "_:h".into(), "urn:6", "_:c".into()));
    beside_a_cycle.push(("", "_:i".into(), "urn:6", "_:c".into()));
    for statements in [below(""), nested, beside_a_cycle] {
        let dataset = parse(statements);
        let expected = Labelled::of_dataset(&dataset).await.lines();
        for seed in 0..20 {
            let shuffled = dataset.shuffled(&mut Random::new(seed));
            assert_eq!(Labelled::of_dataset(&shuffled).await.lines(), expected);
        }
    }
}

/// Only comments tell these nodes apart, and they keep their node.
#[tokio::test]
async fn comments_go_with_their_nodes() {
    let node = |n: usize| Subject::try_from(Graph::term(&format!("_:n{n}"))).unwrap();
    let mut parts = Vec::new();
    for n in 0..12 {
        let object = object_of(&node(n));
        let triple = Triple::new(node((n + 11) % 12), Graph::iri("urn:p"), object);
        let place = CommentPlace::Value(triple.clone());
        let text = comment(&n.to_string(), n as u64);
        parts.push(Part::Comment(GraphName::Default, place, text));
        parts.push(Part::Statement(Quad::new(triple, GraphName::Default)));
    }
    let stray = CommentPlace::Subject(node(99));
    let stray = Part::Comment(GraphName::Default, stray, comment("stray", 99));
    parts.push(stray.clone());
    let read = |labelled: &Labelled| -> BTreeSet<String> {
        let comments = labelled.0.iter().filter_map(|part| match part {
            Part::Comment(_, CommentPlace::Value(triple), comment) => {
                let quad = Quad::new(triple.clone(), GraphName::Default);
                Some(format!("{} #{}", line(&quad), comment.text()))
            }
            _ => None,
        });
        comments.collect()
    };
    let labelled = Labelled::of(parts).await;
    assert!(labelled.0.contains(&stray));
    let comments = read(&labelled);
    let statements = labelled.lines();
    assert_eq!(comments.len(), 12);
    for comment in &comments {
        let (line, _) = comment.split_once(" #").unwrap();
        assert!(statements.contains(line), "{comment}");
    }
}

/// Repeated statements come once, but every comment stays, also if another one
/// has the same text at the same place.
#[tokio::test]
async fn equal_comments_all_stay() {
    let node = Subject::try_from(Graph::term("_:n")).unwrap();
    let triple = Triple::new(node.clone(), Graph::iri("urn:p"), Graph::term("urn:o"));
    let mut parts = Vec::new();
    for at in 0..3 {
        let places = [
            CommentPlace::Subject(node.clone()),
            CommentPlace::ValueLine(triple.clone()),
        ];
        for (place, offset) in places.into_iter().zip([10, 20]) {
            let comment = comment(" TODO", offset + at);
            parts.push(Part::Comment(GraphName::Default, place, comment));
        }
        let quad = Quad::new(triple.clone(), GraphName::Default);
        parts.push(Part::Statement(quad));
    }
    let labelled = Labelled::of(parts).await;
    assert_eq!(labelled.quads().len(), 1);
    let mut offsets: Vec<_> = labelled
        .0
        .iter()
        .filter_map(|part| match part {
            Part::Comment(_, place, comment) => {
                let is_beside = matches!(place, CommentPlace::ValueLine(_));
                assert_eq!(comment.text(), " TODO");
                Some((is_beside, comment.position().byte_offset()))
            }
            Part::Statement(_) => None,
        })
        .collect();
    offsets.sort_unstable();
    let expected = [10, 11, 12].map(|at| (false, at));
    let beside = [20, 21, 22].map(|at| (true, at));
    assert_eq!(offsets, [expected, beside].concat());
}

/// The labels are the same for many orders and names in the source.
async fn has_one_set_of_labels(statements: &[(&str, &str, &str, &str)]) {
    let dataset = Dataset::parse(statements);
    let lines = Labelled::of_dataset(&dataset).await.lines();
    let random = &mut Random::new(3);
    for _ in 0..40 {
        let shuffled = dataset.shuffled(random);
        assert_eq!(Labelled::of_dataset(&shuffled).await.lines(), lines);
    }
}

/// `x` and `y` say the same, and so do the graphs that they are in. Only `r`
/// makes a difference, by referring to `y`.
#[tokio::test]
async fn what_refers_to_a_node_can_tell_others_apart() {
    has_one_set_of_labels(&[
        ("_:g1", "_:x", "urn:p", "_:y"),
        ("_:g2", "_:y", "urn:p", "_:x"),
        ("urn:g", "_:r", "urn:p", "_:y"),
    ])
    .await;
}

/// `y` and `n` both refer to `x`, and `x` leads back to `y` alone. The search
/// is for `l1` and `l2`, and has no need of what refers to `y` and `n`.
#[tokio::test]
async fn a_node_in_a_cycle_differs_from_one_that_leads_to_it() {
    let statements = [
        ("_:y", "urn:p", "_:x"),
        ("_:n", "urn:p", "_:x"),
        ("_:x", "urn:q", "_:c"),
        ("_:c", "urn:1", "_:y"),
        ("_:x", "urn:r", "_:l1"),
        ("_:e", "urn:r", "_:l1"),
        ("_:x", "urn:s", "_:l2"),
        ("_:e", "urn:s", "_:l2"),
        ("_:h1", "urn:1", "_:y"),
        ("_:h2", "urn:2", "_:n"),
        ("_:h3", "urn:3", "_:n"),
    ];
    let mut statements = statements.map(|(s, p, o)| ("", s, p, o)).to_vec();
    // The numbers of `l1` and `l2` among these show the order of the groups.
    let others = (0..30).map(|n| [format!("_:z{n}"), format!("urn:t{n}"), format!("_:k{n}")]);
    let others: Vec<_> = others.collect();
    statements.extend(others.iter().map(|[s, p, o]| ("", &**s, &**p, &**o)));
    has_one_set_of_labels(&statements).await;
}

/// The nodes under `a`, `b` and `d` say nothing. Those of `d` are one step
/// further from a node with a place, wherever `d` is in the source.
#[tokio::test]
async fn nested_nodes_have_one_order() {
    let parents = [
        ("_:a", ["_:a0", "_:two", "_:one"]),
        ("_:b", ["_:two", "_:two", "_:b2"]),
        ("_:c", ["_:one", "_:one", "_:q"]),
        ("_:d", ["_:d0", "_:d1", "_:q"]),
    ];
    let properties = ["urn:p0", "urn:p1", "urn:p2"];
    let mut statements = vec![
        ("", "_:q", "urn:p", "urn:a"),
        ("", "_:top1", "urn:p", "_:a"),
        ("", "_:top2", "urn:p", "_:d"),
    ];
    for (parent, objects) in parents {
        let objects = properties.into_iter().zip(objects);
        statements.extend(objects.map(|(property, object)| ("", parent, property, object)));
    }
    has_one_set_of_labels(&statements).await;
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    /// Neither the order nor the labels of the source make a difference, and
    /// the labels are those that the result has when it is read again.
    #[test]
    fn a_dataset_has_one_set_of_labels(seed: u64, statements in 1_usize..14) {
        let random = &mut Random::new(seed);
        let dataset = Dataset::random(random, statements);
        let shuffled = dataset.shuffled(random);
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (one, other, again) = runtime.block_on(async {
            let one = Labelled::of_dataset(&dataset).await;
            let other = Labelled::of_dataset(&shuffled).await.lines();
            let again = as_source(&one.quads()).into_iter().map(Part::Statement);
            let again = Labelled::of(again).await.quads();
            (one, other, again)
        });
        prop_assert_eq!(one.lines(), other);
        // The labels alone are the same ones.
        for quads in [&dataset.quads, &shuffled.quads] {
            let (labelled, _) = runtime.block_on(with_labels(quads));
            prop_assert_eq!(labelled.iter().map(line).collect::<BTreeSet<_>>(), one.lines());
        }
        let lines = |quads: &[Quad]| quads.iter().map(line).collect::<BTreeSet<_>>();
        prop_assert_eq!(lines(&one.quads()), lines(&again));
        let distinct: BTreeSet<_> = dataset.quads.iter().map(line).collect();
        prop_assert_eq!(one.lines().len(), distinct.len());
    }

    /// The same when most nodes can be told apart only by what refers to them.
    #[test]
    fn equal_nodes_have_one_set_of_labels(seed: u64) {
        let random = &mut Random::new(seed);
        let dataset = Dataset::alike(random);
        let shuffled = dataset.shuffled(random);
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let lines = Labelled::of_dataset(&dataset).await.lines();
            assert_eq!(Labelled::of_dataset(&shuffled).await.lines(), lines);
        });
    }
}
