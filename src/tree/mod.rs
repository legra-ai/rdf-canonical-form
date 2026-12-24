//! One top-level subject with the blank nodes nested in it.

mod build;
mod collection;
mod encode;
mod node;
mod sort;
mod subject;

pub use {
    collection::CollectionLoss,
    node::{NodeId, Property, Value},
    subject::SubjectTree,
};

#[cfg(test)]
mod oracle;
