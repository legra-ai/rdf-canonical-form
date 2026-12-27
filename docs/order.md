---
title: The order
nav_order: 3
permalink: /order/
---

# The order

A document has form 1 or the order of rdf-toolkit. `OrderingStage::open` takes
the choice as a `DocumentOrder`.

# Form 1

Every RDF 1.2 graph has one order. Text compares by Unicode code point.

**Subjects.** The IRIs that the graph declares as `owl:Ontology`, then the
other IRIs, then the blank nodes that are not nested, ordered by their
content.

**Properties.** These eight come first, in this order: `rdf:type`,
`rdfs:subClassOf`, `rdfs:subPropertyOf`, `owl:sameAs`, `rdfs:label`,
`rdfs:comment`, `owl:onProperty` and `owl:onClass`. The others follow by IRI.

**Values.**

1. IRIs.
2. Literals: by text, language, datatype and base direction. One without a
   language comes before one with it.
3. Triple terms: by subject, property and object.
4. Blank nodes with a label, by that label.
5. Nested blank nodes, by content: property by property, in the order above.

**Lists.** A list is a chain of blank nodes in which each has one `rdf:first`,
one `rdf:rest` and nothing else, and is used once. Any other cell is an
ordinary blank node, so nothing is lost.

**Letter case of languages.** Two literals whose language tags differ in letter
case alone are the same literal in RDF. The first in order is kept.

## Blank nodes in form 1

A blank node that one statement refers to is nested there. A blank node that no
statement refers to is a top-level subject without a label. These get a label:

- a blank node that several statements refer to;
- a blank node in a triple term;
- every blank node on a cycle, when each of them is used once. Otherwise the
  labels above have broken the cycle already.

A label is a `c` and 16 hexadecimal digits, the start of a BLAKE3 hash of what
the node says: its statements, with those of the blank nodes that it refers to.
What refers to the node makes no difference, so a change elsewhere in the
document does not change the label.

Several blank nodes can say the same. The second one then has `-2` after its
label, and so on. Which one is second follows from
[RDFC-1.0](https://www.w3.org/TR/rdf-canon/) applied to the blank nodes that
are connected with it, so it depends on the graph alone. This crate extends
RDFC-1.0 to blank nodes in triple terms, and to statements with three blank nodes
or more. If the graph cannot tell two of them apart, only their comments can
differ. Then the one with the first label in the source stays the first, so a
document that is read again keeps its labels.

## Datasets in form 1

`OrderingStage::open_dataset` takes the statements of several graphs. The
default graph comes first. The named graphs follow: those with an IRI by code
point, and then those whose name is a blank node, by its label. In each graph
the subjects have the order above. A graph without statements stays, if it is
declared.

A blank node is one node in all graphs of a dataset. These get a label, besides
those above:

- a blank node in the statements of more than one graph;
- a blank node that is the name of a graph.

The hash of a label also has the graph of each statement. A blank node that is
the name of a graph says what is in that graph too, or that it is empty. So a
label can change when a statement moves to another graph. A dataset with a
default graph alone has the same order and the same labels as that graph.

All statements in a graph whose name is a blank node are connected with that
name, and `OrderingLimits::with_component_bytes` bounds them together.

## Labels for formats of lines

N-Triples and N-Quads write every blank node by its label. `LabellingStage`
gives all blank nodes of a dataset a label of form 1: a hash of what the node
says, and a number for the second one that says the same. So the change of one
statement does not change all labels, as the numbers of RDFC-1.0 would.

If two nodes say the same, the one that is named first follows from the nodes
that several statements refer to, and then from the place that refers to each
of the others. It depends on the dataset alone, as above. This stage does not
order the statements.

`BlankNodeLabels` finds the same labels and returns each blank node with its
label, without the statements. Use it for data that has blank nodes but is not
RDF: say with statements what tells them apart. A blank node gets its label
from the statements that have it as subject. All others only connect it, and can
change no more than the number at the end.

Such data often needs a blank node for each of its facts, which is not in the
data. Give it the scope of `BlankNodeLabels::helper_scope`: it gets no label,
and is not returned.

A statement can also have several forms in the data, such as one with a remark
and one without. `insert_noted` takes a note that says which form it is. The
notes only decide between blank nodes that say the same without them, so they
change no more than the number either.

# The order of rdf-toolkit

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
