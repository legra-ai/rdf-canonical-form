//! All trees of up to some size, each under some names.
//!
//! In a tree, nodes at different depths can say the same. The smallest graphs
//! that show an error there have more nodes than all graphs can have, but trees
//! are few.

use {
    super::{
        graph::{Edge, Names, Small},
        random::Random,
    },
    std::collections::BTreeSet,
};

/// A tree, in which a statement can go either way between two nodes.
struct Tree(Vec<Edge>);

impl Tree {
    /// All trees with one node more, once each.
    fn grown(trees: &[Self]) -> Vec<Self> {
        let mut seen = BTreeSet::new();
        let mut grown = Vec::new();
        for tree in trees {
            let new = tree.0.len() + 1;
            for node in 0..new {
                for edge in [(node, 0, new, None), (new, 0, node, None)] {
                    let mut edges = tree.0.clone();
                    edges.push(edge);
                    let tree = Self(edges);
                    if seen.insert(tree.text()) {
                        grown.push(tree);
                    }
                }
            }
        }
        grown
    }

    /// The same text for all trees that are equal.
    fn text(&self) -> String {
        let roots = 0..=self.0.len();
        roots.map(|root| self.below(root, None)).min().unwrap()
    }

    fn below(&self, node: usize, parent: Option<usize>) -> String {
        let next = self.0.iter().filter_map(|(subject, _, object, _)| {
            let (sign, next) = match node {
                _ if node == *subject => ('>', *object),
                _ if node == *object => ('<', *subject),
                _ => return None,
            };
            (Some(next) != parent).then(|| format!("{sign}{}", self.below(next, Some(node))))
        });
        let mut next: Vec<_> = next.collect();
        next.sort_unstable();
        format!("({})", next.concat())
    }

    fn check(nodes: usize, expected: usize, see: impl Fn(&Small, &Names, &mut Random)) {
        let names = Names::new();
        let random = &mut Random(1);
        let mut trees = vec![Self(Vec::new())];
        for _ in 1..nodes {
            trees = Self::grown(&trees);
            for tree in &trees {
                see(&tree.graph(None), &names, random);
            }
        }
        assert_eq!(trees.len(), expected);
    }

    /// The tree, and maybe one statement more.
    fn graph(&self, more: Option<Edge>) -> Small {
        let edges: BTreeSet<_> = self.0.iter().copied().chain(more).collect();
        Small {
            helpers: vec![false; self.0.len() + 1],
            edges: edges.into_iter().collect(),
        }
    }
}

#[test]
fn trees() {
    Tree::check(8, 1376, |graph, names, random| {
        graph.check_both(names, &random.orders(graph.helpers.len()));
    });
}

/// Trees of nine nodes, and every tree of eight with one statement more.
#[test]
#[ignore = "takes minutes"]
fn larger_trees() {
    Tree::check(9, 5743, |graph, names, random| {
        let nodes = graph.helpers.len();
        graph.check_both(names, &random.orders(nodes));
        if nodes < 9 {
            let tree = Tree(graph.edges.clone());
            for (subject, object) in (0..nodes).flat_map(|it| (0..nodes).map(move |to| (it, to))) {
                let graph = tree.graph(Some((subject, 0, object, None)));
                graph.check_both(names, &random.orders(nodes));
            }
        }
    });
}
