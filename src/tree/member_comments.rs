//! The comments in a collection, by member.

use {
    super::{
        comments::{NodeComments, PropertyComments},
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
pub struct CollectionComments<'a> {
    // bounded: both by the byte limit of the top-level subject.
    members: Vec<MemberComments<'a>>,
    end: Vec<&'a Comment>,
}

/// The comments of one member of a collection.
#[derive(Debug, Default)]
pub struct MemberComments<'a> {
    // bounded: both by the byte limit of the top-level subject.
    above: Vec<&'a Comment>,
    line: Vec<&'a Comment>,
}

impl<'a> CollectionComments<'a> {
    /// Those of the member at this place in [`SubjectTree::collection`].
    #[must_use]
    pub fn member(&self, at: usize) -> Option<&MemberComments<'a>> {
        self.members.get(at)
    }

    /// Below the last member.
    #[must_use]
    pub fn end(&self) -> &[&'a Comment] {
        &self.end
    }
}

impl<'a> MemberComments<'a> {
    /// Above the member.
    #[must_use]
    pub fn above(&self) -> &[&'a Comment] {
        &self.above
    }

    /// At the end of the line of the member.
    #[must_use]
    pub fn line(&self) -> &[&'a Comment] {
        &self.line
    }

    /// Add those of a property of a cell and its only value.
    fn add(&mut self, property: &'a PropertyComments) {
        self.above.extend(property.above());
        self.line.extend(property.line());
        if let Some(value) = property.value(0) {
            self.above.extend(value.above());
            self.line.extend(value.line());
        }
    }
}

impl SubjectTree {
    /// The comments inside the collection that starts at `node`, if there
    /// are any. What stands above the first cell is not one of them: that is
    /// with the [comments](Self::comments) of `node`.
    #[must_use]
    pub fn collection_comments(&self, node: NodeId) -> Option<CollectionComments<'_>> {
        if !self.has_comments() {
            return None;
        }
        let mut found = CollectionComments::default();
        // Between two members is above the second.
        let mut between = Vec::new();
        let mut next = Some(node);
        while let Some(cell) = next {
            let comments = self.comments(cell);
            let mut member = MemberComments {
                above: std::mem::take(&mut between),
                line: Vec::new(),
            };
            if cell != node {
                member
                    .above
                    .extend(comments.map_or(&[][..], NodeComments::above));
            }
            if let Some(first) = self.of_property(cell, RDF_FIRST) {
                member.add(first);
            }
            if let Some(rest) = self.of_property(cell, RDF_REST) {
                let mut all = MemberComments::default();
                all.add(rest);
                between.append(&mut all.above);
                between.append(&mut all.line);
            }
            between.extend(comments.map_or(&[][..], NodeComments::end));
            found.members.push(member);
            next = self.nodes[cell.0].rest();
        }
        found.end = between;
        let is_empty = |it: &MemberComments<'_>| it.above.is_empty() && it.line.is_empty();
        let has_any = !found.end.is_empty() || !found.members.iter().all(is_empty);
        has_any.then_some(found)
    }

    fn of_property(&self, node: NodeId, predicate: &str) -> Option<&PropertyComments> {
        let at = self.nodes[node.0].place_of(predicate)?;
        self.comments(node)?.property(at)
    }
}

impl Node {
    fn place_of(&self, predicate: &str) -> Option<usize> {
        let mut properties = self.properties.iter();
        properties.position(|property| property.predicate.as_str() == predicate)
    }
}
