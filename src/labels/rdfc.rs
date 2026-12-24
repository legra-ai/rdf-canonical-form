//! [`Rdfc10`] — the identifiers of RDF Dataset Canonicalization.
//!
//! An implementation of [RDFC-1.0](https://www.w3.org/TR/rdf-canon/) with
//! SHA-256, extended to blank nodes in triple terms. It takes the statements of
//! one group of connected blank nodes, and stops when it has done too much
//! work: some graphs take time that grows with the factorial of their size.

use {
    super::{
        line::{Line, NodeIndex},
        work::{Exhausted, Work},
    },
    sha2::{Digest as _, Sha256},
    std::{collections::BTreeMap, fmt::Write as _},
};

/// Gives blank nodes identifiers in the order in which they are asked for.
#[derive(Debug, Clone)]
struct Issuer {
    prefix: &'static str,
    // bounded: one entry per blank node of the component.
    issued: BTreeMap<NodeIndex, usize>,
    order: Vec<NodeIndex>,
}

impl Issuer {
    const fn new(prefix: &'static str) -> Self {
        Self {
            prefix,
            issued: BTreeMap::new(),
            order: Vec::new(),
        }
    }

    fn has(&self, node: NodeIndex) -> bool {
        self.issued.contains_key(&node)
    }

    fn issue(&mut self, node: NodeIndex) -> String {
        let next = self.order.len();
        let number = *self.issued.entry(node).or_insert(next);
        if number == next {
            self.order.push(node);
        }
        format!("_:{}{number}", self.prefix)
    }

    fn get(&self, node: NodeIndex) -> Option<String> {
        let number = self.issued.get(&node)?;
        Some(format!("_:{}{number}", self.prefix))
    }
}

pub(super) struct Rdfc10<'a> {
    lines: &'a [Line],
    /// The lines that mention each blank node.
    // bounded: by the byte limit of one component, as the lines are.
    lines_of: Vec<Vec<usize>>,
    first_degree: Vec<String>,
    canonical: Issuer,
    work: &'a mut Work,
}

/// The outcome of the N-degree algorithm for one blank node.
struct Explored {
    hash: String,
    issuer: Issuer,
}

impl<'a> Rdfc10<'a> {
    /// How deep the N-degree algorithm may call itself. It takes stack.
    const MAX_DEPTH: usize = 256;

    /// The blank nodes of `lines`, of which there are `nodes`, in the order
    /// of their canonical identifiers `c14n0`, `c14n1` and so on.
    pub(super) fn order(
        lines: &'a [Line],
        nodes: usize,
        work: &'a mut Work,
    ) -> Result<Vec<NodeIndex>, Exhausted> {
        let mut lines_of = vec![Vec::new(); nodes];
        for (at, line) in lines.iter().enumerate() {
            for mention in line.mentions() {
                let list: &mut Vec<usize> = &mut lines_of[mention.node];
                if list.last() != Some(&at) {
                    list.push(at);
                }
            }
        }
        let mut this = Self {
            lines,
            lines_of,
            first_degree: Vec::with_capacity(nodes),
            canonical: Issuer::new("c14n"),
            work,
        };
        for node in 0..nodes {
            let hash = this.hash_first_degree(node)?;
            this.first_degree.push(hash);
        }
        this.issue_all()?;
        Ok(this.canonical.order)
    }

    fn issue_all(&mut self) -> Result<(), Exhausted> {
        let mut by_hash = BTreeMap::<String, Vec<NodeIndex>>::new();
        for (node, hash) in self.first_degree.iter().enumerate() {
            by_hash.entry(hash.clone()).or_default().push(node);
        }
        by_hash.retain(|_, nodes| {
            if let [only] = nodes[..] {
                self.canonical.issue(only);
            }
            nodes.len() > 1
        });
        for nodes in by_hash.into_values() {
            let mut explored = Vec::new();
            for node in nodes {
                if self.canonical.has(node) {
                    continue;
                }
                let mut issuer = Issuer::new("b");
                issuer.issue(node);
                explored.push(self.hash_n_degree(node, issuer, 0)?);
            }
            explored.sort_by(|left, right| left.hash.cmp(&right.hash));
            for node in explored.into_iter().flat_map(|it| it.issuer.order) {
                self.canonical.issue(node);
            }
        }
        Ok(())
    }

    fn hash(&mut self, text: &str) -> Result<String, Exhausted> {
        self.work.charge(text.len() + 64)?;
        let mut hash = String::with_capacity(64);
        for byte in Sha256::digest(text.as_bytes()) {
            let _ = write!(hash, "{byte:02x}");
        }
        Ok(hash)
    }

    fn hash_first_degree(&mut self, node: NodeIndex) -> Result<String, Exhausted> {
        let mut lines: Vec<_> = self.lines_of[node]
            .iter()
            .map(|at| {
                self.lines[*at].render(|other, line| {
                    line.push(if other == node { 'a' } else { 'z' });
                })
            })
            .collect();
        lines.sort_unstable();
        self.hash(&lines.concat())
    }

    fn hash_related(
        &mut self,
        related: NodeIndex,
        line: &Line,
        issuer: &Issuer,
        position: &str,
    ) -> Result<String, Exhausted> {
        let mut input = position.to_owned();
        if position != "g" {
            input.push_str(line.predicate());
        }
        if position.len() > 1 {
            // In a triple term: all that the statement says.
            input.push_str(&line.render(|_, _| {}));
        }
        let known = self.canonical.get(related).or_else(|| issuer.get(related));
        match known {
            Some(identifier) => input.push_str(&identifier),
            None => input.push_str(&self.first_degree[related]),
        }
        self.hash(&input)
    }

    fn hash_n_degree(
        &mut self,
        node: NodeIndex,
        mut issuer: Issuer,
        depth: usize,
    ) -> Result<Explored, Exhausted> {
        if depth == Self::MAX_DEPTH {
            return Err(Exhausted);
        }
        let mut related = BTreeMap::<String, Vec<NodeIndex>>::new();
        let lines = self.lines;
        for at in self.lines_of[node].clone() {
            for mention in lines[at].mentions() {
                if mention.node != node {
                    let hash =
                        self.hash_related(mention.node, &lines[at], &issuer, &mention.position)?;
                    related.entry(hash).or_default().push(mention.node);
                }
            }
        }
        let mut data = String::new();
        for (hash, nodes) in related {
            data.push_str(&hash);
            let mut chosen: Option<(String, Issuer)> = None;
            let mut permutations = Permutations::new(nodes);
            while let Some(nodes) = permutations.next() {
                let found = self.path(nodes, &issuer, chosen.as_ref().map(|it| &*it.0), depth)?;
                if let Some(found) = found {
                    chosen = Some(found);
                }
            }
            if let Some((path, best)) = chosen {
                data.push_str(&path);
                issuer = best;
            }
        }
        Ok(Explored {
            hash: self.hash(&data)?,
            issuer,
        })
    }

    /// The path for one order of the related nodes, unless `best` is
    /// smaller.
    fn path(
        &mut self,
        nodes: &[NodeIndex],
        issuer: &Issuer,
        best: Option<&str>,
        depth: usize,
    ) -> Result<Option<(String, Issuer)>, Exhausted> {
        self.work
            .charge(32 * (issuer.order.len() + nodes.len() + 1))?;
        let is_worse =
            |path: &str| best.is_some_and(|best| path.len() >= best.len() && path > best);
        let mut issuer = issuer.clone();
        let mut path = String::new();
        let mut unexplored = Vec::new();
        for node in nodes {
            if let Some(identifier) = self.canonical.get(*node) {
                path.push_str(&identifier);
            } else {
                if !issuer.has(*node) {
                    unexplored.push(*node);
                }
                path.push_str(&issuer.issue(*node));
            }
            if is_worse(&path) {
                return Ok(None);
            }
        }
        for node in unexplored {
            let explored = self.hash_n_degree(node, issuer.clone(), depth + 1)?;
            path.push_str(&issuer.issue(node));
            path.push('<');
            path.push_str(&explored.hash);
            path.push('>');
            issuer = explored.issuer;
            if is_worse(&path) {
                return Ok(None);
            }
        }
        let is_best = best.is_none_or(|best| *path < *best);
        Ok(is_best.then_some((path, issuer)))
    }
}

/// Every order of a list, one at a time, from the smallest to the largest.
struct Permutations {
    items: Vec<NodeIndex>,
    is_first: bool,
}

impl Permutations {
    fn new(mut items: Vec<NodeIndex>) -> Self {
        items.sort_unstable();
        Self {
            items,
            is_first: true,
        }
    }

    fn next(&mut self) -> Option<&[NodeIndex]> {
        if std::mem::take(&mut self.is_first) {
            return Some(&self.items);
        }
        let pivot = self.items.windows(2).rposition(|pair| pair[0] < pair[1])?;
        let next = self
            .items
            .iter()
            .rposition(|item| *item > self.items[pivot])?;
        self.items.swap(pivot, next);
        self.items[pivot + 1..].reverse();
        Some(&self.items)
    }
}
