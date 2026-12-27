//! Labels for data that is no RDF: helper nodes stand for its facts.

use {
    super::common::{Graph, Random},
    proptest::prelude::*,
    rdf_canonical_form::{BlankNodeLabels, OrderingLimits},
    rdf_structural_model::{BlankNodeId, GraphName, Quad, Subject, Term, Triple},
    sort_governor::{SorterConfig, SorterHandle, StaticPressure},
    std::{collections::BTreeMap, sync::Arc},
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
}
