//! [`Exploration`] — the N-degree algorithm of RDFC-1.0.
//!
//! The standard defines it as a function that calls itself. How deep it does
//! so depends on the graph, so this keeps the calls on the heap.

use {
    super::{
        line::NodeIndex,
        permutations::Permutations,
        ranks::Ranks,
        rdfc::{Issuer, Rdfc10},
        work::Exhausted,
    },
    std::collections::{BTreeMap, btree_map},
};

/// The outcome for one blank node.
pub(super) struct Explored {
    pub(super) hash: String,
    pub(super) issuer: Issuer,
}

/// The calls that are open, the innermost last.
pub(super) struct Exploration {
    // bounded: `MAX_DEPTH` calls.
    open: Vec<Call>,
}

/// One call for one blank node.
struct Call {
    issuer: Issuer,
    data: String,
    /// The groups of related nodes that are left, by their hash.
    // bounded: by the mentions of the component.
    groups: btree_map::IntoIter<String, Vec<NodeIndex>>,
    /// The group that is being tried.
    group: Option<Group>,
}

struct Group {
    permutations: Permutations,
    /// The smallest path so far.
    chosen: Option<(String, Issuer)>,
    /// The path that is being made.
    path: Option<Path>,
}

struct Path {
    text: String,
    issuer: Issuer,
    /// The nodes that are left to explore, the next one last.
    // bounded: by the nodes of the component.
    unexplored: Vec<NodeIndex>,
}

enum Next {
    /// Go on with the same call.
    Same,
    Explore(NodeIndex, Issuer),
    Return(Explored),
}

impl Exploration {
    /// How deep the calls may nest. Every one of them holds identifiers for
    /// all nodes on the way to it.
    const MAX_DEPTH: usize = 256;

    /// The hash of `node`, for which `issuer` has an identifier.
    pub(super) fn run(
        graph: &mut Rdfc10<'_>,
        node: NodeIndex,
        issuer: Issuer,
    ) -> Result<Explored, Exhausted> {
        let mut this = Self { open: Vec::new() };
        let mut call = Call::new(graph, node, issuer)?;
        loop {
            match call.step(graph)? {
                Next::Same => {}
                Next::Explore(node, issuer) => {
                    if this.open.len() + 1 == Self::MAX_DEPTH {
                        return Err(Exhausted);
                    }
                    let inner = Call::new(graph, node, issuer)?;
                    this.open.push(std::mem::replace(&mut call, inner));
                }
                Next::Return(explored) => {
                    let Some(outer) = this.open.pop() else {
                        return Ok(explored);
                    };
                    call = outer;
                    call.receive(explored);
                }
            }
        }
    }
}

impl Call {
    fn new(graph: &mut Rdfc10<'_>, node: NodeIndex, issuer: Issuer) -> Result<Self, Exhausted> {
        let mut related = BTreeMap::<String, Vec<NodeIndex>>::new();
        let lines = graph.lines;
        for at in graph.lines_of[node].clone() {
            for mention in lines[at].mentions() {
                if mention.node != node {
                    let hash = graph.hash_related(node, mention, &lines[at], &issuer)?;
                    related.entry(hash).or_default().push(mention.node);
                }
            }
        }
        Ok(Self {
            issuer,
            data: String::new(),
            groups: related.into_iter(),
            group: None,
        })
    }

    fn step(&mut self, graph: &mut Rdfc10<'_>) -> Result<Next, Exhausted> {
        let Some(group) = &mut self.group else {
            return self.next_group(graph);
        };
        if let Some(path) = &mut group.path {
            if let Some(node) = path.unexplored.last() {
                return Ok(Next::Explore(*node, path.issuer.clone()));
            }
            group.end_path(graph.ranks);
        } else if let Some(nodes) = group.permutations.next() {
            let best = group.chosen.as_ref().map(|(path, _)| &**path);
            group.path = Path::start(graph, nodes, &self.issuer, best)?;
        } else if let Some(Group { chosen, .. }) = self.group.take()
            && let Some((path, issuer)) = chosen
        {
            self.data.push_str(&path);
            self.issuer = issuer;
        }
        Ok(Next::Same)
    }

    fn next_group(&mut self, graph: &mut Rdfc10<'_>) -> Result<Next, Exhausted> {
        if let Some((hash, nodes)) = self.groups.next() {
            self.data.push_str(&hash);
            self.group = Some(Group {
                permutations: Permutations::new(nodes),
                chosen: None,
                path: None,
            });
            return Ok(Next::Same);
        }
        Ok(Next::Return(Explored {
            hash: graph.hash(&self.data)?,
            issuer: self.issuer.clone(),
        }))
    }

    /// Take the outcome for the node that this call asked for.
    fn receive(&mut self, explored: Explored) {
        let Some(group) = &mut self.group else {
            return;
        };
        let best = group.chosen.as_ref().map(|(path, _)| &**path);
        if let Some(path) = &mut group.path
            && let Some(node) = path.unexplored.pop()
        {
            path.text.push_str(&path.issuer.issue(node));
            path.text.push('<');
            path.text.push_str(&explored.hash);
            path.text.push('>');
            path.issuer = explored.issuer;
            if path.is_worse_than(best) {
                group.path = None;
            }
        }
    }
}

impl Group {
    /// Keep the path if it is the smallest.
    fn end_path(&mut self, ranks: &Ranks) {
        let Some(Path { text, issuer, .. }) = self.path.take() else {
            return;
        };
        let is_smallest = self.chosen.as_ref().is_none_or(|(best, chosen)| {
            // Two paths with one text give equal graphs. For what the lines leave
            // out, see `Ranks::compare`.
            let by_text = text.cmp(best);
            by_text
                .then_with(|| ranks.compare(&issuer.order, &chosen.order))
                .is_lt()
        });
        if is_smallest {
            self.chosen = Some((text, issuer));
        }
    }
}

impl Path {
    /// The path for one order of the related nodes, unless `best` is smaller.
    fn start(
        graph: &mut Rdfc10<'_>,
        nodes: &[NodeIndex],
        issuer: &Issuer,
        best: Option<&str>,
    ) -> Result<Option<Self>, Exhausted> {
        graph
            .work
            .charge(32 * (issuer.order.len() + nodes.len() + 1))?;
        let mut path = Self {
            text: String::new(),
            issuer: issuer.clone(),
            unexplored: Vec::new(),
        };
        for node in nodes {
            if let Some(identifier) = graph.canonical.get(*node) {
                path.text.push_str(&identifier);
            } else {
                if !path.issuer.has(*node) {
                    path.unexplored.push(*node);
                }
                path.text.push_str(&path.issuer.issue(*node));
            }
            if path.is_worse_than(best) {
                return Ok(None);
            }
        }
        path.unexplored.reverse();
        Ok(Some(path))
    }

    fn is_worse_than(&self, best: Option<&str>) -> bool {
        best.is_some_and(|best| self.text.len() >= best.len() && *self.text > *best)
    }
}
