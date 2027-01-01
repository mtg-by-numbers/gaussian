//! `Regions::operands_resolve`, the one predicate per event kind that a
//! `Replace` frame asks after a seat left (13 "Leave"; CR 800.4a, 608.3c,
//! 510.2): whether every object and pool row a staged row names is live.

gx_alloc::install!();

use gx_state::event::emit::{NO_BODY, RESOLVE_KIND, RESOLVE_OBJ, frame_bytes, frame_set, set_tail};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::d04_control_stack::FrameResolve;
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

    /// `o` on the stack: the object a resolving spell's `Resolve` frame
    /// names, which may leave the stack before the frame ends.
    fn put_stack(&mut self) -> ObjRef {
        self.next += 1;
        let to = pack_dest(zone::stack(n4::N), Pos::Top);
        self.em(Event::zone_move(0, self.next, to, Cause::Create).with_b(7))
    }

    /// Writes 8 frame bytes at `at` by `FrameSet`.
    fn set(&mut self, at: usize, width: usize, v: u64) {
        let ev = Event::new(K::FrameSet, 0)
            .with_b(v as u32)
            .with_a((v >> 32) as u32)
            .with_c(frame_set(at as u16, width));
        self.em(ev);
    }

    /// Pushes a base frame and a `Resolve` frame naming `obj` with `n` target
    /// LKI entries; returns the entry-0 byte offset.
    fn resolve_frame(&mut self, obj: u32, n: usize) -> usize {
        let push = |size: usize, kind: u8| {
            Event::new(K::FramePush, 1)
                .with_a(NO_BODY)
                .with_c(frame_bytes(kind, size, 0))
        };
        self.em(push(16, 0));
        let at = 16;
        let size = FrameResolve::SIZE + set_tail::SETS + Lki::SIZE * n;
        self.em(push(size, RESOLVE_KIND));
        let t = at + FrameResolve::SIZE;
        self.set(at + RESOLVE_OBJ, 4, u64::from(obj));
        self.set(t + set_tail::K, 1, 0);
        self.set(t + set_tail::LKI_N, 1, n as u64);
        t + set_tail::SETS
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
    for k in [
        K::Draw,
        K::GainLife,
        K::LoseLife,
        K::Shuffle,
        K::LibraryRandomBottom,
        K::AddMana,
    ] {
        assert!(
            w.ok(&row(k).with_a(0xdead_0001).with_seat(1), None),
            "{k:?}"
        );
    }
}

/// CR 608.2h, 400.7: a `TargetLki` row names the payload word offset at `a`
/// (checked by `fold_target_lki` against `payload.len()`, never `self.lki`),
/// the resolving object at `b`, and the tail entry at `c`. The frame owns `b`,
/// so it may have left the stack (a self-exiling spell) and still resolve; a
/// missing tail, another object, or an entry past `n` does not.
#[test]
fn a_target_lki_row_names_the_frame_tail_entry_its_fold_writes() {
    let mut bare = World::new();
    let stack = bare.put_stack();
    let no_tail = row(K::TargetLki).with_a(0).with_b(stack.to_u32()).with_c(0);
    assert!(!bare.ok(&no_tail, None), "no Resolve frame");

    let mut w = World::new();
    let spell = w.put_stack();
    w.resolve_frame(spell.to_u32(), 2);
    let tail = |c: u32| row(K::TargetLki).with_a(0).with_b(spell.to_u32()).with_c(c);
    assert!(w.ok(&tail(0), None), "a matching open tail");
    assert!(w.ok(&tail(1), None), "inside t.n");
    w.cease(spell);
    assert!(w.ok(&tail(0), None), "the frame owns the object");
    let other = tail(0).with_b(spell.to_u32() ^ 1);
    assert!(!w.ok(&other, None), "another object");
    assert!(!w.ok(&tail(2), None), "c >= t.n");
    let past = tail(0).with_a(w.g.lki.len() as u32);
    assert!(
        w.ok(&past, None),
        "a is a payload word offset, not an lki pool index"
    );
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

/// `GroupLki` names a live pending row (`cause = 0, b = 0`) or a live stack
/// triggered ability (`cause = 1, c = 0`); any other cause or nonzero unused
/// operand resolves false.
#[test]
fn group_lki_resolves_for_pending_row_or_live_stack_ability() {
    use gx_state::event::emit::group_lki_cause;

    let mut w = World::new();
    let pend = row(K::GroupLki)
        .with_cause(group_lki_cause::PENDING)
        .with_c(0);
    assert!(!w.ok(&pend, None), "free pending row");
    w.g.pending_free[0] &= !1;
    assert!(w.ok(&pend, None), "used pending row");
    assert!(!w.ok(&pend.with_b(1), None), "pending rejects nonzero b");
    assert!(
        !w.ok(&pend.with_c(w.g.pending.len() as u32), None),
        "pending past pool"
    );

    let ab = w.put_stack();
    let stk = row(K::GroupLki)
        .with_cause(group_lki_cause::STACK)
        .with_b(ab.to_u32());
    assert!(w.ok(&stk, None), "live stack ability");
    assert!(!w.ok(&stk.with_c(1), None), "stack rejects nonzero c");
    w.cease(ab);
    assert!(!w.ok(&stk, None), "ceased stack ability");

    let bad_cause = row(K::GroupLki).with_cause(16).with_c(0);
    assert!(!w.ok(&bad_cause, None), "invalid cause");
    // The facts bit rides beside a valid cause (D-ARCH1).
    let with_facts = row(K::GroupLki)
        .with_cause(group_lki_cause::PENDING | group_lki_cause::FACTS)
        .with_c(0);
    assert!(
        w.ok(&with_facts, None),
        "facts bit does not change the holder"
    );
    let with_spell = row(K::GroupLki)
        .with_cause(group_lki_cause::PENDING | group_lki_cause::SPELL)
        .with_c(0);
    assert!(
        w.ok(&with_spell, None),
        "spell bit does not change the holder"
    );
}

/// `SourceLki` names the stack ability that takes the source's row (`b`) and
/// a payload word offset (`a`, checked by the fold, CR 113.7a, 608.2h).
#[test]
fn source_lki_resolves_for_a_live_stack_ability() {
    let mut w = World::new();
    let ab = w.put_stack();
    let r = row(K::SourceLki).with_b(ab.to_u32());
    assert!(w.ok(&r, None), "live stack ability");
    assert!(
        w.ok(&r.with_a(96), None),
        "a payload word offset, not a row"
    );
    w.cease(ab);
    assert!(!w.ok(&r, None), "ceased stack ability");
}

/// Every kind, walked: a row whose operands name a ceased object (and a free
/// pool row) resolves false for exactly the kinds that name an object or a
/// pool row, and true for the rest. A new kind has no entry in `NAMING`
/// until someone classifies it, so this test and the exhaustive match in
/// `operands_resolve` move together.
#[test]
fn only_kinds_with_an_object_or_pool_operand_fail_on_a_ceased_one() {
    const NAMING: [K; 41] = [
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
        K::ReselectAttack,
        K::BandJoin,
        K::StopBlock,
        K::CopyStack,
        K::CeEnd,
        K::ShieldUse,
        K::ShieldEnd,
        K::DelayedEnd,
        K::TriggerPut,
        K::PendingLki,
        K::TargetLki,
        K::SetLki,
        K::GroupLki,
        K::SourceLki,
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

/// #1456 item 9: `TargetLki`'s `a` operand is a word offset into `payload`,
/// never an index into `self.lki` (`LKI_ROWS = 96` in `n4::Store`). Offsets
/// at or past `lki.len()` (e.g., the 4th 36-word snapshot at offset 108 in a
/// 144-word payload) must resolve true and fold cleanly.
#[test]
fn target_lki_accepts_payload_word_offset_at_or_past_lki_pool_len() {
    use gx_state::event::emit::{bytes_to_words, lki_to_bytes};

    let mut w = World::new();
    let spell = w.put_stack();
    w.resolve_frame(spell.to_u32(), 4);
    let tail = |c: u32| row(K::TargetLki).with_a(0).with_b(spell.to_u32()).with_c(c);
    assert!(
        w.ok(&tail(0).with_a(w.g.lki.len() as u32), None),
        "a == lki.len() is a valid payload word offset"
    );
    assert!(
        w.ok(&tail(3).with_a(108), None),
        "a == 108 (4th 36-word snapshot) is a valid payload word offset"
    );
    let mut payload = [0u16; 144];
    let img = Lki {
        old: 0x0102_0304,
        ..Lki::ZERO
    };
    assert!(bytes_to_words(&lki_to_bytes(&img), &mut payload[108..144]));
    emit::<NoJournal, (), St>(&mut w.g, &mut w.d, &mut (), &tail(3).with_a(108), &payload)
        .expect("TargetLki at payload word offset 108 folds cleanly");
}
