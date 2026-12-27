//! Random graphs of a dozen nodes, each under some names.

use {
    super::graph::{Names, Orders, Small},
    proptest::prelude::{ProptestConfig, any, proptest},
    std::collections::BTreeSet,
};

/// A small generator of pseudo-random numbers (`SplitMix64`).
pub(super) struct Random(pub(super) u64);

impl Random {
    pub(super) fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut bits = self.0;
        bits = (bits ^ (bits >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        bits = (bits ^ (bits >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        usize::try_from((bits ^ (bits >> 31)) % limit as u64).unwrap()
    }

    pub(super) fn order(&mut self, count: usize) -> Vec<usize> {
        let mut order: Vec<_> = (0..count).collect();
        for last in (1..count).rev() {
            order.swap(last, self.below(last + 1));
        }
        order
    }

    /// Some orders of the numbers up to `count`.
    pub(super) fn orders(&mut self, count: usize) -> Orders {
        Orders((0..12).map(|_| self.order(count)).collect())
    }

    /// Every node but the first is connected to one before it, and a few
    /// statements more make shared nodes and cycles.
    fn graph(&mut self) -> Small {
        let nodes = 5 + self.below(7);
        let has_graphs = self.below(4) == 0;
        let has_helpers = self.below(2) == 0;
        let properties = 1 + self.below(3);
        let mut edges = BTreeSet::new();
        for node in 1..nodes + self.below(4) {
            let (one, other) = if node < nodes {
                (self.below(node), node)
            } else {
                (self.below(nodes), self.below(nodes))
            };
            let (subject, object) = if self.below(3) == 0 {
                (other, one)
            } else {
                (one, other)
            };
            let graph = (has_graphs && self.below(3) == 0).then(|| self.below(nodes));
            edges.insert((subject, self.below(properties), object, graph));
        }
        let mut helpers: Vec<_> = (0..nodes)
            .map(|_| has_helpers && self.below(3) == 0)
            .collect();
        helpers[0] = false;
        Small {
            helpers,
            edges: edges.into_iter().collect(),
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    /// Larger graphs, each under some other names.
    #[test]
    fn random_graphs(seed in any::<u64>()) {
        let random = &mut Random(seed);
        let graph = random.graph();
        let orders = random.orders(graph.helpers.len());
        let names = Names::new();
        graph.check_both(&names, &orders);
    }
}
