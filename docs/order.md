---
title: The order
nav_order: 3
permalink: /order/
---

# The order

The order is that of the EDM Council's
[rdf-toolkit](https://github.com/edmcouncil/rdf-toolkit) 2.0 with the option
`--inline-blank-nodes`.

## Text

Text compares by UTF-16 code unit, as strings do in Java. For characters
above U+FFFF this differs from the order of their code points: U+10000 comes
before U+FFFD.

## Subjects

1. The IRIs that the graph declares as `owl:Ontology`.
2. The other IRIs.
3. The blank nodes that no statement refers to.

The IRIs are ordered by text, and the blank nodes by their content.

## Properties

These eight come first, in this order. The others follow by IRI.

1. `rdf:type`
2. `rdfs:subClassOf`
3. `rdfs:subPropertyOf`
4. `owl:sameAs`
5. `rdfs:label`
6. `rdfs:comment`
7. `owl:onProperty`
8. `owl:onClass`

The types `owl:NamedIndividual`, `owl:DatatypeProperty` and
`owl:ObjectProperty` come before other types.

## Values

IRIs and literals are ordered together:

1. by their text;
2. a literal with a language before one without;
3. by language, where `en-GB` comes before `en`;
4. by the IRI of the datatype.

Blank nodes come after them, ordered by their content.

## The content of blank nodes

Two blank nodes compare property by property, and each property by its IRI and
then value by value. A node without properties comes first, and a collection
comes before a node that is none. If the values of a property are the same as
those of a property that this comparison has seen before, they rank below all
others; this follows from how rdf-toolkit guards against cycles.

## Where the two differ

If two blank nodes have the same content up to a pair of nested blank nodes
that also have the same content, rdf-toolkit decides by the labels that its
parser gave to those two. In practice that is their order in the source, so
it keeps whichever order it finds. This crate goes on to compare the rest of
the content, so that the order depends on the graph alone.
