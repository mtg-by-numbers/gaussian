#!/usr/bin/env python3
"""Python twin of gaussian's SplitMix64 seeding contract (crates/gx-policy/src/seed.rs).

Design: docs/hld/12-state-blob.md (X13). Golden vectors: crates/gx-policy/golden/seed.tsv.
No stdlib `random` import is allowed anywhere under tools/xengine/fuzz/.
"""

MASK64 = (1 << 64) - 1
GOLDEN = 0x9E3779B97F4A7C15


def tag_u64(label):
    """Encode an ASCII tag (at most 8 bytes) big-endian, zero-padded to u64."""
    raw = label.encode("ascii") if isinstance(label, str) else bytes(label)
    if len(raw) > 8:
        raise ValueError(f"tag {label!r} exceeds 8 bytes")
    return int.from_bytes(raw.ljust(8, b"\x00"), "big")


# Matches crates/gx-policy/src/seed.rs::tag::ALL and golden/seed.tsv.
TAGS = {
    "simulation": tag_u64(b"simulate"),
    "redeal": tag_u64(b"redeal"),
    "chance": tag_u64(b"chance"),
    "tiebreak": tag_u64(b"tiebreak"),
    "random": tag_u64(b"random"),
    "candrand": tag_u64(b"candrand"),
    "coverage": tag_u64(b"coverage"),
}


def splitmix64(x):
    """One SplitMix64 step from state `x` (increment GOLDEN, then finaliser)."""
    z = ((x & MASK64) + GOLDEN) & MASK64
    z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & MASK64
    z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & MASK64
    return (z ^ (z >> 31)) & MASK64


# The base of a numbered series (crates/gx-policy/src/seed.rs::NUMBERED).
NUMBERED = 0


def game_seed(base, game):
    """The game seed of game number `game` in the series `base`: splitmix64(base ^ game) (docs/seeding.md)."""
    return splitmix64((base ^ game) & MASK64)


def mix(a, b):
    """The one combining step: splitmix64(a ^ splitmix64(b))."""
    return splitmix64((a & MASK64) ^ splitmix64(b))


def seat_seed(game_seed, seat):
    """Seat `seat`'s seed in a game: game_seed ^ (seat + 1)."""
    return ((game_seed & MASK64) ^ ((seat + 1) & MASK64)) & MASK64


def decision_seed(game_seed, seat, ordinal):
    """The seed of one decision: mix(seat_seed(game_seed, seat), ordinal)."""
    return mix(seat_seed(game_seed, seat), ordinal)


def child(parent, tag):
    """A domain-separated child of `parent`: mix(parent, tag)."""
    return mix(parent, tag)


def stream(parent, tag, j):
    """The `j`th stream of a family: child(child(parent, tag), j)."""
    return child(child(parent, tag), j)


def draw(game_seed, seat, ordinal, salt, bound):
    """Matches crates/gx-policy/src/draw.rs: ((child(decision_seed, salt) >> 32) * bound) >> 32."""
    h = child(decision_seed(game_seed, seat, ordinal), salt)
    return (((h >> 32) * (bound & 0xFFFFFFFF)) >> 32) & 0xFFFFFFFF


def below(state, bound):
    """Unbiased draw in [0, bound) via SplitMix64 rejection sampling."""
    if isinstance(bound, bool) or not isinstance(bound, int) or bound <= 0 or bound > (1 << 64):
        raise ValueError(f"bound must be an integer in 1..=2^64, got {bound!r}")
    if bound == 1:
        return 0
    span = 1 << 64
    limit = span - (span % bound)
    s = state & MASK64
    while True:
        u = splitmix64(s)
        if u < limit:
            return u % bound
        s = (s + GOLDEN) & MASK64
