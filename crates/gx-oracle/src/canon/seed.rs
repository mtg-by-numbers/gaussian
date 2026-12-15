/// SplitMix64 golden-ratio increment.
pub const GOLDEN: u64 = 0x9e37_79b9_7f4a_7c15;

/// One SplitMix64 step from state `x`.
pub const fn splitmix64(x: u64) -> u64 {
    let z = x.wrapping_add(GOLDEN);
    let z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Combining step: `splitmix64(a ^ splitmix64(b))`.
pub const fn mix(a: u64, b: u64) -> u64 {
    splitmix64(a ^ splitmix64(b))
}

/// Seat seed: `game_seed ^ (seat + 1)`.
pub const fn seat_seed(game_seed: u64, seat: u8) -> u64 {
    game_seed ^ (seat as u64 + 1)
}

/// Decision seed: `mix(seat_seed(game_seed, seat), ordinal)`.
pub const fn decision_seed(game_seed: u64, seat: u8, ordinal: u64) -> u64 {
    mix(seat_seed(game_seed, seat), ordinal)
}

/// Domain-separated child stream: `mix(parent, tag)`.
pub const fn child(parent: u64, tag: u64) -> u64 {
    mix(parent, tag)
}

/// `j`-th stream of a family: `child(child(parent, tag), j)`.
pub const fn stream(parent: u64, tag: u64, j: u64) -> u64 {
    child(child(parent, tag), j)
}

/// Reduces a 64-bit hash `h` into `0..bound` by multiply-shift (`0` if `bound == 0`).
pub const fn reduce(h: u64, bound: u32) -> u32 {
    (((h >> 32) * (bound as u64)) >> 32) as u32
}

/// Stateless salted draw matching `gx_policy::draw`.
pub const fn draw(game_seed: u64, seat: u8, ordinal: u64, salt: u64, bound: u32) -> u32 {
    let d = decision_seed(game_seed, seat, ordinal);
    reduce(child(d, salt), bound)
}
