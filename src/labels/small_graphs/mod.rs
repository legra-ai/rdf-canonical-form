//! The rule that the source decides only between nodes that can be swapped, on
//! all small graphs.
//!
//! A graph is right if every order and all names in the source give the same
//! lines after its blank nodes have their places. Two sources of one graph then
//! differ by an automorphism alone. And no two graphs that differ may have the
//! same digests, or the source would decide between them.

mod graph;
mod guided;
mod random;
mod sizes;
mod trees;
