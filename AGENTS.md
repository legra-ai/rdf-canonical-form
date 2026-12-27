# Release approval

Every minor and major version increase requires the user's explicit approval of
the exact level, version and release scope before changing that number or
publishing it. General permission to implement, merge, maintain, or release does
not suffice. Preserve accurate breaking-change markers and stop at the
release-approval gate. Never approve an environment through owner credentials
without that specific user authorization. Patch releases are fully automatic.

## Patch-only automated releases

Automated releases are always patch releases, features and
breaking changes included: release planning and preparation both use
`release-bump: patch`, which caps each releasable change at a patch, so
releases publish automatically without a release-approval review. Keep
breaking-change markers accurate. Whether a minor or major release is needed is a
manual decision the owner makes; automation and agents never make or request
it. Do not add
migrations or compatibility paths for hypothetical consumers.

## This crate

- A change to an order changes the documents of everyone who uses the crate.
  `DocumentOrder::RdfToolkit` is that of rdf-toolkit 2.0; `src/tree/oracle.rs` compares the sort keys
  with a port of rdf-toolkit's comparators.
- The labels of form 1 must not depend on the source: the property tests in
  `tests/graphs/form1.rs` shuffle and rename. `src/labels/rdfc_tests.rs` runs
  the W3C tests of RDFC-1.0.
- The source may decide between two orders of blank nodes only if an
  automorphism swaps them. `Component::places` has the list of the places where
  it can. `src/labels/small_graphs` tests this on all small graphs, under all
  names. After an error in the labels, add the smallest graph that shows it to
  `SMALLEST` in `guided.rs`.
- After a change to the labels, run the workflow *Random cases* on the branch:
  `gh workflow run random-cases.yml --ref <branch>`. It runs the random tests
  with 100,000 cases each, and also runs once a week.
- A change to the list `InvisibleCharacters` changes the documents of everyone
  who uses it. `src/labels/line.rs` must not use it: a line is hashed, and
  canonical N-Quads has its own list.
- All library code is async. Nothing that grows with the graph is held in
  memory outside the sorts; a `// bounded:` comment says why a collection is
  small.
- `docs/` is the GraphArch site. Code in it is an excerpt of
  `tests/example.rs`.
