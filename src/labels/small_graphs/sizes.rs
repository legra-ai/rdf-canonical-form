//! All graphs of up to some size, each under all names.

use {
    super::graph::{Edge, Names, Orders, Small},
    crate::labels::component::LabelledNodes,
    std::collections::BTreeMap,
};

/// All graphs of some size.
struct Sizes {
    nodes: usize,
    /// Which of [`Names::properties`].
    properties: &'static [usize],
    statements: usize,
    has_graphs: bool,
    has_helpers: bool,
}

impl Sizes {
    fn edges(&self, nodes: usize) -> Vec<Edge> {
        let graphs = if self.has_graphs { nodes } else { 0 };
        let mut edges = Vec::new();
        for subject in 0..nodes {
            for property in self.properties {
                for object in 0..nodes {
                    let graphs = (0..graphs).map(Some).chain([None]);
                    edges.extend(graphs.map(|graph| (subject, *property, object, graph)));
                }
            }
        }
        edges.sort_unstable();
        edges
    }

    /// Call `see` with each connected graph, once for all that are equal.
    fn each(&self, mut see: impl FnMut(&Small, &Orders)) {
        for nodes in 1..=self.nodes {
            let edges = self.edges(nodes);
            let orders = Orders::of(nodes);
            let marks = if self.has_helpers { 1 << nodes } else { 2 };
            // The last pattern of marks has helpers alone.
            for marks in 0..marks - 1 {
                let helpers: Vec<_> = (0..nodes).map(|node| marks >> node & 1 == 1).collect();
                // The marks of a representative are in order.
                if !helpers.is_sorted() {
                    continue;
                }
                let mut chosen = vec![0];
                while let Some(last) = chosen.pop() {
                    if last == edges.len() {
                        if let Some(before) = chosen.last_mut() {
                            *before += 1;
                        }
                        continue;
                    }
                    chosen.push(last);
                    let graph = Small {
                        helpers: helpers.clone(),
                        edges: chosen.iter().map(|at| edges[*at]).collect(),
                    };
                    let mut renamed = orders.0.iter().map(|names| graph.renamed(names));
                    if graph.is_connected() && renamed.all(|other| graph <= other) {
                        see(&graph, &orders);
                    }
                    if chosen.len() < self.statements {
                        chosen.push(last + 1);
                    } else if let Some(last) = chosen.last_mut() {
                        *last += 1;
                    }
                }
            }
        }
    }

    /// Check all graphs. The result is a hash of all their digests.
    fn check(&self, which: LabelledNodes) -> String {
        let names = Names::new();
        let mut seen = BTreeMap::new();
        self.each(|graph, orders| {
            if which == LabelledNodes::Shared && !graph.shared().contains(&true) {
                return;
            }
            let digests = graph.check(which, &names, orders);
            if let Some(other) = seen.insert(digests, graph.clone()) {
                panic!("one digest for {graph:?} and {other:?}");
            }
        });
        assert!(seen.len() > 100);
        println!("{} graphs", seen.len());
        let mut all = blake3::Hasher::new();
        for (digest, apart) in seen.keys() {
            all.update(digest).update(apart);
        }
        all.finalize().to_hex()[..16].to_owned()
    }
}

const PLAIN: Sizes = Sizes {
    nodes: 4,
    properties: &[0, 1],
    statements: 4,
    has_graphs: false,
    has_helpers: false,
};

#[test]
fn nodes_with_labels() {
    // A change of these digests can change the labels in every document.
    assert_eq!(PLAIN.check(LabelledNodes::All), "c8444ee2cac0dd51");
}

#[test]
fn shared_nodes_with_labels() {
    assert_eq!(PLAIN.check(LabelledNodes::Shared), "52f8c67a08fe9f9b");
}

#[test]
fn nodes_and_helpers() {
    let sizes = Sizes {
        nodes: 4,
        properties: &[0, 1],
        statements: 3,
        has_graphs: false,
        has_helpers: true,
    };
    assert_eq!(sizes.check(LabelledNodes::All), "9cfa5872ace5dcbe");
}

#[test]
fn nodes_that_name_graphs() {
    let sizes = Sizes {
        nodes: 4,
        properties: &[0],
        statements: 3,
        has_graphs: true,
        has_helpers: false,
    };
    assert_eq!(sizes.check(LabelledNodes::All), "f4fb7b075e9dee23");
}

/// The notes `x` and none on statements with one property.
#[test]
fn statements_with_notes() {
    let sizes = Sizes {
        properties: &[0, 3],
        ..PLAIN
    };
    sizes.check(LabelledNodes::All);
}

/// The same with one node or statement more.
#[test]
#[ignore = "takes minutes"]
fn larger_graphs() {
    let sizes = |nodes, properties, statements, has_graphs, has_helpers| Sizes {
        nodes,
        properties,
        statements,
        has_graphs,
        has_helpers,
    };
    std::thread::scope(|scope| {
        scope.spawn(|| sizes(5, &[0], 6, false, false).check(LabelledNodes::All));
        scope.spawn(|| sizes(5, &[0], 6, false, false).check(LabelledNodes::Shared));
        scope.spawn(|| sizes(5, &[0], 5, false, true).check(LabelledNodes::All));
        scope.spawn(|| sizes(4, &[0], 4, true, false).check(LabelledNodes::All));
        scope.spawn(|| sizes(4, &[0, 1, 3], 4, false, false).check(LabelledNodes::All));
    });
}
