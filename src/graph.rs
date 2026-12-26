//! [`OrderedGraph`] — the subjects of a graph in document order.

use {
    crate::{
        Budget, Comment, DocumentOrder, GraphPlace, OrderingError, OrderingLimits, SubjectTree,
        entry::{Group, InGraph, Item},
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
/// nodes that are not nested. The named graphs of a dataset follow the default
/// graph, one by one: those named by an IRI, and then those named by a blank
/// node.
///
/// One subject at a time is in memory. Reading them all removes the files of
/// the sorts; [`Self::close`] does so earlier.
pub struct OrderedGraph {
    sorter: SorterHandle,
    order: DocumentOrder,
    limits: OrderingLimits,
    ontology: Option<Iri<String>>,
    placed: Sorted<PlacedRow>,
    /// The graph that is being read.
    graph: InGraph,
    unnamed: Unnamed,
    // bounded: by the byte limit of one subject.
    stray: Vec<Comment>,
    stray_bytes: usize,
}

/// A named graph, before its subjects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphBlock {
    name: Subject,
    // bounded: by the byte limit of one subject.
    comments: Vec<(GraphPlace, Comment)>,
}

impl GraphBlock {
    /// The name of the graph. A blank node has the label to write.
    #[must_use]
    pub const fn name(&self) -> &Subject {
        &self.name
    }

    /// The comments at this place, in the order of the source.
    pub fn comments(&self, place: GraphPlace) -> impl Iterator<Item = &Comment> {
        let here = self.comments.iter().filter(move |(at, _)| *at == place);
        here.map(|(_, comment)| comment)
    }
}

/// The top-level blank nodes of a graph, which are ordered by their content.
enum Unnamed {
    /// None were found yet.
    None,
    Collecting(Sorting<SortKey, Group>),
    Sorted(Sorted<Group>),
    /// All subjects of the graph were read.
    Done,
}

impl OrderedGraph {
    pub(crate) const fn open(
        sorter: SorterHandle,
        order: DocumentOrder,
        limits: OrderingLimits,
        ontology: Option<Iri<String>>,
        placed: Sorted<PlacedRow>,
    ) -> Self {
        Self {
            sorter,
            order,
            limits,
            ontology,
            placed,
            graph: None,
            unnamed: Unnamed::None,
            stray: Vec::new(),
            stray_bytes: 0,
        }
    }

    /// The first ontology of the graph, in document order.
    #[must_use]
    pub const fn ontology(&self) -> Option<&Iri<String>> {
        self.ontology.as_ref()
    }

    /// The next top-level subject of the graph, with everything nested in it,
    /// or `None` at the end of the graph.
    ///
    /// # Errors
    ///
    /// [`OrderingError::IndistinctValues`] when the order does not tell two
    /// values apart, [`OrderingError::Budget`], and the errors of the sorts.
    pub async fn next_subject(&mut self) -> Result<Option<SubjectTree>, OrderingError> {
        while matches!(self.unnamed, Unnamed::None | Unnamed::Collecting(_)) {
            let Some(group) = self.next_group().await? else {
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
            self.keep_unnamed(group).await?;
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

    /// Go to the next named graph, or return `None` at the end of the dataset.
    /// Subjects of the graph before it that were not read are passed over.
    ///
    /// # Errors
    ///
    /// [`Budget::SubjectBytes`] when the comments on the graph take too much
    /// memory, and the errors of [`Self::next_subject`].
    pub async fn next_graph(&mut self) -> Result<Option<GraphBlock>, OrderingError> {
        while self.next_subject().await?.is_some() {}
        let Some(row) = self.placed.peek().await? else {
            return Ok(None);
        };
        let graph = row.entry().graph.clone();
        let Some(name) = graph.as_deref().cloned() else {
            unreachable!("the default graph comes first")
        };
        self.graph = graph;
        self.unnamed = Unnamed::None;
        let mut comments = Vec::new();
        let mut bytes = 0;
        while let Some(row) = self.placed.peek().await? {
            if row.entry().graph != self.graph || !row.entry().is_about_graph() {
                break;
            }
            let Some(row) = self.placed.next().await? else {
                break;
            };
            bytes += row.retained_bytes();
            if bytes > self.limits.subject_bytes {
                return Err(Self::too_large(name, self.limits));
            }
            if let Item::GraphComment(place, comment) = row.into_entry().item {
                comments.push((place, *comment));
            }
        }
        comments.sort_by_key(|(_, comment)| comment.position().byte_offset());
        Ok(Some(GraphBlock { name, comments }))
    }

    /// The comments on subjects that the graph says nothing about, in the
    /// order of the source. All of them are known after the last subject of
    /// the graph. Those that are not taken are kept with those of the next
    /// graph.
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
    pub async fn close(self) -> Result<(), OrderingError> {
        self.placed.close().await?;
        if let Unnamed::Sorted(sorted) = self.unnamed {
            sorted.close().await?;
        }
        Ok(())
    }

    /// The entries of the next top-level subject of this graph.
    async fn next_group(&mut self) -> Result<Option<Group>, OrderingError> {
        let (placed, limits) = (&mut self.placed, self.limits);
        if placed
            .peek()
            .await?
            .is_none_or(|it| it.entry().graph != self.graph)
        {
            return Ok(None);
        }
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
                Some(next) if *next.top() == group.top && next.entry().graph == self.graph => {
                    placed.next().await?
                }
                _ => None,
            };
        }
        Ok(Some(group))
    }

    async fn keep_unnamed(&mut self, group: Group) -> Result<(), OrderingError> {
        let key = SubjectTree::content_key(group.clone(), self.order, self.limits)?;
        let bytes = key.retained_bytes() + group.retained_bytes();
        if matches!(self.unnamed, Unnamed::None) {
            let unnamed = Sorting::open(&self.sorter, "top-level blank nodes", false).await?;
            self.unnamed = Unnamed::Collecting(unnamed);
        }
        if let Unnamed::Collecting(unnamed) = &mut self.unnamed {
            unnamed.push(key, group, bytes).await?;
        }
        Ok(())
    }

    async fn sort_unnamed(&mut self) -> Result<(), OrderingError> {
        let unnamed = std::mem::replace(&mut self.unnamed, Unnamed::Done);
        if let Unnamed::Collecting(unnamed) = unnamed {
            self.unnamed = Unnamed::Sorted(unnamed.finish().await?);
        }
        Ok(())
    }
}
