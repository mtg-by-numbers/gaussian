//! `gx-core::payment`: whether and how a cost can be paid, from packed records (CR 601.2g, 601.2h,
//! 602.2b, 605.3a, 118.3).
//!
//! [`table`] holds the records and says what every field means: the rows of a seat, the position a
//! search moves on, the play to be paid. [`step`] is what one step changes, [`search`] whether and how
//! it can be paid; [`board`] is a question with all that it borrows. The builder of the rows is
//! `control::activate::rows`, the play is read by `control::question::packed`, and a step the records
//! do not hold is made there by the rules code itself. Nothing here reads a store.
//!
//! Design: [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md), "Packed rows".

pub mod board;
pub mod search;
pub mod step;
pub mod table;
