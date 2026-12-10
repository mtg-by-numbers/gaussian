//! `repl_index`'s incremental refresh equals a rebuild from zero, byte for
//! byte (07 "Incremental behaviour", "Entry numbering"; D4, D17; #393).
//!
//! A non-quiet refresh no longer clears the whole region: a shield-only
//! change rewrites the shield tail from the kept slot-entry count, and a
//! slot change visits the kept source-slot set, not every slot below the
//! mark. A seeded walk adds and removes replacement sources (creates,
//! moves, ceases, phasing, face-down), shields (CR 615.7) and commander
//! markers (CR 903.3, 903.9b), and after every step the pulled index equals
//! a pull into a zeroed `derived`, at four and eight seats. The engine
//! calls are armed and allocate nothing.

gx_alloc::install!();

use gx_state::event::{EmitDerived, Event, EventKind as K, SEAT_NONE, designation, emit, facet};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::store::d07_replacement::Shield;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::derive::{self, NoProgram, ViewId};
use gx_view::repl_index::{self, stub};

/// Cards the walk creates: replacement sources (one with two entries, a
/// zone-move one, an optional one) and plain cards.
const CARDS: [u16; 8] = [
    stub::DRAW_TWO,
    stub::DOUBLE_PREVENT_ONE,
    stub::DIE_TO_EXILE,
    stub::MAY_ENTER,
    stub::MAY_EXILE_ENTERING,
    stub::NOBODY_LOSES,
    40,
    41,
];

/// Steps per walk.
const STEPS: usize = 400;

fn next(x: &mut u64) -> u64 {
    *x ^= *x << 13;
    *x ^= *x >> 7;
    *x ^= *x << 17;
    *x
}

/// What the walk did, so a walk that never reached a case fails.
#[derive(Default, Debug)]
struct Seen {
    sources: u32,
    shields: u32,
    commanders: u32,
    mixed: u32,
    removed: u32,
}

#[cfg(debug_assertions)]
static FORM_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(debug_assertions)]
fn add_form_delta(totals: &mut [u32; 3], before: [u32; 3]) {
    let after = repl_index::form_counts();
    for i in 0..3 {
        totals[i] += after[i] - before[i];
    }
}

macro_rules! walk {
    ($name:ident, $st:ident, $seed:expr) => {
        #[test]
        fn $name() {
            gx_alloc::alone!();
            use gx_state::scratch::$st::Scratch;
            use gx_state::store::$st::{Derived as Dv, N, Store as St};
            #[cfg(debug_assertions)]
            let _form_guard = FORM_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            #[cfg(debug_assertions)]
            repl_index::reset_form_counts();
            #[cfg(debug_assertions)]
            let mut forms = [0u32; 3];
            let mut g = Box::new(St::EMPTY);
            g.set_rng(&Xoshiro256::from_seed(5));
            // Start in a non-commander format so the first commander designation
            // flips `commander::game_has` from false to true and exercises the
            // incremental-to-full rebuild path after step 0.
            g.header.seat_fields[6] = gx_prog::format::FormatId::Legacy as u8;
            let mut d = Box::new(Dv::ZERO);
            let mut w = Box::new(Scratch::ZERO);
            let mut x: u64 = $seed;
            let mut slots: Vec<u32> = Vec::with_capacity(STEPS);
            let mut seen = Seen::default();
            let bf = zone::battlefield(N);
            for step in 0..STEPS {
                let r = next(&mut x);
                let pick = slots
                    .get((r >> 8) as usize % slots.len().max(1))
                    .copied()
                    .filter(|_| !slots.is_empty());
                let obj = pick.and_then(|s| g.obj(s as u16)).map(|o| o.to_u32());
                let owner = (r >> 16) as usize % N;
                let rows = g.shields.len();
                let row = (r >> 20) as usize % rows;
                let row_free = g.shields_free[row / 32] & (1 << (row % 32)) != 0;
                let armed = gx_alloc::check::arm();
                let em = |g: &mut St, d: &mut Dv, ev: Event| {
                    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).is_ok()
                };
                match r % 10 {
                    0..=2 => {
                        let slot = slots.len() as u32;
                        let card = CARDS[(r >> 24) as usize % CARDS.len()];
                        let to = if r & (1 << 40) != 0 {
                            zone::graveyard(owner)
                        } else {
                            bf
                        };
                        let ev =
                            Event::zone_move(0, slot, pack_dest(to, Pos::Bottom), Cause::Create)
                                .with_b(u32::from(card) | (owner as u32) << 24);
                        if em(&mut g, &mut d, ev) {
                            slots.push(slot);
                            seen.sources += u32::from(card >= stub::FIRST && to == bf);
                        }
                    }
                    3 | 4 => {
                        if let Some(o) = obj {
                            let to = [bf, zone::graveyard(owner), zone::exile(N), zone::NONE]
                                [(r >> 28) as usize % 4];
                            let cause = if to == zone::NONE {
                                Cause::Cease
                            } else {
                                Cause::Effect
                            };
                            let ev = Event::zone_move(0, o, pack_dest(to, Pos::Top), cause);
                            seen.removed += u32::from(em(&mut g, &mut d, ev) && to != bf);
                        }
                    }
                    5 => {
                        if let Some(o) = obj {
                            let st = g.slots[pick.unwrap_or(0) as usize].status;
                            let k = match (r >> 32) % 2 {
                                0 if st & status::PHASED_OUT != 0 => K::PhaseIn,
                                0 => K::PhaseOut,
                                _ if st & status::FACE_DOWN != 0 => K::TurnFaceUp,
                                _ => K::TurnFaceDown,
                            };
                            em(&mut g, &mut d, Event::new(k, 0).with_a(o));
                        }
                    }
                    6 => {
                        if let Some(o) = obj {
                            let on = r & (1 << 33) != 0;
                            let c =
                                u32::from(designation::COMMANDER) | (1 + (r >> 34) as u32 % 2) << 8;
                            let k = if on { K::Designate } else { K::Undesignate };
                            let ev = Event::new(k, 0).with_a(o).with_seat(SEAT_NONE).with_c(c);
                            seen.commanders += u32::from(em(&mut g, &mut d, ev) && on);
                        }
                    }
                    7 | 8 if row_free => {
                        // A new shield on an object or a seat (CR 615.7).
                        let recipient = match obj {
                            Some(o) if r & (1 << 36) != 0 => o,
                            _ => owner as u32,
                        };
                        g.shields[row] = Shield {
                            recipient,
                            remaining: 1 + (r >> 37) as u16 % 4,
                            ..Shield::ZERO
                        };
                        g.shields_free[row / 32] &= !(1 << (row % 32));
                        EmitDerived::regions(&mut *d).bump(facet::SHIELDS);
                        seen.shields += 1;
                    }
                    7 => {
                        let ev = Event::new(K::ShieldUse, 0).with_b(1).with_c(row as u32);
                        em(&mut g, &mut d, ev);
                    }
                    _ if !row_free => {
                        em(
                            &mut g,
                            &mut d,
                            Event::new(K::ShieldEnd, 0).with_c(row as u32),
                        );
                    }
                    _ => {}
                }
                // Some steps stack two changes before the pull.
                let pulled = r & (1 << 44) == 0;
                if pulled {
                    #[cfg(debug_assertions)]
                    let before = repl_index::form_counts();
                    derive::pull(&*g, &mut *d, &NoProgram, &mut *w, ViewId::ReplIndex)
                        .expect("pull");
                    #[cfg(debug_assertions)]
                    add_form_delta(&mut forms, before);
                    assert!(
                        repl_index::numbering_in_order(&*g, &*d, &NoProgram),
                        "step {step}: numbering_in_order"
                    );
                }
                assert_eq!(armed.disarm(), 0, "step {step}");
                if !pulled {
                    continue;
                }
                let mut full = Box::new(Dv::ZERO);
                let armed = gx_alloc::check::arm();
                derive::pull(&*g, &mut *full, &NoProgram, &mut *w, ViewId::ReplIndex)
                    .expect("full");
                assert_eq!(armed.disarm(), 0);
                assert!(
                    d.repl_index == full.repl_index,
                    "step {step}: incremental != rebuild"
                );
                let idx = repl_index::read(&*d).expect("read");
                let live = repl_index::count(&idx.live());
                let shield_entries = (0..live as usize)
                    .filter(|&i| idx.entry(i).shield != repl_index::NIL)
                    .count();
                seen.mixed += u32::from(shield_entries > 0 && (live as usize) > shield_entries);
            }
            assert!(
                seen.sources > 10
                    && seen.shields > 10
                    && seen.commanders > 2
                    && seen.mixed > 10
                    && seen.removed > 10,
                "the walk reached every case: {seen:?}"
            );
            #[cfg(debug_assertions)]
            {
                let [full, slots, shields] = forms;
                println!(
                    "{}: incremental refresh forms: full={full} slots={slots} shields={shields}",
                    stringify!($name)
                );
                assert!(
                    full >= 2 && slots > 10 && shields > 10,
                    "every incremental refresh form ran: full={full} slots={slots} shields={shields}"
                );
            }
        }
    };
}

walk!(
    incremental_index_equals_rebuild_at_four_seats,
    n4,
    0x2545_F491_4F6C_DD1D
);
walk!(
    incremental_index_equals_rebuild_at_eight_seats,
    n8,
    0x9E37_79B9_7F4A_7C15
);
