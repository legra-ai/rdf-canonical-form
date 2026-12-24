//! The input does not decide how much stack is needed.

use {
    super::common::{Graph, Stage},
    rdf_canonical_form::{Budget, OrderingError, OrderingLimits},
    rdf_structural_model::{MAX_TRIPLE_TERM_DEPTH, Term, Triple},
    std::num::NonZeroUsize,
};

/// Less than the smallest main thread has, the 1 MiB of Windows. In a debug
/// build even two statements need more than half of this, for the frames of the
/// asynchronous functions.
const STACK: usize = if cfg!(debug_assertions) { 768 } else { 192 } * 1024;

/// Order `graph` on a thread with a stack of [`STACK`] bytes.
fn order_on_a_small_stack(graph: Graph, is_form_1: bool) -> Result<String, OrderingError> {
    let work = move || {
        let depth = NonZeroUsize::new(OrderingLimits::MAX_DEPTH).unwrap();
        let limits = OrderingLimits::default().with_depth(depth);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        runtime.block_on(async {
            let mut stage = Stage::with(limits, Stage::MEMORY);
            if is_form_1 {
                stage = stage.in_form_1();
            }
            // The result has as many levels as the input, so the helper that
            // prints it cannot be used here.
            let mut ordered = stage.graph(&graph).await?;
            let mut labels = String::new();
            while let Some(tree) = ordered.next_subject().await? {
                labels.push_str(tree.label(tree.top()).unwrap_or("-"));
                labels.push('\n');
            }
            Ok(labels)
        })
    };
    let thread = std::thread::Builder::new().stack_size(STACK);
    thread.spawn(work).unwrap().join().unwrap()
}

fn graph(statements: &[(String, String)]) -> Graph {
    let statements: Vec<_> = statements
        .iter()
        .map(|(subject, object)| (subject.as_str(), "urn:p", object.as_str()))
        .collect();
    Graph::parse(&statements)
}

/// Two chains with the same content, so that all of it is compared.
#[test]
fn nested_blank_nodes() {
    let depth = OrderingLimits::MAX_DEPTH;
    let mut statements = Vec::new();
    for chain in ["a", "b"] {
        statements.push(("urn:top".to_owned(), format!("_:{chain}1")));
        for n in 1..depth {
            statements.push((format!("_:{chain}{n}"), format!("_:{chain}{}", n + 1)));
        }
    }
    for is_form_1 in [false, true] {
        let ordered = order_on_a_small_stack(graph(&statements), is_form_1);
        assert_eq!(ordered.unwrap(), "-\n");
    }
}

/// Blank nodes that say the same, in a ring: a label needs a walk along all of
/// them.
#[test]
fn rings_of_blank_nodes() {
    let ring = |length: usize| {
        let statements: Vec<_> = (0..length)
            .map(|n| (format!("_:n{n}"), format!("_:n{}", (n + 1) % length)))
            .collect();
        graph(&statements)
    };
    let labels = order_on_a_small_stack(ring(200), true).unwrap();
    assert_eq!(labels.lines().count(), 200);
    let error = order_on_a_small_stack(ring(300), true).unwrap_err();
    assert!(
        matches!(&error, OrderingError::Budget(Budget::LabelWork { .. })),
        "{error}"
    );
}

#[test]
fn nested_triple_terms() {
    let nested = |depth: usize| {
        let mut graph = Graph::parse(&[("urn:s", "urn:p", "_:o")]);
        for _ in 0..depth {
            let inner = graph.0.remove(0);
            let subject = inner.subject().clone();
            let predicate = inner.predicate().clone();
            graph.0 = vec![Triple::new(subject, predicate, Term::triple(inner))];
        }
        graph
    };
    let limit = MAX_TRIPLE_TERM_DEPTH.get();
    assert_eq!(order_on_a_small_stack(nested(limit), true).unwrap(), "-\n");
    let error = order_on_a_small_stack(nested(limit + 1), true).unwrap_err();
    assert!(error.is_budget());
    assert!(
        matches!(
            &error,
            OrderingError::Budget(Budget::TripleDepth { limit: 32 })
        ),
        "{error}"
    );
}
