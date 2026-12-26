//! [`Component`] — a group of connected blank nodes, some of which need a
//! label.

use {
    super::{
        content::{ContentDigests, Hash},
        line::{Line, NodeNumbers},
        rdfc::Rdfc10,
        work::{Exhausted, Work},
    },
    rdf_structural_model::{BlankNodeId, Subject, Triple},
    std::collections::BTreeSet,
};

/// Every statement that mentions one of the blank nodes.
#[derive(Default)]
pub(super) struct Component {
    numbers: NodeNumbers,
    // bounded: by the byte limit of one component.
    lines: BTreeSet<Line>,
    labelled: Vec<BlankNodeId<String>>,
}

/// The place of a blank node among those that need a label.
pub(super) struct Placed {
    pub(super) node: BlankNodeId<String>,
    /// The digest of what the node says.
    pub(super) content: Hash,
    /// The place among the blank nodes of its component.
    pub(super) position: u64,
}

/// What does not depend on the source: neither on its order nor on its
/// labels.
pub(super) struct Canonical {
    /// Equal for two components only if they say the same.
    pub(super) digest: Hash,
    pub(super) nodes: Vec<Placed>,
}

impl Component {
    pub(super) fn statement(&mut self, triple: &Triple, graph: Option<&Subject>) {
        self.lines
            .insert(Line::of(triple, graph, &mut self.numbers));
    }

    pub(super) fn labelled(&mut self, node: BlankNodeId<String>) {
        self.numbers.number(&node);
        self.labelled.push(node);
    }

    pub(super) fn canonical(self, work: &mut Work) -> Result<Canonical, Exhausted> {
        let lines: Vec<_> = self.lines.into_iter().collect();
        let count = self.numbers.len();
        let contents = ContentDigests::find(&lines, count, work)?;
        // bounded: one entry per blank node of the component.
        let mut nodes: Vec<_> = self
            .labelled
            .into_iter()
            .filter_map(|node| Some((self.numbers.get(&node)?, node)))
            .collect();
        let distinct: BTreeSet<_> = nodes.iter().map(|(number, _)| contents[*number]).collect();
        let is_distinct = distinct.len() == nodes.len();
        let mut positions = vec![0; count];
        if is_distinct {
            // The contents tell all labels apart. The other blank nodes are
            // nested, and two with one content are interchangeable.
            nodes.sort_by_key(|(number, _)| contents[*number]);
            for (position, (number, _)) in nodes.iter().enumerate() {
                positions[*number] = position;
            }
        } else {
            for (position, number) in Rdfc10::order(&lines, count, work)?.iter().enumerate() {
                positions[*number] = position;
            }
        }
        let mut text: Vec<_> = lines
            .iter()
            .map(|line| {
                line.render(|node, line| {
                    if is_distinct {
                        ContentDigests::hex(&contents[node], line);
                    } else {
                        line.push_str(&positions[node].to_string());
                    }
                })
            })
            .collect();
        text.sort_unstable();
        let text = text.concat();
        work.charge(text.len())?;
        let nodes = nodes
            .into_iter()
            .map(|(number, node)| Placed {
                node,
                content: contents[number],
                position: positions[number] as u64,
            })
            .collect();
        Ok(Canonical {
            digest: *blake3::hash(text.as_bytes()).as_bytes(),
            nodes,
        })
    }
}
