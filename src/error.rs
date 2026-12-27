//! Why a graph has no canonical order here, or why it was not found.

use {
    iri_rfc3987::Iri,
    rdf_structural_model::{BlankNodeId, LiteralFacets, Subject, Term},
    sort_governor::SorterError,
    std::fmt,
};

/// A failure of the ordering stage.
#[derive(Debug, thiserror::Error)]
pub enum OrderingError {
    /// A blank node is the object of more than one statement, so it cannot
    /// be written in the place where it is used.
    #[error(
        "blank node _:{} cannot be written inline: {} statements refer to \
         it: {references}",
        .node.label(),
        .references.total()
    )]
    SharedBlankNode {
        /// The blank node.
        node: Box<BlankNodeId<String>>,
        /// The statements that refer to it.
        references: References,
    },
    /// A blank node contains itself, directly or through other blank nodes.
    #[error(
        "blank node _:{} cannot be written inline: it is part of a cycle, \
         through {references}",
        .node.label()
    )]
    BlankNodeCycle {
        /// A blank node of the cycle.
        node: Box<BlankNodeId<String>>,
        /// The statements that refer to it.
        references: References,
    },
    /// A property has an IRI and a literal with the same text as values. The
    /// order does not tell them apart.
    #[error(
        "{} <{property}> has both an IRI and a literal {text:?} as value, \
         which the order does not tell apart",
        Named(.subject)
    )]
    IndistinctValues {
        /// The subject of both statements.
        subject: Box<Subject>,
        /// The property of both statements.
        property: Box<Iri<String>>,
        /// The text of the IRI and of the literal.
        text: String,
    },
    /// A statement is in a named graph, and the stage is for one graph.
    #[error("the graph {} is not the default graph", Named(.name))]
    NamedGraph {
        /// The name of the graph.
        name: Box<Subject>,
    },
    /// A term of RDF 1.2 that has no place in the order.
    #[error(
        "{} <{property}> has a {term} as value, which has no place in the \
         order",
        Named(.subject)
    )]
    UnorderedTerm {
        /// The subject of the statement.
        subject: Box<Subject>,
        /// The property of the statement.
        property: Box<Iri<String>>,
        /// What the object is.
        term: UnorderedTerm,
    },
    /// A blank node of the input has the scope that is reserved for labels.
    #[error("blank node _:{} has the scope of the labels that this crate makes", .node.label())]
    ReservedScope {
        /// The blank node.
        node: Box<BlankNodeId<String>>,
    },
    /// A bound on memory or work was reached.
    #[error("{0}")]
    Budget(Budget),
    /// An external sort failed.
    #[error(transparent)]
    Sort(#[from] SorterError),
}

impl OrderingError {
    /// Whether a larger budget could have led to a result.
    #[must_use]
    pub const fn is_budget(&self) -> bool {
        matches!(
            self,
            Self::Budget(_) | Self::Sort(SorterError::MemoryBudget { .. } | SorterError::RunLimit)
        )
    }
}

/// A bound that was reached.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Budget {
    /// See
    /// [`OrderingLimits::with_subject_bytes`](crate::OrderingLimits::with_subject_bytes).
    #[error(
        "the statements of {} take more than {limit} bytes",
        Named(.subject)
    )]
    SubjectBytes {
        /// The top-level subject.
        subject: Box<Subject>,
        /// The limit in bytes.
        limit: usize,
    },
    /// The IRIs of the ontology headers take more than their bound.
    #[error("the ontology IRIs take more than {limit} bytes")]
    HeaderBytes {
        /// The limit in bytes.
        limit: usize,
    },
    /// See
    /// [`OrderingLimits::with_key_bytes`](crate::OrderingLimits::with_key_bytes).
    #[error(
        "ordering the blank nodes of {} takes more than {limit} bytes of \
         sort key",
        Named(.subject)
    )]
    KeyBytes {
        /// The top-level subject.
        subject: Box<Subject>,
        /// The limit in bytes.
        limit: usize,
    },
    /// See
    /// [`OrderingLimits::with_depth`](crate::OrderingLimits::with_depth).
    #[error("blank nodes nest deeper than {limit} in {}", Named(.subject))]
    Depth {
        /// The top-level subject.
        subject: Box<Subject>,
        /// The limit.
        limit: usize,
    },
    /// Triple terms nest deeper than the data model can read back from the
    /// disk.
    #[error("triple terms nest deeper than {limit} levels")]
    TripleDepth {
        /// The limit.
        limit: usize,
    },
    /// See
    /// [`OrderingLimits::with_component_bytes`](crate::OrderingLimits::with_component_bytes).
    #[error(
        "the statements about the blank nodes connected to _:{} take more \
         than {limit} bytes",
        .node.label()
    )]
    ComponentBytes {
        /// One of the blank nodes.
        node: Box<BlankNodeId<String>>,
        /// The limit in bytes.
        limit: usize,
    },
    /// See
    /// [`OrderingLimits::with_label_work`](crate::OrderingLimits::with_label_work).
    #[error(
        "finding a label for the blank nodes connected to _:{} takes more \
         work than hashing {limit} bytes",
        .node.label()
    )]
    LabelWork {
        /// One of the blank nodes.
        node: Box<BlankNodeId<String>>,
        /// The limit in bytes.
        limit: usize,
    },
}

/// A kind of RDF 1.2 term without a place in the order of rdf-toolkit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnorderedTerm {
    /// A triple term.
    TripleTerm,
    /// A literal with a base direction.
    DirectionalLiteral,
}

impl UnorderedTerm {
    pub(crate) fn of(term: &Term) -> Option<Self> {
        match term {
            Term::Triple(_) => Some(Self::TripleTerm),
            Term::Literal(literal)
                if matches!(
                    literal.metadata().facets(),
                    LiteralFacets::Directional { .. }
                ) =>
            {
                Some(Self::DirectionalLiteral)
            }
            _ => None,
        }
    }
}

impl fmt::Display for UnorderedTerm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TripleTerm => "triple term",
            Self::DirectionalLiteral => "literal with a base direction",
        })
    }
}

/// The subject and the property of a statement whose object is the blank
/// node that an error is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    subject: Subject,
    property: Iri<String>,
}

impl Reference {
    pub(crate) const fn new(subject: Subject, property: Iri<String>) -> Self {
        Self { subject, property }
    }

    /// The subject of the statement.
    #[must_use]
    pub const fn subject(&self) -> &Subject {
        &self.subject
    }

    /// The property of the statement.
    #[must_use]
    pub const fn property(&self) -> &Iri<String> {
        &self.property
    }
}

impl fmt::Display for Reference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} <{}>", Named(&self.subject), self.property)
    }
}

/// The statements that refer to one blank node.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct References {
    // bounded: at most `Self::KEPT` statements.
    kept: Vec<Reference>,
    total: u64,
}

impl References {
    /// How many statements are named; the others are only counted.
    const KEPT: usize = 16;

    pub(crate) fn add(&mut self, reference: Reference) {
        self.total += 1;
        if self.kept.len() < Self::KEPT {
            self.kept.push(reference);
        }
    }

    /// The first of the statements, at most 16.
    #[must_use]
    pub fn kept(&self) -> &[Reference] {
        &self.kept
    }

    /// The number of statements.
    #[must_use]
    pub const fn total(&self) -> u64 {
        self.total
    }
}

impl fmt::Display for References {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, reference) in self.kept.iter().enumerate() {
            let separator = if index == 0 { "" } else { "; " };
            write!(f, "{separator}{reference}")?;
        }
        match self.total - self.kept.len() as u64 {
            0 => Ok(()),
            more => write!(f, "; and {more} more"),
        }
    }
}

/// Writes a subject as N-Triples does.
struct Named<'a>(&'a Subject);

impl fmt::Display for Named<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Subject::Iri(iri) => write!(f, "<{iri}>"),
            Subject::BlankNode(node) => write!(f, "_:{}", node.label()),
            Subject::Extension(never) => match *never {},
        }
    }
}
