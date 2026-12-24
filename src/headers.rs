//! [`Headers`] — the ontologies that a graph declares.

use {
    crate::{
        Budget, DocumentOrder, OrderingError,
        key::SortKey,
        row::Tier,
        vocabulary::{OWL_ONTOLOGY, RDF_TYPE},
    },
    iri_rfc3987::Iri,
    rdf_structural_model::{Subject, Triple},
    std::collections::BTreeMap,
};

/// The IRIs that the graph declares as ontologies.
pub(crate) struct Headers {
    order: DocumentOrder,
    // bounded: the retained bytes are capped by `limit`.
    iris: BTreeMap<SortKey, Iri<String>>,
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
        triple: &Triple,
        object: &Iri<String>,
    ) -> Result<(), OrderingError> {
        let Subject::Iri(iri) = triple.subject() else {
            return Ok(());
        };
        if triple.predicate().as_str() != RDF_TYPE || object.as_str() != OWL_ONTOLOGY {
            return Ok(());
        }
        let key = SortKey::of(self.order, iri.as_str());
        if self.iris.contains_key(&key) {
            return Ok(());
        }
        let bytes = key.retained_bytes() + size_of::<Iri<String>>() + iri.as_str().len();
        if bytes > self.limit - self.bytes {
            let limit = self.limit;
            return Err(OrderingError::Budget(Budget::HeaderBytes { limit }));
        }
        self.bytes += bytes;
        self.iris.insert(key, iri.clone());
        Ok(())
    }

    pub(crate) fn place(&self, top: &Subject) -> (Tier, SortKey) {
        match top {
            Subject::Iri(iri) => {
                let key = SortKey::of(self.order, iri.as_str());
                let tier = if self.iris.contains_key(&key) {
                    Tier::Ontology
                } else {
                    Tier::Iri
                };
                (tier, key)
            }
            Subject::BlankNode(node) => {
                let mut key = SortKey::of(self.order, node.scope().as_str());
                key.text(self.order, node.label());
                (Tier::BlankNode, key)
            }
            Subject::Extension(never) => match *never {},
        }
    }

    pub(crate) fn into_first(mut self) -> Option<Iri<String>> {
        self.iris.pop_first().map(|(_, iri)| iri)
    }
}
