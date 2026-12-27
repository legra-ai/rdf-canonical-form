//! The smallest graphs that showed an error, and all that are close to them.

use super::{
    graph::{Edge, Names, Small},
    random::Random,
};

/// Each graph, with the number of its helpers, which are the first nodes.
const SMALLEST: [(usize, &[Edge]); 6] = [
    // Two equal nodes, of which one is shared.
    (
        0,
        &[
            (0, 0, 1, None),
            (0, 1, 1, None),
            (2, 0, 1, None),
            (2, 1, 3, None),
        ],
    ),
    // A helper that says the same as a node with a label.
    (1, &[(1, 0, 1, None), (1, 0, 0, None)]),
    // What refers to a node is the only difference.
    (
        0,
        &[
            (0, 0, 1, None),
            (0, 0, 3, None),
            (2, 0, 1, None),
            (4, 0, 2, None),
            (5, 0, 2, None),
            (6, 0, 3, None),
        ],
    ),
    (
        0,
        &[(0, 0, 1, Some(3)), (1, 0, 0, Some(4)), (2, 0, 1, None)],
    ),
    // Equal nodes at different depths.
    (
        0,
        &[
            (0, 0, 1, None),
            (0, 0, 4, None),
            (0, 0, 7, None),
            (2, 0, 0, None),
            (2, 0, 6, None),
            (3, 0, 7, None),
            (5, 0, 1, None),
            (6, 0, 8, None),
        ],
    ),
    // Whether two equal nodes are one is the only difference between groups.
    (
        0,
        &[
            (0, 0, 0, None),
            (0, 0, 1, None),
            (0, 1, 0, None),
            (0, 1, 2, None),
        ],
    ),
];

impl Small {
    fn guide((helpers, edges): &(usize, &[Edge])) -> Self {
        let nodes = edges
            .iter()
            .flat_map(|(subject, _, object, graph)| [Some(*subject), Some(*object), *graph]);
        let count = nodes.flatten().max().unwrap() + 1;
        Self {
            helpers: (0..count).map(|node| node < *helpers).collect(),
            edges: edges.to_vec(),
        }
    }

    /// This graph with one statement more, and with one replaced.
    fn close(&self) -> impl Iterator<Item = Self> {
        let nodes = self.helpers.len();
        let pairs = (0..nodes).flat_map(move |it| (0..nodes).map(move |to| (it, 0, to, None)));
        pairs.flat_map(move |edge| {
            (0..=self.edges.len()).map(move |at| {
                let mut edges = self.edges.clone();
                if at < edges.len() {
                    edges.remove(at);
                }
                edges.push(edge);
                edges.sort_unstable();
                edges.dedup();
                Self {
                    helpers: self.helpers.clone(),
                    edges,
                }
            })
        })
    }
}

#[test]
fn graphs_close_to_an_error() {
    let names = Names::new();
    let random = &mut Random(1);
    for graph in SMALLEST.iter().map(Small::guide) {
        for _ in 0..20 {
            graph.check_both(&names, &random.orders(graph.helpers.len()));
        }
        for graph in graph.close().filter(Small::is_connected) {
            graph.check_both(&names, &random.orders(graph.helpers.len()));
        }
    }
}

/// `p(a, y) with x` and `p(b, x) with y`. Swapping all of `a` with `b` and `x`
/// with `y` changes nothing, so the labels in the source decide. The helpers
/// `0` and `1` stand for the two axioms. The search comes to the nodes in an
/// order that depends on the properties, so this takes all of them.
#[test]
fn axioms_that_can_be_swapped() {
    let names = Names::new();
    let random = &mut Random(1);
    let (a, x, y, b) = (2, 3, 4, 5);
    for code in 0..81 {
        let [says, first, second, third] = [1, 3, 9, 27].map(|digit| code / digit % 3);
        let mut edges = vec![
            (a, says, y, None),
            (b, says, x, None),
            (0, first, x, None),
            (0, second, a, None),
            (0, third, y, None),
            (1, first, y, None),
            (1, second, b, None),
            (1, third, x, None),
        ];
        edges.sort_unstable();
        let helpers = (0..6).map(|node| node < 2).collect();
        let graph = Small { helpers, edges };
        graph.check_both(&names, &random.orders(6));
    }
}
