//! `gx-log`: event logs and replays.
//!
//! Design: [03-events-journal.md](../../../docs/hld/03-events-journal.md); crate graph and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! [`log`] holds the `Full` journal: every 16-byte event row in a ring of
//! one fixed ring of rows, allocated only inside `alloc_scope!(log.ring)`, with the
//! 64-bit chain hash folded over each row and the `Full` journal mark that
//! rollback restores. [`replay`] re-applies a recorded log to its starting
//! store and checks the chain hash and the final store. [`game`] is the
//! `gxgame/1` decision record: a run's games as seeds and choice indices, with
//! a state hash at each turn boundary. [`train`] is the `gxtrain/1`
//! training record beside it: each searched decision's encoder rows, root
//! candidates and values, and each game's result. [`trace`] is the event
//! trace: the `Full` journal written out for a checker, line by line, when a
//! test harness asks.
//!
//! # Chain hash: `gxchain64` version 1
//!
//! The hash is a multiply-rotate fold, not a fixed-key SipHash. It detects
//! divergence between engines and runs; it is not a security boundary (03,
//! "Decisions": chain hash). The fold costs about a dozen integer operations per
//! row, against roughly ten SipHash rounds for a
//! 24-byte message, inside an `emit` budgeted at 30 to 60 instructions. Every
//! step is a bijection of the running hash for a fixed row, and of each row
//! word for a fixed running hash and other word, so two equal-length logs that
//! differ in exactly one 8-byte word of one row always end on different hashes.
//! A row that differs in both words maps 128 bits onto 64 and can collide; the
//! hash detects divergence with high probability there, not with certainty.
//!
//! Every exporter (Rust, Go, Java) computes it bit for bit as follows. All
//! arithmetic is on unsigned 64-bit integers modulo 2^64; `rotl(x, r)` rotates
//! left by `r` bits; `>>` is a logical shift.
//!
//! ```text
//! SEED = 0x6A09E667F3BCC908      the hash of an empty log
//! M1   = 0x9E3779B97F4A7C15
//! M2   = 0xD6E8FEB86659FD93
//!
//! step(h, row):                  row = the event's 16 bytes, Event::to_bytes order
//!     w0 = row[0..8]  read as a little-endian u64
//!     w1 = row[8..16] read as a little-endian u64
//!     h  = rotl(h ^ (w0 * M1), 29) * M2
//!     h  = rotl(h ^ (w1 * M1), 29) * M2
//!     h  = h ^ (h >> 32)
//!     return h
//!
//! chain(rows) = fold step over rows, in log order, starting from SEED
//! ```
//!
//! The row bytes are the event's canonical little-endian form: `kind`,
//! `cause`, `batch` (u16), `a` (u32), `b` (u32), `c` (u24), then the byte
//! holding `seat` (low nibble) and `flags` (high nibble).
//!
//! Golden vectors (pinned by `tests/chain_hash.rs`):
//!
//! | Log | Chain hash |
//! |---|---|
//! | no rows | `0x6a09e667f3bcc908` |
//! | one row of 16 zero bytes | `0xe3855d0319835b6a` |
//! | one row `00 01 02 .. 0f` | `0x2f5b2cee248e9380` |
//! | one row of 16 `ff` bytes | `0xc9b48c739f842fbd` |
//! | the three rows above, zero, ascending, `ff`, in that order | `0xf7ebeee123233546` |
//! | 1,000 rows, byte `j` of row `i` = `((16 i + j) * 37 + 11) mod 256` | `0x1bea16c7e22eec17` |
//! | `step(0, 00 01 02 .. 0f)` | `0x1bd51036c3bb02d3` |

#![forbid(unsafe_code)]

pub mod game;
pub mod log;
pub mod replay;
pub mod trace;
pub mod train;
