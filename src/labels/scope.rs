//! [`LabelScope`] — marks the blank nodes whose label belongs in the document.

use {iri_rfc3987::Iri, rdf_structural_model::BlankNodeId};

/// The scope of the blank nodes that have a label made by this crate. All
/// others are written without a label.
pub(crate) struct LabelScope;

impl LabelScope {
    const IRI: &'static str = "urn:rdf-canonical-form:label";

    pub(crate) fn has(node: &BlankNodeId<String>) -> bool {
        node.scope().as_str() == Self::IRI
    }

    pub(crate) fn iri() -> Iri<String> {
        Iri::parse(Self::IRI).expect("a constant IRI").into()
    }

    const HELPERS: &'static str = "urn:rdf-canonical-form:helper";

    /// Whether this blank node gets no label itself.
    pub(crate) fn has_helper(node: &BlankNodeId<String>) -> bool {
        node.scope().as_str() == Self::HELPERS
    }

    pub(crate) fn helpers() -> Iri<String> {
        Iri::parse(Self::HELPERS).expect("a constant IRI").into()
    }

    pub(super) fn node(label: String) -> BlankNodeId<String> {
        BlankNodeId::try_new(Self::iri(), label).expect("labels are letters and digits")
    }
}
