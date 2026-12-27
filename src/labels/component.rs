//! [`Component`] — a group of connected blank nodes, some of which need a
//! label.

use {
    super::{
        content::{ContentDigests, Hash},
        family::Family,
        line::{Line, NodeIndex, NodeNumbers},
        ranks::Ranks,
        rdfc::Rdfc10,
        told_apart::ToldApart,
        work::{Exhausted, Work},
    },
    rdf_structural_model::{BlankNodeId, Subject, Triple},
    serde::{Deserialize, Serialize},
    std::collections::{BTreeMap, BTreeSet},
};

/// The label of a blank node in the source, shorter ones first. So `c-2` comes
/// before `c-10`, and labels that this crate made keep the order in which it
/// made them.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(super) struct SourceLabel {
    length: usize,
    label: String,
}

impl SourceLabel {
    fn of(node: &BlankNodeId<String>) -> Self {
        let label = node.label().to_owned();
        Self {
            length: label.len(),
            label,
        }
    }

    pub(super) const fn bytes(&self) -> usize {
        size_of::<Self>() + self.length
    }
}

/// Which blank nodes get a label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LabelledNodes {
    /// Those that cannot be nested where they are used.
    Shared,
    /// All of them.
    All,
}

/// Every statement that mentions one of the blank nodes.
pub(super) struct Component {
    which: LabelledNodes,
    numbers: NodeNumbers,
    /// The statements, each with its notes. A statement that also comes
    /// without one has an empty note.
    // bounded: by the byte limit of one component.
    lines: BTreeMap<Line, BTreeSet<String>>,
    labelled: Vec<BlankNodeId<String>>,
    /// The names of graphs, with statements or without.
    graphs: Vec<BlankNodeId<String>>,
}

/// The place of a blank node among those that need a label.
pub(super) struct Placed {
    pub(super) node: BlankNodeId<String>,
    /// The digest of what the node says.
    pub(super) content: Hash,
    /// The place among the blank nodes of its component.
    pub(super) position: u64,
}

/// The order that was found for the blank nodes of a component.
pub(super) struct Places {
    pub(super) lines: Vec<Line>,
    /// The digest of what each blank node says.
    // bounded: these too by the byte limit of one component.
    pub(super) contents: Vec<Hash>,
    /// The same without notes, if there are any. A label shows this, and the
    /// order goes by all that the node says.
    labels: Option<Vec<Hash>>,
    /// If the contents do not tell all apart that they should.
    pub(super) apart: Option<Vec<Hash>>,
    /// The place of each blank node. If `apart` is there, only of those that
    /// need a label.
    pub(super) positions: Vec<usize>,
    /// Whether the contents tell all nodes apart that can be told apart.
    is_distinct: bool,
    first: Option<SourceLabel>,
    /// Those that need a label.
    pub(super) nodes: Vec<(NodeIndex, BlankNodeId<String>)>,
}

/// What does not depend on the source: neither on its order nor on its
/// labels.
pub(super) struct Canonical {
    /// Differs for two components only if they do not say the same.
    pub(super) digest: Hash,
    /// Equal for two components with one `digest` only if they say the same.
    pub(super) apart: Hash,
    /// Tells two components apart that say the same. This does depend on the
    /// source, but a component with the same `digest` and `apart` has the same
    /// lines, and swapping the two is an automorphism of the graph. Only
    /// comments can show which is which, and they stay with their node when the
    /// document is read again.
    pub(super) first: Option<SourceLabel>,
    pub(super) nodes: Vec<Placed>,
}

impl Component {
    pub(super) fn new(which: LabelledNodes) -> Self {
        Self {
            which,
            numbers: NodeNumbers::default(),
            lines: BTreeMap::new(),
            labelled: Vec::new(),
            graphs: Vec::new(),
        }
    }

    /// Add a statement, after all nodes that need a label.
    pub(super) fn statement(&mut self, triple: &Triple, graph: Option<&Subject>, note: String) {
        self.number();
        let line = Line::of(triple, graph, &mut self.numbers);
        self.lines.entry(line).or_default().insert(note);
    }

    pub(super) fn labelled(&mut self, node: BlankNodeId<String>) {
        self.labelled.push(node);
    }

    /// Say that a graph has this name.
    pub(super) fn graph(&mut self, name: BlankNodeId<String>) {
        self.graphs.push(name);
    }

    /// A graph with statements needs no line of its own: the source may leave
    /// out that it is there.
    fn add_empty_graphs(&mut self) {
        let full: BTreeSet<_> = self.lines.keys().filter_map(Line::graph).collect();
        for name in std::mem::take(&mut self.graphs) {
            let node = self.numbers.number(&name);
            if !full.contains(&node) {
                self.lines.entry(Line::of_empty_graph(node)).or_default();
            }
        }
    }

    /// If all nodes need a label, any other one is a helper. It has to differ
    /// from a node that says the same and has a label.
    fn mark_helpers(&mut self) {
        if self.which == LabelledNodes::All {
            let helpers = self.labelled.len()..self.numbers.len();
            let helpers = helpers.map(|node| (Line::of_helper(node), BTreeSet::new()));
            self.lines.extend(helpers);
        }
    }

    /// Give the nodes that need a label the first numbers. Among nodes that
    /// nothing tells apart the first one stays first.
    fn number(&mut self) {
        if self.numbers.len() > 0 {
            return;
        }
        self.labelled.sort_by_cached_key(SourceLabel::of);
        for node in &self.labelled {
            self.numbers.number(node);
        }
    }

    pub(super) fn canonical(self, work: &mut Work) -> Result<Canonical, Exhausted> {
        self.places(work)?.canonical(work)
    }

    /// Order the blank nodes.
    ///
    /// The source may decide between two orders only if an automorphism of the
    /// component swaps them: a renaming of the blank nodes after which the lines
    /// are the same. The lines have to say all that differs, so a helper has a
    /// line of its own. The places where the source can decide are:
    ///
    /// - [`Ranks::compare`], for two ways through the graph in [`Rdfc10`].
    /// - The roots and each generation in [`Family::positions`].
    /// - [`Canonical::first`], for two components.
    ///
    /// Each says why the rule holds there. The folder `small_graphs` tests it on all small
    /// graphs.
    pub(super) fn places(mut self, work: &mut Work) -> Result<Places, Exhausted> {
        self.number();
        self.add_empty_graphs();
        self.mark_helpers();
        let first = self.labelled.first().map(SourceLabel::of);
        let count = self.numbers.len();
        let is_noted = |notes: &BTreeSet<String>| notes.iter().any(|note| !note.is_empty());
        let (lines, labels, contents) = if self.lines.values().any(is_noted) {
            let plain: Vec<_> = self.lines.keys().cloned().collect();
            let labels = ContentDigests::find(&plain, count, work)?;
            let noted = self.lines.into_iter().map(|(line, notes)| {
                if is_noted(&notes) {
                    line.with_notes(&notes)
                } else {
                    line
                }
            });
            let noted: Vec<_> = noted.collect();
            let contents = ContentDigests::find(&noted, count, work)?;
            (noted, Some(labels), contents)
        } else {
            let lines: Vec<_> = self.lines.into_keys().collect();
            let contents = ContentDigests::find(&lines, count, work)?;
            (lines, None, contents)
        };
        // bounded: one entry per blank node of the component.
        let mut nodes: Vec<_> = self
            .labelled
            .into_iter()
            .filter_map(|node| Some((self.numbers.get(&node)?, node)))
            .collect();
        let is_distinct = match self.which {
            LabelledNodes::Shared => {
                let labelled = nodes.iter().map(|(number, _)| contents[*number]);
                labelled.collect::<BTreeSet<_>>().len() == nodes.len()
            }
            LabelledNodes::All => contents.iter().collect::<BTreeSet<_>>().len() == count,
        };
        let labelled = nodes.len();
        let mut positions = vec![0; count];
        let mut apart = None;
        if self.which == LabelledNodes::All {
            positions = Family::of(&lines, count, labelled).positions(&lines, &contents, work)?;
        } else if is_distinct {
            // The contents tell all labels apart. The other blank nodes are
            // nested, and two with one content are interchangeable.
            nodes.sort_by_key(|(number, _)| contents[*number]);
            // Every cycle has a labelled node: one that several statements
            // refer to, or else `references::cut` gives all its nodes a label.
            let labelled = nodes.iter().map(|(number, _)| *number);
            apart = Some(ToldApart::find(&lines, &contents, labelled, work)?);
            for (position, (number, _)) in nodes.iter().enumerate() {
                positions[*number] = position;
            }
        } else {
            let order = Rdfc10::order(&lines, count, &Ranks::new(labelled, count), work)?;
            for (position, number) in order.iter().enumerate() {
                positions[*number] = position;
            }
        }
        Ok(Places {
            lines,
            contents,
            labels,
            apart,
            positions,
            is_distinct,
            first,
            nodes,
        })
    }
}

impl Places {
    /// The hash of all lines, with `name` for each blank node.
    fn digest(
        lines: &[Line],
        work: &mut Work,
        mut name: impl FnMut(NodeIndex, &mut String),
    ) -> Result<Hash, Exhausted> {
        let mut text: Vec<_> = lines.iter().map(|line| line.render(&mut name)).collect();
        text.sort_unstable();
        let text = text.concat();
        work.charge(text.len())?;
        Ok(*blake3::hash(text.as_bytes()).as_bytes())
    }

    pub(super) fn canonical(self, work: &mut Work) -> Result<Canonical, Exhausted> {
        let Self {
            lines,
            contents,
            labels,
            apart,
            positions,
            is_distinct,
            first,
            nodes,
        } = self;
        let digest = Self::digest(&lines, work, |node, line| {
            if is_distinct {
                ContentDigests::hex(&contents[node], line);
            } else {
                line.push_str(&positions[node].to_string());
            }
        })?;
        // Which nodes have a label can be the only difference to a component in
        // which other nodes are shared. Those with a label have the first
        // numbers.
        let apart = match apart {
            Some(apart) => Self::digest(&lines, work, |node, line| {
                line.push(if node < nodes.len() { 's' } else { 'n' });
                ContentDigests::hex(&apart[node], line);
            })?,
            None => digest,
        };
        let labels = labels.as_ref().unwrap_or(&contents);
        let nodes = nodes
            .into_iter()
            .map(|(number, node)| Placed {
                node,
                content: labels[number],
                position: positions[number] as u64,
            })
            .collect();
        Ok(Canonical {
            digest,
            apart,
            first,
            nodes,
        })
    }
}
