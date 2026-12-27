//! [`Small`] — a graph whose nodes are numbers.

use {
    crate::labels::{
        component::{Component, LabelledNodes, Placed},
        content::{ContentDigests, Hash},
        scope::LabelScope,
        work::Work,
    },
    iri_rfc3987::Iri,
    rdf_structural_model::{BlankNodeId, Subject, Term, Triple},
    std::collections::BTreeSet,
};

/// A statement: subject, property, object, and the graph if it has a name.
pub(super) type Edge = (usize, usize, usize, Option<usize>);

/// A graph of which the nodes are numbers.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Small {
    /// Whether each node is a helper.
    pub(super) helpers: Vec<bool>,
    // In order.
    pub(super) edges: Vec<Edge>,
}

/// The digests of a component.
pub(super) type Digests = ([u8; 32], [u8; 32]);

/// The terms for the nodes, made once because parsing takes long.
pub(super) struct Names {
    /// Each with a note. Number 3 is number 0 with a note.
    properties: Vec<(Iri<String>, &'static str)>,
    nodes: Vec<BlankNodeId<String>>,
    helpers: Vec<BlankNodeId<String>>,
}

impl Names {
    pub(super) fn new() -> Self {
        let iri = |text: String| Iri::parse_owned(text).unwrap();
        let nodes = |scope: Iri<String>| {
            let node = |n| BlankNodeId::try_new(scope.clone(), format!("n{n}")).unwrap();
            (0..12).map(node).collect()
        };
        Self {
            properties: [
                ("urn:p0", ""),
                ("urn:p1", ""),
                ("urn:p2", ""),
                ("urn:p0", "x"),
            ]
            .map(|(property, note)| (iri(property.to_owned()), note))
            .to_vec(),
            nodes: nodes(iri("urn:scope".to_owned())),
            helpers: nodes(LabelScope::helpers()),
        }
    }
}

impl Small {
    pub(super) fn renamed(&self, names: &[usize]) -> Self {
        let mut helpers = vec![false; names.len()];
        for (node, is_helper) in self.helpers.iter().enumerate() {
            helpers[names[node]] = *is_helper;
        }
        let edges = self.edges.iter().map(|(subject, property, object, graph)| {
            let graph = graph.map(|graph| names[graph]);
            (names[*subject], *property, names[*object], graph)
        });
        let mut edges: Vec<_> = edges.collect();
        edges.sort_unstable();
        Self { helpers, edges }
    }

    pub(super) fn is_connected(&self) -> bool {
        let mut reached = BTreeSet::from([0]);
        loop {
            let before = reached.len();
            for (subject, _, object, graph) in &self.edges {
                let nodes = [Some(*subject), Some(*object), *graph];
                let nodes = nodes.into_iter().flatten();
                if nodes.clone().any(|node| reached.contains(&node)) {
                    reached.extend(nodes);
                }
            }
            if reached.len() == before {
                return before == self.helpers.len();
            }
        }
    }

    /// The nodes that cannot be nested where they are used: several statements
    /// refer to them, or they lead back to themselves.
    pub(super) fn shared(&self) -> Vec<bool> {
        let mut parents = vec![Vec::new(); self.helpers.len()];
        for (subject, _, object, _) in &self.edges {
            parents[*object].push(*subject);
        }
        let is_shared = (0..parents.len()).map(|start| {
            let mut node = start;
            for _ in 0..parents.len() {
                match parents[node][..] {
                    [parent] if parent == start => return true,
                    [parent] => node = parent,
                    _ => break,
                }
            }
            parents[start].len() > 1
        });
        is_shared.collect()
    }

    /// The lines with the places of the nodes, and the digests. The names and
    /// the order of the source are those of this graph.
    fn places(&self, which: LabelledNodes, names: &Names) -> (String, Digests) {
        let mut work = Work::new(1 << 30);
        let places = self.component(which, names).places(&mut work).unwrap();
        let labelled = places.nodes.len();
        let lines = places.lines.iter().map(|line| {
            line.render(|number, text| {
                if which == LabelledNodes::All || number < labelled {
                    text.push_str(&places.positions[number].to_string());
                } else {
                    let said = places.apart.as_ref().unwrap_or(&places.contents);
                    ContentDigests::hex(&said[number], text);
                }
            })
        });
        let mut lines: Vec<_> = lines.collect();
        lines.sort_unstable();
        let canonical = self.component(which, names).canonical(&mut work).unwrap();
        (lines.concat(), (canonical.digest, canonical.apart))
    }

    fn component(&self, which: LabelledNodes, names: &Names) -> Component {
        let shared = self.shared();
        let blank = |node: usize| {
            if self.helpers[node] {
                names.helpers[node].clone()
            } else {
                names.nodes[node].clone()
            }
        };
        let mut component = Component::new(which);
        for (number, is_helper) in self.helpers.iter().enumerate() {
            let is_labelled = match which {
                LabelledNodes::All => !is_helper,
                LabelledNodes::Shared => shared[number],
            };
            if is_labelled {
                component.labelled(blank(number));
            }
        }
        for (subject, property, object, graph) in &self.edges {
            let (property, note) = &names.properties[*property];
            let triple = Triple::new(
                Subject::BlankNode(blank(*subject)),
                property.clone(),
                Term::BlankNode(blank(*object)),
            );
            let graph = graph.map(|graph| Subject::BlankNode(blank(graph)));
            component.statement(&triple, graph.as_ref(), (*note).to_owned());
        }
        component
    }

    /// The number after each label and what it shows, for the nodes that get
    /// one.
    fn labels(&self, which: LabelledNodes, names: &Names) -> Vec<Option<(usize, Hash)>> {
        let mut work = Work::new(1 << 30);
        let canonical = self.component(which, names).canonical(&mut work).unwrap();
        let mut nodes = canonical.nodes;
        nodes.sort_by_key(|it| (it.content, it.position));
        let mut labels = vec![None; self.helpers.len()];
        let mut last = None;
        for Placed { node, content, .. } in nodes {
            let count = match last {
                Some((count, before)) if before == content => count + 1,
                _ => 0,
            };
            last = Some((count, content));
            let node = names.nodes.iter().position(|it| *it == node).unwrap();
            labels[node] = last;
        }
        labels
    }

    /// Every node keeps the label that it got, also if another one could have
    /// it: a comment stays with its node when the result is ordered again.
    fn check_again(&self, which: LabelledNodes, names: &Names) {
        let labels = self.labels(which, names);
        // Shorter labels come first, so all without a number do. The nodes
        // without a label come last.
        let mut nodes: Vec<_> = (0..labels.len()).collect();
        nodes.sort_by_key(|node| (labels[*node].is_none(), labels[*node]));
        let mut renaming = vec![0; nodes.len()];
        for (name, node) in nodes.iter().enumerate() {
            renaming[*node] = name;
        }
        let again = self.renamed(&renaming).labels(which, names);
        for (node, label) in labels.iter().enumerate() {
            assert!(
                again[renaming[node]] == *label,
                "node {node} of {self:?} gets another label the second time"
            );
        }
    }

    /// The digests, which are the same for all `renamings`.
    pub(super) fn check(&self, which: LabelledNodes, names: &Names, renamings: &Orders) -> Digests {
        let expected = self.places(which, names);
        for renaming in &renamings.0 {
            let other = self.renamed(renaming);
            assert!(
                other.places(which, names) == expected,
                "the source decides the order of {self:?} as {renaming:?}"
            );
        }
        self.check_again(which, names);
        expected.1
    }

    /// Check the labels of all nodes, and those that Turtle needs.
    pub(super) fn check_both(&self, names: &Names, renamings: &Orders) {
        self.check(LabelledNodes::All, names, renamings);
        let has_graphs = self.edges.iter().any(|(.., graph)| graph.is_some());
        if !has_graphs && self.shared().contains(&true) {
            let graph = Self {
                helpers: vec![false; self.helpers.len()],
                edges: self.edges.clone(),
            };
            graph.check(LabelledNodes::Shared, names, renamings);
        }
    }
}

/// Orders of the numbers from 0.
pub(super) struct Orders(pub(super) Vec<Vec<usize>>);

impl Orders {
    /// All of them.
    pub(super) fn of(count: usize) -> Self {
        let mut orders = vec![Vec::new()];
        for next in 0..count {
            let longer = orders.iter().flat_map(|order| {
                (0..=order.len()).map(move |at| {
                    let mut order: Vec<usize> = order.clone();
                    order.insert(at, next);
                    order
                })
            });
            orders = longer.collect();
        }
        Self(orders)
    }
}
