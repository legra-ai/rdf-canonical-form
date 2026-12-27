//! [`Rdfc10`] — the identifiers of RDF Dataset Canonicalization.
//!
//! An implementation of [RDFC-1.0](https://www.w3.org/TR/rdf-canon/) with
//! SHA-256, extended to blank nodes in triple terms and to statements with three
//! blank nodes or more. It takes the statements of
//! one group of connected blank nodes, and stops when it has done too much
//! work: some graphs take time that grows with the factorial of their size.

use {
    super::{
        explore::Exploration,
        line::{Line, Mention, NodeIndex},
        ranks::Ranks,
        work::{Exhausted, Work},
    },
    sha2::{Digest as _, Sha256},
    std::{collections::BTreeMap, fmt::Write as _},
};

/// Gives blank nodes identifiers in the order in which they are asked for.
#[derive(Debug, Clone)]
pub(super) struct Issuer {
    prefix: &'static str,
    // bounded: one entry per blank node of the component.
    issued: BTreeMap<NodeIndex, usize>,
    pub(super) order: Vec<NodeIndex>,
}

impl Issuer {
    const fn new(prefix: &'static str) -> Self {
        Self {
            prefix,
            issued: BTreeMap::new(),
            order: Vec::new(),
        }
    }

    pub(super) fn has(&self, node: NodeIndex) -> bool {
        self.issued.contains_key(&node)
    }

    pub(super) fn issue(&mut self, node: NodeIndex) -> String {
        let next = self.order.len();
        let number = *self.issued.entry(node).or_insert(next);
        if number == next {
            self.order.push(node);
        }
        format!("_:{}{number}", self.prefix)
    }

    pub(super) fn get(&self, node: NodeIndex) -> Option<String> {
        let number = self.issued.get(&node)?;
        Some(format!("_:{}{number}", self.prefix))
    }
}

pub(super) struct Rdfc10<'a> {
    pub(super) lines: &'a [Line],
    /// The lines that mention each blank node.
    // bounded: by the byte limit of one component, as the lines are.
    pub(super) lines_of: Vec<Vec<usize>>,
    first_degree: Vec<String>,
    pub(super) canonical: Issuer,
    pub(super) ranks: &'a Ranks,
    pub(super) work: &'a mut Work,
}

impl<'a> Rdfc10<'a> {
    /// The blank nodes of `lines`, of which there are `nodes`, in the order
    /// of their canonical identifiers `c14n0`, `c14n1` and so on. If
    /// nothing tells two of them apart, `ranks` decides.
    pub(super) fn order(
        lines: &'a [Line],
        nodes: usize,
        ranks: &'a Ranks,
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
            ranks,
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
                explored.push(Exploration::run(self, node, issuer)?);
            }
            // Equal hashes stand for equal graphs around the two nodes. For what
            // the lines leave out, see `Ranks::compare`.
            explored.sort_by(|left, right| {
                let by_hash = left.hash.cmp(&right.hash);
                by_hash.then_with(|| self.ranks.compare(&left.issuer.order, &right.issuer.order))
            });
            for node in explored.into_iter().flat_map(|it| it.issuer.order) {
                self.canonical.issue(node);
            }
        }
        Ok(())
    }

    pub(super) fn hash(&mut self, text: &str) -> Result<String, Exhausted> {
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

    /// The hash of a blank node that `line` mentions together with `node`.
    pub(super) fn hash_related(
        &mut self,
        node: NodeIndex,
        mention: &Mention,
        line: &Line,
        issuer: &Issuer,
    ) -> Result<String, Exhausted> {
        let Mention {
            node: related,
            position,
        } = mention;
        let related = *related;
        let mut input = position.to_owned();
        if position != "g" {
            input.push_str(line.predicate());
        }
        if position.len() > 1 {
            // In a triple term: all that the statement says.
            input.push_str(&line.render(|_, _| {}));
        }
        if line.mentions().len() > 2 {
            // RDFC-1.0 does not say where `node` itself stands. That follows
            // from the position of the other one, unless there are three.
            // Then two nodes that differ could have one hash.
            for own in line.mentions().iter().filter(|it| it.node == node) {
                input.push('@');
                input.push_str(&own.position);
            }
        }
        let known = self.canonical.get(related).or_else(|| issuer.get(related));
        match known {
            Some(identifier) => input.push_str(&identifier),
            None => input.push_str(&self.first_degree[related]),
        }
        self.hash(&input)
    }
}
