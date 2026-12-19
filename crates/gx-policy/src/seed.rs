//! The seeding contract: one primitive, every stream a child of it.
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`).
//!
//! Everything a policy, a search or a driver draws from comes out of this
//! module, and nothing here carries generator state: a stream is a pure
//! function of its inputs, so a game replays and a fork re-derives the same
//! numbers.
//!
//! - [`splitmix64`]: one SplitMix64 step from state `x` (add the
//!   golden-ratio increment [`GOLDEN`], then the finaliser).
//! - [`mix`]`(a, b) = splitmix64(a ^ splitmix64(b))`: the one combining step.
//! - [`game_seed`]`(base, game) = splitmix64(base ^ game)`: game number
//!   `game` of a series, never the number itself (`docs/seeding.md`).
//! - [`seat_seed`]`(game_seed, seat) = game_seed ^ (seat + 1)`.
//! - [`decision_seed`]`(game_seed, seat, ordinal) = mix(seat_seed, ordinal)`.
//! - [`child`]`(parent, tag) = mix(parent, tag)`: a domain-separated stream,
//!   with one constant per use in [`tag`]. [`stream`] adds an index
//!   (simulation `j`): `child(child(parent, tag), j)`.
//!
//! `golden/seed.tsv` holds the vectors, a plain data file the Go side reads
//! too; `tests/seed.rs` checks every row.

/// The SplitMix64 increment (the golden ratio, 64 bits).
pub const GOLDEN: u64 = 0x9e37_79b9_7f4a_7c15;

/// One SplitMix64 step from state `x`: the output of a generator whose
/// state was `x` before the step.
pub const fn splitmix64(x: u64) -> u64 {
    let z = x.wrapping_add(GOLDEN);
    let z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// The one combining step: `splitmix64(a ^ splitmix64(b))`.
pub const fn mix(a: u64, b: u64) -> u64 {
    splitmix64(a ^ splitmix64(b))
}

/// The base of the numbered series every harness plays: game `n` of `pair`,
/// `inspect`, `leaf_screen` and every replay is [`game_seed`]`(NUMBERED, n)`,
/// so a game named by its number is the same game in each of them.
pub const NUMBERED: u64 = 0;

/// The seed of game number `game` of the series `base`:
/// `splitmix64(base ^ game)`. Seat seeds are an XOR with a small constant,
/// so consecutive raw numbers share seat streams; the hash spreads them.
pub const fn game_seed(base: u64, game: u64) -> u64 {
    splitmix64(base ^ game)
}

/// Seat `seat`'s seed in a game: the game seed XOR (seat index + 1).
pub const fn seat_seed(game_seed: u64, seat: u8) -> u64 {
    game_seed ^ (seat as u64 + 1)
}

/// The seed of one decision: `mix(seat_seed, ordinal)`, where `ordinal` is
/// the seat's decision count in the game.
pub const fn decision_seed(game_seed: u64, seat: u8, ordinal: u64) -> u64 {
    mix(seat_seed(game_seed, seat), ordinal)
}

/// A domain-separated child of `parent`: `mix(parent, tag)`. `tag` is one
/// of [`tag`]'s constants.
pub const fn child(parent: u64, tag: u64) -> u64 {
    mix(parent, tag)
}

/// The `j`th stream of a family: `child(child(parent, tag), j)` (simulation
/// `j`, the `j`th redeal).
pub const fn stream(parent: u64, tag: u64, j: u64) -> u64 {
    child(child(parent, tag), j)
}

/// The tag of every child stream, one constant per use. A tag is the
/// eight ASCII bytes of its name, big-endian, zero-padded. A new use adds
/// a line here and a `tag` row to `golden/seed.tsv`; no use shares a tag.
pub mod tag {
    /// One simulation of a search (`stream` index: the simulation number).
    pub const SIMULATION: u64 = u64::from_be_bytes(*b"simulate");
    /// A redeal of hidden cards (`stream` index: the redeal number).
    pub const REDEAL: u64 = u64::from_be_bytes(*b"redeal\0\0");
    /// A chance outcome a driver draws (shuffle, coin, die).
    pub const CHANCE: u64 = u64::from_be_bytes(*b"chance\0\0");
    /// A tie between equal-valued options.
    pub const TIEBREAK: u64 = u64::from_be_bytes(*b"tiebreak");
    /// The `random` baseline's answer.
    pub const RANDOM: u64 = u64::from_be_bytes(*b"random\0\0");
    /// The search's one root candidate drawn from the moves the limit cuts.
    pub const CAND_RANDOM: u64 = u64::from_be_bytes(*b"candrand");

    /// The `coverage` baseline's departure from its default answer.
    pub const COVERAGE: u64 = u64::from_be_bytes(*b"coverage");

    /// Every tag with its name: the table `golden/seed.tsv` repeats.
    pub const ALL: [(&str, u64); 7] = [
        ("simulation", SIMULATION),
        ("redeal", REDEAL),
        ("chance", CHANCE),
        ("tiebreak", TIEBREAK),
        ("random", RANDOM),
        ("candrand", CAND_RANDOM),
        ("coverage", COVERAGE),
    ];
}
