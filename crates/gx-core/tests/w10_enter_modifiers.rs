//! A permanent's own entry modifiers, tapped and counters (w10-enter; docs/hld/07-replacement.md
//! "Algorithms"; CR 614.1c, 614.1d, 122.6, 107.3m, 701.26a): `Program::entry` rewrites the
//! entering `ZoneMove` before any probe. "Tapped" sets `enter_face::TAPPED`: it enters tapped, no
//! `Tap` event (it never "becomes tapped"); counters ride in the same batch as `AddCounters` rows
//! naming the new object. Four seats; every engine call runs armed and allocates nothing.

#![allow(dead_code)]

gx_alloc::install!();

include!("w10_enter_support/world.rs");

use gx_core::exec::{Context, Exec, Routine, Work};
use gx_view::derive::PullCx;

/// CR 614.1d, 701.26a, 305.1: "Stub Slow Marsh" played as a land enters
/// tapped; its `{T}` mana ability is not listed; a "whenever a permanent
/// becomes tapped" trigger does not fire (no `Tap` event). A marsh created
/// by a token-like `Create` move is not a played land and enters untapped
/// (its mana ability is listed); tapping it does fire the trigger.
#[test]
fn a_land_that_enters_tapped_is_tapped_and_never_becomes_tapped() {
    let (mut w, d0) = W::new(7);
    w.put(WATCH, 2, zone::battlefield(n4::N));
    let me = active(&mut w);
    let untapped = w.put(MARSH, me, zone::battlefield(n4::N));
    let marsh = w.put(MARSH, me, zone::hand(usize::from(me)));
    let d = main_phase(&mut w, d0);
    assert_eq!(d.seat, me);
    let play = w
        .index_where(&d, |c| {
            class_of(c) == class::SPECIAL
                && gx_core::control::land::split(arg_of(c)).0 == marsh.slot
        })
        .expect("the land is playable");
    let at = w.log.1;
    let p = decision(w.apply(&d, play));
    let m = w.now(marsh);
    assert!(w.on_battlefield(m.slot));
    assert!(w.tapped(m), "614.1d: it enters tapped");
    assert_eq!(w.logged(at, K::Tap), 0, "entering tapped is no Tap event");
    assert_eq!(
        w.logged(at, K::TriggerPend),
        0,
        "701.26a: it never became tapped"
    );
    assert_eq!(p.kind, DecisionKind::Priority);
    assert!(
        !w.lists_mana_of(&p, m.slot),
        "a tapped land's {{T}} is not listed"
    );
    assert!(w.lists_mana_of(&p, untapped.slot), "the untapped one's is");
    let at = w.log.1;
    w.act(&[Event::new(K::Tap, 0).with_a(untapped.to_u32())]);
    assert_eq!(
        w.logged(at, K::TriggerPend),
        1,
        "a Tap does fire the trigger"
    );
}

/// CR 122.6, 614.1c: "Stub Banded Grub" resolves and enters with two
/// +1/+1 counters, put by one `AddCounters` row of amount 2 in its entering
/// batch, naming the object the move made: what a "whenever counters are
/// put" trigger sees, once, with that amount. It is not tapped.
#[test]
fn a_creature_enters_with_its_counters_in_its_entering_batch() {
    let (mut w, d0) = W::new(3);
    let grub = held_by_next(&mut w, d0, GRUB, 2);
    let d = grub.1;
    let grub = grub.0;
    let at = w.log.1;
    let o = cast(&mut w, &d, grub.slot, None);
    resolve_fully(&mut w, o);
    let g = w.now(grub);
    assert!(w.on_battlefield(g.slot));
    assert!(!w.tapped(g));
    assert_eq!(w.pt(g.slot), (4, 4), "two +1/+1 counters");
    let rows = w.counter_rows(at);
    let batch = w.entering_batch(at, g.slot).expect("it entered");
    assert_eq!(rows, vec![(g.to_u32(), counter::PLUS_ONE, 2, batch)]);
}

/// CR 107.3m, 122.6: "Stub Swelling Grub", cast with X = 3, enters with
/// three +1/+1 counters: the amount is the X it was cast with.
#[test]
fn an_x_creature_enters_with_x_counters() {
    let (mut w, d0) = W::new(5);
    let swell = held_by_next(&mut w, d0, SWELL, 3);
    let d = swell.1;
    let swell = swell.0;
    let at = w.log.1;
    let o = cast(&mut w, &d, swell.slot, Some(3));
    resolve_fully(&mut w, o);
    let s = w.now(swell);
    assert!(w.on_battlefield(s.slot), "a 0/0 with three counters lives");
    assert_eq!(w.pt(s.slot), (3, 3));
    assert_eq!(w.counter_rows(at).len(), 1);
}

/// CR 800.4a, 614.12: "Stub Banded Grub" resolves while a "Stub May Enter"
/// permanent makes its entering batch wait on a replacement choice. A
/// bystander concedes at that choice: the `AddCounters` row names the
/// object the move will make, which does not exist yet; it is kept with
/// the move, and the creature enters with its counters.
#[test]
fn the_counters_row_survives_a_bystanders_concession() {
    let (mut w, d0) = W::new(3);
    let holder = (d0.seat + 2) % 4;
    w.put(stub::MAY_ENTER, holder, zone::battlefield(n4::N));
    for s in 0..4 {
        w.put(GRUB, s, zone::hand(usize::from(s)));
        w.add_mana(s, 2);
    }
    let d = decision(w.apply(&d0, 0));
    let caster = d.seat;
    let grub = w
        .with(|cx| {
            let r = cx.g.regions();
            zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(caster)))
                .iter()
                .copied()
                .find(|&s| r.slots[usize::from(s)].card == GRUB)
        })
        .expect("the caster holds a grub");
    let at = w.log.1;
    let o = cast(&mut w, &d, grub, None);
    let o = w.until(o, |w, d| w.posing(d) == Some(FrameKind::Replace));
    assert!(
        matches!(o, Outcome::Decision(_)),
        "the entry waits on a choice"
    );
    let by = (0..4u8).find(|&s| s != caster && s != holder).unwrap();
    let armed = gx_alloc::check::arm();
    let left = w.with(|cx| game::leave(cx, 1 << by));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(left, Ok(true));
    let o = w.step();
    resolve_fully(&mut w, o);
    assert!(w.on_battlefield(grub), "it entered");
    assert_eq!(w.pt(grub), (4, 4), "with its two counters");
    assert_eq!(w.counter_rows(at).len(), 1);
}

/// CR 614.1c, 122.6: a permanent put onto the battlefield by an effect (an
/// exec `MOVE` to the battlefield, not cast and not played) enters tapped
/// and with its counter too. Its X is 0: it was not cast (107.3m).
#[test]
fn an_effect_that_puts_it_onto_the_battlefield_applies_its_entry() {
    let (mut w, _) = W::new(9);
    let sullen = w.put(SULLEN, 1, zone::hand(1));
    let swell = w.put(SWELL, 1, zone::hand(1));
    let mut ops = [Instr::ZERO; 4];
    let n = assemble("MOVE r0, #2, #0\nMOVE r1, #2, #0\nRET", &mut ops).unwrap();
    let routine = Routine {
        ops: &ops[..n + 1],
        consts: &[],
    };
    let mut staged = [Event::ZERO; 64];
    let mut payload = [0u16; 128];
    let at = w.log.1;
    let armed = gx_alloc::check::arm();
    let mut ex = Exec::new(
        Context::seats(1, 1),
        Work {
            staged: &mut staged,
            payload: &mut payload,
            derive: PullCx::new(&*BOOK, &mut *w.x),
        },
    );
    ex.regs.r[0] = sullen.to_u32();
    ex.regs.r[1] = swell.to_u32();
    let r = ex.run::<Full, Log, St, _>(
        &mut w.g,
        &mut w.d,
        &mut w.log,
        &mut StoreRng,
        &routine,
        1000,
    );
    assert_eq!(armed.disarm(), 0, "exec allocated");
    r.unwrap();
    let s = w.now(sullen);
    assert!(w.on_battlefield(s.slot));
    assert!(w.tapped(s), "it enters tapped");
    assert_eq!(w.logged(at, K::Tap), 0);
    assert_eq!(
        w.counter_rows(at).len(),
        1,
        "one counter row; X 0 puts none"
    );
    assert_eq!(w.pt(s.slot), (3, 3));
}

/// D6, CR 614.1c, 614.1d: an entering batch with a tapped entry and a counter,
/// rolled back to the mark before it, restores the slot byte for byte.
#[test]
fn rollback_restores_the_entering_slot_byte_for_byte() {
    let (mut w, _) = W::new(11);
    let sullen = w.put(SULLEN, 2, zone::hand(2));
    let before = w.g.slots[sullen.slot as usize];
    let spill = w.g.counter_spill;
    let h = open_mark::<Full, Log, St>(&mut w.g, &w.log).unwrap();
    let to = pack_dest(zone::battlefield(n4::N), Pos::Top);
    let mv = Event::zone_move(0, sullen.to_u32(), to, Cause::Effect);
    assert!(matches!(w.act(&[mv]), Acted::Done { emitted: 2, .. }));
    let s = w.now(sullen);
    assert!(w.tapped(s));
    assert_eq!(w.pt(s.slot), (3, 3));
    let mut keeps = [Event::ZERO; 4];
    let armed = gx_alloc::check::arm();
    rollback::<Full, Log, St>(&mut w.g, &mut w.d, &mut w.log, h, &mut keeps, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.g.slots[sullen.slot as usize], before);
    assert_eq!(w.g.counter_spill, spill, "the counter cells too");
}

/// A program with no entries pays one bool per batch: a creature with no
/// entry enters as proposed, one row.
#[test]
fn a_creature_with_no_entry_enters_as_proposed() {
    let (mut w, _) = W::new(13);
    let c = w.put(CARD, 3, zone::hand(3));
    let to = pack_dest(zone::battlefield(n4::N), Pos::Top);
    let mv = Event::zone_move(0, c.to_u32(), to, Cause::Effect);
    assert!(matches!(w.act(&[mv]), Acted::Done { emitted: 1, .. }));
    assert!(!w.tapped(w.now(c)));
}
