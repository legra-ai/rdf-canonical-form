//! [`ContentDigests`] — a digest of everything that each blank node says.

use {
    super::{
        line::{Line, NodeIndex},
        work::{Exhausted, Work},
    },
    std::{collections::BTreeSet, fmt::Write as _},
};

/// A BLAKE3 hash.
pub(super) type Hash = [u8; 32];

/// The digest of each blank node: a hash of the statements about it, in which
/// a blank node that it refers to is represented by its own digest. What
/// refers to a node makes no difference. A blank node that is the name of a
/// graph also says what the graph says.
///
/// Blank nodes that refer to each other in a cycle start out equal and are
/// told apart round by round, until a round finds no new difference. Two nodes
/// with one digest can still differ.
pub(super) struct ContentDigests<'a> {
    lines: &'a [Line],
    /// The lines about each blank node.
    // bounded: by the byte limit of one component, as the lines are.
    about: Vec<Vec<usize>>,
    /// The lines in the graph with the name of each blank node.
    // bounded: as `about`.
    inside: Vec<Vec<usize>>,
    digests: Vec<Hash>,
    work: &'a mut Work,
}

impl<'a> ContentDigests<'a> {
    pub(super) fn find(
        lines: &'a [Line],
        nodes: usize,
        work: &'a mut Work,
    ) -> Result<Vec<Hash>, Exhausted> {
        let mut about = vec![Vec::new(); nodes];
        let mut inside = vec![Vec::new(); nodes];
        for (at, line) in lines.iter().enumerate() {
            if let Some(subject) = line.subject() {
                about[subject].push(at);
            }
            if let Some(graph) = line.graph() {
                inside[graph].push(at);
            }
        }
        let groups = Cycles::find(lines, &about, &inside);
        let mut this = Self {
            lines,
            about,
            inside,
            digests: vec![[0; 32]; nodes],
            work,
        };
        for group in groups {
            this.group(&group)?;
        }
        Ok(this.digests)
    }

    /// The digests of blank nodes that refer to each other, when those of all
    /// others that they refer to are known.
    fn group(&mut self, group: &[NodeIndex]) -> Result<(), Exhausted> {
        let members: BTreeSet<_> = group.iter().copied().collect();
        let mut distinct = 1;
        loop {
            let next = group
                .iter()
                .map(|node| self.hash(*node, &members))
                .collect::<Result<Vec<_>, _>>()?;
            for (node, digest) in group.iter().zip(&next) {
                self.digests[*node] = *digest;
            }
            let count = next.iter().collect::<BTreeSet<_>>().len();
            if count == distinct {
                return Ok(());
            }
            distinct = count;
        }
    }

    fn hash(&mut self, node: NodeIndex, members: &BTreeSet<NodeIndex>) -> Result<Hash, Exhausted> {
        let mut lines: Vec<_> = self.about[node]
            .iter()
            .map(|at| {
                let mut is_subject = true;
                self.lines[*at].render(|other, line| {
                    if std::mem::take(&mut is_subject) {
                        return;
                    }
                    line.push(if members.contains(&other) { 'm' } else { 'n' });
                    Self::hex(&self.digests[other], line);
                })
            })
            .collect();
        lines.extend(self.inside[node].iter().map(|at| {
            self.lines[*at].render(|other, line| {
                if other == node {
                    line.push('g');
                    return;
                }
                line.push(if members.contains(&other) { 'm' } else { 'n' });
                Self::hex(&self.digests[other], line);
            })
        }));
        lines.sort_unstable();
        let text = lines.concat();
        self.work.charge(text.len() + 64)?;
        Ok(*blake3::hash(text.as_bytes()).as_bytes())
    }

    pub(super) fn hex(hash: &[u8], text: &mut String) {
        for byte in hash {
            let _ = write!(text, "{byte:02x}");
        }
    }
}

/// Groups blank nodes that refer to each other (Tarjan's algorithm, with a
/// stack of its own).
struct Cycles {
    // bounded: one entry per blank node of the component, or per reference.
    next: Vec<Vec<NodeIndex>>,
    /// When each node was found, from 1.
    found: Vec<usize>,
    lowest: Vec<usize>,
    is_open: Vec<bool>,
    open: Vec<NodeIndex>,
    count: usize,
    groups: Vec<Vec<NodeIndex>>,
}

impl Cycles {
    /// Every node is in one group, and a group comes after those that it
    /// refers to.
    fn find(lines: &[Line], about: &[Vec<usize>], inside: &[Vec<usize>]) -> Vec<Vec<NodeIndex>> {
        let next = about
            .iter()
            .zip(inside)
            .map(|(about, inside)| {
                let objects = about.iter().flat_map(|at| lines[*at].objects());
                let mentions = inside.iter().flat_map(|at| lines[*at].mentions());
                objects.chain(mentions.map(|it| it.node)).collect()
            })
            .collect();
        let nodes = about.len();
        let mut this = Self {
            next,
            found: vec![0; nodes],
            lowest: vec![0; nodes],
            is_open: vec![false; nodes],
            open: Vec::new(),
            count: 0,
            groups: Vec::new(),
        };
        for node in 0..nodes {
            if this.found[node] == 0 {
                this.visit(node);
            }
        }
        this.groups
    }

    fn enter(&mut self, node: NodeIndex) {
        self.count += 1;
        self.found[node] = self.count;
        self.lowest[node] = self.count;
        self.is_open[node] = true;
        self.open.push(node);
    }

    fn visit(&mut self, start: NodeIndex) {
        self.enter(start);
        let mut path = vec![(start, 0)];
        while let Some((node, at)) = path.last_mut() {
            let node = *node;
            if let Some(&next) = self.next[node].get(*at) {
                *at += 1;
                if self.found[next] == 0 {
                    self.enter(next);
                    path.push((next, 0));
                } else if self.is_open[next] {
                    self.lowest[node] = self.lowest[node].min(self.found[next]);
                }
                continue;
            }
            path.pop();
            if let Some((parent, _)) = path.last() {
                self.lowest[*parent] = self.lowest[*parent].min(self.lowest[node]);
            }
            if self.lowest[node] == self.found[node] {
                self.close(node);
            }
        }
    }

    fn close(&mut self, first: NodeIndex) {
        let mut group = Vec::new();
        while let Some(node) = self.open.pop() {
            self.is_open[node] = false;
            group.push(node);
            if node == first {
                break;
            }
        }
        self.groups.push(group);
    }
}
