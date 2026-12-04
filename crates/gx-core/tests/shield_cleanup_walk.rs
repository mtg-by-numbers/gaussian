//! The cleanup walk `stage_shield_ends` makes (CR 514.2, 615.1; 07 "Shield
//! lifetime"): it ends every live end-of-turn shield row in ascending order,
//! whatever word of the free mask the row sits in and whether it is the
//! pool's last row, and it stages nothing at all when no shield is live (the
//! case almost every cleanup takes). This pins the rows and their order, so
//! the cheap walk (the set bits of the used words, the last word masked to the
//! pool's rows) can replace the per-row test only if it finds the same rows.
//!
//! The shield pool is `S/16` rows: 40 at four seats (rows 0 and 31 in the
//! first free-mask word, 32 and 39 in the second, 39 the pool's last row) and
//! 80 at eight seats (a third word with 16 rows, its last row 79).

gx_alloc::install!();

use gx_core::control::leave::{Ends, stage_shield_ends};
use gx_core::control::{Ctx, Env, StoreRng};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::NoJournal;
use gx_state::store::d07_replacement::Shield;
use gx_view::derive::NoProgram;

macro_rules! suite {
    ($m:ident, $rows:expr) => {
        mod $m {
            use super::*;
            use gx_state::scratch::$m::Scratch;
            use gx_state::store::$m as lay;

            type St = lay::Store;
            type Dv = lay::Derived;

            /// The rows the walk must find: one per free-mask word, and the
            /// pool's last row (inside the mask's part word).
            const ROWS: [usize; 4] = $rows;

            struct World {
                g: Box<St>,
                d: Box<Dv>,
                x: Box<Scratch>,
            }

            impl World {
                fn new() -> Self {
                    Self {
                        g: Box::new(St::EMPTY),
                        d: Box::new(Dv::ZERO),
                        x: Box::new(Scratch::ZERO),
                    }
                }

                /// Takes shield row `k`, live with a prevention amount.
                fn shield(&mut self, k: usize) {
                    self.g.shields_free[k / 32] &= !(1 << (k % 32));
                    self.g.shields[k] = Shield {
                        recipient: 1,
                        remaining: 2,
                        ..Shield::ZERO
                    };
                }

                /// Stages the cleanup's shield ends into the scratch's row
                /// buffer and returns how many rows it wrote.
                fn stage(&mut self) -> usize {
                    let mut src = StoreRng;
                    let mut log = ();
                    let mut env = Env::new(&mut src, &NoProgram, &mut *self.x);
                    let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(
                        &mut *self.g,
                        &mut *self.d,
                        &mut log,
                        &mut env,
                    );
                    stage_shield_ends(&mut cx, 0, Ends::Cleanup).unwrap()
                }
            }

            #[test]
            fn cleanup_ends_every_live_shield_row_ascending() {
                assert_eq!(ROWS[3], lay::S / 16 - 1, "the pool's last row");
                let mut w = World::new();
                for &k in &ROWS {
                    w.shield(k);
                }
                let armed = gx_alloc::check::arm();
                let n = w.stage();
                assert_eq!(armed.disarm(), 0);
                assert_eq!(n, ROWS.len());
                let got: [u32; 4] = core::array::from_fn(|i| w.x.staged[i].c());
                assert_eq!(
                    got,
                    ROWS.map(|k| k as u32),
                    "one `ShieldEnd` per live row, ascending"
                );
                for ev in &w.x.staged[..n] {
                    assert_eq!(ev.event_kind(), Some(K::ShieldEnd));
                }
            }

            /// A store with no shield live stages nothing: almost every
            /// cleanup.
            #[test]
            fn cleanup_with_no_shield_stages_nothing() {
                let mut w = World::new();
                let armed = gx_alloc::check::arm();
                let n = w.stage();
                assert_eq!(armed.disarm(), 0);
                assert_eq!(n, 0, "no live shield, no row");
                assert_eq!(w.x.staged[0], Event::ZERO);
            }

            /// A freed row is skipped: only the rows still in use end.
            #[test]
            fn cleanup_skips_a_freed_row() {
                let mut w = World::new();
                for &k in &ROWS {
                    w.shield(k);
                }
                w.g.shields_free[ROWS[1] / 32] |= 1 << (ROWS[1] % 32);
                let n = w.stage();
                assert_eq!(n, ROWS.len() - 1);
                let got: [u32; 3] = core::array::from_fn(|i| w.x.staged[i].c());
                assert_eq!(got, [ROWS[0] as u32, ROWS[2] as u32, ROWS[3] as u32]);
            }
        }
    };
}

suite!(n4, [0, 31, 32, 39]);
suite!(n8, [0, 31, 32, 79]);
