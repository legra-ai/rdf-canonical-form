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

Outside that budget, two things are in memory:

- one top-level subject at a time, with everything nested in it;
- the IRIs that the graph declares as ontologies.

`OrderingLimits` bounds them. Reaching a bound is an error for which
`OrderingError::is_budget` is true, not a wrong result.

| Bound | Default |
| --- | --- |
| Bytes of one top-level subject | 64 MiB |
| Bytes of the sort keys for the blank nodes of one subject | 256 MiB |
| Nesting depth of blank nodes | 512, at most 1024 |

The cells of one collection count as one level, so a long list is not deep.
