//! The random walk of `dynamic_quiet`: random events over a board of every
//! kind of dynamic static condition, some under a mark that is rolled back as
//! a search rolls back, with the incremental `ce` and `chars` compared with a
//! rebuild from a zeroed `derived` after each step (06 "Incremental
//! behaviour").

use super::*;
use gx_state::facts;
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::store::n4::S;
use gx_state::zone::status;

/// Every `chars` entry (its `gen` and `changed` aside: they count this
/// buffer's history) and every `ce` byte.
pub(super) fn same(a: &Dv, b: &Dv) -> bool {
    let (va, vb) = (a.view(), b.view());
    (0..S).all(|s| {
        let z = gx_state::store::d06_layers::ChEntry::ZERO;
        let mut x = chars::get(&va, s).unwrap_or(z);
        let mut y = chars::get(&vb, s).unwrap_or(z);
        (x.r#gen, x.changed, y.r#gen, y.changed) = (0, 0, 0, 0);
        x == y
    }) && a.ce_entries == b.ce_entries
        && a.ce_orders == b.ce_orders
}

/// Slots of permanents in the walk, some of which leave and return.
const SLOTS: u16 = 26;
/// The slots after them: abilities and tokens that come and cease to exist, and
/// cards with a counted size that move between a hand, the stack, the
/// battlefield and a graveyard.
const EXTRA: u16 = 5;

/// The cards the walk deals, by slot.
const DEAL: [u16; SLOTS as usize] = [
    HOST, HOST, TAPPER, BYSTANDER, UNLESS, WHILE, UNLESS, SENTRY, SENTRY, RAIDER, TURNCOAT, WHILE,
    CROWD, LIFER, TURNER, HISTORIAN, VETERAN, MEDIC, LEGION, BANNER, DELIRIOUS, EMPTY_HANDED,
    PLANNER, RIVAL, KEEPER, LINKER,
];

/// The dynamic condition codes the walk's cards carry. A code of
/// `static_cond` that `head::dyn_code` classifies must be here or in
/// [`NOT_WALKED`], so a new one fails `the_walk_covers_every_dynamic_condition`.
const WALKED: [u8; 12] = [
    static_cond::SOURCE_UNTAPPED,
    static_cond::CONTROLS_AT_LEAST,
    static_cond::LIFE_AT_LEAST,
    static_cond::SOURCE_ATTACKING,
    static_cond::DURING_YOUR_TURN,
    static_cond::HOST_CONTROLLER_MONARCH,
    static_cond::HOST_CONTROLLER_NOT_MONARCH,
    static_cond::LINKED_CREATURE_CARD,
    static_cond::TURN_HISTORY,
    static_cond::YARD_TYPES_AT_LEAST,
    static_cond::HAND_AT_LEAST,
    static_cond::COMPOUND,
];
/// Classified codes with no card in the walk yet: each needs one.
const NOT_WALKED: [u8; 15] = [
    static_cond::CONTROLS_COMMANDER,
    static_cond::LIFE_OVER_START,
    static_cond::YARD_AT_LEAST,
    static_cond::HOST_MATCHES,
    static_cond::MAX_SPEED,
    static_cond::OPPONENT_SEAT_COUNTERS,
    static_cond::SOURCE_MATCHES,
    static_cond::YARD_SUBTYPE_AT_LEAST,
    static_cond::DEVOTION_AT_LEAST,
    static_cond::HAS_DESIGNATION,
    static_cond::DUNGEONS_DONE,
    static_cond::EXILE_AT_LEAST,
    static_cond::LIBRARY_AT_LEAST,
    static_cond::UNSPENT_AT_LEAST,
    static_cond::COLOURS_AMONG,
];

/// The last two slots of [`DEAL`] exile cards: a condition and a linked part.
const EXILERS: u16 = 2;

fn is_aura(card: u16) -> bool {
    matches!(card, UNLESS | WHILE)
}

/// Object `o` attacked this turn, or the mark comes off (CR 508.6).
fn history(o: u32, on: bool) -> Event {
    let kind = if on {
        EventKind::Designate
    } else {
        EventKind::Undesignate
    };
    let c = u32::from(facts::id::ATTACKED_THIS_TURN) | (1 << 8);
    Event::new(kind, 0).with_a(o).with_c(c)
}

/// A change of one of the [`EXTRA`] slots.
fn extra(w: &World, rng: &mut Xoshiro256, seat: u8) -> Option<Event> {
    let s = SLOTS + rng.below(u32::from(EXTRA)) as u16;
    let slot = w.g.slots[usize::from(s)];
    let (bf, stack) = (zone::battlefield(N), zone::stack(N));
    let swarm = s < SLOTS + 2;
    if slot.zone == zone::NONE {
        let (card, to) = match (swarm, rng.below(3)) {
            (true, _) => (SWARM, zone::hand(usize::from(seat))),
            (false, 0) => (HOST, bf),
            (false, _) => (HOST, stack),
        };
        return Some(
            Event::zone_move(0, u32::from(s), pack_dest(to, Pos::Top), Cause::Create)
                .with_b(u32::from(card) | (u32::from(seat) << 24)),
        );
    }
    let o = w.g.obj(s)?.to_u32();
    let owner = usize::from(slot.owner());
    let (to, cause) = if !swarm {
        // A card with no static of its own, so only what reads its zone moves.
        match rng.below(5) {
            0 => (zone::NONE, Cause::Cease),
            1 => (zone::library(owner), Cause::Effect),
            2 => (zone::graveyard(owner), Cause::Effect),
            _ => (zone::hand(owner), Cause::Effect),
        }
    } else if slot.zone == stack {
        match rng.below(3) {
            0 => (zone::graveyard(owner), Cause::Counter),
            _ => (bf, Cause::Resolve),
        }
    } else if slot.zone == zone::hand(owner) {
        (stack, Cause::Play)
    } else {
        (zone::hand(owner), Cause::Effect)
    };
    Some(Event::zone_move(0, o, pack_dest(to, Pos::Top), cause))
}

/// A change of the exiled cards linked to a permanent in the last [`EXILERS`]
/// slots: a card goes to exile, its row is written (CR 607.2a), cleared, or
/// replaced by a row of another kind, or the card returns.
fn linking(w: &World, rng: &mut Xoshiro256) -> Option<Event> {
    let src = w.g.obj(SLOTS - 1 - rng.below(u32::from(EXILERS)) as u16)?.to_u32();
    let c = rng.below(u32::from(SLOTS - EXILERS)) as u16;
    let (slot, card) = (w.g.slots[usize::from(c)], w.g.obj(c)?.to_u32());
    let to = |z| pack_dest(z, Pos::Top);
    if slot.zone != zone::exile(N) {
        return Some(Event::zone_move(0, card, to(zone::exile(N)), Cause::Exile));
    }
    let tag = (src & 0x0FFF) | ((src >> 16 & 0xF) << 12);
    Some(match rng.below(4) {
        0 => Event::new(EventKind::LinkSet, 0)
            .with_a(card)
            .with_b(1 | (tag << 16)),
        1 => {
            let row = (0..w.g.links.len()).find(|&i| {
                w.g.links_free[i / 32] & (1 << (i % 32)) == 0 && w.g.links[i].owner == card
            })?;
            Event::new(EventKind::LinkClear, 0).with_c(row as u32)
        }
        2 => Event::new(EventKind::LinkSet, 0).with_a(src).with_b(0x8001),
        _ => Event::zone_move(0, card, to(zone::battlefield(N)), Cause::Effect),
    })
}

/// One random event of a game of `seats` seats, or `None` when the pick does
/// not apply to the board.
fn step(w: &mut World, rng: &mut Xoshiro256, seats: u32) -> Option<()> {
    let bf = zone::battlefield(N);
    let s = rng.below(u32::from(SLOTS)) as u16;
    let slot = w.g.slots[usize::from(s)];
    let live = slot.zone == bf;
    let o = w.g.obj(s).map(|o| o.to_u32());
    let seat = rng.below(seats) as u8;
    let ev = match rng.below(32) {
        26..=31 => linking(w, rng)?,
        20..=25 => extra(w, rng, seat)?,
        19 => {
            // Damage from `s` to another permanent (CR 120.3).
            let to = w.g.obj(rng.below(u32::from(SLOTS)) as u16)?.to_u32();
            Event::new(EventKind::DamageDealt, 0)
                .with_a(live.then_some(o?)?)
                .with_b(to)
                .with_c(1)
        }
        17 | 18 => history(live.then_some(o?)?, rng.below(3) != 0),
        16 => Event::new(EventKind::TurnBegin, 0).with_seat(seat),
        0 | 1 => Event::new(EventKind::Tap, 0).with_a(live.then_some(o?)?),
        2 | 3 => Event::new(EventKind::Untap, 0).with_a(live.then_some(o?)?),
        4 => {
            w.monarch(seat);
            return Some(());
        }
        5 => {
            w.uncrown(seat);
            return Some(());
        }
        6 | 7 => {
            // An Aura moves onto a creature, or comes off.
            let a = live.then_some(o?)?;
            if !is_aura(slot.card) {
                return None;
            }
            let h = rng.below(u32::from(SLOTS)) as u16;
            let host = w.g.slots[usize::from(h)];
            if rng.below(3) == 0 || host.zone != bf || is_aura(host.card) {
                Event::new(EventKind::Unattach, 0).with_a(a)
            } else {
                Event::new(EventKind::Attach, 0)
                    .with_a(a)
                    .with_b(w.g.obj(h)?.to_u32())
            }
        }
        8 => Event::new(EventKind::ControlChange, 0)
            .with_a(live.then_some(o?)?)
            .with_seat(seat),
        9 => {
            // Leaves for a graveyard, or comes back from one.
            let to = if live { zone::graveyard(0) } else { bf };
            Event::zone_move(0, o?, pack_dest(to, Pos::Top), Cause::Effect)
        }
        10 => Event::new(EventKind::SetFace, 0)
            .with_a(live.then_some(o?)?)
            .with_c(u32::from(slot.face == 0))
            .with_cause(face_change::TRANSFORM),
        11 => {
            if rng.below(2) == 0 {
                Event::gain_life(0, seat, 3, 0)
            } else {
                Event::lose_life(0, seat, 1, 0)
            }
        }
        12 => {
            let kind = if slot.status & status::PHASED_OUT != 0 {
                EventKind::PhaseIn
            } else {
                EventKind::PhaseOut
            };
            Event::new(kind, 0).with_a(live.then_some(o?)?)
        }
        13 => {
            let kind = if slot.status & status::FACE_DOWN != 0 {
                EventKind::TurnFaceUp
            } else {
                EventKind::TurnFaceDown
            };
            Event::new(kind, 0).with_a(live.then_some(o?)?)
        }
        14 => {
            if !live || is_aura(slot.card) || slot.status & status::ATTACKING != 0 {
                return None;
            }
            Event::new(EventKind::DeclareAttacker, 0)
                .with_a(o?)
                .with_b(u32::from(seat))
        }
        _ => {
            if !live || slot.status & status::ATTACKING == 0 {
                return None;
            }
            Event::new(EventKind::RemoveFromCombat, 0).with_a(o?)
        }
    };
    w.try_em(ev).then_some(())
}

/// Every dynamic condition code, `DYNAMIC` up to the last one, is a card of the
/// walk or listed as not yet in it; the two that no pull reads are set aside.
/// A new code is the new last: move the bound with it.
#[test]
fn the_walk_covers_every_dynamic_condition() {
    let p = Prog::default();
    let quiet = [static_cond::UNLESS_OTHER_POWER, static_cond::START_YOUR_ENGINES];
    for code in static_cond::DYNAMIC..=static_cond::COMPOUND {
        let dealt = DEAL.iter().any(|&k| p.static_cond(k, 0, 0) == code);
        let (walked, listed) = (WALKED.contains(&code), NOT_WALKED.contains(&code));
        assert_eq!(walked, dealt, "code {code}: a card of the walk carries it");
        assert!(
            walked || listed || quiet.contains(&code),
            "code {code} is not in the walk"
        );
    }
}

/// The Auras that lost their host from `was` to `now`, each a list of (Aura,
/// host): those taken off a host that stayed, and those whose host left.
fn lost(w: &World, was: &[(u16, u16)]) -> (u32, u32) {
    let bf = zone::battlefield(N);
    let (mut off, mut left) = (0, 0);
    for &(aura, host) in was {
        let a = w.g.slots[usize::from(aura)];
        if w.g.slots[usize::from(host)].zone != bf {
            left += 1;
        } else if a.zone == bf && a.attached == 0 {
            off += 1;
        }
    }
    (off, left)
}

/// Each Aura on the battlefield with the slot of its host there.
fn worn(w: &World) -> Vec<(u16, u16)> {
    let f = derive::Source::facts(&*w.g);
    let bf = zone::battlefield(N);
    (0..SLOTS)
        .filter(|&s| f.slots[usize::from(s)].zone == bf && is_aura(f.slots[usize::from(s)].card))
        .filter_map(|s| Some((s, f.resolve(f.slots[usize::from(s)].attached)? as u16)))
        .filter(|&(_, h)| f.slots[usize::from(h)].zone == bf)
        .collect()
}

/// An Aura's next step, so that hosts come and go often: a worn one comes off
/// or its host leaves, any other is brought back and put on a creature.
fn dress(w: &mut World, rng: &mut Xoshiro256) {
    let bf = zone::battlefield(N);
    let at = [4u16, 5, 6, 11][rng.below(4) as usize];
    if let Some(&(_, host)) = worn(w).iter().find(|&&(a, _)| a == at) {
        if rng.below(2) == 0 {
            w.unattach(at);
        } else {
            w.leave(host);
        }
        return;
    }
    let host = [0u16, 1, 2][rng.below(3) as usize];
    for s in [at, host] {
        if w.g.slots[usize::from(s)].zone != bf {
            let o = w.obj(s);
            w.em(Event::zone_move(
                0,
                o,
                pack_dest(bf, Pos::Top),
                Cause::Effect,
            ));
        }
    }
    let (a, h) = (w.obj(at), w.obj(host));
    let _ = w.try_em(Event::new(EventKind::Attach, 0).with_a(a).with_b(h));
}

/// After every random event the incremental `ce` and `chars` equal a rebuild
/// from a zeroed `derived`: no skipped rebuild would have written anything
/// else. Some pulls are of `ce` alone first, as the control follow's are, and
/// some events are played under a mark, pulled, and rolled back, as a search
/// plays them. Every other game has two seats in the four-seat store.
#[test]
fn incremental_views_equal_a_rebuild_through_random_events() {
    let mut full = Box::new(Dv::ZERO);
    let (mut events, mut rebuilt, mut kept, mut undone) = (0u32, 0u32, 0u32, 0u32);
    let (mut unattached, mut hostless) = (0u32, 0u32);
    for seed in 1..=10u64 {
        let mut rng = Xoshiro256::from_seed(seed);
        let mut w = World::new();
        let seats = if seed % 2 == 0 { 2 } else { 4 };
        w.setup(seats);
        for (s, &card) in DEAL.iter().enumerate() {
            // The last boards hold no condition decided at the build.
            let card = match card {
                SENTRY | RAIDER | TURNCOAT if seed > 6 => HOST,
                // A reader of the turn's history walks the board for a card in any
                // zone, which hides a gate that leaves out a zone it reads.
                HISTORIAN | VETERAN | MEDIC if matches!(seed, 5 | 6 | 9 | 10) => HOST,
                _ => card,
            };
            w.create(rng.below(seats) as u8, s as u32, card);
        }
        for step_no in 0..600 {
            // One to three events between pulls.
            let was = worn(&w);
            for _ in 0..=rng.below(3) {
                events += u32::from(step(&mut w, &mut rng, seats).is_some());
            }
            // With no condition decided at the build, neither rebuilds `ce`.
            if seed > 6 {
                if rng.below(2) == 0 {
                    dress(&mut w, &mut rng);
                }
                let (off, left) = lost(&w, &was);
                (unattached, hostless) = (unattached + off, hostless + left);
            }
            if rng.below(4) == 0 {
                // A search's look ahead: events under a mark, some pulled,
                // then all of it rolled back.
                if rng.below(2) == 0 {
                    let _ = w.pt(0);
                }
                let h = open_mark::<Undo, (), St>(&mut *w.g, &()).expect("mark");
                w.marked = true;
                for _ in 0..=rng.below(4) {
                    undone += u32::from(step(&mut w, &mut rng, seats).is_some());
                    match rng.below(4) {
                        0 => drop(w.rebuilds()),
                        1 => drop(w.pt(0)),
                        2 => drop(w.pull_sba()),
                        _ => {}
                    }
                }
                w.marked = false;
                rollback::<Undo, (), St>(&mut *w.g, &mut *w.d, &mut (), h, &mut [], &[])
                    .expect("rollback");
            }
            if rng.below(3) == 0 {
                let did = w.rebuilds();
                rebuilt += u32::from(did);
                kept += u32::from(!did);
            }
            if rng.below(2) == 0 {
                let _ = w.pull_sba();
            }
            let _ = w.pt(0);
            *full = Dv::ZERO;
            derive::pull(
                &*w.g,
                &mut *full,
                &Prog::default(),
                &mut *w.w,
                ViewId::Chars,
            )
            .expect("full");
            assert!(same(&w.d, &full), "seed {seed} step {step_no}");
        }
    }
    assert!(events > 2_000, "events applied: {events}");
    assert!(undone > 500, "events rolled back: {undone}");
    assert!(
        unattached > 20 && hostless > 20,
        "Auras unattached {unattached}, hosts gone {hostless}"
    );
    assert!(
        rebuilt > 100 && kept > 100,
        "rebuilt {rebuilt}, kept {kept}"
    );
}
