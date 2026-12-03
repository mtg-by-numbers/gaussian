//! `Regions::operands_resolve`, the one predicate per event kind that a
//! `Replace` frame asks after a seat left (13 "Leave"; CR 800.4a, 608.3c,
//! 510.2): whether every object and pool row a staged row names is live.

gx_alloc::install!();

use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

struct World {
    g: Box<St>,
    d: Box<Dv>,
    next: u32,
}

impl World {
    fn new() -> Self {
        Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            next: 100,
        }
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).unwrap()
    }

    fn put(&mut self) -> ObjRef {
        self.next += 1;
        let to = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
        self.em(Event::zone_move(0, self.next, to, Cause::Create).with_b(7))
    }

    /// `o` leaves the battlefield: its `ObjRef` no longer resolves.
    fn cease(&mut self, o: ObjRef) {
        let to = pack_dest(zone::graveyard(0), Pos::Top);
        self.em(Event::zone_move(0, o.to_u32(), to, Cause::Discard));
    }

    fn ok(&mut self, ev: &Event, prev: Option<&Event>) -> bool {
        let armed = gx_alloc::check::arm();
        let r = self.g.regions().operands_resolve(ev, prev);
        assert_eq!(armed.disarm(), 0);
        r
    }
}

fn row(k: K) -> Event {
    Event::new(k, 0)
}

/// Every kind that names one object by `a` is true while it is live and
/// false once it ceased.
#[test]
fn a_row_naming_an_object_resolves_while_it_is_live() {
    let mut w = World::new();
    let o = w.put();
    let kinds = [
        K::ZoneMove,
        K::Tap,
        K::Untap,
        K::ClearDamage,
        K::Unattach,
        K::ControlChange,
        K::PopStack,
        K::RemoveFromCombat,
        K::MarkDamage,
        K::DamageDealt,
    ];
    for k in kinds {
        assert!(w.ok(&row(k).with_a(o.to_u32()), None), "{k:?} live");
    }
    w.cease(o);
    for k in kinds {
        assert!(!w.ok(&row(k).with_a(o.to_u32()), None), "{k:?} ceased");
    }
    let make = row(K::ZoneMove).with_a(o.to_u32());
    assert!(
        w.ok(&make.with_cause(Cause::Create as u8), None),
        "a creation names no object yet"
    );
}

/// CR 120.3, 800.4a: a damage source that is a seat or nothing needs no
/// object; one that is an object must be live. `MarkDamage` names the
/// source in `b`.
#[test]
fn damage_names_its_source_as_well_as_its_recipient() {
    let mut w = World::new();
    let (src, to) = (w.put(), w.put());
    let dealt = row(K::DamageDealt).with_a(src.to_u32()).with_b(to.to_u32());
    let mark = row(K::MarkDamage).with_a(to.to_u32()).with_b(src.to_u32());
    assert!(w.ok(&dealt, None) && w.ok(&mark, None));
    assert!(
        w.ok(&row(K::DamageDealt).with_a(2).with_b(0), None),
        "a seat"
    );
    assert!(
        w.ok(&row(K::MarkDamage).with_a(to.to_u32()), None),
        "nothing"
    );
    w.cease(src);
    assert!(!w.ok(&dealt, None) && !w.ok(&mark, None));
    w.cease(to);
    assert!(!w.ok(&row(K::MarkDamage).with_a(to.to_u32()), None));
}

/// CR 608.3c: an `Attach` names the object the `ZoneMove` right before it
/// makes (an Aura spell entering attached); with no such move it needs its
/// object live. Its host must be live either way.
#[test]
fn an_attach_may_name_the_object_the_move_before_it_makes() {
    let mut w = World::new();
    let host = w.put();
    let spell = ObjRef {
        slot: 300,
        incarnation: 1,
    };
    let to = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    let mv = Event::zone_move(0, spell.to_u32(), to, Cause::Resolve);
    let next = ObjRef {
        slot: 300,
        incarnation: zone::next_incarnation(1),
    };
    let attach = row(K::Attach).with_a(next.to_u32()).with_b(host.to_u32());
    assert!(w.ok(&attach, Some(&mv)));
    assert!(!w.ok(&attach, None), "no move before it");
    assert!(!w.ok(&attach, Some(&row(K::Tap))), "not a move");
    let other = Event::zone_move(0, 301 | 1 << 16, to, Cause::Resolve);
    assert!(!w.ok(&attach, Some(&other)), "another slot");
    w.cease(host);
    assert!(!w.ok(&attach, Some(&mv)), "the host ceased");
}

/// The combat rows name their objects, and an attacked object by `b`.
#[test]
fn combat_rows_name_attackers_blockers_and_attacked_objects() {
    let mut w = World::new();
    let (x, y, pw) = (w.put(), w.put(), w.put());
    let at_seat = row(K::DeclareAttacker).with_a(x.to_u32()).with_b(1);
    let at_pw = row(K::DeclareAttacker)
        .with_a(x.to_u32())
        .with_b(pw.to_u32());
    let block = row(K::DeclareBlocker).with_a(y.to_u32()).with_b(x.to_u32());
    let snap = row(K::CombatSnap).with_a(x.to_u32());
    for r in [at_seat, at_pw, block, snap, row(K::CombatSnap)] {
        assert!(w.ok(&r, None), "{r:?}");
    }
    w.cease(pw);
    assert!(w.ok(&at_seat, None) && !w.ok(&at_pw, None));
    w.cease(x);
    assert!(!w.ok(&at_seat, None) && !w.ok(&block, None) && !w.ok(&snap, None));
    assert!(w.ok(&row(K::CombatSnap), None), "the empty snapshot");
}

/// A pool row an ending row names (`c`) must still be in use: a departure
/// frees a leaver's continuous effects, shields and trigger rows.
#[test]
fn a_row_naming_a_pool_row_resolves_while_it_is_used() {
    let mut w = World::new();
    let ends = [
        row(K::CeEnd).with_c(0),
        row(K::ShieldUse).with_c(0),
        row(K::ShieldEnd).with_c(0),
        row(K::DelayedEnd).with_c(0),
        row(K::TriggerPut).with_c(0).with_cause(1),
        row(K::PendingLki).with_c(0),
    ];
    for r in &ends {
        assert!(!w.ok(r, None), "{:?} free", r.event_kind());
    }
    w.g.ce_free[0] &= !1;
    w.g.shields_free[0] &= !1;
    w.g.delayed_free[0] &= !1;
    w.g.pending_free[0] &= !1;
    for r in &ends {
        assert!(w.ok(r, None), "{:?} used", r.event_kind());
    }
    let past = row(K::CeEnd).with_c(u32::MAX >> 8);
    assert!(!w.ok(&past, None), "past the pool");
}

/// `ShieldAdd` takes a free shield row (`c`), so it resolves while the row is
/// free and fails once the row is in use or past the pool.
#[test]
fn a_shield_add_resolves_while_its_row_is_free() {
    let mut w = World::new();
    assert!(w.ok(&row(K::ShieldAdd).with_c(0), None), "free row");
    w.g.shields_free[0] &= !1;
    assert!(!w.ok(&row(K::ShieldAdd).with_c(0), None), "used row");
    assert!(w.ok(&row(K::ShieldAdd).with_c(1), None), "other free row");
    assert!(
        !w.ok(&row(K::ShieldAdd).with_c(w.g.shields.len() as u32), None),
        "past the pool"
    );
}

/// A kind with no object or pool operand is always true.
#[test]
fn other_rows_name_nothing() {
    let mut w = World::new();
    for k in [K::Draw, K::GainLife, K::LoseLife, K::Shuffle, K::AddMana] {
        assert!(
            w.ok(&row(k).with_a(0xdead_0001).with_seat(1), None),
            "{k:?}"
        );
    }
}

/// `PushAbility`, `TriggerPend`, `DelayedAdd` and `CeAdd` carry object refs
/// only as last-known information (CR 603.10a, 608.2h, 611.2a), so a ceased
/// source or payload ref still resolves true.
#[test]
fn a_row_naming_a_source_by_record_resolves_after_the_source_ceased() {
    let mut w = World::new();
    let src = w.put();
    w.cease(src);
    assert!(
        w.ok(&row(K::PushAbility).with_b(src.to_u32()), None),
        "PushAbility"
    );
    for k in [K::TriggerPend, K::DelayedAdd, K::CeAdd] {
        assert!(
            w.ok(&row(k).with_a(0).with_b(src.to_u32()), None),
            "{k:?} with payload offset and ceased ref"
        );
    }
}

/// Every kind, walked: a row whose operands name a ceased object (and a free
/// pool row) resolves false for exactly the kinds that name an object or a
/// pool row, and true for the rest. A new kind has no entry in `NAMING`
/// until someone classifies it, so this test and the exhaustive match in
/// `operands_resolve` move together.
#[test]
fn only_kinds_with_an_object_or_pool_operand_fail_on_a_ceased_one() {
    const NAMING: [K; 35] = [
        K::ZoneMove,
        K::Tap,
        K::Untap,
        K::ClearDamage,
        K::DeathtouchSeen,
        K::Unattach,
        K::ControlChange,
        K::TurnFaceUp,
        K::TurnFaceDown,
        K::SetFace,
        K::PhaseOut,
        K::PhaseIn,
        K::PushSpell,
        K::PopStack,
        K::RemoveFromCombat,
        K::CastCommitted,
        K::StackWord,
        K::Designate,
        K::Undesignate,
        K::AddCounters,
        K::RemoveCounters,
        K::MarkDamage,
        K::DamageDealt,
        K::Attach,
        K::DeclareAttacker,
        K::DeclareBlocker,
        K::CombatSnap,
        K::CopyStack,
        K::CeEnd,
        K::ShieldUse,
        K::ShieldEnd,
        K::DelayedEnd,
        K::TriggerPut,
        K::PendingLki,
        K::TargetLki,
    ];
    const LKI_RECORD: [K; 4] = [K::PushAbility, K::TriggerPend, K::DelayedAdd, K::CeAdd];
    let mut w = World::new();
    let o = w.put();
    w.cease(o);
    for k in LKI_RECORD {
        assert!(!NAMING.contains(&k), "{k:?} must stay deliberately true");
        let r = row(k)
            .with_a(o.to_u32())
            .with_b(o.to_u32())
            .with_cause(Cause::Discard as u8);
        assert!(w.ok(&r, None), "{k:?} resolves true on a ceased ref");
    }
    for k in K::ALL {
        let r = row(k)
            .with_a(o.to_u32())
            .with_b(o.to_u32())
            .with_cause(Cause::Discard as u8);
        assert_eq!(w.ok(&r, None), !NAMING.contains(&k), "{k:?}");
    }
}
