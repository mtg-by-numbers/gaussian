//! `derive` and the seat SBA checks of `sba_cand`: incremental refresh equals
//! a full recompute after every `emit`, across rollback and fork, with no work
//! when nothing is dirty and no allocation (docs/hld/09-sba.md "Refresh",
//! "Invariants and verify"; 06 "Flow"; 03 "Incremental behaviour"; D4, D6,
//! D11; CR 704.5a, 704.5b, 704.5c, 704.6c, 903.10a; issue #75).

gx_alloc::install!();

use gx_state::event::{EmitDerived, Event, EventKind, counter, emit, facet, open_mark, rollback};
use gx_state::journal::{NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::store::{n4, n8};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::derive::{self, DeriveError, NoProgram, Pull, ViewId};
use gx_view::sba_cand::{self, SeatCheck, SeatSets};
use std::sync::{Mutex, MutexGuard};

type St = n4::Store;
type Dv = n4::Derived;
const N: usize = n4::N;

/// One `Scratch` per seat count, shared by the tests (D2: the caller owns it).
static SCRATCH4: Mutex<gx_state::scratch::n4::Scratch> =
    Mutex::new(gx_state::scratch::n4::Scratch::ZERO);
static SCRATCH8: Mutex<gx_state::scratch::n8::Scratch> =
    Mutex::new(gx_state::scratch::n8::Scratch::ZERO);

fn sc4() -> MutexGuard<'static, gx_state::scratch::n4::Scratch> {
    SCRATCH4.lock().unwrap_or_else(|e| e.into_inner())
}
fn sc8() -> MutexGuard<'static, gx_state::scratch::n8::Scratch> {
    SCRATCH8.lock().unwrap_or_else(|e| e.into_inner())
}

fn em<J: gx_state::journal::Journal>(g: &mut St, d: &mut Dv, ev: Event) -> bool {
    emit::<J, (), St>(g, d, &mut (), &ev, &[]).is_ok()
}

/// Four seats at 20 life, each with a small library and two battlefield objects.
fn game(lib: u32) -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut slot = 0u32;
    for s in 0..N {
        for _ in 0..lib {
            let ev = Event::zone_move(
                0,
                slot,
                pack_dest(zone::library(s), Pos::Bottom),
                Cause::Create,
            )
            .with_b(slot | (s as u32) << 24);
            assert!(em::<NoJournal>(&mut g, &mut d, ev));
            slot += 1;
        }
        for _ in 0..2 {
            let ev = Event::zone_move(
                0,
                slot,
                pack_dest(zone::battlefield(N), Pos::Bottom),
                Cause::Create,
            )
            .with_b(slot | (s as u32) << 24);
            assert!(em::<NoJournal>(&mut g, &mut d, ev));
            slot += 1;
        }
        assert!(em::<NoJournal>(
            &mut g,
            &mut d,
            Event::gain_life(0, s as u8, 20, 0)
        ));
    }
    (g, d)
}

/// The `DamageDealt` fold is not built in gx-state yet (CR 903.10a): this
/// stands in for it, writing the matrix cell, setting dirty `CMDR_DAMAGE` on
/// the victim and bumping its generation as `emit` will.
fn commander_damage(g: &mut St, d: &mut Dv, victim: usize, cell: usize, n: u8) {
    let c = &mut g.cmd_damage[victim][cell];
    *c = c.saturating_add(n);
    let mut r = d.regions();
    r.set_dirty_seat(victim, facet::CMDR_DAMAGE);
    r.bump(facet::CMDR_DAMAGE);
}

fn poison(seat: u8, n: u32, add: bool) -> Event {
    let k = if add {
        EventKind::AddCounters
    } else {
        EventKind::RemoveCounters
    };
    Event::new(k, 0)
        .with_seat(seat)
        .with_c(counter::POISON as u32 | n << 8)
}

fn draw(g: &St, seat: usize) -> Event {
    let top = g.zone_slots(zone::library(seat)).first().copied();
    let a = top.and_then(|s| g.obj(s)).map_or(0, |r| r.to_u32());
    Event::draw(0, seat as u8, a)
}

/// One random event among those that write the seat checks' inputs, plus
/// noise that writes none of them (taps, zone moves).
fn random_event(g: &St, rng: &mut Xoshiro256) -> Option<Event> {
    let seat = rng.below(N as u32) as u8;
    Some(match rng.below(11) {
        0 | 1 => Event::lose_life(0, seat, rng.below(9), 0),
        2 | 3 => Event::gain_life(0, seat, rng.below(9), 0),
        10 => poison(seat, rng.below(4), true),
        4 => poison(seat, rng.below(4), false),
        9 => poison(seat, rng.below(4), false),
        5 => draw(g, seat as usize),
        6 => {
            if rng.below(400) != 0 {
                return None;
            }
            Event::new(EventKind::SeatLeaves, 0).with_b(1 << seat)
        }
        _ => {
            let bf = g.zone_slots(zone::battlefield(N));
            let s = *bf.get(rng.below(bf.len().max(1) as u32) as usize)?;
            let o = g.obj(s)?.to_u32();
            if rng.below(2) == 0 {
                Event::tap(0, o)
            } else {
                Event::untap(0, o)
            }
        }
    })
}

fn current(g: &St, d: &mut Dv) -> SeatSets {
    sba_cand::pull(g, d, &NoProgram, &mut *sc4())
        .expect("sba_cand is built")
        .seat_sets()
}

/// After every emit of a seeded random sequence, the incremental `sba_cand`
/// equals a full recompute from the store (09 "Invariants and verify").
#[test]
fn incremental_equals_full_recompute_after_every_emit() {
    for seed in 1..=4u64 {
        let (mut g, mut d) = game(6);
        let mut rng = Xoshiro256::from_seed(seed);
        let (mut last, mut changes, mut seen) = (SeatSets::default(), 0, 0u32);
        let armed = gx_alloc::check::arm();
        for step in 0..1500 {
            if step % 97 == 0 {
                let victim = rng.below(2) as usize;
                let cell = rng.below(2) as usize;
                commander_damage(&mut g, &mut d, victim, cell, rng.below(12) as u8);
            } else if let Some(ev) = random_event(&g, &mut rng) {
                em::<NoJournal>(&mut g, &mut d, ev);
            }
            let now = current(&g, &mut d);
            assert_eq!(now, sba_cand::recompute(&*g), "seed {seed} step {step}");
            if now != last {
                changes += 1;
            }
            seen |= now.summary;
            last = now;
        }
        assert_eq!(armed.disarm(), 0);
        // The sequence exercised every built seat check, set and cleared.
        assert!(changes >= 20, "seed {seed}: {changes} changes");
        let built = SeatCheck::Life.summary_bit()
            | SeatCheck::DrewEmpty.summary_bit()
            | SeatCheck::Poison.summary_bit()
            | SeatCheck::CommanderDamage.summary_bit();
        assert_eq!(seen, built, "seed {seed}");
    }
}

/// Pulling only every few emits, so dirty bits and generations pile up
/// between refreshes, still matches the recompute.
#[test]
fn sparse_pulls_match_the_recompute() {
    let (mut g, mut d) = game(4);
    let mut rng = Xoshiro256::from_seed(99);
    let armed = gx_alloc::check::arm();
    for step in 0..2000 {
        if let Some(ev) = random_event(&g, &mut rng) {
            em::<NoJournal>(&mut g, &mut d, ev);
        }
        if rng.below(5) == 0 {
            assert_eq!(current(&g, &mut d), sba_cand::recompute(&*g), "step {step}");
        }
    }
    assert_eq!(armed.disarm(), 0);
}

/// Rollback to an undo mark leaves `sba_cand` correct: the restored seats are
/// dirty with higher generations, so the next pull refreshes them (D6, D11),
/// whether or not the view was pulled inside the mark. A fork taken inside
/// the mark rolls back the same way.
#[test]
fn rollback_leaves_sba_cand_correct() {
    for seed in 10..14u64 {
        let (mut g, mut d) = game(5);
        let mut rng = Xoshiro256::from_seed(seed);
        let armed = gx_alloc::check::arm();
        for round in 0..30 {
            let at_mark = current(&g, &mut d);
            let gen_mark = derive::view_generation(&*d, ViewId::SbaCand);
            let h = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
            let mut fork: Option<(St, Dv)> = None;
            for i in 0..12 {
                if let Some(ev) = random_event(&g, &mut rng) {
                    em::<Undo>(&mut g, &mut d, ev);
                }
                if i == 6 {
                    fork = Some((*g, *d));
                }
                if rng.below(3) == 0 {
                    assert_eq!(current(&g, &mut d), sba_cand::recompute(&*g));
                }
            }
            rollback::<Undo, (), St>(&mut g, &mut d, &mut (), h, &mut [], &[]).unwrap();
            assert_eq!(
                current(&g, &mut d),
                sba_cand::recompute(&*g),
                "seed {seed} round {round}"
            );
            assert_eq!(current(&g, &mut d), at_mark);
            assert!(derive::view_generation(&*d, ViewId::SbaCand) >= gen_mark);
            if let Some((mut fg, mut fd)) = fork {
                rollback::<Undo, (), St>(&mut fg, &mut fd, &mut (), h, &mut [], &[]).unwrap();
                assert_eq!(current(&fg, &mut fd), at_mark);
            }
            if round % 3 == 0 {
                // Keep some rounds' writes so the next rounds start elsewhere.
                for _ in 0..4 {
                    if let Some(ev) = random_event(&g, &mut rng) {
                        em::<NoJournal>(&mut g, &mut d, ev);
                    }
                }
                assert_eq!(current(&g, &mut d), sba_cand::recompute(&*g));
            }
        }
        assert_eq!(armed.disarm(), 0);
    }
}

/// A pull with nothing written since the last does no work: one stamp
/// compare, no refresh, no view generation bump. A tap changes `chars`
/// (its status bits), which the object checks read, so it refreshes and
/// re-tests the slots, never a seat; a life change re-tests exactly one seat
/// and no slot, and the refresh takes its dirty bits.
#[test]
fn no_work_when_nothing_is_dirty() {
    let (mut g, mut d) = game(3);
    let armed = gx_alloc::check::arm();
    let first = derive::pull(&*g, &mut *d, &NoProgram, &mut *sc4(), ViewId::SbaCand).unwrap();
    assert!(matches!(first, Pull::Refreshed { views, .. } if views & ViewId::SbaCand.bit() != 0));
    for _ in 0..100 {
        assert_eq!(
            derive::pull(&*g, &mut *d, &NoProgram, &mut *sc4(), ViewId::SbaCand),
            Ok(Pull::Fresh)
        );
    }
    let bf = g.zone_slots(zone::battlefield(N))[0];
    let o = g.obj(bf).unwrap().to_u32();
    let summary = sba_cand::pull(&*g, &mut *d, &NoProgram, &mut *sc4())
        .unwrap()
        .summary();
    assert!(em::<NoJournal>(&mut g, &mut d, Event::tap(0, o)));
    let p = derive::pull(&*g, &mut *d, &NoProgram, &mut *sc4(), ViewId::SbaCand).unwrap();
    assert!(
        matches!(p, Pull::Refreshed { views, .. } if views == ViewId::Chars.bit()),
        "{p:?}"
    );
    let after = sba_cand::pull(&*g, &mut *d, &NoProgram, &mut *sc4()).unwrap();
    assert_eq!(after.summary(), summary, "a tap needs no action");
    let gen0 = derive::view_generation(&*d, ViewId::SbaCand);

    assert!(em::<NoJournal>(
        &mut g,
        &mut d,
        Event::lose_life(0, 2, 3, 0)
    ));
    assert_eq!(d.regions().dirty_seat(2) & facet::LIFE, facet::LIFE);
    let p = derive::pull(&*g, &mut *d, &NoProgram, &mut *sc4(), ViewId::SbaCand).unwrap();
    assert!(
        // One seat and no slot: life changes no slot (09 "Incremental behaviour").
        matches!(p, Pull::Refreshed { entries, .. } if entries == 1),
        "{p:?}"
    );
    assert!(derive::view_generation(&*d, ViewId::SbaCand) > gen0);
    // Taken: only the facets the view reads. LIFE_TALLY stays for its readers.
    let left = d.regions().dirty_seat(2);
    assert_eq!(left & sba_cand::SEAT_INPUTS, 0);
    assert_ne!(left & facet::LIFE_TALLY, 0);
    assert_eq!(
        derive::pull(&*g, &mut *d, &NoProgram, &mut *sc4(), ViewId::SbaCand),
        Ok(Pull::Fresh)
    );
    assert_eq!(armed.disarm(), 0);
}

/// The seat SBA checks against their CR conditions, one by one.
#[test]
fn seat_checks_follow_their_rules() {
    let (mut g, mut d) = game(1);
    let armed = gx_alloc::check::arm();
    let v = sba_cand::pull(&*g, &mut *d, &NoProgram, &mut *sc4()).unwrap();
    assert_eq!(v.summary(), 0, "a fresh game needs no action");

    // CR 704.5a: life 0 or less.
    assert!(em::<NoJournal>(
        &mut g,
        &mut d,
        Event::lose_life(0, 1, 20, 0)
    ));
    assert_eq!(
        sba_cand::pull(&*g, &mut *d, &NoProgram, &mut *sc4())
            .unwrap()
            .seats(SeatCheck::Life),
        0b0010
    );
    assert!(em::<NoJournal>(
        &mut g,
        &mut d,
        Event::lose_life(0, 1, 5, 0)
    ));
    assert_eq!(
        sba_cand::pull(&*g, &mut *d, &NoProgram, &mut *sc4())
            .unwrap()
            .seats(SeatCheck::Life),
        0b0010
    );
    assert!(em::<NoJournal>(
        &mut g,
        &mut d,
        Event::gain_life(0, 1, 6, 0)
    ));
    let v = sba_cand::pull(&*g, &mut *d, &NoProgram, &mut *sc4()).unwrap();
    assert_eq!(v.seats(SeatCheck::Life), 0);
    assert_eq!(v.summary(), 0);

    // CR 704.5b, 121.4: draw from an empty library; the first draw empties it.
    let ev = draw(&g, 3);
    assert!(em::<NoJournal>(&mut g, &mut d, ev));
    assert_eq!(
        sba_cand::pull(&*g, &mut *d, &NoProgram, &mut *sc4())
            .unwrap()
            .seats(SeatCheck::DrewEmpty),
        0
    );
    let ev = draw(&g, 3);
    assert!(em::<NoJournal>(&mut g, &mut d, ev));
    let v = sba_cand::pull(&*g, &mut *d, &NoProgram, &mut *sc4()).unwrap();
    assert_eq!(v.seats(SeatCheck::DrewEmpty), 0b1000);
    assert_eq!(v.summary(), SeatCheck::DrewEmpty.summary_bit());

    // CR 704.5c: ten or more poison counters; nine is not enough.
    assert!(em::<NoJournal>(&mut g, &mut d, poison(0, 9, true)));
    assert_eq!(
        sba_cand::pull(&*g, &mut *d, &NoProgram, &mut *sc4())
            .unwrap()
            .seats(SeatCheck::Poison),
        0
    );
    assert!(em::<NoJournal>(&mut g, &mut d, poison(0, 1, true)));
    assert_eq!(
        sba_cand::pull(&*g, &mut *d, &NoProgram, &mut *sc4())
            .unwrap()
            .seats(SeatCheck::Poison),
        0b0001
    );

    // CR 704.6c, 903.10a: 21 from one commander; 11 + 10 from two does not.
    commander_damage(&mut g, &mut d, 2, 0, 11);
    commander_damage(&mut g, &mut d, 2, 1, 10);
    assert_eq!(
        sba_cand::pull(&*g, &mut *d, &NoProgram, &mut *sc4())
            .unwrap()
            .seats(SeatCheck::CommanderDamage),
        0
    );
    commander_damage(&mut g, &mut d, 2, 0, 10);
    assert_eq!(
        sba_cand::pull(&*g, &mut *d, &NoProgram, &mut *sc4())
            .unwrap()
            .seats(SeatCheck::CommanderDamage),
        0b0100
    );

    // A seat that left the game takes no action (CR 800.4a).
    assert!(em::<NoJournal>(
        &mut g,
        &mut d,
        Event::new(EventKind::SeatLeaves, 0).with_b(0b1001)
    ));
    let v = sba_cand::pull(&*g, &mut *d, &NoProgram, &mut *sc4()).unwrap();
    assert_eq!(v.seats(SeatCheck::DrewEmpty), 0);
    assert_eq!(v.seats(SeatCheck::Poison), 0);
    assert_eq!(v.summary(), SeatCheck::CommanderDamage.summary_bit());
    assert_eq!(v.seat_sets(), sba_cand::recompute(&*g));
    assert_eq!(armed.disarm(), 0);
}

/// Views not built yet compile, keep their dependency order, and report so;
/// `ce`, `chars` (06) and `repl_index` (07) are built.
#[test]
fn views_not_built_report_so() {
    let (g, mut d) = game(1);
    let armed = gx_alloc::check::arm();
    let p = &NoProgram;
    assert!(gx_view::ce::pull(&*g, &mut *d, p, &mut *sc4()).is_ok());
    assert!(gx_view::chars::pull(&*g, &mut *d, p, &mut *sc4()).is_ok());
    // The first view not built in a closure is named.
    assert_eq!(
        gx_view::seat_view::pull(&*g, &mut *d, p, &mut *sc4()),
        Err(DeriveError::NotBuilt(ViewId::SeatView))
    );
    assert!(gx_view::trig_index::pull(&*g, &mut *d, p, &mut *sc4()).is_ok());
    // repl_index is built (07): its closure refreshes ce and chars, and its
    // sources read through `repl_index::stub`.
    assert!(gx_view::repl_index::pull(&*g, &mut *d, p, &mut *sc4()).is_ok());
    assert!(gx_view::mana_potential::pull(&*g, &mut *d, p, &mut *sc4()).is_err());
    assert!(gx_view::cast_cand::pull(&*g, &mut *d, p, &mut *sc4()).is_err());
    for v in ViewId::ALL {
        assert_eq!(
            u16::from(derive::closure(v)) >> (v as u16 + 1),
            0,
            "{v:?} depends only on lower ids"
        );
    }
    // trig_index is built (08): its closure refreshes ce and chars.
    assert_ne!(derive::view_generation(&*d, ViewId::TrigIndex), 0);
    assert_eq!(armed.disarm(), 0);
}

/// The eight-seat layout refreshes the same way.
#[test]
fn eight_seats_refresh() {
    let mut g = Box::new(n8::Store::EMPTY);
    let mut d = Box::new(n8::Derived::ZERO);
    let armed = gx_alloc::check::arm();
    for s in 0..8u8 {
        emit::<NoJournal, (), n8::Store>(
            &mut g,
            &mut d,
            &mut (),
            &Event::gain_life(0, s, 1, 0),
            &[],
        )
        .unwrap();
    }
    emit::<NoJournal, (), n8::Store>(&mut g, &mut d, &mut (), &Event::lose_life(0, 7, 1, 0), &[])
        .unwrap();
    let v = sba_cand::pull(&*g, &mut *d, &NoProgram, &mut *sc8()).unwrap();
    assert_eq!(v.seats(SeatCheck::Life), 0b1000_0000);
    assert_eq!(v.seat_sets(), sba_cand::recompute(&*g));
    assert_eq!(armed.disarm(), 0);
}

/// CR 704.5a reads players: a two-seat game on the four-seat layout (and a
/// three-seat game on the eight-seat one) never flags its unused seats, whose
/// life is 0 (REVIEW-main F5; `GameSetup`, CR 103.1).
#[test]
fn unused_seats_never_lose() {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    let (mut g8, mut d8) = (Box::new(n8::Store::EMPTY), Box::new(n8::Derived::ZERO));
    let armed = gx_alloc::check::arm();
    assert!(em::<NoJournal>(
        &mut g,
        &mut d,
        Event::new(EventKind::GameSetup, 0).with_seat(0).with_c(2)
    ));
    for s in 0..2 {
        assert!(em::<NoJournal>(
            &mut g,
            &mut d,
            Event::gain_life(0, s, 20, 0)
        ));
    }
    let v = sba_cand::pull(&*g, &mut *d, &NoProgram, &mut *sc4()).unwrap();
    assert_eq!(v.summary(), 0, "seats 2 and 3 are not in the game");
    assert_eq!(v.seat_sets(), sba_cand::recompute(&*g));
    assert!(em::<NoJournal>(
        &mut g,
        &mut d,
        Event::lose_life(0, 1, 20, 0)
    ));
    let v = sba_cand::pull(&*g, &mut *d, &NoProgram, &mut *sc4()).unwrap();
    assert_eq!(v.seats(SeatCheck::Life), 0b10);

    let em8 = |g: &mut n8::Store, d: &mut n8::Derived, ev: Event| {
        emit::<NoJournal, (), n8::Store>(g, d, &mut (), &ev, &[]).is_ok()
    };
    assert!(em8(
        &mut g8,
        &mut d8,
        Event::new(EventKind::GameSetup, 0).with_seat(0).with_c(3)
    ));
    for s in 0..3 {
        assert!(em8(&mut g8, &mut d8, Event::gain_life(0, s, 20, 0)));
    }
    let v = sba_cand::pull(&*g8, &mut *d8, &NoProgram, &mut *sc8()).unwrap();
    assert_eq!(v.summary(), 0);
    assert_eq!(v.seat_sets(), sba_cand::recompute(&*g8));
    assert_eq!(armed.disarm(), 0);
}

/// CR 903.10a through the real `DamageDealt` fold: 21 noncombat damage from
/// a commander is not commander damage; 21 combat damage is (F6).
#[test]
fn only_combat_damage_from_a_commander_loses() {
    let (mut g, mut d) = game(1);
    let src = (0..n4::S as u16)
        .find(|&s| {
            g.slots[s as usize].zone == zone::battlefield(N) && g.slots[s as usize].owner() == 1
        })
        .unwrap();
    g.slots[src as usize].cmdr = 1;
    let hit = Event::new(EventKind::DamageDealt, 0)
        .with_a(g.obj(src).unwrap().to_u32())
        .with_b(2)
        .with_c(21);
    let armed = gx_alloc::check::arm();
    assert!(em::<NoJournal>(&mut g, &mut d, hit));
    let v = sba_cand::pull(&*g, &mut *d, &NoProgram, &mut *sc4()).unwrap();
    assert_eq!(v.seats(SeatCheck::CommanderDamage), 0);
    let combat = hit.with_flags(gx_state::event::emit::DEALT_COMBAT);
    assert!(em::<NoJournal>(&mut g, &mut d, combat));
    let v = sba_cand::pull(&*g, &mut *d, &NoProgram, &mut *sc4()).unwrap();
    assert_eq!(v.seats(SeatCheck::CommanderDamage), 0b100);
    assert_eq!(armed.disarm(), 0);
}

/// REVIEW-main F15 (CR 704.6c, 903.12h): the commander damage threshold is
/// the format row's, so a `GameSetup` that changes the format re-tests every
/// seat's 704.6c check even when it sets no life (b = 0). Failed before: the
/// check's read-set lacked `GAME` and the fold dirtied no seat.
#[test]
fn a_format_change_retests_commander_damage() {
    let (mut g, mut d) = game(1);
    let setup = |format: u32| {
        Event::new(EventKind::GameSetup, 0)
            .with_seat(0)
            .with_c(N as u32 | format << 8)
    };
    let armed = gx_alloc::check::arm();
    // Brawl (CR 903.12h) has no 704.6c threshold.
    assert!(em::<NoJournal>(&mut g, &mut d, setup(1)));
    commander_damage(&mut g, &mut d, 2, 0, 21);
    let v = sba_cand::pull(&*g, &mut *d, &NoProgram, &mut *sc4()).unwrap();
    assert_eq!(v.seats(SeatCheck::CommanderDamage), 0);
    // Commander's row: 21 from one commander (CR 903.10a).
    assert!(em::<NoJournal>(&mut g, &mut d, setup(0)));
    let v = sba_cand::pull(&*g, &mut *d, &NoProgram, &mut *sc4()).unwrap();
    assert_eq!(v.seats(SeatCheck::CommanderDamage), 0b100);
    assert_eq!(v.seat_sets(), sba_cand::recompute(&*g));
    assert_eq!(armed.disarm(), 0);
}

/// CR 704.5e, 702.26b, 707.10a: a copy that is on the battlefield is never
/// "gone", phased out or not (the check is for a copy in another zone).
#[test]
fn a_phased_out_copy_on_the_battlefield_is_not_gone() {
    let (mut g, mut d) = game(3);
    let bf = g.zone_slots(zone::battlefield(N))[0];
    g.slots[usize::from(bf)].status |= status::PHASED_OUT | status::COPY;
    let c = sba_cand::pull(&*g, &mut *d, &NoProgram, &mut *sc4()).unwrap();
    let set = c.slots(sba_cand::obj::COPY_GONE);
    assert_eq!(set.iter().map(|b| b.count_ones()).sum::<u32>(), 0);
}
