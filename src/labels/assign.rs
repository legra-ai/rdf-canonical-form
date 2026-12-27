//! [`Labels`] — labels for the blank nodes that need one, derived from what
//! the graph says about them.

use {
    super::{
        component::{Component, LabelledNodes, SourceLabel},
        connect::{Connections, Edge},
        content::Hash,
        mentions::{Mentions, NodeDigest},
        scope::LabelScope,
        work::Work,
    },
    crate::{
        Budget, OrderingError, OrderingLimits,
        entry::InGraph,
        row::{Retained, StatementDigest},
        session::{Sorted, Sorting},
    },
    rdf_structural_model::{BlankNodeId, Subject, Triple},
    serde::{Deserialize, Serialize},
    sort_governor::SorterHandle,
    std::fmt::Write as _,
};

/// The label of a blank node of the source.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct LabelRow {
    pub(super) node: NodeDigest,
    pub(crate) label: String,
}

impl LabelRow {
    pub(crate) fn is_of(&self, node: NodeDigest) -> bool {
        self.node == node
    }
}

/// Something about a blank node, ordered by that node.
#[derive(Debug, Clone, Serialize, Deserialize)]
enum Fact {
    /// It needs a label.
    Labelled(BlankNodeId<String>),
    /// A statement in which it is the first blank node, its graph and its note.
    Statement(Box<Triple>, InGraph, String),
    /// It is the name of a graph.
    Graph(BlankNodeId<String>),
}

/// Orders the facts by blank node or by group, with [`Fact::Labelled`] first
/// and the statements in an order of their own.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct FactKey {
    node: NodeDigest,
    is_statement: bool,
    #[serde(with = "serde_bytes")]
    fact: [u8; 32],
}

/// A fact with the blank node or group that it is about.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct FactRow {
    key: FactKey,
    fact: Fact,
}

/// Orders the blank nodes that need a label by what they say. The second part
/// tells nodes apart that say the same, and does not depend on the source
/// unless nothing else could tell them apart.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct RankKey {
    #[serde(with = "serde_bytes")]
    content: Hash,
    #[serde(with = "serde_bytes")]
    component: Hash,
    #[serde(with = "serde_bytes")]
    apart: Hash,
    first: Option<SourceLabel>,
    group: NodeDigest,
    position: u64,
}

/// A blank node and the digest of what it says.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct RankRow {
    #[serde(with = "serde_bytes")]
    content: Hash,
    node: NodeDigest,
}

/// Collects the statements that are connected to a blank node with a label,
/// and finds the labels.
pub(crate) struct Labels {
    sorter: SorterHandle,
    limits: OrderingLimits,
    which: LabelledNodes,
    connections: Connections,
    facts: Sorting<FactKey, FactRow>,
}

impl Labels {
    /// The part of the digest that a label shows.
    const PREFIX: usize = 8;

    pub(crate) async fn open(
        sorter: &SorterHandle,
        limits: OrderingLimits,
        which: LabelledNodes,
    ) -> Result<Self, OrderingError> {
        Ok(Self {
            which,
            connections: Connections::open(sorter).await?,
            facts: Sorting::open(sorter, "blank node facts", true).await?,
            sorter: sorter.clone(),
            limits,
        })
    }

    pub(crate) const fn sorter(&self) -> &SorterHandle {
        &self.sorter
    }

    /// Add a statement. One without blank nodes makes no difference. `note` is
    /// empty, or says which form of the statement this is.
    pub(crate) async fn statement(
        &mut self,
        triple: &Triple,
        graph: &InGraph,
        note: &str,
    ) -> Result<(), OrderingError> {
        // bounded: by the terms of one statement.
        let mut nodes = Vec::new();
        triple.each_node(&mut |node| nodes.push(NodeDigest::of(node)));
        if let Some(graph) = graph {
            graph.each_node(&mut |node| nodes.push(NodeDigest::of(node)));
        }
        let Some((first, others)) = nodes.split_first() else {
            return Ok(());
        };
        for other in others {
            self.connections.add(*first, *other).await?;
        }
        let key = FactKey {
            node: *first,
            is_statement: true,
            fact: StatementDigest::of_quad(triple, graph.as_deref())
                .with_note(note)
                .into_bytes(),
        };
        let fact = Fact::Statement(Box::new(triple.clone()), graph.clone(), note.to_owned());
        Self::push(&mut self.facts, FactRow { key, fact }).await
    }

    /// Say that there is a graph with this name.
    pub(crate) async fn graph(&mut self, name: &Subject) -> Result<(), OrderingError> {
        let Subject::BlankNode(node) = name else {
            return Ok(());
        };
        let key = FactKey {
            node: NodeDigest::of(node),
            is_statement: true,
            fact: StatementDigest::of_graph(name).into_bytes(),
        };
        let fact = Fact::Graph(node.clone());
        Self::push(&mut self.facts, FactRow { key, fact }).await
    }

    /// Find the label of every blank node in `labelled`.
    pub(crate) async fn finish(
        mut self,
        mut labelled: Sorted<BlankNodeId<String>>,
    ) -> Result<Sorted<LabelRow>, OrderingError> {
        while let Some(node) = labelled.next().await? {
            let digest = NodeDigest::of(&node);
            let key = FactKey {
                node: digest,
                is_statement: false,
                fact: *digest.bytes(),
            };
            let fact = Fact::Labelled(node);
            Self::push(&mut self.facts, FactRow { key, fact }).await?;
        }
        let groups = self.connections.groups().await?;
        let facts = Self::by_group(&self.sorter, self.facts.finish().await?, groups).await?;
        let ranked = Self::rank(&self.sorter, facts, self.limits, self.which).await?;
        Self::name(&self.sorter, ranked).await
    }

    fn fact_bytes(fact: &Fact) -> usize {
        match fact {
            Fact::Labelled(node) | Fact::Graph(node) => node.retained_bytes(),
            Fact::Statement(triple, graph, note) => {
                triple.retained_bytes() + graph.retained_bytes() + note.len()
            }
        }
    }

    async fn push(
        facts: &mut Sorting<FactKey, FactRow>,
        row: FactRow,
    ) -> Result<(), OrderingError> {
        let bytes = 2 * size_of::<FactKey>() + Self::fact_bytes(&row.fact);
        facts.push(row.key.clone(), row, bytes).await
    }

    /// Order the facts by group.
    async fn by_group(
        sorter: &SorterHandle,
        mut facts: Sorted<FactRow>,
        mut groups: Sorted<Edge>,
    ) -> Result<Sorted<FactRow>, OrderingError> {
        let mut grouped = Sorting::open(sorter, "groups of blank nodes", false).await?;
        while let Some(mut row) = facts.next().await? {
            while groups
                .peek()
                .await?
                .is_some_and(|it| it.from < row.key.node)
            {
                groups.next().await?;
            }
            // A blank node without a row here stands for its own group.
            if let Some(group) = groups.peek().await?.filter(|it| it.from == row.key.node) {
                row.key.node = group.to;
            }
            Self::push(&mut grouped, row).await?;
        }
        groups.close().await?;
        grouped.finish().await
    }

    /// Read one group at a time and order its blank nodes.
    async fn rank(
        sorter: &SorterHandle,
        mut facts: Sorted<FactRow>,
        limits: OrderingLimits,
        which: LabelledNodes,
    ) -> Result<Sorted<RankRow>, OrderingError> {
        let mut ranked = Sorting::open(sorter, "labels", false).await?;
        while let Some(row) = facts.next().await? {
            // What needs a label comes first in a group. If nothing does, the
            // statements pass by one at a time.
            let Fact::Labelled(first) = row.fact else {
                continue;
            };
            let group = row.key.node;
            let budget = |budget: fn(_, _) -> Budget, limit| {
                OrderingError::Budget(budget(Box::new(first.clone()), limit))
            };
            let mut component = Component::new(which);
            let mut bytes = first.retained_bytes();
            component.labelled(first.clone());
            while let Some(row) = facts.peek().await?.filter(|it| it.key.node == group) {
                bytes += Self::fact_bytes(&row.fact);
                if bytes > limits.component_bytes {
                    return Err(budget(
                        |node, limit| Budget::ComponentBytes { node, limit },
                        limits.component_bytes,
                    ));
                }
                match facts.next().await?.map(|row| row.fact) {
                    Some(Fact::Labelled(node)) => component.labelled(node),
                    Some(Fact::Statement(triple, graph, note)) => {
                        component.statement(&triple, graph.as_deref(), note);
                    }
                    Some(Fact::Graph(name)) => component.graph(name),
                    None => {}
                }
            }
            let canonical = component
                .canonical(&mut Work::new(limits.label_work))
                .map_err(|_| {
                    budget(
                        |node, limit| Budget::LabelWork { node, limit },
                        limits.label_work,
                    )
                })?;
            for placed in canonical.nodes {
                let key = RankKey {
                    content: placed.content,
                    component: canonical.digest,
                    apart: canonical.apart,
                    first: canonical.first.clone(),
                    group,
                    position: placed.position,
                };
                let row = RankRow {
                    content: placed.content,
                    node: NodeDigest::of(&placed.node),
                };
                let first = canonical.first.as_ref().map_or(0, SourceLabel::bytes);
                let bytes = size_of::<RankKey>() + first + size_of::<RankRow>();
                ranked.push(key, row, bytes).await?;
            }
        }
        ranked.finish().await
    }

    /// Number the blank nodes whose digests begin the same.
    async fn name(
        sorter: &SorterHandle,
        mut ranked: Sorted<RankRow>,
    ) -> Result<Sorted<LabelRow>, OrderingError> {
        let mut labels = Sorting::open(sorter, "labels by blank node", false).await?;
        let mut previous = None;
        let mut number = 0_u64;
        while let Some(row) = ranked.next().await? {
            let prefix = &row.content[..Self::PREFIX];
            number = if previous.as_deref() == Some(prefix) {
                number + 1
            } else {
                1
            };
            let mut label = String::from("c");
            super::content::ContentDigests::hex(prefix, &mut label);
            if number > 1 {
                let _ = write!(label, "-{number}");
            }
            previous = Some(prefix.to_vec());
            let bytes = 2 * size_of::<LabelRow>() + label.len();
            let node = row.node;
            labels.push(node, LabelRow { node, label }, bytes).await?;
        }
        labels.finish().await
    }

    /// The blank node to write for a label.
    pub(crate) fn node(label: String) -> BlankNodeId<String> {
        LabelScope::node(label)
    }
}
