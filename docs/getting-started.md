---
title: Getting started
nav_order: 2
permalink: /getting-started/
---

# Getting started

## Add the dependency

```sh
cargo add rdf-canonical-form rdf-structural-model sort-governor
```

Statements are values of `rdf_structural_model::Triple`. The sorts run in a
`sort_governor::SorterHandle`, which has the memory budget and the folder for
temporary files. Everything is `async` and needs a [Tokio](https://tokio.rs)
runtime.

## 1. Start a sorter

One sorter serves a whole program: all sorts share its budget.

<!-- excerpt of tests/example.rs -->
```rust
let sorter = SorterHandle::spawn(
    SorterConfig::default(),
    32,
    Arc::new(StaticPressure::new(256 * 1024 * 1024, 0)),
    std::env::temp_dir(),
);
```

The number 32 is how many files the sorts may have open at the same time.

## 2. Insert the statements

They can come in any order, and more than once.

<!-- excerpt of tests/example.rs -->
```rust
let mut stage =
    OrderingStage::open(sorter, DocumentOrder::Form1, OrderingLimits::default()).await?;
for triple in statements {
    stage.insert(triple).await?;
}
```

## 3. Read them in document order

<!-- excerpt of tests/example.rs -->
```rust
let mut graph = stage.finish().await?;
while let Some(tree) = graph.next_subject().await? {
    write_node(&mut text, &tree, tree.top());
}
```

A `SubjectTree` is one top-level subject. A value that is a blank node has the
`NodeId` of a node in the same tree, with properties of its own:

<!-- excerpt of tests/example.rs -->
```rust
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
```

A blank node that several statements refer to is a `Value::Label`, and a
top-level subject of its own if it says anything: `SubjectTree::label` returns
its label there.

`SubjectTree::collection` returns the members of a node that is an RDF
collection, for syntaxes that have a short form for it.
