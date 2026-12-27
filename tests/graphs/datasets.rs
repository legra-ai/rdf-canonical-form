//! The order and the labels of datasets.

use {
    super::common::{Graph, Random, Stage},
    proptest::prelude::*,
    rdf_canonical_form::{
        Comment, CommentPlace, DocumentOrder, GraphPlace, OrderedGraph, OrderingError,
        OrderingLimits, OrderingStage,
    },
    rdf_structural_model::{BlankNodeId, DocumentPosition, GraphName, Quad, Subject, Term, Triple},
    sort_governor::{SorterConfig, SorterHandle, StaticPressure},
    std::{collections::BTreeMap, fmt::Write as _, num::NonZeroU64, sync::Arc},
};

#[derive(Clone, Default)]
pub struct Dataset {
    pub quads: Vec<Quad>,
    graphs: Vec<GraphName>,
}

impl Dataset {
    /// The first part is the graph, or empty for the default graph.
    pub fn parse(statements: &[(&str, &str, &str, &str)]) -> Self {
        let quads = statements.iter().map(|(graph, s, p, o)| {
            let mut triples = Graph::parse(&[(s, p, o)]).0;
            Quad::new(triples.remove(0), Self::name(graph))
        });
        Self {
            quads: quads.collect(),
            graphs: Vec::new(),
        }
    }

    pub fn name(text: &str) -> GraphName {
        if text.is_empty() {
            return GraphName::Default;
        }
        match Graph::term(text) {
            Term::Iri(iri) => GraphName::Iri(iri),
            Term::BlankNode(node) => GraphName::BlankNode(node),
            other => panic!("{other:?}"),
        }
    }

    /// Parents that refer to the same few properties, over nodes of which most
    /// say nothing. So most nodes say the same as another one, and some of
    /// them are shared.
    pub fn alike(random: &mut Random) -> Self {
        let leaves = 2 + random.below(6);
        let mut quads = Vec::new();
        for parent in 0..2 + random.below(3) {
            for property in 0..3 {
                let property = format!("urn:p{property}");
                let leaf = format!("_:leaf{}", random.below(leaves));
                quads.push((format!("_:parent{parent}"), property, leaf));
            }
        }
        for leaf in 0..random.below(3) {
            quads.push((format!("_:leaf{leaf}"), "urn:p".into(), "urn:a".into()));
        }
        for parent in 0..random.below(3) {
            let object = format!("_:parent{parent}");
            quads.push((format!("_:top{parent}"), "urn:p".into(), object));
        }
        let quads: Vec<_> = quads
            .iter()
            .map(|(s, p, o)| ("", s.as_str(), p.as_str(), o.as_str()))
            .collect();
        Self::parse(&quads)
    }

    pub fn random(random: &mut Random, statements: usize) -> Self {
        let graphs = ["", "urn:g", "urn:h", "_:n0", "_:n1"];
        let mut quads = Vec::new();
        for _ in 0..statements {
            let mut node = || match random.below(7) {
                0 => "urn:a".to_owned(),
                1 => "urn:b".to_owned(),
                n => format!("_:n{}", n - 2),
            };
            let (subject, object) = (node(), node());
            let property = format!("urn:p{}", random.below(2));
            let graph = graphs[random.below(graphs.len())];
            quads.push((graph, subject, property, object));
        }
        let quads: Vec<_> = quads
            .iter()
            .map(|(g, s, p, o)| (*g, s.as_str(), p.as_str(), o.as_str()))
            .collect();
        let mut this = Self::parse(&quads);
        if random.below(2) == 0 {
            this.graphs.push(Self::name("_:n4"));
        }
        this
    }

    pub fn shuffled(&self, random: &mut Random) -> Self {
        let mut quads = self.quads.clone();
        for at in (1..quads.len()).rev() {
            quads.swap(at, random.below(at + 1));
        }
        let mut labels = BTreeMap::new();
        let rename = &mut |node: &BlankNodeId<String>| {
            let next = labels.len();
            let salt = random.below(1000);
            let label = labels
                .entry(node.label().to_owned())
                .or_insert_with(|| format!("r{salt}-{next}"));
            BlankNodeId::try_new(node.scope().clone(), label.clone()).unwrap()
        };
        let mut quads = quads.into_iter().map(|quad| {
            let (triple, graph) = quad.into_parts();
            let triple = Graph::renamed(triple, rename);
            let graph = match graph {
                GraphName::BlankNode(node) => GraphName::BlankNode(rename(&node)),
                other => other,
            };
            Quad::new(triple, graph)
        });
        let quads = quads.by_ref().collect();
        let graphs = self.graphs.iter().map(|graph| match graph {
            GraphName::BlankNode(node) => GraphName::BlankNode(rename(node)),
            other => other.clone(),
        });
        Self {
            quads,
            graphs: graphs.collect(),
        }
    }

    async fn insert(&self, stage: &mut OrderingStage) {
        for quad in &self.quads {
            stage.insert_quad(quad.clone()).await.unwrap();
        }
        for graph in &self.graphs {
            stage.declare_graph(graph.clone()).await.unwrap();
        }
    }

    async fn order(&self) -> String {
        let mut stage = Stage::new().dataset().await;
        self.insert(&mut stage).await;
        Self::text(stage.finish().await.unwrap()).await
    }

    async fn text(mut graph: OrderedGraph) -> String {
        let mut text = Stage::subjects(&mut graph).await.unwrap();
        while let Some(block) = graph.next_graph().await.unwrap() {
            for comment in block.comments(GraphPlace::Above) {
                writeln!(text, "#{}", comment.text()).unwrap();
            }
            match block.name() {
                Subject::Iri(iri) => write!(text, "GRAPH <{iri}>").unwrap(),
                Subject::BlankNode(node) => write!(text, "GRAPH _:{}", node.label()).unwrap(),
                Subject::Extension(never) => match *never {},
            }
            for comment in block.comments(GraphPlace::Line) {
                write!(text, " #{}", comment.text()).unwrap();
            }
            text.push('\n');
            text.push_str(&Stage::subjects(&mut graph).await.unwrap());
            let stray = graph.take_stray_comments();
            for comment in stray.iter().chain(block.comments(GraphPlace::End)) {
                writeln!(text, "#{} (end)", comment.text()).unwrap();
            }
        }
        text
    }
}

#[tokio::test]
async fn the_default_graph_then_iris_then_blank_nodes() {
    let mut dataset = Dataset::parse(&[
        ("urn:z", "urn:a", "urn:p", "urn:1"),
        ("_:g", "urn:a", "urn:p", "urn:2"),
        ("urn:B", "urn:b", "urn:p", "_:own"),
        ("urn:B", "_:own", "urn:p", "urn:3"),
        ("urn:B", "_:free", "urn:p", "urn:4"),
        ("urn:B", "urn:a", "urn:p", "urn:5"),
        ("", "urn:z", "urn:p", "urn:6"),
    ]);
    dataset.graphs.push(Dataset::name("urn:empty"));
    dataset.graphs.push(Dataset::name("urn:B"));
    let text = dataset.order().await;
    let (named, blank) = text.split_once("GRAPH _:c").unwrap();
    assert_eq!(
        named,
        "<urn:z>\n  <urn:p> <urn:6>\n\
         GRAPH <urn:B>\n<urn:a>\n  <urn:p> <urn:5>\n<urn:b>\n  <urn:p> []\n    <urn:p> <urn:3>\n\
         []\n  <urn:p> <urn:4>\n\
         GRAPH <urn:empty>\n\
         GRAPH <urn:z>\n<urn:a>\n  <urn:p> <urn:1>\n"
    );
    assert_eq!(&blank[16..], "\n<urn:a>\n  <urn:p> <urn:2>\n");
}

/// A node that is used in one graph is nested there. One that is used in two
/// has the same label in both.
#[tokio::test]
async fn a_node_of_two_graphs_has_one_label() {
    let dataset = Dataset::parse(&[
        ("", "urn:a", "urn:p", "_:x"),
        ("urn:g", "_:x", "urn:p", "urn:1"),
        ("_:x", "urn:b", "urn:p", "urn:2"),
    ]);
    let text = dataset.order().await;
    let (_, rest) = text.split_once("_:").unwrap();
    let label = &rest[..17];
    let expected = format!(
        "<urn:a>\n  <urn:p> _:{label}\n\
         GRAPH <urn:g>\n_:{label}\n  <urn:p> <urn:1>\n\
         GRAPH _:{label}\n<urn:b>\n  <urn:p> <urn:2>\n"
    );
    assert_eq!(text, expected);
}

#[tokio::test]
async fn one_graph_has_the_order_that_it_has_alone() {
    let random = &mut Random::new(7);
    for _ in 0..50 {
        let graph = Graph::random(random, 12);
        let alone = Stage::new().in_form_1().order(&graph).await.unwrap();
        for name in ["", "urn:g"] {
            let quads = graph.0.iter().cloned();
            let dataset = Dataset {
                quads: quads.map(|it| Quad::new(it, Dataset::name(name))).collect(),
                graphs: Vec::new(),
            };
            let text = dataset.order().await;
            let body = match name {
                "" => &text[..],
                _ => text.strip_prefix("GRAPH <urn:g>\n").unwrap(),
            };
            assert_eq!(body, alone);
        }
    }
}

pub fn comment(text: &str, offset: u64) -> Comment {
    let position = DocumentPosition::new(offset, NonZeroU64::MIN);
    Comment::new(text.to_owned(), position, false)
}

#[tokio::test]
async fn comments_stay_in_their_graph() {
    let dataset = Dataset::parse(&[
        ("", "urn:a", "urn:p", "urn:1"),
        ("urn:g", "urn:a", "urn:p", "urn:1"),
    ]);
    let mut stage = Stage::new().dataset().await;
    dataset.insert(&mut stage).await;
    let graph = Subject::Iri(Graph::iri("urn:g"));
    let places = [
        (GraphPlace::End, "last"),
        (GraphPlace::Line, "line"),
        (GraphPlace::Above, "one"),
        (GraphPlace::Above, "two"),
    ];
    for (offset, (place, text)) in (0..).zip(places) {
        let comment = comment(text, offset);
        stage
            .graph_comment(graph.clone(), place, comment)
            .await
            .unwrap();
    }
    let gone = CommentPlace::Subject(Subject::Iri(Graph::iri("urn:gone")));
    let name = Dataset::name("urn:g");
    stage
        .comment_in(name, gone, comment("stray", 9))
        .await
        .unwrap();
    let text = Dataset::text(stage.finish().await.unwrap()).await;
    assert_eq!(
        text,
        "<urn:a>\n  <urn:p> <urn:1>\n#one\n#two\nGRAPH <urn:g> #line\n<urn:a>\n  \
         <urn:p> <urn:1>\n#stray (end)\n#last (end)\n"
    );
}

/// Nothing but a comment tells these nodes apart. A comment stays with its
/// node, and the label that it gets is the one it had, also with ten nodes or
/// more.
#[tokio::test]
async fn labels_of_equal_nodes_stay_with_their_comments() {
    // Alone, in one group of connected nodes, and as names of graphs.
    let shapes = |shape: usize, n: usize| match shape {
        0 => (format!("_:n{n}"), format!("_:n{n}"), String::new()),
        1 => (
            format!("_:n{n}"),
            format!("_:n{}", (n + 1) % 12),
            String::new(),
        ),
        _ => ("urn:a".to_owned(), "urn:b".to_owned(), format!("_:n{n}")),
    };
    for shape in 0..3 {
        let mut labels: Vec<_> = (0..12).map(|n| format!("n{n}")).collect();
        for run in 0..3 {
            let mut stage = Stage::new().dataset().await;
            let rename = |text: &str| match text.strip_prefix("_:n") {
                Some(n) => format!("_:{}", labels[n.parse::<usize>().unwrap()]),
                None => text.to_owned(),
            };
            for n in 0..12 {
                let (subject, object, graph) = shapes(shape, n);
                let (subject, object, graph) = (rename(&subject), rename(&object), rename(&graph));
                let dataset = Dataset::parse(&[(&graph, &subject, "urn:p", &object)]);
                dataset.insert(&mut stage).await;
                let comment = comment(&n.to_string(), n as u64);
                if graph.is_empty() {
                    let subject = Subject::try_from(Graph::term(&subject)).unwrap();
                    let place = CommentPlace::Subject(subject);
                    stage.comment(place, comment).await.unwrap();
                } else {
                    let name = Subject::try_from(Graph::term(&graph)).unwrap();
                    let place = GraphPlace::Above;
                    stage.graph_comment(name, place, comment).await.unwrap();
                }
            }
            let mut graph = stage.finish().await.unwrap();
            let mut next = vec![String::new(); 12];
            while let Some(tree) = graph.next_subject().await.unwrap() {
                let comments = tree.comments(tree.top()).unwrap();
                let n: usize = comments.above()[0].text().parse().unwrap();
                next[n] = tree.label(tree.top()).unwrap().to_owned();
            }
            while let Some(block) = graph.next_graph().await.unwrap() {
                let n = block.comments(GraphPlace::Above).next().unwrap();
                let n: usize = n.text().parse().unwrap();
                let Subject::BlankNode(node) = block.name() else {
                    panic!("{block:?}");
                };
                next[n] = node.label().to_owned();
            }
            if run > 0 {
                assert_eq!(next, labels, "shape {shape}, run {run}");
            }
            labels = next;
        }
    }
}

#[tokio::test]
async fn subjects_can_be_passed_over() {
    let dataset = Dataset::parse(&[
        ("", "urn:a", "urn:p", "urn:1"),
        ("", "_:x", "urn:p", "urn:1"),
        ("urn:g", "urn:a", "urn:p", "urn:1"),
        ("urn:h", "urn:a", "urn:p", "urn:1"),
    ]);
    let mut stage = Stage::new().dataset().await;
    dataset.insert(&mut stage).await;
    let mut graph = stage.finish().await.unwrap();
    for name in ["urn:g", "urn:h"] {
        let block = graph.next_graph().await.unwrap().unwrap();
        assert_eq!(*block.name(), Subject::Iri(Graph::iri(name)));
    }
    assert!(graph.next_graph().await.unwrap().is_none());
    assert!(graph.next_subject().await.unwrap().is_none());
}

#[tokio::test]
async fn a_stage_for_one_graph_refuses_named_graphs() {
    let sorter = SorterHandle::spawn(
        SorterConfig::default(),
        4,
        Arc::new(StaticPressure::new(Stage::MEMORY, 0)),
        std::env::temp_dir(),
    );
    let (order, limits) = (DocumentOrder::Form1, OrderingLimits::default());
    let mut stage = OrderingStage::open(sorter, order, limits).await.unwrap();
    let subject = Subject::Iri(Graph::iri("urn:a"));
    let triple = Triple::new(subject, Graph::iri("urn:p"), Graph::term("urn:b"));
    let quad = Quad::new(triple.clone(), GraphName::Default);
    stage.insert_quad(quad).await.unwrap();
    let quad = Quad::new(triple, Dataset::name("_:g"));
    let error = stage.insert_quad(quad).await.unwrap_err();
    assert!(matches!(error, OrderingError::NamedGraph { .. }));
    assert_eq!(error.to_string(), "the graph _:g is not the default graph");
}

/// Two nodes with another place in a statement of three blank nodes, and the
/// name of an empty graph beside a node that says the same.
#[tokio::test]
async fn nodes_that_only_their_graphs_tell_apart() {
    let mut empty = Dataset::parse(&[
        ("_:n0", "_:n1", "urn:p", "_:n1"),
        ("_:n0", "_:n2", "urn:p", "_:n2"),
    ]);
    empty.graphs.push(Dataset::name("_:n2"));
    let three = Dataset::parse(&[
        ("", "_:other", "urn:p", "_:shared"),
        ("_:x", "_:y", "urn:p", "_:free"),
        ("_:y", "_:x", "urn:p", "_:shared"),
    ]);
    let random = &mut Random::new(3);
    for dataset in [empty, three] {
        let expected = dataset.order().await;
        for _ in 0..40 {
            assert_eq!(dataset.shuffled(random).order().await, expected);
        }
    }
}

/// Two groups of nodes with one label that differ only in whether a node with
/// that label is the one that another node refers to.
#[tokio::test]
async fn groups_that_only_a_shared_node_tells_apart() {
    for seed in [18_010_408_099_970_129_653, 1_159_971_123_481_456_052] {
        let random = &mut Random::new(seed);
        let dataset = Dataset::alike(random);
        let expected = dataset.order().await;
        for _ in 0..20 {
            assert_eq!(dataset.shuffled(random).order().await, expected);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    /// Neither the order of the source nor its labels make a difference.
    #[test]
    fn a_dataset_has_one_order(seed: u64, statements in 1_usize..14) {
        let random = &mut Random::new(seed);
        let dataset = Dataset::random(random, statements);
        let shuffled = dataset.shuffled(random);
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let (one, other) = runtime.block_on(async {
            (dataset.order().await, shuffled.order().await)
        });
        prop_assert_eq!(one, other);
    }

    /// The same when most nodes can be told apart only by what refers to them.
    #[test]
    fn equal_nodes_have_one_order(seed: u64) {
        let random = &mut Random::new(seed);
        let dataset = Dataset::alike(random);
        let shuffled = dataset.shuffled(random);
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            assert_eq!(dataset.order().await, shuffled.order().await);
        });
    }
}
