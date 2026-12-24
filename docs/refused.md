---
title: What is refused
nav_order: 4
permalink: /refused/
---

# What is refused

Each of these is a variant of `OrderingError`. No statement is ever left out
or written twice.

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

Triple terms and literals with a base direction have no place in the order.
The error is `UnorderedTerm`.
