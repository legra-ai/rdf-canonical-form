//! Labels for data that is no RDF: helper nodes stand for its facts.

use {
    super::{
        common::{Graph, Random},
        datasets::Dataset,
        labels::{renamed, with_labels},
    },
    proptest::prelude::*,
    rdf_canonical_form::{BlankNodeLabels, OrderingLimits},
    rdf_structural_model::{BlankNodeId, GraphName, Quad, Subject, Term, Triple},
    sort_governor::{SorterConfig, SorterHandle, StaticPressure},
    std::{
        collections::{BTreeMap, BTreeSet},
        hash::{DefaultHasher, Hash, Hasher},
        sync::Arc,
    },
};

/// Facts about things that have no name. The order of the things in it
/// means something, unless the fact is a set.
#[derive(Clone)]
struct Facts(Vec<Fact>);

#[derive(Clone)]
struct Fact {
    kind: usize,
    things: Vec<String>,
}

impl Fact {
    const fn is_set(&self) -> bool {
        self.kind < 2
    }
}

impl Facts {
    fn random(random: &mut Random, count: usize) -> Self {
        let facts = (0..count).map(|_| {
            let kind = random.below(4);
            let things = 1 + random.below(3);
            let things = (0..things).map(|_| format!("t{}", random.below(6)));
            let mut things: Vec<_> = things.collect();
            if kind < 2 {
                things.sort_unstable();
                things.dedup();
            }
            Fact { kind, things }
        });
        Self(facts.collect())
    }

    /// Rename the things and change the order of whatever has none.
    fn disguised(&self, random: &mut Random) -> Self {
        let mut names: Vec<_> = (0..6).map(|n| format!("other{n}")).collect();
        random.shuffle(&mut names);
        let mut facts = self.renamed(&|name| names[name[1..].parse::<usize>().unwrap()].clone());
        random.shuffle(&mut facts.0);
        for fact in facts.0.iter_mut().filter(|fact| fact.is_set()) {
            random.shuffle(&mut fact.things);
        }
        facts
    }

    fn renamed(&self, rename: &dyn Fn(&str) -> String) -> Self {
        let facts = self.0.iter().map(|fact| Fact {
            kind: fact.kind,
            things: fact.things.iter().map(|it| rename(it)).collect(),
        });
        Self(facts.collect())
    }

    fn text(&self) -> Vec<String> {
        let facts = self.0.iter().map(|fact| {
            let mut things = fact.things.clone();
            if fact.is_set() {
                things.sort_unstable();
            }
            format!("{} {things:?}", fact.kind)
        });
        let mut facts: Vec<_> = facts.collect();
        facts.sort_unstable();
        facts
    }

    /// Each fact has a helper node, whose label says nothing.
    fn quads(&self, random: &mut Random) -> Vec<Quad> {
        let node =
            |scope: &str, label: String| BlankNodeId::try_new(Graph::iri(scope), label).unwrap();
        let helper = BlankNodeLabels::helper_scope();
        let mut quads = Vec::new();
        for (number, fact) in self.0.iter().enumerate() {
            let label = format!("h{}-{number}", random.below(100));
            let subject = Subject::BlankNode(node(helper.as_str(), label));
            let mut say = |property: String, object| {
                let triple = Triple::new(subject.clone(), Graph::iri(&property), object);
                quads.push(Quad::new(triple, GraphName::Default));
            };
            say(
                "urn:kind".into(),
                Graph::term(&format!("urn:{}", fact.kind)),
            );
            for (place, thing) in fact.things.iter().enumerate() {
                let place = if fact.is_set() { 0 } else { place };
                let thing = Term::BlankNode(node("urn:document", thing.clone()));
                say(format!("urn:has:{place}"), thing);
            }
        }
        random.shuffle(&mut quads);
        quads
    }

    async fn labels(&self, random: &mut Random) -> BTreeMap<String, String> {
        let sorter = SorterHandle::spawn(
            SorterConfig::default(),
            32,
            Arc::new(StaticPressure::new(64 * 1024 * 1024, 0)),
            std::env::temp_dir(),
        );
        let limits = OrderingLimits::default();
        let mut stage = BlankNodeLabels::open(&sorter, limits).await.unwrap();
        for quad in self.quads(random) {
            stage.insert(&quad).await.unwrap();
        }
        let mut nodes = stage.finish().await.unwrap();
        let mut labels = BTreeMap::new();
        while let Some(node) = nodes.next().await.unwrap() {
            assert_eq!(node.source.scope().as_str(), "urn:document");
            let label = node.labelled.label().to_owned();
            labels.insert(node.source.label().to_owned(), label);
        }
        labels
    }
}

/// Statements in which some blank nodes are helpers.
struct Helped(Dataset);

impl Helped {
    /// Every node whose label starts with one of `helpers` becomes a helper.
    fn new(mut dataset: Dataset, helpers: &[String]) -> Self {
        let scope = BlankNodeLabels::helper_scope();
        dataset.quads = renamed(&dataset.quads, &mut |node| {
            if helpers.iter().any(|it| node.label().starts_with(it)) {
                BlankNodeId::try_new(scope.clone(), node.label().to_owned()).unwrap()
            } else {
                node.clone()
            }
        });
        Self(dataset)
    }

    fn parse(statements: &[(&str, &str, &str)]) -> Self {
        let statements: Vec<_> = statements
            .iter()
            .map(|(s, p, o)| ("", *s, *p, *o))
            .collect();
        Self::new(Dataset::parse(&statements), &["h".to_owned()])
    }

    fn random(random: &mut Random) -> Self {
        let (dataset, names) = if random.below(2) == 0 {
            let names = (0..8).map(|n| format!("leaf{n}"));
            let names = names.chain(["parent".to_owned(), "top".to_owned()]);
            (Dataset::alike(random), names.collect::<Vec<_>>())
        } else {
            let statements = 1 + random.below(10);
            let names = (0..5).map(|n| format!("n{n}")).collect();
            (Dataset::random(random, statements), names)
        };
        let names = names.into_iter().filter(|_| random.below(2) == 0);
        let helpers: Vec<_> = names.collect();
        Self::new(dataset, &helpers)
    }

    /// The statements with their labels, whatever the names of the helpers.
    async fn labelled(&self) -> (Vec<Quad>, Vec<u64>) {
        let (quads, _) = with_labels(&self.0.quads).await;
        let shape = Self::shape(&quads);
        (quads, shape)
    }

    fn hash(value: impl Hash) -> u64 {
        let mut hasher = DefaultHasher::new();
        value.hash(&mut hasher);
        hasher.finish()
    }

    /// A number for each statement, from the labels and from the statements
    /// around it. The names of the helpers make no difference.
    fn shape(quads: &[Quad]) -> Vec<u64> {
        let mut nodes = BTreeMap::new();
        let mut statements = BTreeSet::new();
        for quad in quads {
            let subject = match quad.triple().subject() {
                Subject::BlankNode(node) => Ok(node.clone()),
                other => Err(format!("{other:?}")),
            };
            let object = match quad.triple().object() {
                Term::BlankNode(node) => Ok(node.clone()),
                other => Err(format!("{other:?}")),
            };
            let graph = match quad.graph() {
                GraphName::BlankNode(node) => Ok(node.clone()),
                other => Err(format!("{other:?}")),
            };
            let terms = [subject, object, graph];
            for node in terms.iter().flatten() {
                let is_helper = *node.scope() == BlankNodeLabels::helper_scope();
                let color = (!is_helper).then(|| node.label().to_owned());
                nodes.insert(node.clone(), Self::hash(color));
            }
            statements.insert((quad.triple().predicate().to_string(), terms));
        }
        let color = |nodes: &BTreeMap<_, u64>, term: &Result<_, String>| match term {
            Ok(node) => nodes[node],
            Err(text) => Self::hash(text),
        };
        for _ in 0..12 {
            let next = nodes.iter().map(|(node, old)| {
                let mut around = Vec::new();
                for (property, terms) in &statements {
                    let colors: Vec<_> = terms.iter().map(|it| color(&nodes, it)).collect();
                    for (place, term) in terms.iter().enumerate() {
                        if term.as_ref() == Ok(node) {
                            around.push(Self::hash((place, property, &colors)));
                        }
                    }
                }
                around.sort_unstable();
                (node.clone(), Self::hash((old, around)))
            });
            nodes = next.collect();
        }
        let statements = statements.iter().map(|(property, terms)| {
            let colors: Vec<_> = terms.iter().map(|it| color(&nodes, it)).collect();
            Self::hash((property, colors))
        });
        let mut statements: Vec<_> = statements.collect();
        statements.sort_unstable();
        statements
    }

    async fn check(&self, random: &mut Random) {
        let (quads, expected) = self.labelled().await;
        for _ in 0..4 {
            let shuffled = Self(self.0.shuffled(random));
            assert_eq!(shuffled.labelled().await.1, expected, "{:#?}", self.0.quads);
        }
        // The labels are there already, and stay.
        let (again, _) = with_labels(&quads).await;
        assert_eq!(again, quads);
    }
}

/// `x1` and `x2` say nothing, and neither do the helpers beside them.
#[tokio::test]
async fn a_helper_differs_from_a_node_that_says_the_same() {
    let random = &mut Random::new(1);
    let two = [
        ("_:hr1", "urn:1", "_:x1"),
        ("_:hr1", "urn:2", "_:h1"),
        ("_:hr2", "urn:1", "_:h2"),
        ("_:hr2", "urn:2", "_:x2"),
    ];
    Helped::parse(&two).check(random).await;
    // The same in one component.
    let connected = [("_:top", "urn:1", "_:hr1"), ("_:top", "urn:1", "_:hr2")];
    let one: Vec<_> = two.into_iter().chain(connected).collect();
    Helped::parse(&one).check(random).await;
}

/// `hs` is shared in both components, but not in the same places.
#[tokio::test]
async fn a_shared_helper_differs_from_equal_helpers() {
    let random = &mut Random::new(2);
    let statements = [
        ("_:x1", "_:hs1", "_:ha1", "_:hs1"),
        ("_:x2", "_:hs1", "_:hb1", "_:hc1"),
        ("_:x3", "_:hs2", "_:ha2", "_:hs2"),
        ("_:x4", "_:hb2", "_:hs2", "_:hc2"),
    ];
    let statements = statements.iter().flat_map(|(subject, one, two, three)| {
        let objects = [("urn:1", *one), ("urn:2", *two), ("urn:3", *three)];
        objects.map(|(property, object)| (*subject, property, object))
    });
    let statements: Vec<_> = statements.collect();
    Helped::parse(&statements).check(random).await;
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    /// Neither the names nor the order in the source make a difference, and
    /// neither do the helpers. If the things have their labels already, they
    /// keep them, also those that nothing tells apart: a comment about one of
    /// them stays with it.
    #[test]
    fn labels_stay_the_same(seed: u64, count in 1_usize..9) {
        let random = &mut Random::new(seed);
        let facts = Facts::random(random, count);
        let disguised = facts.disguised(random);
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let labels = facts.labels(random).await;
            let labelled = facts.renamed(&|name| labels[name].clone());
            let others = disguised.labels(random).await;
            let other = disguised.renamed(&|name| others[name].clone());
            assert_eq!(labelled.text(), other.text());
            for (before, after) in labelled.labels(random).await {
                assert_eq!(before, after);
            }
        });
    }

    /// The same for any statements: helpers can say anything or nothing, and
    /// refer to each other.
    #[test]
    fn helpers_can_say_anything(seed: u64) {
        let random = &mut Random::new(seed);
        let helped = Helped::random(random);
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(helped.check(random));
    }
}
