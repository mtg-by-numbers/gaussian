//! What the engine answers wrongly today inside a payment (`payment_window_search`): the issue, what
//! is wrong and at which question, and each payment with how often. A payment is the mode, the board
//! in slot order with what it starts with, and its black, red, green and generic pips. Rows are only
//! deleted, or their numbers lowered.

pub const TWO: &[(u32, &str, &str)] = &[
];
pub const TAPS: &[(u32, &str, &str)] = &[
];
pub const THREE: &[(u32, &str, &str)] = &[
    (6734, "DEAD sacrifice", "Delve DOLL BLOOM KILN 0211*2"),
    (
        6734,
        "DEAD sacrificing-source",
        "Convoke CENSER MOSS VAULT+r 3001*1, Convoke SPIRE PEAT TOMB 0203*1, \
         Convoke VAULT CAIRN SIEVE+B 1121*1",
    ),
    (
        6734,
        "DEAD source",
        "Delve SIEVE CAIRN WITCH 2011*2",
    ),
];

/// A source that turns one mana into one of any colour. Main lists the same losing answers.
pub const SWAPS: &[(u32, &str, &str)] = &[
];
/// Of abilities with a cost of their own: the plays no run of listed answers finishes.
pub const OWN: &[(u32, &str, &str)] = &[
];
