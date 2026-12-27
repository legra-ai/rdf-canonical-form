//! [`ToldApart`] — digests that tell some blank nodes from all others.

use {
    super::{
        content::{ContentDigests, Hash},
        line::{Line, NodeIndex},
        work::{Exhausted, Work},
    },
    std::collections::BTreeSet,
};

/// Two blank nodes can say the same, although several statements refer to one
/// of them and only one statement to the other. Then a node that refers to the
/// first is not the same as one that refers to the second, but their digests
/// are equal.
///
/// This finds a digest for every node that is not marked, in which a marked
/// node counts as another one than a node that is not. Every cycle of nodes that
/// refer to each other must have a marked node.
pub(super) struct ToldApart<'a> {
    lines: &'a [Line],
    /// The lines about each blank node.
    // bounded: by the byte limit of one component, as the lines are.
    about: Vec<Vec<usize>>,
    contents: &'a [Hash],
    is_marked: Vec<bool>,
    digests: Vec<Option<Hash>>,
    /// The nodes that wait for the digests of those that they refer to.
    is_waiting: Vec<bool>,
}

impl<'a> ToldApart<'a> {
    /// The digest of a marked node is that of its content. So are all others,
    /// if no two nodes need this.
    pub(super) fn find(
        lines: &'a [Line],
        contents: &'a [Hash],
        marked: impl IntoIterator<Item = NodeIndex>,
        work: &mut Work,
    ) -> Result<Vec<Hash>, Exhausted> {
        let mut is_marked = vec![false; contents.len()];
        // bounded: by the nodes of the component, as all others here.
        let mut said = BTreeSet::new();
        for node in marked {
            is_marked[node] = true;
            said.insert(contents[node]);
        }
        let mut rest = contents.iter().zip(&is_marked);
        if !rest.any(|(content, is_marked)| !is_marked && said.contains(content)) {
            return Ok(contents.to_vec());
        }
        let mut about = vec![Vec::new(); contents.len()];
        for (at, line) in lines.iter().enumerate() {
            if let Some(subject) = line.subject() {
                about[subject].push(at);
            }
        }
        let digests = is_marked.iter().zip(contents);
        let digests = digests.map(|(is_marked, content)| is_marked.then_some(*content));
        let mut this = Self {
            lines,
            about,
            contents,
            digests: digests.collect(),
            is_waiting: vec![false; contents.len()],
            is_marked,
        };
        for node in 0..contents.len() {
            this.visit(node, work)?;
        }
        let digests = this.digests.into_iter().zip(contents);
        Ok(digests
            .map(|(digest, content)| digest.unwrap_or(*content))
            .collect())
    }

    /// Find the digests of all that `start` refers to, and then its own. The
    /// nodes that wait are on the heap, because a chain can be long.
    fn visit(&mut self, start: NodeIndex, work: &mut Work) -> Result<(), Exhausted> {
        let mut path = vec![(start, false)];
        while let Some((node, is_ready)) = path.pop() {
            if self.digests[node].is_some() {
                continue;
            }
            if is_ready {
                self.digests[node] = Some(self.hash(node, work)?);
                continue;
            }
            // Each node waits once, so this ends also if a cycle has no marked
            // node. One of the cycle then counts by its content alone.
            if std::mem::replace(&mut self.is_waiting[node], true) {
                debug_assert!(false, "a cycle without a marked node");
                continue;
            }
            path.push((node, true));
            let lines = self.about[node].iter().map(|at| &self.lines[*at]);
            let next = lines.flat_map(Line::objects);
            path.extend(next.map(|next| (next, false)));
        }
        Ok(())
    }

    fn hash(&self, node: NodeIndex, work: &mut Work) -> Result<Hash, Exhausted> {
        let lines = self.about[node].iter().map(|at| {
            self.lines[*at].render(|other, line| {
                if other != node {
                    line.push(if self.is_marked[other] { 's' } else { 'n' });
                    let digest = self.digests[other].unwrap_or(self.contents[other]);
                    ContentDigests::hex(&digest, line);
                }
            })
        });
        let mut lines: Vec<_> = lines.collect();
        lines.sort_unstable();
        let text = lines.concat();
        work.charge(text.len() + 64)?;
        Ok(*blake3::hash(text.as_bytes()).as_bytes())
    }
}
