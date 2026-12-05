//! A fixture for tools/static/no_alloc.sh: only mutant.rs may name std, so other.rs fails.
#![no_std]

mod mutant;
mod other;
