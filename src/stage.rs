//! [`OrderingStage`] — takes statements in any order.

use {
    crate::{
        Budget, Comment, CommentPlace, DocumentOrder, GraphPlace, OrderedGraph, OrderingError,
        OrderingLimits, UnorderedTerm,
        boxed::Boxed,
        comment::PlacedComment,
        entry::{Entry, InGraph, Item, name_of},
        headers::Headers,
        labels::{LabelScope, Mentions, Relabelling},
        placing::Placing,
        references::{Places, Referrers},
        row::{PlacedRow, ReferencePlace, ReferenceRow, Referrer, Retained, StatementKey},
        session::{Sorted, Sorting},
    },
    rdf_structural_model::{
        BlankNodeId, GraphName, MAX_TRIPLE_TERM_DEPTH, NestingDepth, Quad, Subject, Term, Triple,
    },
    sort_governor::SorterHandle,
};

/// Takes the statements of one graph in any order, repeated ones included,
/// and returns them as an [`OrderedGraph`]. With [`Self::open_dataset`] it
/// takes those of several graphs.
pub struct OrderingStage {
    sorter: SorterHandle,
    order: DocumentOrder,
    limits: OrderingLimits,
    statements: Sorting<StatementKey, Entry>,
    references: Sorting<ReferenceRow, ReferenceRow>,
    headers: Headers,
    is_dataset: bool,
}

impl OrderingStage {
    /// Open a stage for one graph, whose sorts are admitted, budgeted and
    /// spilled by `sorter`.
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
            is_dataset: false,
        })
    }

    /// Open a stage for a dataset, in form 1: a default graph and any number
    /// of named graphs. A blank node that is used in several graphs, or that
    /// is the name of one, is the same everywhere and has a label.
    ///
    /// # Errors
    ///
    /// [`OrderingError::Sort`] when the sorter has stopped.
    pub async fn open_dataset(
        sorter: SorterHandle,
        limits: OrderingLimits,
    ) -> Result<Self, OrderingError> {
        let mut stage = Self::open(sorter, DocumentOrder::Form1, limits).await?;
        stage.is_dataset = true;
        Ok(stage)
    }

    /// Add a statement of the default graph. Its blank nodes are the same as those of earlier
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
        self.insert_in(None, triple).await
    }

    /// Add a statement of any graph.
    ///
    /// # Errors
    ///
    /// As [`Self::insert`], and [`OrderingError::NamedGraph`] if the stage is
    /// for one graph and this is not the default graph.
    pub async fn insert_quad(&mut self, quad: Quad) -> Result<(), OrderingError> {
        let (triple, graph) = quad.into_parts();
        let graph = self.graph(graph)?;
        self.insert_in(graph, triple).await
    }

    /// Say that there is a graph, which may have no statements. The default
    /// graph is always there.
    ///
    /// # Errors
    ///
    /// [`OrderingError::NamedGraph`] if the stage is for one graph,
    /// [`OrderingError::ReservedScope`] for the name, and the errors of the
    /// sorts.
    pub async fn declare_graph(&mut self, graph: GraphName) -> Result<(), OrderingError> {
        let graph = self.graph(graph)?;
        self.declare(&graph).await?;
        match graph {
            Some(_) => {
                self.push(Entry {
                    graph,
                    item: Item::Graph,
                })
                .await
            }
            None => Ok(()),
        }
    }

    /// Say that the name of a graph is a blank node, if it is.
    async fn declare(&mut self, graph: &InGraph) -> Result<(), OrderingError> {
        if let Some(Subject::BlankNode(node)) = graph.as_deref() {
            self.reference(node.clone(), ReferencePlace::Name(None))
                .await?;
        }
        Ok(())
    }

    fn graph(&self, graph: GraphName) -> Result<InGraph, OrderingError> {
        let Some(name) = name_of(graph).map(Box::new) else {
            return Ok(None);
        };
        if !self.is_dataset {
            return Err(OrderingError::NamedGraph { name });
        }
        Self::check_scopes(&*name)?;
        Ok(Some(name))
    }

    /// Say in which graph the blank nodes of a statement are, and what is in
    /// a graph whose name is a blank node.
    async fn locate(&mut self, graph: &InGraph, triple: &Triple) -> Result<(), OrderingError> {
        // bounded: by the terms of one statement.
        let mut nodes = Vec::new();
        triple.each_node(&mut |node| nodes.push(node.clone()));
        for node in nodes {
            self.reference(node, ReferencePlace::Graph(graph.clone()))
                .await?;
        }
        if let Some(Subject::BlankNode(name)) = graph.as_deref() {
            let place = ReferencePlace::Name(Some(triple.subject().clone()));
            self.reference(name.clone(), place).await?;
        }
        Ok(())
    }

    async fn insert_in(&mut self, graph: InGraph, triple: Triple) -> Result<(), OrderingError> {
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
        if self.is_dataset {
            self.locate(&graph, &triple).await?;
        }
        match triple.object() {
            Term::BlankNode(node) => {
                let place = ReferencePlace::Object(Referrer {
                    subject: triple.subject().clone(),
                    property: triple.predicate().clone(),
                });
                self.reference(node.clone(), place).await?;
            }
            Term::Triple(nested) => {
                // bounded: by the terms of one statement.
                let mut nodes = Vec::new();
                nested.each_node(&mut |node| nodes.push(node.clone()));
                for node in nodes {
                    let place = ReferencePlace::TripleTerm(triple.subject().clone());
                    self.reference(node, place).await?;
                }
            }
            Term::Iri(kind) => self.headers.observe(&graph, &triple, kind)?,
            Term::Literal(_) => {}
            Term::Extension(never) => match *never {},
        }
        let item = Item::Statement(triple);
        self.push(Entry { graph, item }).await
    }

    /// Add a comment in the default graph, which the [`SubjectTree`](crate::SubjectTree) returns
    /// at the same `place`. It makes no difference to the order of the
    /// statements or to the labels of the blank nodes. No two comments of one
    /// stage may start at the same position.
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
        self.comment_in(GraphName::Default, place, comment).await
    }

    /// Add a comment in any graph, as [`Self::comment`] does.
    ///
    /// # Errors
    ///
    /// As [`Self::comment`], and [`OrderingError::NamedGraph`] if the stage is
    /// for one graph and this is not the default graph.
    pub async fn comment_in(
        &mut self,
        graph: GraphName,
        place: CommentPlace,
        comment: Comment,
    ) -> Result<(), OrderingError> {
        let graph = self.graph(graph)?;
        if let CommentPlace::Value(triple) | CommentPlace::ValueLine(triple) = &place {
            Self::check_depth(triple)?;
        }
        Self::check_scopes(&place)?;
        let comment = Box::new(PlacedComment { place, comment });
        let item = Item::Comment(comment);
        self.push(Entry { graph, item }).await
    }

    /// Add a comment on the graph called `name`, which the
    /// [`GraphBlock`](crate::GraphBlock) of that graph returns. The graph is
    /// declared with it.
    ///
    /// # Errors
    ///
    /// As [`Self::declare_graph`].
    pub async fn graph_comment(
        &mut self,
        name: Subject,
        place: GraphPlace,
        comment: Comment,
    ) -> Result<(), OrderingError> {
        let graph = match name {
            Subject::Iri(iri) => GraphName::Iri(iri),
            Subject::BlankNode(node) => GraphName::BlankNode(node),
            Subject::Extension(never) => match never {},
        };
        let graph = self.graph(graph)?;
        self.declare(&graph).await?;
        let item = Item::GraphComment(place, Box::new(comment));
        self.push(Entry { graph, item }).await
    }

    async fn push(&mut self, entry: Entry) -> Result<(), OrderingError> {
        let key = StatementKey::of(&entry);
        let bytes = StatementKey::bytes(&entry) + entry.retained_bytes();
        self.statements.push(key, entry, bytes).await
    }

    async fn reference(
        &mut self,
        node: BlankNodeId<String>,
        place: ReferencePlace,
    ) -> Result<(), OrderingError> {
        let row = ReferenceRow { node, place };
        let bytes = 2 * row.retained_bytes();
        self.references.push(row.clone(), row, bytes).await
    }

    /// Refuse what the labels cannot take.
    pub(crate) fn check(entry: &Entry) -> Result<(), OrderingError> {
        match &entry.item {
            Item::Statement(triple) => Self::check_depth(triple)?,
            Item::Comment(comment) => {
                if let CommentPlace::Value(triple) | CommentPlace::ValueLine(triple) =
                    &comment.place
                {
                    Self::check_depth(triple)?;
                }
            }
            Item::Graph | Item::GraphComment(..) => {}
        }
        Self::check_scopes(entry)
    }

    /// Triple terms are visited recursively from here on.
    pub(crate) fn check_depth(triple: &Triple) -> Result<(), OrderingError> {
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
        let Self {
            sorter,
            order,
            limits,
            statements,
            references,
            headers,
            is_dataset: _,
        } = self;
        let references = Boxed::make(|| references.finish()).await?;
        let referrers = Boxed::make(|| Referrers::resolve(&sorter, order, references)).await?;
        let statements = Boxed::make(|| statements.finish()).await?;
        let found = match referrers {
            Referrers::Resolved(found) => found,
            Referrers::Cycle(node) => {
                return Err(Boxed::make(|| Referrers::cycle(node, statements)).await?);
            }
        };
        let placed =
            Boxed::make(|| Self::place(&sorter, limits, &headers, statements, found)).await?;
        let ontology = headers.into_first();
        Ok(OrderedGraph::open(sorter, order, limits, ontology, placed))
    }

    /// Sort every statement under the top-level subject it belongs to.
    async fn place(
        sorter: &SorterHandle,
        limits: OrderingLimits,
        headers: &Headers,
        statements: Sorted<Entry>,
        found: Box<Places>,
    ) -> Result<Sorted<PlacedRow>, OrderingError> {
        let Places { tops, labelled } = *found;
        let mut placing = Placing::open(sorter, headers).await?;
        match labelled {
            None => Boxed::make(|| placing.merge(statements, tops)).await?,
            Some(labelled) => {
                Boxed::make(|| {
                    Relabelling::apply(sorter, limits, statements, tops, labelled, &mut placing)
                })
                .await?;
            }
        }
        placing.finish().await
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
