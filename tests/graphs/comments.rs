//! Comments come back at what they belong to.

use {
    super::common::{Graph, Random, Stage},
    proptest::prelude::*,
    rdf_canonical_form::{
        Comment, CommentPlace, NodeId, OrderedGraph, OrderingLimits, SubjectTree, Value,
    },
    rdf_structural_model::{BlankNodeId, DocumentPosition, Subject, Term, Triple},
    std::{collections::BTreeMap, fmt::Write as _, num::NonZeroU64},
};

const FIRST: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#first";
const REST: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#rest";
const NIL: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#nil";

fn comment(at: usize, text: &str) -> Comment {
    let position = DocumentPosition::new(at as u64, NonZeroU64::MIN);
    Comment::new(text.to_owned(), position, false)
}

/// Places comments in a graph, one after another.
struct Notes<'a> {
    graph: &'a Graph,
    placed: Vec<(CommentPlace, Comment)>,
}

impl<'a> Notes<'a> {
    fn on(graph: &'a Graph) -> Self {
        Self {
            graph,
            placed: Vec::new(),
        }
    }

    /// Everything that a comment can be with, for the statement at `at`.
    fn add(&mut self, at: usize, kind: usize, text: &str) {
        let triple = self.graph.0[at].clone();
        let subject = triple.subject().clone();
        let predicate = triple.predicate().clone();
        let place = match kind {
            0 => CommentPlace::Subject(subject),
            1 => CommentPlace::Property(subject, predicate),
            2 => CommentPlace::PropertyLine(subject, predicate),
            3 => CommentPlace::Value(triple),
            4 => CommentPlace::ValueLine(triple),
            _ => CommentPlace::End(subject),
        };
        let comment = comment(self.placed.len(), text);
        self.placed.push((place, comment));
    }

    async fn show(&self) -> String {
        let stage = Stage::new().in_form_1();
        Self::text(stage.commented(self.graph, &self.placed).await.unwrap()).await
    }

    async fn text(mut graph: OrderedGraph) -> String {
        let mut text = String::new();
        while let Some(tree) = graph.next_subject().await.unwrap() {
            let top = tree.top();
            let subject = match (tree.subject(top), tree.label(top)) {
                (Subject::Iri(iri), _) => iri.as_str(),
                (_, Some(label)) => label,
                _ => "[]",
            };
            Self::node(&mut text, &tree, top, 0, subject);
        }
        for stray in graph.take_stray_comments() {
            writeln!(text, "stray {}", stray.text()).unwrap();
        }
        text
    }

    fn list(text: &mut String, level: usize, mark: &str, comments: &[Comment]) {
        for comment in comments {
            writeln!(text, "{}{mark} {}", "  ".repeat(level), comment.text()).unwrap();
        }
    }

    fn node(text: &mut String, tree: &SubjectTree, node: NodeId, level: usize, name: &str) {
        let comments = tree.comments(node);
        Self::list(text, level, "#", comments.map_or(&[], |it| it.above()));
        writeln!(text, "{}{name}", "  ".repeat(level)).unwrap();
        let level = level + 1;
        for (at, property) in tree.properties(node).iter().enumerate() {
            let comments = comments.and_then(|it| it.property(at));
            Self::list(text, level, "#", comments.map_or(&[], |it| it.above()));
            writeln!(text, "{}{}", "  ".repeat(level), property.predicate()).unwrap();
            for (at, value) in property.values().iter().enumerate() {
                let level = level + 1;
                let comments = comments.and_then(|it| it.value(at));
                Self::list(text, level, "#", comments.map_or(&[], |it| it.above()));
                match value {
                    Value::Node(node) => Self::node(text, tree, *node, level, "[]"),
                    Value::Label(label) => {
                        writeln!(text, "{}{}", "  ".repeat(level), label.label()).unwrap();
                    }
                    Value::Literal(literal) => {
                        text.push_str(&"  ".repeat(level));
                        Stage::literal(text, literal);
                    }
                    other => writeln!(text, "{}{other:?}", "  ".repeat(level)).unwrap(),
                }
                Self::list(text, level, "|", comments.map_or(&[], |it| it.line()));
            }
            Self::list(text, level, "|", comments.map_or(&[], |it| it.line()));
        }
        Self::list(text, level, ".", comments.map_or(&[], |it| it.end()));
    }
}

#[tokio::test]
async fn every_place_comes_back() {
    let graph = Graph::parse(&[
        ("urn:a", "urn:p", "\"z"),
        ("urn:a", "urn:p", "\"b"),
        ("urn:a", "urn:o", "_:n"),
        ("_:n", "urn:p", "\"c"),
        ("urn:a", "urn:o", "_:shared"),
        ("urn:a", "urn:q", "_:shared"),
        ("_:shared", "urn:p", "\"d"),
    ]);
    let mut notes = Notes::on(&graph);
    for (at, kind, text) in [
        (0, 0, "subject"),
        (1, 5, "end"),
        (0, 1, "property"),
        (0, 2, "property line"),
        (0, 3, "z"),
        (1, 4, "b line"),
        (2, 3, "node as value"),
        (3, 0, "node as subject"),
        (3, 3, "c"),
        (4, 4, "shared line"),
        (6, 0, "shared"),
        (0, 0, "subject again"),
    ] {
        notes.add(at, kind, text);
    }
    assert_eq!(
        notes.show().await,
        "# subject\n# subject again\nurn:a\n  urn:o\n    c5372c8604ede1a75\n    \
         | shared line\n    # node as value\n    # node as subject\n    []\n      urn:p\n        \
         # c\n        \"c\"\n  # property\n  urn:p\n    \"b\"\n    | b line\n    # z\n    \"z\"\n  \
         | property line\n  urn:q\n    c5372c8604ede1a75\n  . end\n# shared\nc5372c8604ede1a75\n  \
         urn:p\n    \"d\"\n"
    );
}

/// The graph alone decides about the order.
#[tokio::test]
async fn comments_do_not_change_the_order() {
    let mut random = Random::new(7);
    for _ in 0..40 {
        let graph = Graph::random(&mut random, 8);
        if graph.0.is_empty() {
            continue;
        }
        let mut notes = Notes::on(&graph);
        for n in 0..6 {
            let (at, kind) = (random.below(graph.0.len()), random.below(6));
            notes.add(at, kind, &format!("comment {n}"));
        }
        let is_statement = |line: &&str| !line.contains("comment ");
        let with = notes.show().await;
        let with: Vec<_> = with.lines().filter(is_statement).collect();
        let without = Notes::on(&graph).show().await;
        assert_eq!(with, without.lines().collect::<Vec<_>>());
    }
}

#[tokio::test]
async fn blank_nodes_that_say_the_same_differ_by_their_comments() {
    let graph = Graph::parse(&[
        ("urn:a", "urn:p", "_:x"),
        ("_:x", "urn:q", "_:y"),
        ("_:y", "urn:r", "\"1"),
        ("urn:a", "urn:p", "_:z"),
        ("_:z", "urn:q", "_:w"),
        ("_:w", "urn:r", "\"1"),
        ("_:top", "urn:r", "\"1"),
        ("_:other", "urn:r", "\"1"),
    ]);
    let other = Graph::parse(&[
        ("urn:a", "urn:p", "_:z"),
        ("_:z", "urn:q", "_:w"),
        ("_:w", "urn:r", "\"1"),
        ("urn:a", "urn:p", "_:x"),
        ("_:x", "urn:q", "_:y"),
        ("_:y", "urn:r", "\"1"),
        ("_:other", "urn:r", "\"1"),
        ("_:top", "urn:r", "\"1"),
    ]);
    let mut texts = Vec::new();
    for (graph, at) in [
        (&graph, [2, 6]),
        (&graph, [5, 7]),
        (&other, [2, 6]),
        (&other, [5, 7]),
    ] {
        let mut notes = Notes::on(graph);
        notes.add(at[0], 4, "nested");
        notes.add(at[1], 0, "top");
        texts.push(notes.show().await);
    }
    texts.dedup();
    assert_eq!(texts.len(), 1, "{texts:#?}");
}

#[tokio::test]
async fn a_subject_without_statements_keeps_its_comments_apart() {
    let graph = Graph::parse(&[("urn:a", "urn:p", "\"1")]);
    let stage = Stage::new().in_form_1();
    let place = |text: &str| CommentPlace::Subject(Subject::Iri(Graph::iri(text)));
    let comments = [
        (place("urn:z"), comment(1, "first")),
        (place("urn:b"), comment(2, "second")),
    ];
    let ordered = stage.commented(&graph, &comments).await.unwrap();
    let text = Notes::text(ordered).await;
    assert!(text.ends_with("stray first\nstray second\n"), "{text}");
}

#[tokio::test]
async fn a_collection_has_its_comments_by_member() {
    let graph = Graph::parse(&[
        ("urn:a", "urn:p", "_:1"),
        ("_:1", FIRST, "\"x"),
        ("_:1", REST, "_:2"),
        ("_:2", FIRST, "\"y"),
        ("_:2", REST, NIL),
    ]);
    let mut notes = Notes::on(&graph);
    notes.add(1, 3, "above x");
    notes.add(1, 4, "beside x");
    notes.add(2, 3, "above y");
    notes.add(3, 0, "above y too");
    notes.add(4, 5, "end");
    notes.add(1, 0, "above the collection");
    let stage = Stage::new().in_form_1();
    let mut ordered = stage.commented(&graph, &notes.placed).await.unwrap();
    let tree = ordered.next_subject().await.unwrap().unwrap();
    let [Value::Node(head)] = tree.properties(tree.top())[0].values() else {
        panic!("a collection");
    };
    let comments = tree.collection_comments(*head).unwrap();
    let texts = |list: &[&Comment]| {
        let texts = list.iter().map(|it| it.text().to_owned());
        texts.collect::<Vec<_>>()
    };
    let member = |at: usize| comments.member(at).unwrap();
    assert_eq!(texts(member(0).above()), ["above x"]);
    assert_eq!(texts(member(0).line()), ["beside x"]);
    assert_eq!(texts(member(1).above()), ["above y", "above y too"]);
    assert_eq!(texts(comments.end()), ["end"]);
    let head = tree.comments(*head).unwrap();
    assert_eq!(head.above()[0].text(), "above the collection");
}

/// More comments than the memory of the sorts holds.
#[tokio::test]
async fn comments_spill() {
    let graph = Graph::parse(&[("urn:a", "urn:p", "\"1"), ("urn:b", "urn:p", "\"1")]);
    let stage = Stage::with(OrderingLimits::default(), 1024 * 1024).in_form_1();
    let mut notes = Notes::on(&graph);
    for n in 0..4000 {
        notes.add(n % 2, 0, &format!("{n:01000}"));
    }
    let ordered = stage.commented(&graph, &notes.placed).await.unwrap();
    let text = Notes::text(ordered).await;
    let comments: Vec<_> = text
        .lines()
        .filter_map(|it| it.strip_prefix("# "))
        .collect();
    let expected = (0..4000).step_by(2).chain((1..4000).step_by(2));
    let expected: Vec<_> = expected.map(|n| format!("{n:01000}")).collect();
    assert_eq!(comments, expected);
}

/// The same graph and comments with other labels and in another order.
fn shuffled(notes: &Notes<'_>, random: &mut Random) -> (Graph, Vec<(CommentPlace, Comment)>) {
    let mut labels = BTreeMap::new();
    let rename = &mut |node: &BlankNodeId<String>| {
        let next = labels.len();
        let label = labels
            .entry(node.label().to_owned())
            .or_insert_with(|| format!("{}-{next}", random.below(1000)));
        BlankNodeId::try_new(node.scope().clone(), label.clone()).unwrap()
    };
    let mut triple = |it: &Triple| Graph::renamed(it.clone(), rename);
    let mut graph: Vec<_> = notes.graph.0.iter().map(&mut triple).collect();
    let mut subject = |it: &Subject| {
        let object = Term::Iri(Graph::iri("urn:x"));
        let statement = Triple::new(it.clone(), Graph::iri("urn:x"), object);
        triple(&statement).subject().clone()
    };
    let mut comments = Vec::new();
    for (place, comment) in &notes.placed {
        let place = match place {
            CommentPlace::Subject(it) => CommentPlace::Subject(subject(it)),
            CommentPlace::End(it) => CommentPlace::End(subject(it)),
            CommentPlace::Property(it, p) => CommentPlace::Property(subject(it), p.clone()),
            CommentPlace::PropertyLine(it, p) => CommentPlace::PropertyLine(subject(it), p.clone()),
            CommentPlace::Value(it) | CommentPlace::ValueLine(it) => {
                let at = notes.graph.0.iter().position(|other| other == it).unwrap();
                match place {
                    CommentPlace::Value(_) => CommentPlace::Value(graph[at].clone()),
                    _ => CommentPlace::ValueLine(graph[at].clone()),
                }
            }
        };
        comments.push((place, comment.clone()));
    }
    for at in (1..graph.len()).rev() {
        graph.swap(at, random.below(at + 1));
    }
    (Graph(graph), comments)
}

/// Repeated statements come once, but every comment stays, also if another one
/// has the same text at the same place. One node has a label, one has none.
#[tokio::test]
async fn equal_comments_all_stay() {
    let graph = Graph::parse(&[
        ("_:shared", "urn:p", "urn:o"),
        ("urn:a", "urn:p", "_:shared"),
        ("urn:b", "urn:p", "_:shared"),
        ("urn:a", "urn:q", "urn:o"),
    ]);
    let mut notes = Notes::on(&graph);
    for _ in 0..3 {
        for kind in 0..6 {
            notes.add(0, kind, "blank");
            notes.add(3, kind, "named");
        }
    }
    let text = notes.show().await;
    for word in ["blank", "named"] {
        assert_eq!(text.matches(word).count(), 18, "{text}");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(200))]

    #[test]
    fn none_is_lost_and_the_source_makes_no_difference(seed: u64) {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let mut random = Random::new(seed);
            let graph = Graph::random(&mut random, 9);
            if graph.0.is_empty() {
                return;
            }
            let mut notes = Notes::on(&graph);
            let count = random.below(12);
            for n in 0..count {
                let (at, kind) = (random.below(graph.0.len()), random.below(6));
                notes.add(at, kind, &format!("comment {n}"));
            }
            let text = notes.show().await;
            for n in 0..count {
                let line = format!("comment {n}");
                let found = text.lines().filter(|it| it.ends_with(&line)).count();
                assert_eq!(found, 1, "{text}");
            }
            let (graph, comments) = shuffled(&notes, &mut random);
            let ordered = Stage::new().in_form_1().commented(&graph, &comments).await;
            assert_eq!(Notes::text(ordered.unwrap()).await, text);
        });
    }
}

/// Writing a document puts the comments in the order of the statements, so
/// their order in the source makes no difference.
#[tokio::test]
async fn the_order_of_comments_does_not_decide_between_equal_nodes() {
    let graph = Graph::parse(&[
        ("_:x", "urn:p", "\"1"),
        ("_:x", "urn:q", "\"1"),
        ("_:y", "urn:p", "\"1"),
        ("_:y", "urn:q", "\"1"),
    ]);
    for (one, other) in [("a", "b"), ("b", "a"), ("c", "d"), ("e", "f")] {
        let mut texts = Vec::new();
        for order in [[0, 1, 2], [2, 1, 0], [1, 2, 0]] {
            let mut notes = Notes::on(&graph);
            for at in order {
                let (statement, text) = [(0, one), (1, other), (2, other)][at];
                notes.add(statement, 1, text);
            }
            texts.push(notes.show().await);
        }
        texts.dedup();
        assert_eq!(texts.len(), 1, "{texts:#?}");
    }
}

/// Where several comments cannot end one line they go above it, and one on
/// the type can go above the node. Neither may change the order.
#[tokio::test]
async fn moving_comments_up_does_not_change_the_order() {
    const TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
    let graph = Graph::parse(&[
        ("_:x", TYPE, "urn:T"),
        ("_:x", "urn:p", "\"1"),
        ("_:y", TYPE, "urn:T"),
        ("_:y", "urn:p", "\"1"),
    ]);
    for number in 0..20 {
        let mut orders = Vec::new();
        // At the end of the lines, and where writing puts them. On the type
        // is above the subject in RDF/XML.
        for (on_type, on_value) in [(4, 4), (3, 3), (0, 3)] {
            let mut notes = Notes::on(&graph);
            for (node, mark) in [(0, "x"), (2, "y")] {
                notes.add(node, on_type, &format!("{mark}{number} type"));
                notes.add(node + 1, on_value, &format!("{mark}{number} one"));
                notes.add(node + 1, on_value, &format!("{mark}{number} two"));
            }
            let text = notes.show().await;
            orders.push(text.find(" x").unwrap() < text.find(" y").unwrap());
        }
        orders.dedup();
        assert_eq!(orders.len(), 1, "{number}");
    }
}
