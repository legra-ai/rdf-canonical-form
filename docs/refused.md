---
title: What is refused
nav_order: 4
permalink: /refused/
---

# What is refused

Each of these is a variant of `OrderingError`. No statement is ever left out
or written twice.

Form 1 has a place for every graph. It refuses only a blank node whose scope is
`urn:rdf-canonical-form:label`, which marks the labels that it makes itself
(`ReservedScope`), and a graph that takes more [memory or work](memory.md) than
its bounds allow. The rest of this page is about the order of rdf-toolkit.

## A blank node with two uses

A blank node is nested in the one place where it is used. If several
statements refer to it, the error `SharedBlankNode` names the node and those
statements.

## A cycle of blank nodes

If a blank node contains itself, directly or through others, there is no place
to start. The error `BlankNodeCycle` names a node of the cycle and the
statements that refer to it.

## Two values that the order cannot tell apart

If a property has an IRI and a literal with the same text as values, the order
has no rule for which comes first. The error `IndistinctValues` names the
subject, the property and the text.

Two literals whose language tags differ in letter case alone are the same
literal in RDF. One of them is kept.

## Terms without an order

Triple terms and literals with a base direction have no place in that order.
The error is `UnorderedTerm`.
