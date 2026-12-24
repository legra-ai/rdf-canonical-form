//! [`OrderedGraph`] — the subjects of a graph in document order.

use {
    crate::{
        Budget, Comment, DocumentOrder, OrderingError, OrderingLimits, SubjectTree,
        entry::Group,
        key::SortKey,
        row::{PlacedRow, Retained},
        session::{Sorted, Sorting},
    },
    iri_rfc3987::Iri,
    rdf_structural_model::Subject,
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
    // bounded: by the byte limit of one subject.
    stray: Vec<Comment>,
    stray_bytes: usize,
}

/// The top-level blank nodes, which are ordered by their content.
enum Unnamed {
    Collecting(Sorting<SortKey, Group>),
    Sorted(Sorted<Group>),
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
            stray: Vec::new(),
            stray_bytes: 0,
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
            let Some(group) = Self::next_group(placed, self.limits).await? else {
                self.placed = None;
                self.sort_unnamed().await?;
                break;
            };
            if group.triples.is_empty() {
                self.keep_stray(group)?;
                continue;
            }
            if matches!(group.top, Subject::Iri(_)) {
                return SubjectTree::new(group, self.order, self.limits).map(Some);
            }
            let key = SubjectTree::content_key(group.clone(), self.order, self.limits)?;
            let bytes = key.retained_bytes() + group.retained_bytes();
            if let Unnamed::Collecting(unnamed) = &mut self.unnamed {
                unnamed.push(key, group, bytes).await?;
            }
        }
        let Unnamed::Sorted(sorted) = &mut self.unnamed else {
            return Ok(None);
        };
        let Some(group) = sorted.next().await? else {
            self.unnamed = Unnamed::Done;
            return Ok(None);
        };
        SubjectTree::new(group, self.order, self.limits).map(Some)
    }

    /// The comments on subjects that the graph says nothing about, in the
    /// order of the source. All of them are known after the last subject.
    #[must_use]
    pub fn take_stray_comments(&mut self) -> Vec<Comment> {
        let mut stray = std::mem::take(&mut self.stray);
        self.stray_bytes = 0;
        stray.sort_by_key(|comment| comment.position().byte_offset());
        stray
    }

    fn keep_stray(&mut self, group: Group) -> Result<(), OrderingError> {
        self.stray_bytes += group.retained_bytes();
        if self.stray_bytes > self.limits.subject_bytes {
            return Err(Self::too_large(group.top, self.limits));
        }
        let comments = group.comments.into_iter().map(|it| it.comment);
        self.stray.extend(comments);
        Ok(())
    }

    fn too_large(subject: Subject, limits: OrderingLimits) -> OrderingError {
        OrderingError::Budget(Budget::SubjectBytes {
            subject: Box::new(subject),
            limit: limits.subject_bytes,
        })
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

    /// The entries of the next top-level subject.
    async fn next_group(
        placed: &mut Sorted<PlacedRow>,
        limits: OrderingLimits,
    ) -> Result<Option<Group>, OrderingError> {
        let Some(first) = placed.next().await? else {
            return Ok(None);
        };
        let mut group = Group::new(first.top().clone());
        let mut bytes = 0;
        let mut row = Some(first);
        while let Some(current) = row {
            bytes += current.retained_bytes();
            if bytes > limits.subject_bytes {
                return Err(Self::too_large(group.top, limits));
            }
            group.add(current.into_entry());
            row = match placed.peek().await? {
                Some(next) if *next.top() == group.top => placed.next().await?,
                _ => None,
            };
        }
        Ok(Some(group))
    }

    async fn sort_unnamed(&mut self) -> Result<(), OrderingError> {
        let unnamed = std::mem::replace(&mut self.unnamed, Unnamed::Done);
        if let Unnamed::Collecting(unnamed) = unnamed {
            self.unnamed = Unnamed::Sorted(unnamed.finish().await?);
        }
        Ok(())
    }
}
