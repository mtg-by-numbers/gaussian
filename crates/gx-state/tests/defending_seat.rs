//! The defending player (CR 508.5) as the store keeps it, and the event's other object.
//!
//! - An attacker's row keeps the seat it attacks: written by a declaration, an entry attacking (CR
//!   508.4) and a move (CR 508.7a), unchanged when what it attacks leaves combat (CR 506.4c).
//! - A pending row keeps the seat its trigger names; the put moves it to the ability's facts word,
//!   and a copy keeps it (CR 707.10).
//! - The run of a pending row's event group may end with the event's other object, which is no
//!   member of the group.
//!
//! Every rollback is byte-equal. Design: docs/hld/10-combat.md, docs/hld/08-triggers.md.

gx_alloc::install!();

use gx_state::event::emit::{
    COMBAT_NO_TARGET, GROUP_GIVER_BIT, GROUP_LKI_BIT, GROUP_OTHER_BIT, NO_LKI, TRIG_LKI_WORDS,
    TRIG_RECORD_WORDS, ability_giver, ability_group, ability_other, bytes_to_words, combat_flag,
    lki_to_bytes, members_of, pend, pending_to_bytes, stack_word, trig_put, with_protector,
};
use gx_state::event::{EmitError, Event, EventKind as K, emit, open_mark, rollback};
use gx_state::facts;
use gx_state::journal::Undo;
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::d08_triggers::Pending;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

/// `DeclareAttacker`'s flag of a creature put onto the battlefield attacking (CR 508.4).
const ENTERED: u8 = 1;

/// A four-seat game with `n` permanents of seat 0 in slots `0..n`.
fn game(n: u16) -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    g.header.seat_fields[0] = 4;
    for i in 0..n {
        let bf = zone::battlefield(4);
        g.create(i, 100 + i, 0, 0, bf, Pos::Bottom).unwrap();
    }
    (g, Box::new(Dv::ZERO))
}

fn em_with(g: &mut St, d: &mut Dv, ev: Event, w: &[u16]) -> Result<ObjRef, EmitError> {
    emit::<Undo, (), St>(g, d, &mut (), &ev, w)
}

fn em(g: &mut St, d: &mut Dv, ev: Event) -> Result<ObjRef, EmitError> {
    em_with(g, d, ev, &[])
}

fn attack(a: ObjRef, target: u32, def: u32) -> Event {
    Event::new(K::DeclareAttacker, 1)
        .with_a(a.to_u32())
        .with_b(target)
        .with_c(def + 1)
}

fn row(g: &St, o: ObjRef) -> u8 {
    let mut rows = g.combatants.iter();
    rows.find(|c| c.obj == o.to_u32()).expect("a row").defending
}

/// CR 508.5: the row says who defends, for an attack on a player, on a permanent and by a
/// creature that enters attacking; the attacked permanent's own row says nothing.
#[test]
fn an_attackers_row_keeps_its_defending_player() {
    let (mut g, mut d) = game(4);
    let [a, b, c, walker] = [0, 1, 2, 3].map(|i| g.obj(i).unwrap());
    g.slots[3].set_controller(2);
    em(&mut g, &mut d, attack(a, 1, 1)).unwrap();
    em(&mut g, &mut d, attack(b, walker.to_u32(), 2)).unwrap();
    em(&mut g, &mut d, attack(c, 3, 3).with_flags(ENTERED)).unwrap();
    assert_eq!([a, b, c, walker].map(|o| row(&g, o)), [2, 3, 4, 0]);
}

/// CR 508.7a: a move writes the new one. CR 506.4c: the attacked permanent's removal from combat,
/// its new controller and its leaving the battlefield do not. Undo restores each byte.
#[test]
fn only_a_move_rewrites_the_defending_player() {
    let (mut g, mut d) = game(2);
    let [a, walker] = [0, 1].map(|i| g.obj(i).unwrap());
    g.slots[1].set_controller(2);
    em(&mut g, &mut d, attack(a, 1, 1)).unwrap();
    let snap = *g;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let to = Event::new(K::ReselectAttack, 1)
        .with_a(a.to_u32())
        .with_b(walker.to_u32())
        .with_c(3);
    em(&mut g, &mut d, to).unwrap();
    assert_eq!(row(&g, a), 3, "moved to seat 2's permanent");
    let out = Event::new(K::RemoveFromCombat, 1).with_a(walker.to_u32());
    em(&mut g, &mut d, out).unwrap();
    g.slots[1].set_controller(3);
    assert_eq!(row(&g, a), 3, "it was defended by seat 2");
    g.slots[1].set_controller(2);
    let dies = Event::zone_move(1, 1, pack_dest(zone::graveyard(0), Pos::Top), Cause::Destroy);
    let dies = dies.with_a(walker.to_u32());
    em(&mut g, &mut d, dies).unwrap();
    assert_eq!(row(&g, a), 3, "gone, and still seat 2");
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*g == snap, "byte-equal after rollback");
}

/// CR 506.4c: when an attacked planeswalker or battle leaves combat (by `RemoveFromCombat` or
/// `ZoneMove`), every attacker naming it attacks nothing (`COMBAT_NO_TARGET`), keeping its
/// `declared_target` and `defending`. Reselecting one attacker back onto the permanent leaves the
/// other attacking nothing. Journalled: undo restores every byte.
#[test]
fn attacked_permanent_leaving_clears_attackers_target_and_undoes() {
    for (is_battle, by_move) in [(false, false), (false, true), (true, false), (true, true)] {
        let (mut g, mut d) = game(3);
        let [a, b, perm] = [0, 1, 2].map(|i| g.obj(i).unwrap());
        g.slots[2].set_controller(2);
        if is_battle {
            g.slots[2].cmdr = with_protector(0, Some(2));
        }
        em(&mut g, &mut d, attack(a, perm.to_u32(), 2)).unwrap();
        em(&mut g, &mut d, attack(b, perm.to_u32(), 2)).unwrap();
        let snap = *g;
        let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
        let ev = if by_move {
            Event::zone_move(1, 2, pack_dest(zone::graveyard(2), Pos::Top), Cause::Destroy)
                .with_a(perm.to_u32())
        } else {
            Event::new(K::RemoveFromCombat, 1).with_a(perm.to_u32())
        };
        em(&mut g, &mut d, ev).unwrap();
        for o in [a, b] {
            let c = g.combatants.iter().find(|c| c.obj == o.to_u32()).unwrap();
            assert_eq!(c.target, COMBAT_NO_TARGET, "is_battle={is_battle} by_move={by_move}");
            assert_eq!(c.declared_target, perm.to_u32());
            assert_eq!(c.defending, 3);
            assert_eq!(c.flags & combat_flag::REMOVED_PW != 0, !is_battle);
        }
        if !by_move {
            g.slots[2].set_controller(3);
            if is_battle {
                g.slots[2].cmdr = with_protector(0, Some(3));
            }
            let to = Event::new(K::ReselectAttack, 1)
                .with_a(a.to_u32())
                .with_b(perm.to_u32())
                .with_c(4);
            em(&mut g, &mut d, to).unwrap();
            let ca = g.combatants.iter().find(|c| c.obj == a.to_u32()).unwrap();
            let cb = g.combatants.iter().find(|c| c.obj == b.to_u32()).unwrap();
            assert_eq!((ca.target, ca.defending, ca.flags & combat_flag::REMOVED_PW), (perm.to_u32(), 4, 0));
            assert_eq!((cb.target, cb.defending), (COMBAT_NO_TARGET, 3));
            g.slots[2].set_controller(2);
            g.slots[2].cmdr = if is_battle { with_protector(0, Some(2)) } else { 0 };
        }
        rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
        assert!(*g == snap, "byte-equal after rollback");
    }
}

/// The staged record of a trigger of `source`, naming event seat `seat` and defending seat `def`
/// (each seat + 1, 0 none).
fn record(source: ObjRef, seat: u8, def: u8) -> Pending {
    let mut p = Pending {
        source: source.to_u32(),
        subject: source.to_u32(),
        ability: 1,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        ..Pending::ZERO
    };
    p.set_event_seat(seat);
    p.set_defending(def);
    p
}

fn words(p: &Pending) -> Vec<u16> {
    let mut w = vec![0u16; TRIG_RECORD_WORDS];
    assert!(bytes_to_words(&pending_to_bytes(p), &mut w));
    w
}

/// Pushes an ability of `source` into free slot `slot` and puts pending row 0 on it.
fn put(g: &mut St, d: &mut Dv, slot: u16, source: ObjRef) -> Result<ObjRef, EmitError> {
    let push = Event::new(K::PushAbility, 1)
        .with_seat(0)
        .with_a(u32::from(slot))
        .with_b(source.to_u32())
        .with_c(1);
    let o = em(g, d, push)?;
    put_on(g, d, o).map(|_| o)
}

fn put_on(g: &mut St, d: &mut Dv, o: ObjRef) -> Result<ObjRef, EmitError> {
    let ev = Event::new(K::TriggerPut, 1).with_a(o.to_u32());
    em(g, d, ev.with_cause(trig_put::PUT))
}

/// The seats a stack ability's facts word names: the event's player and the defending player.
fn named(g: &St, o: ObjRef) -> [u64; 2] {
    let w = g.facts[usize::from(o.slot)];
    [facts::REF_SEAT, facts::ATTACKED_SEAT].map(|f| facts::get(w, f))
}

/// CR 508.5, 603.2: the put gives the ability both seats, or either alone, and a copy has them
/// too. An ability that names only a defending player was put: a second put is refused.
#[test]
fn a_put_moves_the_defending_player_to_the_ability_and_a_copy_keeps_it() {
    for (seat, def) in [(0, 0), (0, 4), (3, 0), (4, 2)] {
        let (mut g, mut d) = game(1);
        let a = g.obj(0).unwrap();
        let snap = *g;
        let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
        let w = words(&record(a, seat, def));
        em_with(&mut g, &mut d, Event::new(K::TriggerPend, 1), &w).unwrap();
        let o = put(&mut g, &mut d, 10, a).unwrap();
        let want = [seat, def].map(u64::from);
        assert_eq!(named(&g, o), want);
        let copy = Event::new(K::CopyStack, 1).with_seat(0).with_a(11).with_b(o.to_u32());
        let copy = em(&mut g, &mut d, copy).unwrap();
        assert_eq!(named(&g, copy), want, "the copy");
        if def != 0 {
            em_with(&mut g, &mut d, Event::new(K::TriggerPend, 1), &w).unwrap();
            let again = put_on(&mut g, &mut d, o);
            assert_eq!(again, Err(EmitError::BadOperand(K::TriggerPut)));
        }
        rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
        assert!(*g == snap, "byte-equal after rollback");
    }
}

/// CR 508.7a: `Designate` corrects the seat on an ability that waits on the stack.
#[test]
fn a_designation_reaches_an_ability_on_the_stack() {
    let (mut g, mut d) = game(1);
    let a = g.obj(0).unwrap();
    let w = words(&record(a, 3, 2));
    em_with(&mut g, &mut d, Event::new(K::TriggerPend, 1), &w).unwrap();
    let o = put(&mut g, &mut d, 10, a).unwrap();
    let ev = Event::new(K::Designate, 1)
        .with_a(o.to_u32())
        .with_c(u32::from(facts::id::ATTACKED_SEAT) | 4 << 8);
    em(&mut g, &mut d, ev).unwrap();
    assert_eq!(named(&g, o), [3, 4]);
}

/// A trigger's staged payload whose group is `members` and then `other`.
fn with_other(source: ObjRef, members: &[ObjRef], other: ObjRef) -> Vec<u16> {
    let mut p = record(source, 0, 0);
    p.set_other();
    let mut w = words(&p);
    w.push(members.len() as u16 + 1);
    for o in members.iter().chain([&other]) {
        w.extend([o.to_u32() as u16, (o.to_u32() >> 16) as u16]);
    }
    w
}

fn pools_empty(g: &St) -> bool {
    let free = |bits: &[u32], n| (0..n).all(|i| zone::bit(bits, i));
    free(&g.targets_free, g.targets.len())
        && free(&g.choices_free, g.choices.len())
        && free(&g.lki_free, g.lki.len())
}

/// The members and the other object of the ability `o`.
fn group(g: &St, o: ObjRef) -> (Vec<ObjRef>, Option<ObjRef>) {
    let si = usize::from(o.slot);
    let run = ability_group(&g.slots, &g.choices, si).and_then(|(at, _)| stack_word::run(at));
    let members = run.map_or(vec![], |(at, n)| g.targets[at..at + n].to_vec());
    let other = ability_other(&g.slots, &g.choices, si).map(|i| g.targets[i]);
    (members, other)
}

/// The other object is on the ability and on its copy, apart from the members, for a group of
/// none, of one (which takes a word of its own), of 32 (whose run is then a long one) and of more;
/// both leaving the stack frees every entry.
#[test]
fn the_events_other_object_is_no_member() {
    for n in [0u16, 1, 2, 31, 32, 40] {
        let (mut g, mut d) = game(n + 1);
        let all: Vec<ObjRef> = (0..=n).map(|i| g.obj(i).unwrap()).collect();
        let (other, members) = all.split_last().unwrap();
        let snap = *g;
        let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
        let w = with_other(*other, members, *other);
        let ev = Event::new(K::TriggerPend, 1).with_cause(pend::GROUP);
        em_with(&mut g, &mut d, ev, &w).unwrap();
        let p = g.pending[0];
        let run = |at| stack_word::run(at).map_or(0, |(_, n)| n);
        assert_eq!(run(p.group_at), usize::from(n) + 1);
        assert_eq!(run(p.members_at()), usize::from(n));
        let o = put(&mut g, &mut d, 60, *other).unwrap();
        let copy = Event::new(K::CopyStack, 1).with_seat(0).with_a(61).with_b(o.to_u32());
        let copy = em(&mut g, &mut d, copy).unwrap();
        for x in [o, copy] {
            assert_eq!(group(&g, x), (members.to_vec(), Some(*other)), "{n}");
        }
        for x in [copy, o] {
            let pop = Event::new(K::PopStack, 1).with_a(x.to_u32());
            em(&mut g, &mut d, pop.with_cause(Cause::Resolve as u8)).unwrap();
        }
        assert!(pools_empty(&g), "{n}");
        rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
        assert!(*g == snap, "byte-equal after rollback");
    }
}

/// The other object may be a member too (a creature that dealt damage to itself); a member twice
/// is refused as before. A live other object beside a departed member keeps its full reference.
#[test]
fn the_other_object_may_be_a_member_and_stays_live_beside_a_departed_one() {
    let (mut g, mut d) = game(3);
    let [a, b, c] = [0, 1, 2].map(|i| g.obj(i).unwrap());
    let ev = Event::new(K::TriggerPend, 1).with_cause(pend::GROUP);
    let twice = with_other(a, &[a, a], b);
    assert!(em_with(&mut g, &mut d, ev, &twice).is_err());
    em_with(&mut g, &mut d, ev, &with_other(a, &[a, b], a)).unwrap();
    let o = put(&mut g, &mut d, 10, a).unwrap();
    assert_eq!(group(&g, o), (vec![a, b], Some(a)));

    let mut w = with_other(c, &[b], a);
    let gone = Lki {
        old: b.to_u32(),
        from: zone::battlefield(4),
        to: zone::graveyard(0),
        ..Lki::ZERO
    };
    let mut img = [0u16; TRIG_LKI_WORDS];
    assert!(bytes_to_words(&lki_to_bytes(&gone), &mut img));
    w.extend(img);
    w.extend([0u16; TRIG_LKI_WORDS]);
    let ev = ev.with_cause(pend::GROUP | pend::GROUP_LKI);
    em_with(&mut g, &mut d, ev, &w).unwrap();
    let o = put(&mut g, &mut d, 11, c).unwrap();
    let (members, other) = group(&g, o);
    assert_eq!(other, Some(a), "live: a full reference");
    assert_eq!(members.len(), 1);
    assert_eq!(members[0].incarnation, 0, "departed: its row");
    assert_eq!(g.lki[usize::from(members[0].slot)].old, b.to_u32());
    let word = g.choices[stack_word::run(g.slots[11].choice_at).unwrap().0];
    assert_ne!(word & GROUP_LKI_BIT, 0);
}

/// [`members_of`] drops the last entry of a marked run only.
#[test]
fn the_members_of_a_run_word() {
    let (other, giver) = (GROUP_OTHER_BIT, GROUP_GIVER_BIT);
    assert_eq!(members_of(0, 0), 0);
    assert_eq!(members_of(stack_word::at(5, 3), 0), stack_word::at(5, 3));
    for one in [other, giver] {
        assert_eq!(members_of(stack_word::at(5, 3), one), stack_word::at(5, 2));
        assert_eq!(members_of(stack_word::at(5, 1), one), 0);
    }
    assert_eq!(members_of(stack_word::at(5, 3), other | giver), stack_word::at(5, 1));
    assert_eq!(members_of(stack_word::at(5, 2), other | giver), 0);
    let long = stack_word::at(16, stack_word::MAX_RUN + 1);
    let short = stack_word::at(16, stack_word::MAX_RUN);
    assert_eq!(members_of(long, other), short);
}

/// The giver goes behind the event's other object; each is read alone, on the ability and on its
/// copy, and neither is a member.
#[test]
fn the_giver_stands_behind_the_other_object() {
    for n in [0u16, 1, 3] {
        let (mut g, mut d) = game(n + 2);
        let all: Vec<ObjRef> = (0..n + 2).map(|i| g.obj(i).unwrap()).collect();
        let (members, [other, giver]) = all.split_at(usize::from(n)) else {
            panic!("two behind the members");
        };
        let mut p = record(*giver, 0, 0);
        p.set_other();
        p.set_giver();
        let mut w = words(&p);
        w.push(n + 2);
        for o in &all {
            w.extend([o.to_u32() as u16, (o.to_u32() >> 16) as u16]);
        }
        let ev = Event::new(K::TriggerPend, 1).with_cause(pend::GROUP);
        em_with(&mut g, &mut d, ev, &w).unwrap();
        let o = put(&mut g, &mut d, 60, *giver).unwrap();
        let copy = Event::new(K::CopyStack, 1).with_seat(0).with_a(61).with_b(o.to_u32());
        let copy = em(&mut g, &mut d, copy).unwrap();
        for x in [o, copy] {
            assert_eq!(group(&g, x), (members.to_vec(), Some(*other)), "{n}");
            let at = ability_giver(&g.slots, &g.choices, usize::from(x.slot));
            assert_eq!(at.map(|i| g.targets[i]), Some(*giver), "{n}");
        }
        for x in [copy, o] {
            let pop = Event::new(K::PopStack, 1).with_a(x.to_u32());
            em(&mut g, &mut d, pop.with_cause(Cause::Resolve as u8)).unwrap();
        }
        assert!(pools_empty(&g), "{n}");
    }
}
