//! [`OrderingStage`] — takes statements in any order.

use {
    crate::{
        Budget, Comment, CommentPlace, DocumentOrder, OrderedGraph, OrderingError, OrderingLimits,
        UnorderedTerm,
        comment::PlacedComment,
        entry::Entry,
        headers::Headers,
        labels::{LabelScope, Mentions, Relabelling},
        references::Referrers,
        row::{AncestorRow, PlacedKey, PlacedRow, ReferenceRow, Referrer, Retained, StatementKey},
        session::{Sorted, Sorting},
    },
    rdf_structural_model::{
        BlankNodeId, MAX_TRIPLE_TERM_DEPTH, NestingDepth, Subject, Term, Triple,
    },
    sort_governor::SorterHandle,
};

/// Takes the statements of one graph in any order, repeated ones included,
/// and returns them as an [`OrderedGraph`].
pub struct OrderingStage {
    sorter: SorterHandle,
    order: DocumentOrder,
    limits: OrderingLimits,
    statements: Sorting<StatementKey, Entry>,
    references: Sorting<ReferenceRow, ReferenceRow>,
    headers: Headers,
}

impl OrderingStage {
    /// Open a stage whose sorts are admitted, budgeted and spilled by
    /// `sorter`.
    ///
    /// # Errors
    ///
    /// [`OrderingError::Sort`] when the sorter has stopped.
    pub async fn open(
        sorter: SorterHandle,
        order: DocumentOrder,
        limits: OrderingLimits,
    ) -> Result<Self, OrderingError> {
        Ok(Self {
            statements: Sorting::open(&sorter, "statements", true).await?,
            references: Sorting::open(&sorter, "references", true).await?,
            headers: Headers::new(order, limits.subject_bytes),
            sorter,
            order,
            limits,
        })
    }

    /// Add a statement. Its blank nodes are the same as those of earlier
    /// statements with the same scope and label.
    ///
    /// # Errors
    ///
    /// In the order of rdf-toolkit, [`OrderingError::UnorderedTerm`] for a
    /// triple term or a literal with a base direction. In form 1,
    /// [`OrderingError::ReservedScope`] for a blank node whose scope this
    /// crate uses itself, and [`Budget::TripleDepth`]. And the errors of the sorts. The stage cannot go on
    /// after an error.
    pub async fn insert(&mut self, triple: Triple) -> Result<(), OrderingError> {
        match self.order {
            DocumentOrder::RdfToolkit => {
                if let Some(term) = UnorderedTerm::of(triple.object()) {
                    return Err(Self::unordered(triple, term));
                }
            }
            DocumentOrder::Form1 => {
                Self::check_depth(&triple)?;
                Self::check_scopes(&triple)?;
            }
        }
        match triple.object() {
            Term::BlankNode(node) => {
                let referrer = Some(Referrer {
                    subject: triple.subject().clone(),
                    property: triple.predicate().clone(),
                });
                self.reference(node.clone(), referrer).await?;
            }
            Term::Triple(nested) => {
                // bounded: by the terms of one statement.
                let mut nodes = Vec::new();
                nested.each_node(&mut |node| nodes.push(node.clone()));
                for node in nodes {
                    self.reference(node, None).await?;
                }
            }
            Term::Iri(kind) => self.headers.observe(&triple, kind)?,
            Term::Literal(_) => {}
            Term::Extension(never) => match *never {},
        }
        self.push(Entry::Statement(triple)).await
    }

    /// Add a comment, which the [`SubjectTree`](crate::SubjectTree) returns
    /// at the same `place`. It makes no difference to the order of the
    /// statements or to the labels of the blank nodes. No two comments of one
    /// graph may start at the same position.
    ///
    /// # Errors
    ///
    /// [`OrderingError::ReservedScope`] and [`Budget::TripleDepth`] for the
    /// terms of the place, and the errors of the sorts.
    pub async fn comment(
        &mut self,
        place: CommentPlace,
        comment: Comment,
    ) -> Result<(), OrderingError> {
        if let CommentPlace::Value(triple) | CommentPlace::ValueLine(triple) = &place {
            Self::check_depth(triple)?;
        }
        Self::check_scopes(&place)?;
        let comment = Box::new(PlacedComment { place, comment });
        self.push(Entry::Comment(comment)).await
    }

    async fn push(&mut self, entry: Entry) -> Result<(), OrderingError> {
        let key = StatementKey::of(&entry);
        let bytes = StatementKey::bytes(&entry) + entry.retained_bytes();
        self.statements.push(key, entry, bytes).await
    }

    async fn reference(
        &mut self,
        node: BlankNodeId<String>,
        referrer: Option<Referrer>,
    ) -> Result<(), OrderingError> {
        let row = ReferenceRow { node, referrer };
        let bytes = 2 * row.retained_bytes();
        self.references.push(row.clone(), row, bytes).await
    }

    /// Triple terms are visited recursively from here on.
    fn check_depth(triple: &Triple) -> Result<(), OrderingError> {
        let mut depth = NestingDepth::ROOT;
        let mut object = triple.object();
        while let Term::Triple(nested) = object {
            let limit = MAX_TRIPLE_TERM_DEPTH.get();
            depth = depth
                .descend()
                .map_err(|_| OrderingError::Budget(Budget::TripleDepth { limit }))?;
            object = nested.object();
        }
        Ok(())
    }

    fn check_scopes(mentions: &impl Mentions) -> Result<(), OrderingError> {
        let mut reserved = None;
        mentions.each_node(&mut |node| {
            if LabelScope::has(node) {
                reserved = Some(node);
            }
        });
        match reserved {
            Some(node) => Err(OrderingError::ReservedScope {
                node: Box::new(node.clone()),
            }),
            None => Ok(()),
        }
    }

    /// Find the order of all statements.
    ///
    /// # Errors
    ///
    /// In the order of rdf-toolkit, [`OrderingError::SharedBlankNode`] and
    /// [`OrderingError::BlankNodeCycle`] when a blank node cannot be written
    /// inline. In form 1, [`OrderingError::Budget`] when the labels of the
    /// blank nodes take too much memory or work. And the errors of the sorts.
    pub async fn finish(self) -> Result<OrderedGraph, OrderingError> {
        let references = self.references.finish().await?;
        let referrers = Referrers::resolve(&self.sorter, self.order, references).await?;
        let mut statements = self.statements.finish().await?;
        let found = match referrers {
            Referrers::Resolved(found) => *found,
            Referrers::Cycle(node) => {
                return Err(Referrers::cycle(node, statements).await?);
            }
        };
        let mut tops = found.tops;
        if let Some(labelled) = found.labelled {
            let relabelled =
                Relabelling::apply(&self.sorter, self.limits, statements, tops, labelled).await?;
            statements = relabelled.statements;
            tops = relabelled.tops;
        }
        let placed = Self::place(&self.sorter, &self.headers, &mut statements, tops).await?;
        let ontology = self.headers.into_first();
        OrderedGraph::open(self.sorter, self.order, self.limits, ontology, placed).await
    }

    /// Sort every statement under the top-level subject it belongs to.
    async fn place(
        sorter: &SorterHandle,
        headers: &Headers,
        statements: &mut Sorted<Entry>,
        mut tops: Sorted<AncestorRow>,
    ) -> Result<Sorted<PlacedRow>, OrderingError> {
        let mut placed = Sorting::open(sorter, "document order", false).await?;
        while let Some(entry) = statements.next().await? {
            let top = match entry.subject() {
                Subject::BlankNode(node) => {
                    // Both sides are ordered by blank node.
                    while tops.peek().await?.is_some_and(|row| row.node < *node) {
                        tops.next().await?;
                    }
                    tops.peek()
                        .await?
                        .filter(|row| row.node == *node)
                        .map(|row| row.ancestor.clone())
                }
                _ => None,
            };
            let digest = entry.digest();
            let row = PlacedRow::new(top, entry);
            let (tier, top) = headers.place(row.top());
            let key = PlacedKey { tier, top, digest };
            let bytes = size_of::<PlacedKey>() + key.top.retained_bytes() + row.retained_bytes();
            placed.push(key, row, bytes).await?;
        }
        tops.close().await?;
        placed.finish().await
    }

    fn unordered(triple: Triple, term: UnorderedTerm) -> OrderingError {
        let (subject, property, _) = triple.into_parts();
        OrderingError::UnorderedTerm {
            subject: Box::new(subject),
            property: Box::new(property),
            term,
        }
    }
}
