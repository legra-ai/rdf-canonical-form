//! [`Relabelling`] — puts the labels in the statements.

use {
    super::{
        assign::{LabelRow, Labels},
        component::LabelledNodes,
        labelling::Labelled,
        mentions::{Mentions, NodeDigest, Renames},
    },
    crate::{
        OrderingError, OrderingLimits,
        entry::{Entry, Item},
        placing::Placing,
        row::{AncestorRow, Retained, StatementDigest, StatementKey},
        session::{Sorted, Sorting},
    },
    rdf_structural_model::BlankNodeId,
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

/// Statements that wait until the labels of their blank nodes are known.
pub(crate) struct Waiting {
    sorter: SorterHandle,
    labels: Labels,
    /// By digest.
    entries: Sorting<StatementDigest, Entry>,
    mentions: Sorting<MentionRow, MentionRow>,
}

impl Waiting {
    pub(crate) async fn open(
        sorter: &SorterHandle,
        limits: OrderingLimits,
        which: LabelledNodes,
    ) -> Result<Self, OrderingError> {
        Ok(Self {
            labels: Labels::open(sorter, limits, which).await?,
            entries: Sorting::open(sorter, "statements to label", true).await?,
            mentions: Sorting::open(sorter, "mentions", true).await?,
            sorter: sorter.clone(),
        })
    }

    pub(crate) async fn push(&mut self, entry: Entry) -> Result<(), OrderingError> {
        match &entry.item {
            Item::Statement(triple) => self.labels.statement(triple, &entry.graph, "").await?,
            Item::Graph | Item::GraphComment(..) => self.labels.graph(entry.subject()).await?,
            Item::Comment(_) => {}
        }
        let digest = entry.digest();
        // bounded: by the terms of one statement.
        let mut nodes = Vec::new();
        entry.each_node(&mut |node| nodes.push(NodeDigest::of(node)));
        for node in nodes {
            let digest = digest.clone();
            let row = MentionRow { node, digest };
            let bytes = 2 * size_of::<MentionRow>();
            self.mentions.push(row.clone(), row, bytes).await?;
        }
        let bytes = size_of::<StatementDigest>() + entry.retained_bytes();
        self.entries.push(digest, entry, bytes).await
    }

    /// Give `nodes` their labels, which come back too, in the order of the
    /// nodes.
    pub(crate) async fn finish(
        self,
        nodes: Sorted<BlankNodeId<String>>,
    ) -> Result<(Renaming, Sorted<LabelRow>), OrderingError> {
        let sorter = &self.sorter;
        let mut labels = self.labels.finish(nodes).await?;
        let mut again = Sorting::open(sorter, "labels for subjects", false).await?;
        let mut renames = Sorting::open(sorter, "labels for statements", false).await?;
        let mut mentions = self.mentions.finish().await?;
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
        let renaming = Renaming {
            entries: self.entries.finish().await?,
            renames: renames.finish().await?,
        };
        Ok((renaming, again.finish().await?))
    }
}

/// Puts the labels in the statements. Both sides are ordered by the digest of
/// the entry.
pub(crate) struct Renaming {
    entries: Sorted<Entry>,
    renames: Sorted<RenameRow>,
}

impl Renaming {
    pub(crate) async fn next(&mut self) -> Result<Option<Entry>, OrderingError> {
        let Some(entry) = self.entries.next().await? else {
            return Ok(None);
        };
        let digest = entry.digest();
        // bounded: by the terms of one statement.
        let mut renames = Renames::new();
        let rows = &mut self.renames;
        while rows.peek().await?.is_some_and(|row| row.digest == digest) {
            if let Some(row) = rows.next().await? {
                renames.insert(row.label.node, Labels::node(row.label.label));
            }
        }
        Ok(Some(entry.rename(&renames)))
    }
}

/// Labels the shared blank nodes, and gives every statement its place.
pub(crate) struct Relabelling<'a> {
    sorter: &'a SorterHandle,
    /// The statements that are connected to a label.
    waiting: Waiting,
    /// The rows of the nested subjects of these statements.
    tops: Sorting<BlankNodeId<String>, AncestorRow>,
}

impl<'a> Relabelling<'a> {
    /// Put the labels in `statements` and send everything to `placing`. Both
    /// `statements` and `tops` are ordered by blank subject.
    pub(crate) async fn apply(
        sorter: &'a SorterHandle,
        limits: OrderingLimits,
        mut statements: Sorted<Entry>,
        mut tops: Sorted<AncestorRow>,
        labelled: Labelled,
        placing: &mut Placing<'_>,
    ) -> Result<(), OrderingError> {
        let Labelled { nodes, connected } = labelled;
        let mut this = Self {
            waiting: Waiting::open(sorter, limits, LabelledNodes::Shared).await?,
            tops: Sorting::open(sorter, "nodes near labels", true).await?,
            sorter,
        };
        while let Some(entry) = statements.next().await? {
            let row = AncestorRow::find(&mut tops, entry.subject()).await?;
            let top = row.map_or(entry.subject(), |row| &row.ancestor);
            // What is not connected to a label is placed as it is.
            let mut is_connected = connected.may_have(top);
            entry.each_node(&mut |node| is_connected |= connected.may_have_node(node));
            if is_connected {
                this.wait(entry, row).await?;
            } else {
                let top = row.map(|row| row.ancestor.clone());
                placing.push(top, entry).await?;
            }
        }
        tops.close().await?;
        this.finish(nodes, placing).await
    }

    /// Keep an entry until the labels are known.
    async fn wait(&mut self, entry: Entry, row: Option<&AncestorRow>) -> Result<(), OrderingError> {
        if let Some(row) = row {
            Self::top(&mut self.tops, row.clone()).await?;
        }
        self.waiting.push(entry).await
    }

    async fn finish(
        self,
        nodes: Sorted<BlankNodeId<String>>,
        placing: &mut Placing<'_>,
    ) -> Result<(), OrderingError> {
        let sorter = self.sorter;
        let (mut renaming, labels) = self.waiting.finish(nodes).await?;
        let mut done = Sorting::open(sorter, "labelled statements", true).await?;
        while let Some(entry) = renaming.next().await? {
            let key = StatementKey::of(&entry);
            let bytes = StatementKey::bytes(&entry) + entry.retained_bytes();
            done.push(key, entry, bytes).await?;
        }
        let tops = self.tops.finish().await?;
        let tops = Self::rename_tops(sorter, tops, labels).await?;
        placing.merge(done.finish().await?, tops).await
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
