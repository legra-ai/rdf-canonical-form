# rdf-canonical-form

This crate puts the statements of an RDF graph in one fixed order, so that a
writer gives the same document for the same graph. It is not an
implementation of the W3C's
[RDF Dataset Canonicalization (RDFC-1.0)](https://www.w3.org/TR/rdf-canon/).
RDFC-1.0 gives every blank node a label that identifies it, so that a dataset
can be hashed, signed or compared; its result is a sorted list of N-Quads.
This crate decides where each statement goes in a document that people read
and keep under version control, with blank nodes nested where they are used, so
that a small change to a graph is a small change to its document. A blank node
gets a label only if it cannot be nested, and that label comes from what the
node itself says. The algorithm of RDFC-1.0 decides between nodes that say the
same.

[![crates.io](https://img.shields.io/crates/v/rdf-canonical-form.svg)](https://crates.io/crates/rdf-canonical-form)
[![Documentation](https://docs.rs/rdf-canonical-form/badge.svg)](https://docs.rs/rdf-canonical-form)
[![CI](https://github.com/legra-ai/rdf-canonical-form/actions/workflows/ci.yml/badge.svg)](https://github.com/legra-ai/rdf-canonical-form/actions/workflows/ci.yml)
[![License](https://img.shields.io/crates/l/rdf-canonical-form.svg)](https://github.com/legra-ai/rdf-canonical-form#license)

- `OrderingStage` takes statements in any order.
- `OrderedGraph` returns them as a stream of `SubjectTree`s: a top-level
  subject with its properties, their values, and the blank nodes nested in
  them, all in document order.

Comments can go along. `OrderingStage::comment` takes one with the subject,
property or value that it belongs to, and the `SubjectTree` returns it there. A
comment makes no difference to the order of the statements.

`OrderingStage::open_dataset` takes a dataset in the same way. The default graph
comes first, and `OrderedGraph::next_graph` goes to each named graph.

`LabellingStage` gives all blank nodes of a dataset such a label, for N-Triples
and N-Quads, which cannot nest them. `BlankNodeLabels` returns the
labels alone. That is for data with blank nodes that is not RDF.

`InvisibleCharacters` is the list of the characters that a writer for people
writes as codes such as `\u200B`, because nobody would see them.

The order depends on the graph alone: not on the order of the source, and not
on its blank node labels. Graphs larger than memory are sorted on disk.

## The order

`DocumentOrder` has two:

- `Form1` has a place for every RDF 1.2 graph: shared blank nodes, cycles,
  triple terms and literals with a base direction included. Text sorts by code
  point.
- `RdfToolkit` is the order of the EDM Council's
  [rdf-toolkit](https://github.com/edmcouncil/rdf-toolkit) 2.0, which has kept
  the Financial Industry Business Ontology (FIBO) in one layout for years.
  This crate reimplements its comparators, with thanks to its authors.

[The order](https://legra-ai.github.io/rdf-canonical-form/order/) has all
rules.

## Guides

- [Getting started](https://legra-ai.github.io/rdf-canonical-form/getting-started/)
- [The order](https://legra-ai.github.io/rdf-canonical-form/order/)
- [What is refused](https://legra-ai.github.io/rdf-canonical-form/refused/)
- [Invisible characters](https://legra-ai.github.io/rdf-canonical-form/invisible/)
- [Memory](https://legra-ai.github.io/rdf-canonical-form/memory/)

## License

Apache License, Version 2.0. [NOTICE.md](https://github.com/legra-ai/rdf-canonical-form/blob/main/NOTICE.md)
has the licence of rdf-toolkit, whose comparators are reimplemented here.
