//! All graphs of up to some size, each under all names.

use {
    super::graph::{Edge, Names, Orders, Small},
    crate::labels::component::LabelledNodes,
    std::collections::BTreeMap,
};

/// All graphs of some size.
struct Sizes {
    nodes: usize,
    properties: usize,
    statements: usize,
    has_graphs: bool,
    has_helpers: bool,
}

impl Sizes {
    fn edges(&self, nodes: usize) -> Vec<Edge> {
        let graphs = if self.has_graphs { nodes } else { 0 };
        let mut edges = Vec::new();
        for subject in 0..nodes {
            for property in 0..self.properties {
                for object in 0..nodes {
                    let graphs = (0..graphs).map(Some).chain([None]);
                    edges.extend(graphs.map(|graph| (subject, property, object, graph)));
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

    fn check(&self, which: LabelledNodes) {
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
    }
}

const PLAIN: Sizes = Sizes {
    nodes: 4,
    properties: 2,
    statements: 4,
    has_graphs: false,
    has_helpers: false,
};

#[test]
fn nodes_with_labels() {
    PLAIN.check(LabelledNodes::All);
}

#[test]
fn shared_nodes_with_labels() {
    PLAIN.check(LabelledNodes::Shared);
}

#[test]
fn nodes_and_helpers() {
    let sizes = Sizes {
        nodes: 4,
        properties: 2,
        statements: 3,
        has_graphs: false,
        has_helpers: true,
    };
    sizes.check(LabelledNodes::All);
}

#[test]
fn nodes_that_name_graphs() {
    let sizes = Sizes {
        nodes: 4,
        properties: 1,
        statements: 3,
        has_graphs: true,
        has_helpers: false,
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
        scope.spawn(|| sizes(5, 1, 6, false, false).check(LabelledNodes::All));
        scope.spawn(|| sizes(5, 1, 6, false, false).check(LabelledNodes::Shared));
        scope.spawn(|| sizes(5, 1, 5, false, true).check(LabelledNodes::All));
        scope.spawn(|| sizes(4, 1, 4, true, false).check(LabelledNodes::All));
    });
}
