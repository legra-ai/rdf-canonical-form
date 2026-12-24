//! [`Connections`] — finds the groups of connected blank nodes with sorts.

use {
    super::mentions::NodeDigest,
    crate::{
        OrderingError,
        session::{Sorted, Sorting},
    },
    serde::{Deserialize, Serialize},
    sort_governor::SorterHandle,
};

/// Two connected blank nodes. In a result, `to` stands for the group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(super) struct Edge {
    pub(super) from: NodeDigest,
    pub(super) to: NodeDigest,
}

impl Edge {
    fn reversed(self) -> Self {
        Self {
            from: self.to,
            to: self.from,
        }
    }

    /// The same edge from the larger to the smaller blank node.
    fn descending(self) -> Self {
        if self.from < self.to {
            self.reversed()
        } else {
            self
        }
    }
}

/// Collects the edges, repeated ones included.
pub(super) struct Connections {
    sorter: SorterHandle,
    edges: Sorting<Edge, Edge>,
}

/// Tells whether two sets of edges are the same, whatever their order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Checksum {
    count: u64,
    sum: u128,
}

impl Checksum {
    fn add(&mut self, edge: Edge) {
        let mut hasher = blake3::Hasher::new();
        hasher.update(edge.from.bytes()).update(edge.to.bytes());
        let mut bytes = [0; 16];
        hasher.finalize_xof().fill(&mut bytes);
        self.count += 1;
        self.sum = self.sum.wrapping_add(u128::from_le_bytes(bytes));
    }
}

impl Connections {
    pub(super) async fn open(sorter: &SorterHandle) -> Result<Self, OrderingError> {
        Ok(Self {
            sorter: sorter.clone(),
            edges: Self::sort(sorter).await?,
        })
    }

    async fn sort(sorter: &SorterHandle) -> Result<Sorting<Edge, Edge>, OrderingError> {
        Sorting::open(sorter, "connected blank nodes", true).await
    }

    async fn push(edges: &mut Sorting<Edge, Edge>, edge: Edge) -> Result<(), OrderingError> {
        edges.push(edge, edge, 2 * size_of::<Edge>()).await
    }

    pub(super) async fn add(
        &mut self,
        left: NodeDigest,
        right: NodeDigest,
    ) -> Result<(), OrderingError> {
        if left == right {
            return Ok(());
        }
        let edge = Edge {
            from: left,
            to: right,
        };
        Self::push(&mut self.edges, edge.descending()).await
    }

    /// The group of every blank node with an edge, ordered by blank node. The
    /// group is named by its smallest member, which has no row of its own.
    ///
    /// This alternates the large-star and small-star steps of Kiveris and
    /// others, *Connected Components in `MapReduce` and Beyond*, until nothing
    /// changes. It takes few rounds: at worst the square of the logarithm of
    /// the number of nodes.
    pub(super) async fn groups(self) -> Result<Sorted<Edge>, OrderingError> {
        let mut edges = self.edges.finish().await?;
        let mut previous = Checksum::default();
        loop {
            // Write the edges down in both directions, and keep them.
            let mut kept = Self::sort(&self.sorter).await?;
            let mut both = Self::sort(&self.sorter).await?;
            let mut checksum = Checksum::default();
            while let Some(edge) = edges.next().await? {
                checksum.add(edge);
                Self::push(&mut kept, edge).await?;
                Self::push(&mut both, edge).await?;
                Self::push(&mut both, edge.reversed()).await?;
            }
            if checksum == previous {
                return kept.finish().await;
            }
            previous = checksum;
            drop(kept);
            let large = Self::star(&self.sorter, both.finish().await?, true).await?;
            edges = Self::star(&self.sorter, large, false).await?;
        }
    }

    /// Connect the neighbours of every node to the smallest of them and the
    /// node itself: only the larger ones, or all of them.
    async fn star(
        sorter: &SorterHandle,
        mut edges: Sorted<Edge>,
        only_larger: bool,
    ) -> Result<Sorted<Edge>, OrderingError> {
        let mut next = Self::sort(sorter).await?;
        let mut group: Option<Edge> = None;
        while let Some(edge) = edges.next().await? {
            let node = edge.from;
            // The neighbours come in order, so the first is the smallest.
            let smallest = match group {
                Some(group) if group.from == node => group.to,
                _ => {
                    let smallest = edge.to.min(node);
                    group = Some(Edge {
                        from: node,
                        to: smallest,
                    });
                    if !only_larger && smallest != node {
                        let edge = Edge {
                            from: node,
                            to: smallest,
                        };
                        Self::push(&mut next, edge).await?;
                    }
                    smallest
                }
            };
            if edge.to != smallest && (!only_larger || edge.to > node) {
                let edge = Edge {
                    from: edge.to,
                    to: smallest,
                };
                Self::push(&mut next, edge).await?;
            }
        }
        next.finish().await
    }
}
