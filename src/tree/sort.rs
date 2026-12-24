//! Puts the properties and values of every node in order.

use {
    super::{
        collection::Members,
        comment_keys::CommentKeys,
        encode::{KeyEncoder, KeyTooLong},
        node::{Node, NodeId},
        value::Value,
    },
    crate::{
        Budget, DocumentOrder, OrderingError, OrderingLimits,
        key::SortKey,
        vocabulary::{LEADING_PREDICATES, LEADING_TYPES, RDF_TYPE},
    },
    rdf_structural_model::Subject,
};

/// Sorts the nodes of one tree, whose properties are in the order of their
/// IRIs.
pub(super) struct Sorter {
    // bounded: by the byte limit of the top-level subject.
    nodes: Vec<Node>,
    order: DocumentOrder,
    limits: OrderingLimits,
    /// The bytes of sort key that may still be made.
    key_bytes: usize,
    comments: CommentKeys,
    /// What the comments in each node come down to; empty without comments.
    // bounded: one per node of the tree.
    comment_keys: Vec<[u8; 32]>,
}

impl Sorter {
    pub(super) fn new(
        nodes: Vec<Node>,
        comments: CommentKeys,
        order: DocumentOrder,
        limits: OrderingLimits,
    ) -> Result<Self, OrderingError> {
        let count = if comments.is_empty() { 0 } else { nodes.len() };
        let sorter = Self {
            comments,
            comment_keys: vec![[0; 32]; count],
            nodes,
            order,
            limits,
            key_bytes: limits.key_bytes,
        };
        sorter.check_depth()?;
        Ok(sorter)
    }

    /// Sort the values of every node. Returns which nodes are collections.
    pub(super) fn sort_values(&mut self, members: Members) -> Result<Vec<bool>, OrderingError> {
        let collections = members.collections(&self.nodes);
        // Nested nodes come later, so their values are in order already.
        for node in (0..self.nodes.len()).rev() {
            for property in 0..self.nodes[node].properties.len() {
                self.sort_property(node, property, &collections)?;
            }
            if !self.comment_keys.is_empty() {
                let key = self.comments.key(&self.nodes, node, &self.comment_keys);
                self.comment_keys[node] = key;
            }
        }
        Ok(collections)
    }

    /// The key of the top-level subject.
    pub(super) fn key(&mut self, collections: &[bool]) -> Result<SortKey, OrderingError> {
        let mut key = self.encode(NodeId(0), collections)?;
        if let Some(comments) = self.comment_keys.first() {
            key.bytes(comments);
        }
        Ok(key)
    }

    /// Move the leading predicates and types to the front.
    pub(super) fn into_document_order(mut self) -> Vec<Node> {
        if self.order == DocumentOrder::Form1 {
            // The properties are in order, and the types are as other values.
            return self.nodes;
        }
        let rank = |leading: &[&str], iri: &str| {
            leading
                .iter()
                .position(|it| *it == iri)
                .unwrap_or(leading.len())
        };
        for node in &mut self.nodes {
            for property in &mut node.properties {
                if property.predicate.as_str() == RDF_TYPE {
                    property.values.sort_by_key(|value| match value {
                        Value::Iri(iri) => rank(&LEADING_TYPES, iri.as_str()),
                        _ => LEADING_TYPES.len(),
                    });
                }
            }
            node.properties
                .sort_by_key(|property| rank(&LEADING_PREDICATES, property.predicate.as_str()));
        }
        self.nodes
    }

    #[cfg(test)]
    pub(super) fn into_nodes(self) -> Vec<Node> {
        self.nodes
    }

    fn sort_property(
        &mut self,
        node: usize,
        property: usize,
        collections: &[bool],
    ) -> Result<(), OrderingError> {
        let values = &mut self.nodes[node].properties[property].values;
        let order = self.order;
        values.sort_by(|left, right| left.compare(right, order));
        Value::drop_respelled(values);
        let mut pairs = values.windows(2);
        // Form 1 tells an IRI from a literal.
        if order == DocumentOrder::RdfToolkit
            && let Some([Value::Iri(iri), _]) = pairs.find(|pair| {
                matches!(pair, [Value::Iri(_), Value::Literal(_)])
                    && pair[0].text() == pair[1].text()
            })
        {
            return Err(OrderingError::IndistinctValues {
                text: iri.as_str().to_owned(),
                subject: Box::new(self.nodes[node].subject.clone()),
                property: Box::new(self.nodes[node].properties[property].predicate.clone()),
            });
        }
        let first = values.partition_point(|value| value.node().is_none());
        // bounded: blank nodes of one tree, with keys within `key_bytes`.
        let nested: Vec<_> = values[first..].iter().filter_map(Value::node).collect();
        if nested.len() < 2 {
            return Ok(());
        }
        let mut keyed = nested
            .into_iter()
            .map(|node| Ok((self.encode(node, collections)?, node)))
            .collect::<Result<Vec<_>, OrderingError>>()?;
        let comments = &self.comment_keys;
        keyed.sort_by(|(left, at), (right, other)| {
            let comments = || comments.get(at.0).cmp(&comments.get(other.0));
            left.cmp(right).then_with(comments)
        });
        let values = &mut self.nodes[node].properties[property].values;
        for (value, (_, node)) in values[first..].iter_mut().zip(keyed) {
            *value = Value::Node(node);
        }
        Ok(())
    }

    fn encode(&mut self, node: NodeId, collections: &[bool]) -> Result<SortKey, OrderingError> {
        let key = KeyEncoder::encode(&self.nodes, collections, node, self.order, self.key_bytes)
            .map_err(|KeyTooLong| {
                OrderingError::Budget(Budget::KeyBytes {
                    subject: Box::new(self.top()),
                    limit: self.limits.key_bytes,
                })
            })?;
        self.key_bytes -= key.len();
        Ok(key)
    }

    /// Every level of nesting is a level of indentation in the document, so
    /// how deep nodes nest has a limit. The cells of a collection are on one
    /// level.
    fn check_depth(&self) -> Result<(), OrderingError> {
        let collections = Members::written(self.order).collections(&self.nodes);
        let mut depth = vec![0_usize; self.nodes.len()];
        for (at, node) in self.nodes.iter().enumerate() {
            let rest = node.rest().filter(|_| collections[at]);
            let nested = node.properties.iter().flat_map(|it| &it.values);
            for child in nested.filter_map(Value::node) {
                let step = usize::from(rest != Some(child));
                depth[child.0] = depth[at] + step;
                if depth[child.0] > self.limits.depth {
                    return Err(OrderingError::Budget(Budget::Depth {
                        subject: Box::new(self.top()),
                        limit: self.limits.depth,
                    }));
                }
            }
        }
        Ok(())
    }

    fn top(&self) -> Subject {
        self.nodes[0].subject.clone()
    }
}
