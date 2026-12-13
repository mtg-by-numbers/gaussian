//! `gx-state::scratch`: the per-thread Scratch layout: walk, solver, staging (D2).
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! One buffer of transient working memory per thread, owned by the caller of
//! `step()` and `apply()`, never forked, never part of the store or `derived`
//! (D2; 14, "Scratch"). Its regions are the "Scratch" rows of 01's byte ledger,
//! in ledger order; [`n4`] and [`n8`] are the four- and eight-seat layouts,
//! named generically as [`Scratch<N, S>`].

use crate::store::{Dims, Layout};

/// `Scratch` at N seats and S slots: `Scratch<4, 640>` or `Scratch<8, 1280>`.
pub type Scratch<const N: usize, const S: usize> = <Dims<N, S> as Layout>::Scratch;

/// Staged rows a replacement batch holds in phase 1 (`gx-core::replace::MAX_ROWS`, 07).
pub const REPL_ROWS: usize = 384;

/// Words in one replacement applied set (`gx-view::repl_index::MAX_E / 64`, 07).
pub const REPL_SET_WORDS: usize = 5;

macro_rules! scratch {
    ($m:ident, $s:literal) => {
        #[doc = concat!("`Scratch` at S=", stringify!($s), " (01 ledger, \"Scratch\").")]
        pub mod $m {
            use super::{REPL_ROWS, REPL_SET_WORDS};

            /// Words of the grant table: the count, then as many records as the
            /// grant pool holds items (S/2 entries of six, less the header),
            /// and one spare word so the next region stays 8-aligned.
            pub const GRANT_WORDS: usize = 6 * (S / 2 - 1) + 2;
            use crate::store::d03_events_journal::Event;
            use crate::store::d06_layers::{CeEntry, ChEntry};
            use crate::store::d10_combat::{FlowArc, FlowNode};

            /// Slot count.
            pub const S: usize = $s;

            /// Per-thread working memory; nothing in it survives a decision (D2).
            #[repr(C)]
            #[derive(Clone, Copy)]
            pub struct Scratch {
                /// Layer walk copies: working `ChEntry` per object in R (06): 56 B x S.
                pub walk: [ChEntry; S],
                /// Layer walk started bits (06): S/2 bits.
                pub walk_started: [u32; S / 64],
                /// Walk-made entries (06): 32 B x 64.
                pub walk_made: [CeEntry; 64],
                /// Walk member sets (06): S bits x 64.
                pub walk_members: [[u32; S / 32]; 64],
                /// Granted trigger routines a `chars` walk records in layer 6
                /// (06 "Granted abilities"): 4 B x (6 (S/2 - 1) + 2), one word
                /// for each item the grant pool can hold, the count and a spare. Word 0
                /// is the count; each of the rest is one grant, `kind << 27 |
                /// slot << 16 | routine`, in walk order.
                pub grants: [u32; GRANT_WORDS],
                /// Can't-have masks per object in R (06): 16 B x S.
                pub cant_have: [[u32; 4]; S],
                /// Combat solver nodes (10): 12 B x S.
                pub nodes: [FlowNode; S],
                /// Combat solver arcs (10): 12 B x 8S.
                pub arcs: [FlowArc; 8 * S],
                /// ETB projection (07): 56 B x S/32.
                pub etb: [ChEntry; S / 32],
                /// Legal list action codes (04): 4 B x 1,024.
                pub legal: [u32; 1024],
                /// Legal list tag (04): 16 B.
                pub legal_tag: [u8; 16],
                /// Loop-check ranks (04): 4 B x (S + S/4).
                pub ranks: [u32; S + S / 4],
                /// Payload staging: shuffle orders, multi-object lists (03): 2 B x S.
                pub staging: [u16; S],
                /// Batch phase 1 staged rows (03): 16 B x S/2.
                pub staged: [Event; S / 2],
                /// Batch phase 2 LKI copies (03, 08): 56 B x S/8, 20 per seat.
                /// 01 "Bookkeeping worst cases": the wipe's 10 departures per
                /// seat, twice over for a batch that also moves 10 objects per
                /// seat out of a graveyard (leaves-the-graveyard looks back too,
                /// CR 603.10a).
                pub lki_copies: [ChEntry; S / 8],
                /// Batch phase 2 look-back matches: entry, member, LKI index (08):
                /// 8 B x S/4, one per pending row (40 per seat: the wipe's four
                /// death triggers for each of 10 permanents per seat).
                pub matches: [[u16; 4]; S / 4],
                /// Hall-test zeta tables: four attribute bins and demand (05): 5 x 64 x 2 B.
                pub zeta: [[u16; 64]; 5],
                /// Replacement batch rows and their applied sets (07): 16 B + 40 B x 384 = 21,504 B.
                pub repl_ev: [Event; REPL_ROWS],
                /// Replacement batch applied sets (07): 40 B x 384 = 15,360 B.
                pub repl_applied: [[u64; REPL_SET_WORDS]; REPL_ROWS],
            }

            impl Scratch {
                /// Every byte zero.
                pub const ZERO: Self = Self {
                    walk: [ChEntry::ZERO; S],
                    walk_started: [0; S / 64],
                    walk_made: [CeEntry::ZERO; 64],
                    walk_members: [[0; S / 32]; 64],
                    grants: [0; GRANT_WORDS],
                    cant_have: [[0; 4]; S],
                    nodes: [FlowNode::ZERO; S],
                    arcs: [FlowArc::ZERO; 8 * S],
                    etb: [ChEntry::ZERO; S / 32],
                    legal: [0; 1024],
                    legal_tag: [0; 16],
                    ranks: [0; S + S / 4],
                    staging: [0; S],
                    staged: [Event::ZERO; S / 2],
                    lki_copies: [ChEntry::ZERO; S / 8],
                    matches: [[0; 4]; S / 4],
                    zeta: [[0; 64]; 5],
                    repl_ev: [Event::ZERO; REPL_ROWS],
                    repl_applied: [[0; REPL_SET_WORDS]; REPL_ROWS],
                };
            }
        }
    };
}

scratch!(n2, 320);
scratch!(n4, 640);
scratch!(n8, 1280);
