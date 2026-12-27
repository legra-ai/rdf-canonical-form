//! The code that the documentation shows.

use std::{error::Error, fmt::Write as _, sync::Arc};

use iri_rfc3987::Iri;
use rdf_canonical_form::{
    DocumentOrder, InvisibleCharacters, NodeId, OrderingLimits, OrderingStage, SubjectTree, Value,
};
use rdf_structural_model::{BlankNodeId, Literal, Subject, Term, Triple};
use sort_governor::{SorterConfig, SorterHandle, StaticPressure};

fn write_node(text: &mut String, tree: &SubjectTree, node: NodeId) {
    text.push('[');
    for property in tree.properties(node) {
        for value in property.values() {
            match value {
                Value::Iri(iri) => write!(text, "<{iri}>").unwrap(),
                Value::Literal(it) => write!(text, "{:?}", it.lexical()).unwrap(),
                Value::Label(node) => write!(text, "_:{}", node.label()).unwrap(),
                Value::Triple(triple) => write!(text, "{triple:?}").unwrap(),
                Value::Node(nested) => write_node(text, tree, *nested),
            }
        }
    }
    text.push(']');
}

fn write_text(written: &mut String, mut text: &str) -> std::fmt::Result {
    while let Some((position, invisible)) = InvisibleCharacters::first_in(text) {
        let (visible, rest) = text.split_at(position);
        written.push_str(visible);
        match invisible.get() {
            '\t' => written.push_str("\\t"),
            '\n' => written.push_str("\\n"),
            '\r' => written.push_str("\\r"),
            _ => write!(written, "{invisible}")?,
        }
        text = &rest[invisible.get().len_utf8()..];
    }
    written.push_str(text);
    Ok(())
}

#[test]
fn invisible_characters_are_written_as_codes() {
    let mut written = String::new();
    write_text(&mut written, "zero\u{200B}width\nnext line").unwrap();
    assert_eq!(written, "zero\\u200Bwidth\\nnext line");
}

fn statements() -> Vec<Triple> {
    let iri = |text: &str| Iri::parse_owned(text.to_owned()).unwrap();
    let node = BlankNodeId::try_new(iri("urn:document"), "b".to_owned()).unwrap();
    let named = |text: &str| Subject::Iri(iri(text));
    vec![
        Triple::new(named("urn:z"), iri("urn:p"), Term::Iri(iri("urn:y"))),
        Triple::new(named("urn:a"), iri("urn:p"), Term::BlankNode(node.clone())),
        Triple::new(
            Subject::BlankNode(node),
            iri("urn:p"),
            Term::Literal(Literal::string("nested")),
        ),
        Triple::new(named("urn:a"), iri("urn:p"), Term::Iri(iri("urn:x"))),
    ]
}

#[tokio::test]
async fn a_graph_is_read_in_document_order() -> Result<(), Box<dyn Error>> {
    let statements = statements();
    let mut text = String::new();

    let sorter = SorterHandle::spawn(
        SorterConfig::default(),
        32,
        Arc::new(StaticPressure::new(256 * 1024 * 1024, 0)),
        std::env::temp_dir(),
    );

    let mut stage =
        OrderingStage::open(sorter, DocumentOrder::Form1, OrderingLimits::default()).await?;
    for triple in statements {
        stage.insert(triple).await?;
    }

    let mut graph = stage.finish().await?;
    while let Some(tree) = graph.next_subject().await? {
        write_node(&mut text, &tree, tree.top());
    }

    assert_eq!(text, "[<urn:x>[\"nested\"]][<urn:y>]");
    Ok(())
}
