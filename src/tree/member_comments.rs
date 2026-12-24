//! The comments in a collection, by member.

use {
    super::{
        comments::{NodeComments, PropertyComments, ValueComments},
        node::{Node, NodeId},
        subject::SubjectTree,
    },
    crate::{
        Comment,
        vocabulary::{RDF_FIRST, RDF_REST},
    },
};

/// The comments of a collection that is written as one, where its cells do
/// not show.
#[derive(Debug, Default)]
pub struct CollectionComments {
    // bounded: both by the byte limit of the top-level subject.
    members: Vec<ValueComments>,
    end: Vec<Comment>,
}

impl CollectionComments {
    /// Those of the member at this place in [`SubjectTree::collection`].
    #[must_use]
    pub fn member(&self, at: usize) -> Option<&ValueComments> {
        self.members.get(at)
    }

    /// Below the last member.
    #[must_use]
    pub fn end(&self) -> &[Comment] {
        &self.end
    }
}

impl SubjectTree {
    /// The comments inside the collection that starts at `node`, if there
    /// are any. What stands above the first cell is not one of them: that is
    /// with the [comments](Self::comments) of `node`.
    #[must_use]
    pub fn collection_comments(&self, node: NodeId) -> Option<CollectionComments> {
        if !self.has_comments() {
            return None;
        }
        let mut found = CollectionComments::default();
        // Between two members is above the second.
        let mut between = Vec::new();
        let mut next = Some(node);
        while let Some(cell) = next {
            let comments = self.comments(cell);
            let mut member = ValueComments {
                above: std::mem::take(&mut between),
                line: Vec::new(),
            };
            if cell != node {
                member
                    .above
                    .extend_from_slice(NodeComments::above_of(comments));
            }
            if let Some(first) = self.of_property(cell, RDF_FIRST) {
                first.add_to(&mut member);
            }
            if let Some(rest) = self.of_property(cell, RDF_REST) {
                let mut all = ValueComments::default();
                rest.add_to(&mut all);
                between.append(&mut all.above);
                between.append(&mut all.line);
            }
            between.extend_from_slice(comments.map_or(&[], NodeComments::end));
            found.members.push(member);
            next = self.nodes[cell.0].rest();
        }
        found.end = between;
        let is_empty = |it: &ValueComments| it.above.is_empty() && it.line.is_empty();
        let has_any = !found.end.is_empty() || !found.members.iter().all(is_empty);
        has_any.then_some(found)
    }

    fn of_property(&self, node: NodeId, predicate: &str) -> Option<&PropertyComments> {
        let at = self.nodes[node.0].place_of(predicate)?;
        self.comments(node)?.property(at)
    }
}

impl NodeComments {
    fn above_of(comments: Option<&Self>) -> &[Comment] {
        comments.map_or(&[], Self::above)
    }
}

impl PropertyComments {
    /// Add those of the property and its only value.
    fn add_to(&self, value: &mut ValueComments) {
        value.above.extend_from_slice(self.above());
        value.line.extend_from_slice(self.line());
        if let Some(own) = self.value(0) {
            value.above.extend_from_slice(own.above());
            value.line.extend_from_slice(own.line());
        }
    }
}

impl Node {
    fn place_of(&self, predicate: &str) -> Option<usize> {
        let mut properties = self.properties.iter();
        properties.position(|property| property.predicate.as_str() == predicate)
    }
}
