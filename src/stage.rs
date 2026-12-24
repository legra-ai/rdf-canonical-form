//! [`OrderingStage`] — takes statements in any order.

use {
    crate::{
        Budget, OrderedGraph, OrderingError, OrderingLimits, UnorderedTerm,
        key::SortKey,
        references::Referrers,
        row::{
            AncestorRow, PlacedKey, PlacedRow, ReferenceRow, Retained, StatementDigest,
            StatementKey, Tier,
        },
        session::{Sorted, Sorting},
        vocabulary::{OWL_ONTOLOGY, RDF_TYPE},
    },
    iri_rfc3987::Iri,
    rdf_structural_model::{LiteralFacets, Subject, Term, Triple},
    sort_governor::SorterHandle,
    std::collections::BTreeMap,
};

/// Takes the statements of one graph in any order, repeated ones included,
/// and returns them as an [`OrderedGraph`].
pub struct OrderingStage {
    sorter: SorterHandle,
    limits: OrderingLimits,
    statements: Sorting<StatementKey, Triple>,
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
    pub async fn open(sorter: SorterHandle, limits: OrderingLimits) -> Result<Self, OrderingError> {
        Ok(Self {
            statements: Sorting::open(&sorter, "statements", true).await?,
            references: Sorting::open(&sorter, "references", true).await?,
            headers: Headers::new(limits.subject_bytes),
            sorter,
            limits,
        })
    }

    /// Add a statement. Its blank nodes are the same as those of earlier
    /// statements with the same scope and label.
    ///
    /// # Errors
    ///
    /// [`OrderingError::UnorderedTerm`] for a triple term or a literal with a
    /// base direction, and the errors of the sorts. The stage cannot go on
    /// after an error.
    pub async fn insert(&mut self, triple: Triple) -> Result<(), OrderingError> {
        match triple.object() {
            Term::Triple(_) => {
                return Err(Self::unordered(triple, UnorderedTerm::TripleTerm));
            }
            Term::Literal(literal)
                if matches!(
                    literal.metadata().facets(),
                    LiteralFacets::Directional { .. }
                ) =>
            {
                let term = UnorderedTerm::DirectionalLiteral;
                return Err(Self::unordered(triple, term));
            }
            Term::BlankNode(node) => {
                let row = ReferenceRow {
                    node: node.clone(),
                    subject: triple.subject().clone(),
                    property: triple.predicate().clone(),
                };
                let bytes = 2 * triple.retained_bytes();
                self.references.push(row.clone(), row, bytes).await?;
            }
            Term::Iri(kind) => self.headers.observe(&triple, kind)?,
            Term::Literal(_) => {}
            Term::Extension(never) => match *never {},
        }
        let key = StatementKey::of(&triple);
        let bytes =
            size_of::<StatementKey>() + triple.subject().retained_bytes() + triple.retained_bytes();
        self.statements.push(key, triple, bytes).await
    }

    /// Find the order of all statements.
    ///
    /// # Errors
    ///
    /// [`OrderingError::SharedBlankNode`] and
    /// [`OrderingError::BlankNodeCycle`] when a blank node cannot be written
    /// inline, and the errors of the sorts.
    pub async fn finish(self) -> Result<OrderedGraph, OrderingError> {
        let referrers = Referrers::resolve(&self.sorter, self.references.finish().await?).await?;
        let mut statements = self.statements.finish().await?;
        let tops = match referrers {
            Referrers::Resolved(tops) => *tops,
            Referrers::Cycle(node) => {
                return Err(Referrers::cycle(node, statements).await?);
            }
        };
        let placed = Self::place(&self.sorter, &self.headers, &mut statements, tops).await?;
        OrderedGraph::open(self.sorter, self.limits, self.headers.into_first(), placed).await
    }

    /// Sort every statement under the top-level subject it belongs to.
    async fn place(
        sorter: &SorterHandle,
        headers: &Headers,
        statements: &mut Sorted<Triple>,
        mut tops: Sorted<AncestorRow>,
    ) -> Result<Sorted<PlacedRow>, OrderingError> {
        let mut placed = Sorting::open(sorter, "document order", false).await?;
        while let Some(triple) = statements.next().await? {
            let top = match triple.subject() {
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
            let digest = StatementDigest::of(&triple);
            let row = PlacedRow::new(top, triple);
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

/// The IRIs that the graph declares as ontologies.
struct Headers {
    // bounded: the retained bytes are capped by `limit`.
    iris: BTreeMap<SortKey, Iri<String>>,
    bytes: usize,
    limit: usize,
}

impl Headers {
    const fn new(limit: usize) -> Self {
        Self {
            iris: BTreeMap::new(),
            bytes: 0,
            limit,
        }
    }

    fn observe(&mut self, triple: &Triple, object: &Iri<String>) -> Result<(), OrderingError> {
        let Subject::Iri(iri) = triple.subject() else {
            return Ok(());
        };
        if triple.predicate().as_str() != RDF_TYPE || object.as_str() != OWL_ONTOLOGY {
            return Ok(());
        }
        let key = SortKey::of(iri.as_str());
        if self.iris.contains_key(&key) {
            return Ok(());
        }
        let bytes = key.retained_bytes() + size_of::<Iri<String>>() + iri.as_str().len();
        if bytes > self.limit - self.bytes {
            let limit = self.limit;
            return Err(OrderingError::Budget(Budget::HeaderBytes { limit }));
        }
        self.bytes += bytes;
        self.iris.insert(key, iri.clone());
        Ok(())
    }

    fn place(&self, top: &Subject) -> (Tier, SortKey) {
        match top {
            Subject::Iri(iri) => {
                let key = SortKey::of(iri.as_str());
                let tier = if self.iris.contains_key(&key) {
                    Tier::Ontology
                } else {
                    Tier::Iri
                };
                (tier, key)
            }
            Subject::BlankNode(node) => {
                let mut key = SortKey::of(node.scope().as_str());
                key.text(node.label());
                (Tier::BlankNode, key)
            }
            Subject::Extension(never) => match *never {},
        }
    }

    fn into_first(mut self) -> Option<Iri<String>> {
        self.iris.pop_first().map(|(_, iri)| iri)
    }
}
