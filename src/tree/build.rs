//! Builds a tree from the statements of one top-level subject.

use {
    super::{
        node::{Node, NodeId, Property},
        value::Value,
    },
    crate::{DocumentOrder, labels::LabelScope},
    iri_rfc3987::Iri,
    rdf_structural_model::{BlankNodeId, Subject, Term, Triple},
    std::collections::BTreeMap,
};

/// Nodes in breadth-first order: every node comes after the node that
/// refers to it, so a pass from the end sees the nested nodes first.
pub(super) struct Builder {
    // bounded: by the byte limit of the top-level subject.
    statements: BTreeMap<BlankNodeId<String>, Vec<(Iri<String>, Term)>>,
    // bounded: one per blank node of the statements.
    nodes: Vec<Node>,
    order: DocumentOrder,
}

impl Builder {
    pub(super) fn build(top: Subject, triples: Vec<Triple>, order: DocumentOrder) -> Vec<Node> {
        let mut own = Vec::new();
        let mut statements = BTreeMap::<_, Vec<_>>::new();
        for triple in triples {
            let (subject, predicate, object) = triple.into_parts();
            match subject {
                Subject::BlankNode(node) if !Self::is(&top, &node) => {
                    statements
                        .entry(node)
                        .or_default()
                        .push((predicate, object));
                }
                _ => own.push((predicate, object)),
            }
        }
        let mut builder = Self {
            statements,
            nodes: Vec::new(),
            order,
        };
        builder.nodes.push(Node {
            subject: top,
            properties: Vec::new(),
        });
        builder.fill(0, own);
        let mut at = 1;
        while at < builder.nodes.len() {
            if let Subject::BlankNode(node) = &builder.nodes[at].subject {
                let statements = builder.statements.remove(node).unwrap_or_default();
                builder.fill(at, statements);
            }
            at += 1;
        }
        builder.nodes
    }

    fn is(top: &Subject, node: &BlankNodeId<String>) -> bool {
        matches!(top, Subject::BlankNode(top) if top == node)
    }

    /// Group the statements of a node by property, in the order of the IRIs,
    /// and add a node for every blank node among the objects.
    fn fill(&mut self, at: usize, mut statements: Vec<(Iri<String>, Term)>) {
        let order = self.order;
        statements.sort_by(|(left, _), (right, _)| {
            order.compare_predicates(left.as_str(), right.as_str())
        });
        let mut properties = Vec::<Property>::new();
        for (predicate, object) in statements {
            let value = match object {
                Term::Iri(iri) => Value::Iri(iri),
                Term::Literal(literal) => Value::Literal(literal),
                Term::BlankNode(node) if LabelScope::has(&node) => Value::Label(node),
                Term::BlankNode(node) => {
                    let id = NodeId(self.nodes.len());
                    let subject = Subject::BlankNode(node);
                    self.nodes.push(Node {
                        subject,
                        properties: Vec::new(),
                    });
                    Value::Node(id)
                }
                Term::Triple(triple) => Value::Triple(triple),
                Term::Extension(never) => match never {},
            };
            match properties.last_mut() {
                Some(last) if last.predicate == predicate => {
                    last.values.push(value);
                }
                _ => {
                    properties.push(Property {
                        predicate,
                        values: vec![value],
                    });
                }
            }
        }
        self.nodes[at].properties = properties;
    }
}
