//! One top-level subject with the blank nodes nested in it.

mod build;
mod collection;
mod content_key;
mod encode;
mod node;
mod sort;
mod subject;
mod value;

pub use {
    collection::CollectionLoss,
    node::{NodeId, Property},
    subject::SubjectTree,
    value::Value,
};

#[cfg(test)]
mod oracle;
