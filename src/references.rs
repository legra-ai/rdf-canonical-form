//! Finds the top-level subject under which each blank node is written.

use {
    crate::{
        OrderingError, Reference, References,
        row::{AncestorRow, ReferenceRow, Retained},
        session::{Sorted, Sorting},
    },
    rdf_structural_model::{BlankNodeId, Subject, Term, Triple},
    sort_governor::SorterHandle,
};

/// What the references among the blank nodes of a graph lead to.
pub(crate) enum Referrers {
    /// The top-level subject of every blank node that something refers to,
    /// ordered by blank node. The others are top-level subjects themselves.
    Resolved(Box<Sorted<AncestorRow>>),
    /// A blank node that contains itself.
    Cycle(Box<BlankNodeId<String>>),
}

impl Referrers {
    /// Follow every reference up to its end.
    ///
    /// Each round replaces the ancestor of a node by the ancestor of that
    /// ancestor, so a chain of `n` nodes takes about `log2(n)` rounds, each
    /// of which sorts the rows twice.
    pub(crate) async fn resolve(
        sorter: &SorterHandle,
        references: Sorted<ReferenceRow>,
    ) -> Result<Self, OrderingError> {
        let (mut table, mut counts) = Self::parents(sorter, references).await?;
        // Following n references without an end means that some node came up
        // twice: after this many rounds, more than n have been followed.
        let rounds = counts.rows.bit_width();
        for _ in 0..rounds {
            if counts.open == 0 {
                break;
            }
            (table, counts) = Self::climb(sorter, table).await?;
        }
        if counts.open == 0 {
            return Ok(Self::Resolved(Box::new(table)));
        }
        while let Some(row) = table.next().await? {
            if let (false, Subject::BlankNode(node)) = (row.is_top, row.ancestor) {
                table.close().await?;
                return Ok(Self::Cycle(Box::new(node)));
            }
        }
        unreachable!("an open row has a blank node as ancestor")
    }

    /// The parent of each node. A node with two is an error.
    async fn parents(
        sorter: &SorterHandle,
        mut references: Sorted<ReferenceRow>,
    ) -> Result<(Sorted<AncestorRow>, Counts), OrderingError> {
        let mut table = Sorting::open(sorter, "parents", false).await?;
        let mut counts = Counts::default();
        while let Some(row) = references.next().await? {
            if references
                .peek()
                .await?
                .is_some_and(|it| it.node == row.node)
            {
                return Err(Self::shared(row, references).await?);
            }
            let is_top = matches!(row.subject, Subject::Iri(_));
            let row = AncestorRow {
                node: row.node,
                ancestor: row.subject,
                is_top,
            };
            counts.push(&mut table, row).await?;
        }
        Ok((table.finish().await?, counts))
    }

    /// One round: look every open ancestor up in the table itself.
    async fn climb(
        sorter: &SorterHandle,
        mut table: Sorted<AncestorRow>,
    ) -> Result<(Sorted<AncestorRow>, Counts), OrderingError> {
        let mut next = Sorting::open(sorter, "ancestors", false).await?;
        let mut open = Sorting::open(sorter, "open references", false).await?;
        let mut lookup = Sorting::open(sorter, "lookup", false).await?;
        let mut counts = Counts::default();
        while let Some(row) = table.next().await? {
            let bytes = row.retained_bytes() + row.node.retained_bytes();
            lookup.push(row.node.clone(), row.clone(), bytes).await?;
            match &row.ancestor {
                Subject::BlankNode(ancestor) if !row.is_top => {
                    let bytes = row.retained_bytes() + ancestor.retained_bytes();
                    open.push(ancestor.clone(), row, bytes).await?;
                }
                _ => counts.push(&mut next, row).await?,
            }
        }
        let mut open = open.finish().await?;
        let mut lookup = lookup.finish().await?;
        while let Some(row) = open.next().await? {
            let Subject::BlankNode(ancestor) = &row.ancestor else {
                unreachable!("only open rows are looked up");
            };
            while lookup
                .peek()
                .await?
                .is_some_and(|found| found.node < *ancestor)
            {
                lookup.next().await?;
            }
            let found = lookup.peek().await?.filter(|found| found.node == *ancestor);
            let row = match found {
                Some(found) => AncestorRow {
                    node: row.node,
                    ancestor: found.ancestor.clone(),
                    is_top: found.is_top,
                },
                // Nothing refers to the ancestor.
                None => AncestorRow {
                    is_top: true,
                    ..row
                },
            };
            counts.push(&mut next, row).await?;
        }
        lookup.close().await?;
        Ok((next.finish().await?, counts))
    }

    async fn shared(
        first: ReferenceRow,
        mut others: Sorted<ReferenceRow>,
    ) -> Result<OrderingError, OrderingError> {
        let node = first.node.clone();
        let mut references = References::default();
        references.add(first.into_reference());
        while let Some(row) = others.next().await? {
            if row.node != node {
                break;
            }
            references.add(row.into_reference());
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
        mut statements: Sorted<Triple>,
    ) -> Result<OrderingError, OrderingError> {
        let mut references = References::default();
        while let Some(triple) = statements.next().await? {
            let (subject, property, object) = triple.into_parts();
            if matches!(object, Term::BlankNode(object) if object == *node) {
                references.add(Reference::new(subject, property));
            }
        }
        Ok(OrderingError::BlankNodeCycle { node, references })
    }
}

/// The rows of a table, and those whose ancestor is not known to be the end.
#[derive(Default)]
struct Counts {
    rows: u64,
    open: u64,
}

impl Counts {
    async fn push(
        &mut self,
        table: &mut Sorting<BlankNodeId<String>, AncestorRow>,
        row: AncestorRow,
    ) -> Result<(), OrderingError> {
        self.rows += 1;
        self.open += u64::from(!row.is_top);
        let bytes = row.retained_bytes() + row.node.retained_bytes();
        table.push(row.node.clone(), row, bytes).await
    }
}

impl ReferenceRow {
    fn into_reference(self) -> Reference {
        Reference::new(self.subject, self.property)
    }
}

impl Retained for AncestorRow {
    fn retained_bytes(&self) -> usize {
        self.node.retained_bytes() + self.ancestor.retained_bytes()
    }
}
