---
title: Memory
nav_order: 5
permalink: /memory/
---

# Memory

The statements are sorted by
[sort-governor](https://crates.io/crates/sort-governor). It keeps them in
memory while they fit in its budget, and in files in the folder you gave it
when they do not. Give it 16 MiB or more; with a much smaller budget it can
fail with an error instead of sorting more slowly.

Outside that budget, three things are in memory:

- one top-level subject at a time, with everything nested in it and its
  comments;
- the IRIs that the graph declares as ontologies;
- in form 1, one group of connected blank nodes at a time, if some of them need
  a label. Two blank nodes are connected if one statement has both. One more
  mebibyte then tells which statements the labels do not depend on.

`OrderingLimits` bounds them. Reaching a bound is an error for which
`OrderingError::is_budget` is true, not a wrong result.

| Bound | Default |
| --- | --- |
| Bytes of one top-level subject | 64 MiB |
| Bytes of the sort keys for the blank nodes of one subject | 256 MiB |
| Nesting depth of blank nodes | 512, at most 1024 |
| Bytes of one group of connected blank nodes | 64 MiB |
| Bytes hashed to find the labels of one group | 512 MiB |

The last bound is on work. Some graphs, such as ten blank nodes that all refer
to each other, take RDFC-1.0 longer than anyone can wait.

The cells of one collection count as one level, so a long list is not deep.
