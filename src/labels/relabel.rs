//! [`Relabelling`] — puts the labels in the statements.

use {
    super::{
        assign::{LabelRow, Labelled, Labels},
        mentions::{Mentions, NodeDigest, Renames},
    },
    crate::{
        OrderingError, OrderingLimits,
        row::{AncestorRow, Retained, StatementDigest, StatementKey},
        session::{Sorted, Sorting},
    },
    rdf_structural_model::{BlankNodeId, Triple},
    serde::{Deserialize, Serialize},
    sort_governor::SorterHandle,
};

/// A blank node in a statement or in another row, which `digest` identifies.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct MentionRow {
    node: NodeDigest,
    digest: StatementDigest,
}

/// The label for one mention.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct RenameRow {
    digest: StatementDigest,
    label: LabelRow,
}

/// A graph whose shared blank nodes have the labels that the document shows.
pub(crate) struct Relabelling {
    /// Ordered by [`StatementKey`].
    pub(crate) statements: Sorted<Triple>,
    /// The top-level subject of every nested blank node, ordered by node.
    pub(crate) tops: Sorted<AncestorRow>,
}

impl Relabelling {
    pub(crate) async fn apply(
        sorter: &SorterHandle,
        limits: OrderingLimits,
        mut statements: Sorted<Triple>,
        tops: Sorted<AncestorRow>,
        labelled: Labelled,
    ) -> Result<Self, OrderingError> {
        let mut labels = Labels::open(sorter, limits).await?;
        let mut done = Sorting::open(sorter, "labelled statements", true).await?;
        let mut waiting = Sorting::open(sorter, "statements to label", false).await?;
        let mut mentions = Sorting::open(sorter, "mentions", true).await?;
        while let Some(triple) = statements.next().await? {
            let digest = StatementDigest::of(&triple);
            // bounded: by the terms of one statement.
            let mut nodes = Vec::new();
            triple.each_node(&mut |node| nodes.push(NodeDigest::of(node)));
            if nodes.is_empty() {
                Self::statement(&mut done, triple).await?;
                continue;
            }
            labels.statement(&triple).await?;
            for node in nodes {
                let digest = digest.clone();
                let row = MentionRow { node, digest };
                let bytes = 2 * size_of::<MentionRow>();
                mentions.push(row.clone(), row, bytes).await?;
            }
            let bytes = size_of::<StatementDigest>() + triple.retained_bytes();
            waiting.push(digest, triple, bytes).await?;
        }
        let mut labels = labels.finish(labelled).await?;
        let mut again = Sorting::open(sorter, "labels for subjects", false).await?;
        let mut renames = Sorting::open(sorter, "labels for statements", false).await?;
        let mut mentions = mentions.finish().await?;
        while let Some(label) = labels.next().await? {
            while let Some(mention) = mentions.peek().await? {
                if mention.node > label.node {
                    break;
                }
                if mention.node == label.node {
                    let digest = mention.digest.clone();
                    let bytes =
                        size_of::<StatementDigest>() + size_of::<RenameRow>() + label.label.len();
                    let label = label.clone();
                    renames
                        .push(digest.clone(), RenameRow { digest, label }, bytes)
                        .await?;
                }
                mentions.next().await?;
            }
            let bytes = 2 * size_of::<LabelRow>() + label.label.len();
            again.push(label.node, label, bytes).await?;
        }
        mentions.close().await?;
        Self::rename(&mut done, waiting.finish().await?, renames.finish().await?).await?;
        Ok(Self {
            statements: done.finish().await?,
            tops: Self::rename_tops(sorter, tops, again.finish().await?).await?,
        })
    }

    async fn statement(
        done: &mut Sorting<StatementKey, Triple>,
        triple: Triple,
    ) -> Result<(), OrderingError> {
        let key = StatementKey::of(&triple);
        let bytes =
            size_of::<StatementKey>() + triple.subject().retained_bytes() + triple.retained_bytes();
        done.push(key, triple, bytes).await
    }

    /// Both sides are ordered by the digest of the statement.
    async fn rename(
        done: &mut Sorting<StatementKey, Triple>,
        mut waiting: Sorted<Triple>,
        mut rows: Sorted<RenameRow>,
    ) -> Result<(), OrderingError> {
        while let Some(triple) = waiting.next().await? {
            let digest = StatementDigest::of(&triple);
            let mut renames = Renames::new();
            while rows.peek().await?.is_some_and(|row| row.digest == digest) {
                if let Some(row) = rows.next().await? {
                    renames.insert(row.label.node, Labels::node(row.label.label));
                }
            }
            Self::statement(done, triple.rename(&renames)).await?;
        }
        Ok(())
    }

    /// Give the top-level subjects that have a label their new name.
    async fn rename_tops(
        sorter: &SorterHandle,
        mut tops: Sorted<AncestorRow>,
        mut labels: Sorted<LabelRow>,
    ) -> Result<Sorted<AncestorRow>, OrderingError> {
        let mut by_top = Sorting::open(sorter, "nodes by subject", false).await?;
        let mut done = Sorting::open(sorter, "nodes of subjects", false).await?;
        while let Some(row) = tops.next().await? {
            let mut top = None;
            row.ancestor
                .each_node(&mut |node| top = Some(NodeDigest::of(node)));
            match top {
                Some(top) => {
                    let bytes = size_of::<NodeDigest>() + row.retained_bytes();
                    by_top.push(top, row, bytes).await?;
                }
                None => Self::top(&mut done, row).await?,
            }
        }
        let mut by_top = by_top.finish().await?;
        while let Some(mut row) = by_top.next().await? {
            let mut top = None;
            row.ancestor
                .each_node(&mut |node| top = Some(NodeDigest::of(node)));
            while labels.peek().await?.is_some_and(|it| Some(it.node) < top) {
                labels.next().await?;
            }
            if let Some(label) = labels.peek().await?.filter(|it| Some(it.node) == top) {
                let node = Labels::node(label.label.clone());
                row.ancestor = rdf_structural_model::Subject::BlankNode(node);
            }
            Self::top(&mut done, row).await?;
        }
        labels.close().await?;
        done.finish().await
    }

    async fn top(
        done: &mut Sorting<BlankNodeId<String>, AncestorRow>,
        row: AncestorRow,
    ) -> Result<(), OrderingError> {
        let bytes = row.node.retained_bytes() + row.retained_bytes();
        done.push(row.node.clone(), row, bytes).await
    }
}
