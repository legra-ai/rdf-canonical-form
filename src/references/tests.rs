//! Following references needs little stack, whatever the graph.

use {
    super::Referrers,
    crate::{
        DocumentOrder, OrderingError,
        row::{ReferencePlace, ReferenceRow, Referrer, Retained},
        session::{Sorted, Sorting},
    },
    iri_rfc3987::Iri,
    rdf_structural_model::{BlankNodeId, Subject},
    sort_governor::{SorterConfig, SorterHandle, StaticPressure},
    std::sync::Arc,
};

/// In a debug build, less than was needed when each step was part of the frame
/// of its caller.
const STACK: usize = if cfg!(debug_assertions) { 320 } else { 128 } * 1024;

/// A ring of blank nodes, and a chain of others below its first node.
struct RingWithChain {
    ring: usize,
    chain: usize,
}

impl RingWithChain {
    fn node(kind: &str, n: usize) -> BlankNodeId<String> {
        let scope: Iri<String> = Iri::parse("urn:scope").unwrap().into();
        BlankNodeId::try_new(scope, format!("{kind}{n}")).unwrap()
    }

    fn row(node: BlankNodeId<String>, subject: BlankNodeId<String>) -> ReferenceRow {
        let referrer = Referrer {
            subject: Subject::BlankNode(subject),
            property: Iri::parse("urn:p").unwrap().into(),
        };
        let place = ReferencePlace::Object(referrer);
        ReferenceRow { node, place }
    }

    fn rows(&self) -> impl Iterator<Item = ReferenceRow> {
        let ring = self.ring;
        let below = |n: usize| match n {
            0 => Self::node("ring", 0),
            _ => Self::node("chain", n - 1),
        };
        (0..ring)
            .map(move |n| Self::row(Self::node("ring", (n + 1) % ring), Self::node("ring", n)))
            .chain((0..self.chain).map(move |n| Self::row(Self::node("chain", n), below(n))))
    }

    async fn sorted(&self, sorter: &SorterHandle) -> Result<Sorted<ReferenceRow>, OrderingError> {
        let mut rows = Sorting::open(sorter, "references", true).await?;
        for row in self.rows() {
            let bytes = 2 * row.retained_bytes();
            rows.push(row.clone(), row, bytes).await?;
        }
        rows.finish().await
    }

    /// The number of nested nodes, all of which have the first node of the
    /// ring as top-level subject.
    async fn nested(&self, memory: u64) -> Result<usize, OrderingError> {
        let sorter = SorterHandle::spawn(
            SorterConfig::default(),
            32,
            Arc::new(StaticPressure::new(memory, 0)),
            std::env::temp_dir(),
        );
        let references = Box::pin(self.sorted(&sorter)).await?;
        let resolved = Referrers::resolve(&sorter, DocumentOrder::Form1, references);
        let Referrers::Resolved(mut places) = Box::pin(resolved).await? else {
            panic!("Form 1 labels the nodes of a ring");
        };
        assert!(places.labelled.is_some());
        let top = Subject::BlankNode(Self::node("ring", 0));
        let mut nested = 0;
        while let Some(row) = places.tops.next().await? {
            assert_eq!(row.ancestor, top);
            nested += 1;
        }
        Ok(nested)
    }
}

#[test]
fn rings_and_chains_need_little_stack() {
    for memory in [64, 8] {
        let work = move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap();
            let graph = RingWithChain {
                ring: 1_000,
                chain: 3_000,
            };
            runtime.block_on(graph.nested(memory * 1024 * 1024))
        };
        let thread = std::thread::Builder::new().stack_size(STACK);
        let nested = thread.spawn(work).unwrap().join().unwrap();
        assert_eq!(nested.unwrap(), 3_000);
    }
}
