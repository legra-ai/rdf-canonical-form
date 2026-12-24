//! [`OrderedGraph`] — the subjects of a graph in document order.

use {
    crate::{
        Budget, DocumentOrder, OrderingError, OrderingLimits, SubjectTree,
        key::SortKey,
        row::{PlacedRow, Retained},
        session::{Sorted, Sorting},
    },
    iri_rfc3987::Iri,
    rdf_structural_model::{Subject, Triple},
    sort_governor::SorterHandle,
};

/// The statements of one graph, as a stream of top-level subjects in
/// document order: the ontology headers, the other IRIs, and then the blank
/// nodes that are not nested.
///
/// One subject at a time is in memory. Reading them all removes the files of
/// the sorts; [`Self::close`] does so earlier.
pub struct OrderedGraph {
    order: DocumentOrder,
    limits: OrderingLimits,
    ontology: Option<Iri<String>>,
    placed: Option<Sorted<PlacedRow>>,
    unnamed: Unnamed,
}

/// The top-level blank nodes, which are ordered by their content.
enum Unnamed {
    Collecting(Sorting<SortKey, Vec<Triple>>),
    Sorted(Sorted<Vec<Triple>>),
    Done,
}

impl OrderedGraph {
    pub(crate) async fn open(
        sorter: SorterHandle,
        order: DocumentOrder,
        limits: OrderingLimits,
        ontology: Option<Iri<String>>,
        placed: Sorted<PlacedRow>,
    ) -> Result<Self, OrderingError> {
        let unnamed = Sorting::open(&sorter, "top-level blank nodes", false).await?;
        Ok(Self {
            order,
            limits,
            ontology,
            placed: Some(placed),
            unnamed: Unnamed::Collecting(unnamed),
        })
    }

    /// The first ontology of the graph, in document order.
    #[must_use]
    pub const fn ontology(&self) -> Option<&Iri<String>> {
        self.ontology.as_ref()
    }

    /// The next top-level subject, with everything nested in it, or `None`
    /// at the end.
    ///
    /// # Errors
    ///
    /// [`OrderingError::IndistinctValues`] when the order does not tell two
    /// values apart, [`OrderingError::Budget`], and the errors of the sorts.
    pub async fn next_subject(&mut self) -> Result<Option<SubjectTree>, OrderingError> {
        while let Some(placed) = &mut self.placed {
            let Some((top, triples)) = Self::next_group(placed, self.limits).await? else {
                self.placed = None;
                self.sort_unnamed().await?;
                break;
            };
            if matches!(top, Subject::Iri(_)) {
                return SubjectTree::new(top, triples, self.order, self.limits).map(Some);
            }
            let key = SubjectTree::content_key(&top, triples.clone(), self.order, self.limits)?;
            let bytes =
                key.retained_bytes() + triples.iter().map(Retained::retained_bytes).sum::<usize>();
            // The top-level subject comes first in its group.
            if let Unnamed::Collecting(unnamed) = &mut self.unnamed {
                unnamed.push(key, triples, bytes).await?;
            }
        }
        let Unnamed::Sorted(sorted) = &mut self.unnamed else {
            return Ok(None);
        };
        let Some(triples) = sorted.next().await? else {
            self.unnamed = Unnamed::Done;
            return Ok(None);
        };
        let top = triples[0].subject().clone();
        SubjectTree::new(top, triples, self.order, self.limits).map(Some)
    }

    /// Drop the remaining subjects and wait until their files are removed.
    ///
    /// # Errors
    ///
    /// [`OrderingError::Sort`] when a file cannot be removed.
    pub async fn close(mut self) -> Result<(), OrderingError> {
        if let Some(placed) = self.placed.take() {
            placed.close().await?;
        }
        if let Unnamed::Sorted(sorted) = self.unnamed {
            sorted.close().await?;
        }
        Ok(())
    }

    /// The statements of the next top-level subject, its own first.
    async fn next_group(
        placed: &mut Sorted<PlacedRow>,
        limits: OrderingLimits,
    ) -> Result<Option<(Subject, Vec<Triple>)>, OrderingError> {
        let Some(first) = placed.next().await? else {
            return Ok(None);
        };
        let top = first.top().clone();
        let mut bytes = 0;
        let mut own = Vec::new();
        // bounded: both lists by the byte limit of one subject.
        let mut nested = Vec::new();
        let mut row = Some(first);
        while let Some(current) = row {
            bytes += current.retained_bytes();
            if bytes > limits.subject_bytes {
                return Err(OrderingError::Budget(Budget::SubjectBytes {
                    subject: Box::new(top),
                    limit: limits.subject_bytes,
                }));
            }
            let triple = current.into_triple();
            if *triple.subject() == top {
                own.push(triple);
            } else {
                nested.push(triple);
            }
            row = match placed.peek().await? {
                Some(next) if *next.top() == top => placed.next().await?,
                _ => None,
            };
        }
        own.append(&mut nested);
        Ok(Some((top, own)))
    }

    async fn sort_unnamed(&mut self) -> Result<(), OrderingError> {
        let unnamed = std::mem::replace(&mut self.unnamed, Unnamed::Done);
        if let Unnamed::Collecting(unnamed) = unnamed {
            self.unnamed = Unnamed::Sorted(unnamed.finish().await?);
        }
        Ok(())
    }
}
