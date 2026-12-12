//! Dungeons (CR 309, 701.49).
//!
//! A group of `Program`'s methods, assembled into the one trait body by
//! `part.rs` (`program.rs` explains the scheme).

macro_rules! items {
    () => {
        /// The dungeons a venture picks from: each card with its room graph
        /// (CR 309.2, 701.49a). Empty by default.
        fn dungeons(&self) -> &[gx_prog::dungeon::Dungeon] {
            &[]
        }
    };
}

pub(in crate::ce::part) use items;
