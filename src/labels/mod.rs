//! Labels for the blank nodes that cannot be nested where they are used.

mod assign;
mod component;
mod connect;
mod content;
mod explore;
mod line;
mod mentions;
mod permutations;
mod rdfc;
mod relabel;
mod scope;
mod work;

pub(crate) use {
    assign::Labelled,
    mentions::{Mentions, Renames},
    relabel::Relabelling,
    scope::LabelScope,
};

#[cfg(test)]
mod rdfc_tests;
