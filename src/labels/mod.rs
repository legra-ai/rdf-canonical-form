//! Labels for the blank nodes that cannot be nested where they are used.

mod assign;
mod component;
mod connect;
mod connected;
mod content;
mod explore;
mod family;
mod labelling;
mod line;
mod mentions;
mod permutations;
mod ranks;
mod rdfc;
mod relabel;
mod scope;
mod told_apart;
mod work;

pub(crate) use {
    assign::{LabelRow, Labels},
    component::LabelledNodes,
    labelling::{Labelled, Labelling},
    mentions::{Mentions, NodeDigest, Renames},
    relabel::{Relabelling, Renaming, Waiting},
    scope::LabelScope,
};

#[cfg(test)]
mod rdfc_tests;
#[cfg(test)]
mod small_graphs;
