//! [`Family`] — an order for all blank nodes of a component.

use {
    super::{
        content::{ContentDigests, Hash},
        line::{Line, NodeIndex},
        ranks::Ranks,
        rdfc::Rdfc10,
        told_apart::ToldApart,
        work::{Exhausted, Work},
    },
    std::collections::{BTreeMap, BTreeSet},
};

/// How the blank nodes of a component hang together.
///
/// Most blank nodes are used in one place, or in none. Then the place and what
/// they say tell them apart, and two that have both in common are
/// interchangeable. RDFC-1.0 finds that out by trying every order, which takes
/// forever for a dozen of them, so it gets only the nodes that need it.
pub(super) struct Family {
    /// The only line that mentions the node in its object, and nowhere else.
    // bounded: all by the number of blank nodes in the component.
    parent: Vec<Option<usize>>,
    /// The nodes with a parent, each after its parent.
    nested: Vec<NodeIndex>,
    /// The nodes that no line refers to.
    roots: Vec<NodeIndex>,
    /// All others.
    shared: Vec<NodeIndex>,
    ranks: Ranks,
}

impl Family {
    pub(super) fn of(lines: &[Line], count: usize, labelled: usize) -> Self {
        // bounded: as the nodes.
        let mut references = vec![0_usize; count];
        let mut parent = vec![None; count];
        for (at, line) in lines.iter().enumerate() {
            for mention in line.mentions().iter().filter(|it| it.position != "s") {
                references[mention.node] += 1;
                parent[mention.node] = (mention.position == "o").then_some(at);
            }
        }
        for (parent, references) in parent.iter_mut().zip(&references) {
            if *references != 1 {
                *parent = None;
            }
        }
        Self::cut_cycles(lines, &mut parent);
        let mut children = vec![Vec::new(); count];
        let mut nested = Vec::new();
        for (node, parent) in parent.iter().enumerate() {
            match parent.map(|at| lines[at].subject()) {
                Some(Some(subject)) => children[subject].push(node),
                Some(None) => nested.push(node),
                None => {}
            }
        }
        for node in 0..count {
            if parent[node].is_none() {
                nested.append(&mut children[node]);
            }
        }
        let mut at = 0;
        while let Some(node) = nested.get(at).copied() {
            nested.append(&mut children[node]);
            at += 1;
        }
        let mut ranks = Ranks::new(labelled, count);
        for node in nested.iter().rev() {
            if let Some(subject) = parent[*node].and_then(|at: usize| lines[at].subject()) {
                ranks.nest(*node, subject);
            }
        }
        let (roots, shared) = (0..count)
            .filter(|node| parent[*node].is_none())
            .partition(|node| references[*node] == 0);
        Self {
            parent,
            nested,
            roots,
            shared,
            ranks,
        }
    }

    /// Nodes that lead back to themselves have no parent. What hangs below them
    /// keeps its own.
    fn cut_cycles(lines: &[Line], parent: &mut [Option<usize>]) {
        // The start from which each node was visited first.
        // bounded: as the nodes.
        let mut visited = vec![None; parent.len()];
        for start in 0..parent.len() {
            let up = |parent: &[Option<usize>], node: NodeIndex| {
                parent[node].and_then(|at| lines[at].subject())
            };
            let mut next = Some(start);
            while let Some(node) = next.filter(|node| visited[*node].is_none()) {
                visited[node] = Some(start);
                next = up(parent, node);
            }
            // A node of this same walk: it is in a cycle, and so is all that
            // is above it. The walk ends when it comes round.
            while let Some(node) = next.filter(|node| visited[*node] == Some(start)) {
                next = up(parent, node);
                parent[node] = None;
            }
        }
    }

    /// The place of every blank node. It depends on the source only for nodes
    /// that are interchangeable: then the one with the lower rank is first.
    pub(super) fn positions(
        self,
        lines: &[Line],
        contents: &[Hash],
        work: &mut Work,
    ) -> Result<Vec<usize>, Exhausted> {
        let mut positions = vec![0; contents.len()];
        let mut next = 0;
        let mut place = |positions: &mut Vec<usize>, node: NodeIndex| {
            positions[node] = next;
            next += 1;
        };
        // Every cycle has a shared node: `cut_cycles` leaves no node of a cycle
        // with a parent, and none of them is a root.
        let apart = ToldApart::find(lines, contents, self.shared.iter().copied(), work)?;
        let distinct: BTreeSet<_> = self.shared.iter().map(|node| contents[*node]).collect();
        // bounded: by the nodes of the component.
        let mut placed = BTreeSet::new();
        if distinct.len() == self.shared.len() {
            for nodes in [&self.shared, &self.roots] {
                let mut nodes = nodes.clone();
                nodes.sort_by_key(|node| (contents[*node], apart[*node], self.ranks.get(*node)));
                for node in nodes {
                    place(&mut positions, node);
                    placed.insert(node);
                }
            }
        } else {
            let known = self.known(lines, contents, &apart);
            let is_known = |node: NodeIndex| known[node].clone();
            let twins = self.twins(contents, &known);
            // bounded: by the lines of the component.
            let mut counts = BTreeMap::<Line, usize>::new();
            for line in lines {
                let is_open = line.subject().is_none_or(|node| known[node].is_none());
                if is_open || line.objects().any(|node| twins.contains(&node)) {
                    *counts.entry(line.clone().replace(is_known)).or_default() += 1;
                }
            }
            let rest: Vec<_> = counts
                .into_iter()
                .map(|(line, count)| line.times(count))
                .collect();
            let order = Rdfc10::order(&rest, contents.len(), &self.ranks, work)?;
            let mut roots = self.roots.clone();
            roots.sort_by_key(|node| (contents[*node], apart[*node], self.ranks.get(*node)));
            let first = order.into_iter().filter(|node| known[*node].is_none());
            let roots = roots.into_iter().filter(|node| known[*node].is_some());
            for node in first.chain(roots) {
                place(&mut positions, node);
                placed.insert(node);
            }
        }
        for nodes in self.generations(lines, &placed) {
            let mut generation = Vec::new();
            for (node, at) in nodes {
                let place = lines[at].render(|other, line| {
                    if other == node {
                        line.push('n');
                    } else {
                        line.push_str(&self.ranks.write(positions[other]));
                    }
                });
                work.charge(place.len())?;
                generation.push((
                    place,
                    contents[node],
                    apart[node],
                    self.ranks.get(node),
                    node,
                ));
            }
            generation.sort_unstable();
            for (.., node) in generation {
                place(&mut positions, node);
            }
        }
        Ok(positions)
    }

    /// The nested nodes that have no place yet, each with the line that
    /// mentions it. Those directly below a node with a place come first, then
    /// the next generation, so each parent has its place before its children.
    fn generations(
        &self,
        lines: &[Line],
        placed: &BTreeSet<NodeIndex>,
    ) -> Vec<Vec<(NodeIndex, usize)>> {
        // bounded: both by the nodes of the component.
        let mut depth = vec![0; self.parent.len()];
        let mut generations: Vec<Vec<_>> = Vec::new();
        for node in self.nested.iter().filter(|node| !placed.contains(node)) {
            let Some(at) = self.parent[*node] else {
                continue;
            };
            let above = lines[at].subject().map_or(0, |parent| depth[parent]);
            depth[*node] = above + 1;
            if generations.len() == above {
                generations.push(Vec::new());
            }
            generations[above].push((*node, at));
        }
        generations
    }

    /// The shared nodes that say the same as a node that is not shared, if it
    /// is not in `known`. What refers to such a node can be the only
    /// difference between the two.
    fn twins(&self, contents: &[Hash], known: &[Option<String>]) -> BTreeSet<NodeIndex> {
        let single = self.nested.iter().chain(&self.roots);
        let open = single.filter(|node| known[**node].is_none());
        let said: BTreeSet<_> = open.map(|node| contents[*node]).collect();
        let shared = self.shared.iter().copied();
        shared
            .filter(|node| said.contains(&contents[*node]))
            .collect()
    }

    /// For each nested node and each root that leads to no shared node which
    /// says the same as another one: a text that says all about it. Its lines
    /// can tell such shared nodes apart only through one of [`Self::twins`].
    fn known(&self, lines: &[Line], contents: &[Hash], apart: &[Hash]) -> Vec<Option<String>> {
        let mut counts = BTreeMap::<Hash, usize>::new();
        for node in &self.shared {
            *counts.entry(contents[*node]).or_default() += 1;
        }
        let mut is_open = vec![false; contents.len()];
        for node in &self.shared {
            is_open[*node] = counts[&contents[*node]] > 1;
        }
        let mut about = vec![Vec::new(); contents.len()];
        for line in lines {
            if let Some(subject) = line.subject() {
                about[subject].extend(line.objects());
            }
        }
        for node in self.nested.iter().rev().chain(&self.roots) {
            is_open[*node] = about[*node].iter().any(|object| is_open[*object]);
        }
        let mut texts = vec![None; contents.len()];
        let mut variants = BTreeMap::<Hash, BTreeSet<Hash>>::new();
        for node in self.nested.iter().chain(&self.roots) {
            variants
                .entry(contents[*node])
                .or_default()
                .insert(apart[*node]);
        }
        for node in self.nested.iter().chain(&self.roots) {
            if !is_open[*node] {
                let mut text = String::from("_:n");
                ContentDigests::hex(&contents[*node], &mut text);
                if variants[&contents[*node]].len() > 1 {
                    ContentDigests::hex(&apart[*node], &mut text);
                }
                texts[*node] = Some(text);
            }
        }
        texts
    }
}
