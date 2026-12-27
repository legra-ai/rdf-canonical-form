//! [`Headers`] — the ontologies that a graph declares.

use {
    crate::{
        Budget, DocumentOrder, OrderingError,
        entry::InGraph,
        key::SortKey,
        row::{GraphKey, Tier},
        vocabulary::{OWL_ONTOLOGY, RDF_TYPE},
    },
    iri_rfc3987::Iri,
    rdf_structural_model::{BlankNodeId, Subject, Triple},
    std::collections::BTreeMap,
};

/// The IRIs that each graph declares as ontologies.
pub(crate) struct Headers {
    order: DocumentOrder,
    // bounded: the retained bytes are capped by `limit`.
    iris: BTreeMap<(GraphKey, SortKey), Iri<String>>,
    bytes: usize,
    limit: usize,
}

impl Headers {
    pub(crate) const fn new(order: DocumentOrder, limit: usize) -> Self {
        Self {
            order,
            iris: BTreeMap::new(),
            bytes: 0,
            limit,
        }
    }

    pub(crate) fn observe(
        &mut self,
        graph: &InGraph,
        triple: &Triple,
        object: &Iri<String>,
    ) -> Result<(), OrderingError> {
        let Subject::Iri(iri) = triple.subject() else {
            return Ok(());
        };
        if triple.predicate().as_str() != RDF_TYPE || object.as_str() != OWL_ONTOLOGY {
            return Ok(());
        }
        let key = (
            self.declaring(graph.as_deref()),
            SortKey::of(self.order, iri.as_str()),
        );
        if self.iris.contains_key(&key) {
            return Ok(());
        }
        let bytes = key.0.retained_bytes()
            + key.1.retained_bytes()
            + size_of::<Iri<String>>()
            + iri.as_str().len();
        if bytes > self.limit - self.bytes {
            let limit = self.limit;
            return Err(OrderingError::Budget(Budget::HeaderBytes { limit }));
        }
        self.bytes += bytes;
        self.iris.insert(key, iri.clone());
        Ok(())
    }

    /// The graph as far as ontologies go. Blank nodes get other labels later,
    /// so the graphs that they name count as one here.
    fn declaring(&self, graph: Option<&Subject>) -> GraphKey {
        GraphKey(graph.map(|graph| match graph {
            Subject::Iri(iri) => (false, SortKey::of(self.order, iri.as_str())),
            Subject::BlankNode(_) => (true, SortKey::default()),
            Subject::Extension(never) => match *never {},
        }))
    }

    /// The place of a graph among the others.
    pub(crate) fn graph(&self, graph: Option<&Subject>) -> GraphKey {
        GraphKey(graph.map(|graph| match graph {
            Subject::Iri(iri) => (false, SortKey::of(self.order, iri.as_str())),
            Subject::BlankNode(node) => (true, self.node(node)),
            Subject::Extension(never) => match *never {},
        }))
    }

    fn node(&self, node: &BlankNodeId<String>) -> SortKey {
        let mut key = SortKey::of(self.order, node.scope().as_str());
        key.text(self.order, node.label());
        key
    }

    /// The place of a top-level subject in its graph.
    pub(crate) fn place(&self, graph: Option<&Subject>, top: &Subject) -> (Tier, SortKey) {
        match top {
            Subject::Iri(iri) => {
                let key = (self.declaring(graph), SortKey::of(self.order, iri.as_str()));
                let tier = if self.iris.contains_key(&key) {
                    Tier::Ontology
                } else {
                    Tier::Iri
                };
                (tier, key.1)
            }
            Subject::BlankNode(node) => (Tier::BlankNode, self.node(node)),
            Subject::Extension(never) => match *never {},
        }
    }

    pub(crate) fn into_first(mut self) -> Option<Iri<String>> {
        self.iris.pop_first().map(|(_, iri)| iri)
    }
}
