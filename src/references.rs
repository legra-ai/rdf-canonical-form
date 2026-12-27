//! Finds the top-level subject under which each blank node is written.

mod climb;
mod cut;
#[cfg(test)]
mod tests;

use {
    crate::{
        DocumentOrder, OrderingError, Reference, References,
        boxed::Boxed,
        entry::{Entry, Item},
        labels::{Labelled, Labelling},
        row::{AncestorRow, ReferencePlace, ReferenceRow, Referrer},
        session::{Sorted, Sorting},
    },
    climb::{Counts, Table},
    rdf_structural_model::{BlankNodeId, Subject, Term},
    sort_governor::SorterHandle,
};

/// What the references among the blank nodes of a graph lead to.
pub(crate) enum Referrers {
    /// Every blank node has a place.
    Resolved(Box<Places>),
    /// A blank node that contains itself, which the order refuses.
    Cycle(Box<BlankNodeId<String>>),
}

/// Where the blank nodes are written.
pub(crate) struct Places {
    /// The top-level subject of every nested blank node, ordered by blank
    /// node. The others are top-level subjects themselves.
    pub(crate) tops: Sorted<AncestorRow>,
    /// The blank nodes that need a label, unless there are none.
    pub(crate) labelled: Option<Labelled>,
}

impl Referrers {
    /// Follow every reference up to its end.
    ///
    /// Each round replaces the ancestor of a node by the ancestor of that
    /// ancestor, so a chain of `n` nodes takes about `log2(n)` rounds, each
    /// of which sorts the rows twice. Each step is made on the heap, once for
    /// a document.
    pub(crate) async fn resolve(
        sorter: &SorterHandle,
        order: DocumentOrder,
        references: Sorted<ReferenceRow>,
    ) -> Result<Self, OrderingError> {
        let mut labelled = Labelling::open(sorter).await?;
        let table = Boxed::make(|| Self::parents(sorter, order, references, &mut labelled)).await?;
        let mut table = Boxed::make(|| table.climb(sorter)).await?;
        if table.counts.open > 0 {
            // Every row that is still open leads to a cycle, and its ancestor
            // is on that cycle. Each node of a cycle is the ancestor of one.
            if order == DocumentOrder::RdfToolkit {
                return Boxed::make(|| Self::first_on_cycle(table)).await;
            }
            table = Boxed::make(|| table.cut(sorter, &mut labelled)).await?;
            table = Boxed::make(|| table.climb(sorter)).await?;
        }
        let (tops, labelled) = Boxed::make(|| labelled.finish(sorter, table.rows)).await?;
        Ok(Self::Resolved(Box::new(Places { tops, labelled })))
    }

    async fn first_on_cycle(mut table: Table) -> Result<Self, OrderingError> {
        while let Some(row) = table.rows.next().await? {
            if let (false, Subject::BlankNode(node)) = (row.is_top, row.ancestor) {
                table.rows.close().await?;
                return Ok(Self::Cycle(Box::new(node)));
            }
        }
        unreachable!("an open row has a blank node as ancestor")
    }

    /// The parent of each node that can be nested. The others go to
    /// `labelled`.
    async fn parents(
        sorter: &SorterHandle,
        order: DocumentOrder,
        mut references: Sorted<ReferenceRow>,
        labelled: &mut Labelling,
    ) -> Result<Table, OrderingError> {
        let mut table = Sorting::open(sorter, "parents", false).await?;
        let mut counts = Counts::default();
        let mut next = references.next().await?;
        while let Some(ReferenceRow { node, place }) = next {
            let mut graphs = 0_u64;
            let mut only = None;
            let mut needs_label = false;
            let mut place = Some(place);
            while let Some(current) = place {
                let is_last = references.peek().await?.is_none_or(|it| it.node != node);
                match current {
                    ReferencePlace::Graph(_) => {
                        graphs += 1;
                        needs_label |= graphs > 1;
                    }
                    ReferencePlace::Object(referrer) if is_last && !needs_label => {
                        only = Some(referrer);
                    }
                    ReferencePlace::Object(referrer) if order == DocumentOrder::RdfToolkit => {
                        return Err(Self::shared(node, referrer, references).await?);
                    }
                    current => {
                        needs_label = true;
                        if let Some(subject) = current.subject() {
                            labelled.mentioned_under(subject).await?;
                        }
                    }
                }
                place = if is_last {
                    None
                } else {
                    references.next().await?.map(|row| row.place)
                };
            }
            if needs_label {
                labelled.add(node).await?;
            } else if let Some(referrer) = only {
                let row = AncestorRow {
                    node,
                    is_top: matches!(referrer.subject, Subject::Iri(_)),
                    parent: referrer.subject.clone(),
                    ancestor: referrer.subject,
                };
                counts.push(&mut table, row).await?;
            }
            next = references.next().await?;
        }
        let rows = table.finish().await?;
        Ok(Table { rows, counts })
    }

    async fn shared(
        node: BlankNodeId<String>,
        first: Referrer,
        mut others: Sorted<ReferenceRow>,
    ) -> Result<OrderingError, OrderingError> {
        let mut references = References::default();
        references.add(first.into_reference());
        while let Some(row) = others.next().await? {
            if row.node != node {
                break;
            }
            if let ReferencePlace::Object(referrer) = row.place {
                references.add(referrer.into_reference());
            }
        }
        others.close().await?;
        Ok(OrderingError::SharedBlankNode {
            node: Box::new(node),
            references,
        })
    }

    /// The error for a cycle through `node`, with the statements that refer
    /// to it.
    pub(crate) async fn cycle(
        node: Box<BlankNodeId<String>>,
        mut statements: Sorted<Entry>,
    ) -> Result<OrderingError, OrderingError> {
        let mut references = References::default();
        while let Some(entry) = statements.next().await? {
            let Item::Statement(triple) = entry.item else {
                continue;
            };
            let (subject, property, object) = triple.into_parts();
            if matches!(object, Term::BlankNode(object) if object == *node) {
                references.add(Reference::new(subject, property));
            }
        }
        Ok(OrderingError::BlankNodeCycle { node, references })
    }
}

impl Referrer {
    fn into_reference(self) -> Reference {
        Reference::new(self.subject, self.property)
    }
}
