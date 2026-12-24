//! What the listing answers wrongly today (`payable_search`, #6704): a board, and each cost with how
//! many of its questions (slot orders, flexible sources off and on) are answered wrongly. A cost is
//! its black, red, green and generic pips, one digit each; `!` is listed and cannot be paid, without
//! it can be paid and is not listed. Rows are only deleted, or their numbers lowered.

pub const PAIRS: &[(&str, &str)] = &[];
pub const THREES: &[(&str, &str)] = &[];

/// By spell and direction, for the larger search.
pub const LARGER: &[(&str, &str, u32)] = &[];
