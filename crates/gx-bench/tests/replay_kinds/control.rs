//! The control, stack, trigger, shield and turn half of `replay_kinds.rs`
//! (brief I438b): one replay test per kind, with the tamper check where the
//! kind has an operand whose other legal value leaves another store.
//!
//! The tamper check does not apply to five kinds, each replayed only:
//! `Act` and `EmptyBatch` write no store field of their own (a notification,
//! and a batch id the row names); `Restart` has no operand; `TailOwed`'s one
//! operand, `b`, has no other legal value (setting a set bit, or clearing a
//! clear one, is refused); `DropTurn`'s seat must be the newest queued extra
//! turn's, so another seat is refused.

use super::{BF, Bench, big};
use gx_log::replay::{Record, verify};
use gx_state::event::emit::{
    EmitError, NO_BODY, NO_LKI, RECORD_WORDS, RESOLVE_KIND, RESOLVE_OBJ, SHIELD_WORDS, TRIG_LKI_WORDS,
    TRIG_RECORD_WORDS, bytes_to_words, delayed_to_bytes, frame_bytes, frame_set, group_lki_cause,
    lki_row_cells, lki_to_bytes, pend, pending_to_bytes, record_to_words, set_tail, shield_to_words,
};
use gx_state::event::push_ability::ACTIVATED_FLAG;
use gx_state::event::{Event, EventKind as K, emit, next_batch, open_mark, rollback, tally};
use gx_state::journal::{Full, NoJournal};
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::d07_replacement::Shield;
use gx_state::store::d08_triggers::{Delayed, Pending};
use gx_state::store::n4;
use gx_state::zone::{self, Cause, DREW_EMPTY, Pos};

type St = n4::Store;
type Rec = Record<St>;

/// Free slots for ability objects (past the board's 24).
const FREE: u32 = 30;

/// A plain continuous effect's record words (no locked set).
fn ce_words(src: u32, routine: u16) -> Vec<u16> {
    let rec = CeRecord {
        src,
        scope: src,
        routine,
        ..CeRecord::ZERO
    };
    let mut w = vec![0u16; RECORD_WORDS];
    assert!(record_to_words(&rec, &mut w));
    w
}

/// A shield record's words with `remaining` prevention left.
fn shield_words(remaining: u16) -> Vec<u16> {
    let sh = Shield {
        recipient: 1,
        remaining,
        ..Shield::ZERO
    };
    let mut w = [0u16; 64];
    assert!(shield_to_words(&sh, &mut w));
    w[..SHIELD_WORDS].to_vec()
}

/// A delayed trigger's record words.
fn delayed_words(routine: u16) -> Vec<u16> {
    let dl = Delayed {
        named_lki: NO_LKI,
        routine,
        ..Delayed::ZERO
    };
    let mut w = [0u16; 64];
    assert!(bytes_to_words(&delayed_to_bytes(&dl), &mut w));
    w[..TRIG_RECORD_WORDS].to_vec()
}

/// A pending trigger's record words with no LKI rows, then `images`, each
/// one LKI image of `TRIG_LKI_WORDS` words filled with its value.
fn pending_words(images: &[u16]) -> Vec<u16> {
    let p = Pending {
        source: 1,
        subject: 1,
        ability: 1,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        ..Pending::ZERO
    };
    let mut w = [0u16; 64];
    assert!(bytes_to_words(&pending_to_bytes(&p), &mut w));
    let mut v = w[..TRIG_RECORD_WORDS].to_vec();
    for &x in images {
        v.extend(core::iter::repeat_n(x, TRIG_LKI_WORDS));
    }
    v
}

/// `PushAbility` (CR 602.2a, 603.3), `CopyStack` (CR 707.10) and `PopStack`
/// (CR 608.2n): ability objects on the stack.
#[test]
fn stack_objects_replay() {
    big(|| {
        let mut b = Bench::new();
        let src = b.obj(BF);
        let ev = b.emit(
            |id| {
                Event::new(K::PushAbility, id)
                    .with_seat(1)
                    .with_a(FREE)
                    .with_b(src)
                    .with_c(3)
            },
            &[],
        );
        let ability = b.made;
        b.check(1, ev.with_c(4), &[], "ability ordinal");
        let ev = b.emit(
            |id| {
                Event::new(K::CopyStack, id)
                    .with_seat(1)
                    .with_a(FREE + 1)
                    .with_b(ability)
            },
            &[],
        );
        let copy = b.made;
        b.check(2, ev.with_seat(2), &[], "controller");
        let resolve = Cause::Resolve as u8;
        let ev = b.emit(
            |id| Event::new(K::PopStack, id).with_a(copy).with_cause(resolve),
            &[],
        );
        b.check(3, ev.with_a(ability), &[], "object");
    });
}

/// `AddTurn` (CR 500.7), `SkipNext` (CR 500.11) and `DropTurn` (CR 500.11,
/// 800.4j): the turn plan.
#[test]
fn turn_plan_rows_replay() {
    big(|| {
        let mut b = Bench::new();
        let ev = b.emit(|id| Event::new(K::AddTurn, id).with_seat(1), &[]);
        b.check(1, ev.with_seat(2), &[], "seat");
        let ev = b.emit(|id| Event::new(K::SkipNext, id).with_seat(1).with_c(1), &[]);
        b.check(2, ev.with_c(2), &[], "skip kind");
        b.emit(|id| Event::new(K::DropTurn, id).with_seat(1), &[]);
        assert_eq!(b.replays(), 3);
    });
}

/// `DeclareBlocker` (CR 509.1a) after a `DeclareAttacker`.
#[test]
fn a_blocker_replays() {
    big(|| {
        let mut b = Bench::new();
        let (att, blk, other) = (b.obj(BF), b.obj(BF + 1), b.obj(BF + 2));
        b.emit(
            |id| Event::new(K::DeclareAttacker, id).with_a(att).with_b(1),
            &[],
        );
        let ev = b.emit(
            |id| Event::new(K::DeclareBlocker, id).with_a(blk).with_b(att),
            &[],
        );
        b.check(2, ev.with_a(other), &[], "blocker");
    });
}

/// `ReselectAttack` (CR 508.7a) after a `DeclareAttacker`: the tampered row
/// names another new defender.
#[test]
fn a_reselect_replays() {
    big(|| {
        let mut b = Bench::new();
        let att = b.obj(BF);
        b.emit(
            |id| Event::new(K::DeclareAttacker, id).with_a(att).with_b(1),
            &[],
        );
        let ev = b.emit(
            |id| Event::new(K::ReselectAttack, id).with_a(att).with_b(2),
            &[],
        );
        b.check(2, ev.with_b(3), &[], "new target");
    });
}

/// `BandJoin` (CR 508.1e) after a `DeclareAttacker`: the tampered row names
/// another band.
#[test]
fn a_band_join_replays() {
    big(|| {
        let mut b = Bench::new();
        let att = b.obj(BF);
        b.emit(
            |id| Event::new(K::DeclareAttacker, id).with_a(att).with_b(1),
            &[],
        );
        let ev = b.emit(|id| Event::new(K::BandJoin, id).with_a(att).with_b(1), &[]);
        b.check(2, ev.with_b(2), &[], "band id");
    });
}

/// `StopBlock` (CR 506.4d) after an attacked permanent blocked: the tampered
/// row names the attacker.
#[test]
fn a_stopped_block_replays() {
    big(|| {
        let mut b = Bench::new();
        let (att, pw) = (b.obj(BF), b.obj(BF + 1));
        b.emit(
            |id| Event::new(K::DeclareAttacker, id).with_a(att).with_b(pw),
            &[],
        );
        b.emit(
            |id| Event::new(K::DeclareBlocker, id).with_a(pw).with_b(att),
            &[],
        );
        let ev = b.emit(|id| Event::new(K::StopBlock, id).with_a(pw), &[]);
        assert_eq!(b.replays(), 3);
        assert!(
            b.tampered(ev.with_a(att), &[]).is_some(),
            "a row naming an attacker that blocks nothing must not replay"
        );
    });
}

/// A plain `CeAdd` (CR 611.2, no locked set; the locked-set form is in
/// `replay_branches.rs`) and `CeEnd` (CR 611.2b).
#[test]
fn plain_continuous_effects_replay() {
    big(|| {
        let mut b = Bench::new();
        let (o, o2) = (b.obj(BF), b.obj(BF + 1));
        let ev = b.emit(
            |id| Event::new(K::CeAdd, id).with_a(0).with_c(0),
            &ce_words(o, 1),
        );
        // Past the version word and the entry's header (#439).
        assert_eq!(
            &b.rec.bodies()[3..],
            &ce_words(o, 1)[..],
            "the record holds it"
        );
        b.check(1, ev, &ce_words(o, 2), "effect record");
        b.emit(
            |id| Event::new(K::CeAdd, id).with_a(0).with_c(1),
            &ce_words(o2, 1),
        );
        let ev = b.emit(|id| Event::new(K::CeEnd, id).with_c(0), &[]);
        b.check(3, ev.with_c(1), &[], "effect row");
    });
}

/// `ShieldAdd` (CR 615.1a), `ShieldUse` (CR 615.7) and `ShieldEnd` (CR
/// 514.2, 615.1): the prevention shield pool.
#[test]
fn shields_replay() {
    big(|| {
        let mut b = Bench::new();
        let src = b.obj(BF);
        let ev = b.emit(
            |id| Event::new(K::ShieldAdd, id).with_a(0).with_c(0),
            &shield_words(5),
        );
        b.check(1, ev, &shield_words(6), "shield record");
        let ev = b.emit(
            |id| Event::new(K::ShieldUse, id).with_a(src).with_b(2).with_c(0),
            &[],
        );
        b.check(2, ev.with_b(3), &[], "amount used");
        b.emit(
            |id| Event::new(K::ShieldAdd, id).with_a(0).with_c(1),
            &shield_words(4),
        );
        let ev = b.emit(|id| Event::new(K::ShieldEnd, id).with_c(0), &[]);
        b.check(4, ev.with_c(1), &[], "shield row");
    });
}

/// `DelayedEnd` (CR 603.7c) after two `DelayedAdd` rows.
#[test]
fn a_delayed_trigger_end_replays() {
    big(|| {
        let mut b = Bench::new();
        let add = |c| move |id| Event::new(K::DelayedAdd, id).with_a(0).with_c(c);
        b.emit(add(0), &delayed_words(77));
        b.emit(add(1), &delayed_words(78));
        let ev = b.emit(|id| Event::new(K::DelayedEnd, id).with_c(0), &[]);
        b.check(3, ev.with_c(1), &[], "delayed row");
    });
}

/// `TriggerPut` (CR 603.3) and `PendingLki` (CR 603.3, 608.2h) on pending
/// triggers.
#[test]
fn pending_trigger_rows_replay() {
    big(|| {
        let mut b = Bench::new();
        let pend = |id| Event::new(K::TriggerPend, id).with_a(0);
        b.emit(pend, &pending_words(&[]));
        b.emit(pend, &pending_words(&[]));
        let ev = b.emit(|id| Event::new(K::TriggerPut, id).with_c(0), &[]);
        b.check(3, ev.with_c(1), &[], "pending row");
        let image = vec![7u16; TRIG_LKI_WORDS];
        let ev = b.emit(
            |id| Event::new(K::PendingLki, id).with_a(0).with_c(1),
            &image,
        );
        b.check(4, ev, &[8u16; TRIG_LKI_WORDS], "LKI image");
    });
}

/// A `TriggerPend` whose subject and source LKI images differ (CR 603.10a,
/// 608.2h): both are staged and each lands in its own LKI row, so swapping
/// them leaves another store.
#[test]
fn a_pend_with_two_distinct_images_replays() {
    big(|| {
        let mut b = Bench::new();
        let both = pend::SUBJECT_LKI | pend::SOURCE_LKI;
        let ev = b.emit(
            |id| Event::new(K::TriggerPend, id).with_a(0).with_cause(both),
            &pending_words(&[7, 9]),
        );
        b.check(1, ev, &pending_words(&[9, 7]), "image order");
    });
}

/// A `TriggerPend` that carries the counters its subject had as it left (CR 122.2, 603.10a): the
/// `c` last words of its payload. They land behind the subject's last-known row, so other counters
/// leave another store; a `c` with no such words behind the rest is refused.
#[test]
fn a_pend_with_kept_counters_replays() {
    big(|| {
        let image = Lki {
            old: 1,
            ..Lki::ZERO
        };
        let mut row = [0u16; TRIG_LKI_WORDS];
        assert!(bytes_to_words(&lki_to_bytes(&image), &mut row));
        let words = |n: u16| {
            // The object, one kind, and `n` counters of kind 1.
            let tail = [1, 0, 1, n << 8 | 1, 0];
            [pending_words(&[]), row.to_vec(), tail.to_vec()].concat()
        };
        let pend = |id| {
            let ev = Event::new(K::TriggerPend, id).with_a(0).with_c(5);
            ev.with_cause(pend::SUBJECT_LKI)
        };
        let mut other = Bench::new();
        let mut d = Box::new(n4::Derived::ZERO);
        let short = &words(3)[..TRIG_RECORD_WORDS + TRIG_LKI_WORDS];
        let refused = emit::<NoJournal, (), St>(&mut other.live, &mut d, &mut (), &pend(1), short);
        assert_eq!(refused, Err(EmitError::BadOperand(K::TriggerPend)));
        let mut b = Bench::new();
        let ev = b.emit(pend, &words(3));
        let cells = lki_row_cells(&b.live.lki[0], &b.live.lki_spill);
        assert_eq!(cells.collect::<Vec<_>>(), [0x301], "three counters of kind 1");
        b.check(1, ev, &words(4), "counter count");
    });
}

/// Prepares a spell on the stack and an innermost `Resolve` frame with a
/// two-entry target LKI tail so `TargetLki` can write either entry.
fn prep_resolve_lki(st: &mut St) {
    st.create(FREE as u16, 3000, 0, 0, zone::hand(0), Pos::Bottom)
        .expect("hand");
    let hand = st.obj(FREE as u16).expect("obj").to_u32();
    let mut d = Box::new(n4::Derived::ZERO);
    let mut run =
        |ev: Event| emit::<NoJournal, (), St>(st, &mut d, &mut (), &ev, &[]).expect("prep");
    let spell = run(Event::new(K::PushSpell, 1).with_a(hand).with_seat(0)).to_u32();
    let push = |size: usize, kind: u8| {
        Event::new(K::FramePush, 0)
            .with_a(NO_BODY)
            .with_c(frame_bytes(kind, size, 0))
    };
    run(push(16, 0));
    run(push(FrameResolve::SIZE + set_tail::SETS + 2 * Lki::SIZE, RESOLVE_KIND));
    let t = 16 + FrameResolve::SIZE;
    let mut set = |at: usize, width: usize, v: u64| {
        run(Event::new(K::FrameSet, 0)
            .with_b(v as u32)
            .with_a((v >> 32) as u32)
            .with_c(frame_set(at as u16, width)));
    };
    set(16 + RESOLVE_OBJ, 4, u64::from(spell));
    set(t + set_tail::K, 1, 0);
    set(t + set_tail::LKI_N, 1, 2);
}

/// `TargetLki` (CR 608.2h, 400.7): a target's LKI image written into the
/// innermost `Resolve` frame's target LKI tail.
#[test]
fn target_lki_replays() {
    big(|| {
        let mut b = Bench::with(prep_resolve_lki);
        let spell = b.obj(b.live.zone_slots(zone::stack(4))[0]);
        let image = vec![7u16; TRIG_LKI_WORDS];
        let ev = b.emit(
            |id| {
                Event::new(K::TargetLki, id)
                    .with_a(0)
                    .with_b(spell)
                    .with_c(0)
            },
            &image,
        );
        b.check(1, ev, &[8u16; TRIG_LKI_WORDS], "LKI image");
        b.check(1, ev.with_c(1), &image, "target index");
    });
}

/// An innermost `Resolve` frame with one set register, for `SetLki`.
fn prep_resolve_set(st: &mut St) {
    let mut d = Box::new(n4::Derived::ZERO);
    let mut run =
        |ev: Event| emit::<NoJournal, (), St>(st, &mut d, &mut (), &ev, &[]).expect("prep");
    let push = |size: usize, kind: u8| {
        Event::new(K::FramePush, 0)
            .with_a(NO_BODY)
            .with_c(frame_bytes(kind, size, 0))
    };
    run(push(16, 0));
    run(push(FrameResolve::SIZE + set_tail::SETS + 80, RESOLVE_KIND));
    let t = 16 + FrameResolve::SIZE;
    run(Event::new(K::FrameSet, 0)
        .with_b(1)
        .with_c(frame_set((t + set_tail::K) as u16, 1)));
}

/// `SetLki` (CR 608.2h, 400.7j): a moved member's image in the pool run the
/// innermost `Resolve` frame's set tail names, then the run freed.
#[test]
fn set_lki_replays() {
    big(|| {
        let mut b = Bench::with(prep_resolve_set);
        let image = vec![7u16; TRIG_LKI_WORDS];
        let ev = b.emit(|id| Event::new(K::SetLki, id).with_b(0).with_c(2), &image);
        b.check(1, ev, &[8u16; TRIG_LKI_WORDS], "LKI image");
        b.emit(|id| Event::new(K::SetLki, id).with_cause(1), &[]);
    });
}

/// `GroupLki` (CR 608.2h; #1398 item 18): snapshots a departing live member of
/// a pending or stack triggered ability's event group.
#[test]
fn group_lki_replays() {
    big(|| {
        let mut b = Bench::new();
        let o = b.obj(BF);
        let mut pw = pending_words(&[]);
        pw.extend([1, o as u16, (o >> 16) as u16]);
        b.emit(
            |id| {
                Event::new(K::TriggerPend, id)
                    .with_a(0)
                    .with_cause(pend::GROUP)
            },
            &pw,
        );
        b.emit(
            |id| {
                Event::new(K::TriggerPend, id)
                    .with_a(0)
                    .with_cause(pend::GROUP)
            },
            &pw,
        );
        let img = |to: u8| {
            let mut w = [0u16; TRIG_LKI_WORDS];
            let rec = Lki {
                old: o,
                from: zone::battlefield(4),
                to,
                ..Lki::ZERO
            };
            assert!(bytes_to_words(&lki_to_bytes(&rec), &mut w));
            w
        };
        let img_gy = img(zone::graveyard(0));
        let img_ex = img(zone::exile(4));
        let ev = b.emit(
            |id| {
                Event::new(K::GroupLki, id)
                    .with_a(0)
                    .with_cause(group_lki_cause::PENDING)
                    .with_c(0)
            },
            &img_gy,
        );
        b.check(3, ev, &img_ex, "LKI image");
        b.check(3, ev.with_c(1), &img_gy, "pending row");
    });
}

/// `LinkSet` and `LinkClear` (CR 607): the linked-ability pool.
#[test]
fn links_replay() {
    big(|| {
        let mut b = Bench::new();
        let (o, o2) = (b.obj(BF), b.obj(BF + 1));
        let ev = b.emit(
            |id| Event::new(K::LinkSet, id).with_a(o).with_b(5 | 9 << 16),
            &[],
        );
        b.check(1, ev.with_b(5 | 10 << 16), &[], "linked value");
        b.emit(
            |id| Event::new(K::LinkSet, id).with_a(o2).with_b(6 | 9 << 16),
            &[],
        );
        let ev = b.emit(|id| Event::new(K::LinkClear, id).with_c(0), &[]);
        b.check(3, ev.with_c(1), &[], "link row");
    });
}

/// `Restart` (CR 728) after a `GameOver`, `Tally`, `Act` (CR 701.62b) and
/// `TailOwed` (CR 800.4a): game and history rows.
#[test]
fn game_and_history_rows_replay() {
    big(|| {
        let mut b = Bench::new();
        b.emit(|id| Event::new(K::GameOver, id).with_b(0b0010), &[]);
        b.emit(|id| Event::new(K::Restart, id), &[]);
        assert_eq!(b.replays(), 2);
        let n = |n: u32| tally::FIRST as u32 | n << 8;
        let ev = b.emit(|id| Event::new(K::Tally, id).with_seat(0).with_c(n(1)), &[]);
        b.check(3, ev.with_c(n(2)), &[], "count");
        let (o, o2) = (b.obj(BF), b.obj(BF + 1));
        b.emit(|id| Event::new(K::Act, id).with_a(o).with_b(o2), &[]);
        assert_eq!(b.replays(), 4);
        b.emit(|id| Event::new(K::TailOwed, id).with_b(1), &[]);
        assert_eq!(b.replays(), 5);
    });
}

/// `SbaChecked` (CR 704.5b) clears a drew-from-empty flag; `DeathtouchSeen`
/// (CR 704.5h) clears a deathtouch mark.
#[test]
fn state_check_rows_replay() {
    big(|| {
        let mut b = Bench::with(|st| st.seats[0].flags |= DREW_EMPTY);
        let ev = b.emit(|id| Event::new(K::SbaChecked, id).with_a(0b0001), &[]);
        b.check(1, ev.with_a(0b0010), &[], "seat mask");
        let (o, src, other) = (b.obj(BF), b.obj(BF + 1), b.obj(BF + 2));
        b.emit(
            |id| {
                Event::new(K::MarkDamage, id)
                    .with_a(o)
                    .with_b(src)
                    .with_c(1)
                    .with_flags(1)
            },
            &[],
        );
        let ev = b.emit(|id| Event::new(K::DeathtouchSeen, id).with_a(o), &[]);
        b.check(3, ev.with_a(other), &[], "object");
    });
}

/// `EmptyBatch` (#486): the row names an id `next_batch` took, so the
/// replay takes it too.
#[test]
fn an_empty_batch_replays() {
    big(|| {
        let mut b = Bench::new();
        b.emit(|id| Event::new(K::EmptyBatch, id), &[]);
        assert_eq!(b.replays(), 1);
    });
}

/// The record as the `Full` log, rolled back (CR 734.1) to a mark taken
/// before a batch holding a `CeAdd` and a `ShieldAdd`: the record drops the
/// batch's rows and staged words, and the shortened log replays.
#[test]
fn a_rollback_drops_a_staged_batch() {
    big(|| {
        let mut b = Bench::new();
        let o = b.obj(BF);
        b.emit(|id| Event::new(K::GainLife, id).with_seat(0).with_b(2), &[]);
        let (rows, bodies) = (b.rec.log.len(), b.rec.bodies().len());
        let m = open_mark::<Full, Rec, St>(&mut b.live, &*b.rec).expect("mark");
        let id = next_batch(&mut *b.live).expect("batch");
        let ce = Event::new(K::CeAdd, id).with_a(0).with_c(0);
        emit::<Full, Rec, St>(&mut b.live, &mut b.d, &mut b.rec, &ce, &ce_words(o, 1))
            .expect("effect");
        let sh = Event::new(K::ShieldAdd, id).with_a(0).with_c(0);
        emit::<Full, Rec, St>(&mut b.live, &mut b.d, &mut b.rec, &sh, &shield_words(5))
            .expect("shield");
        assert_eq!(b.rec.log.len(), rows + 2);
        rollback::<Full, Rec, St>(&mut b.live, &mut b.d, &mut b.rec, m, &mut [], &[])
            .expect("rollback");
        assert_eq!(b.rec.log.len(), rows, "the batch's rows left the log");
        assert_eq!(b.rec.bodies().len(), bodies, "and their staged words");
        assert_eq!(verify(&b.rec, &b.live).map(|r| r.events), Ok(1));
    });
}

/// `SourceLki` (CR 113.7a, 608.2h, D17): a stack ability whose source has left
/// takes a reference on the source's `Lki` row, shared by equal image, and
/// holds row + 1 in `cast_flags`.
#[test]
fn source_lki_replays() {
    big(|| {
        let mut b = Bench::new();
        let src = b.obj(BF);
        b.emit(
            |id| {
                Event::new(K::PushAbility, id)
                    .with_seat(0)
                    .with_a(FREE)
                    .with_b(src)
                    .with_c(1)
                    .with_flags(ACTIVATED_FLAG)
            },
            &[],
        );
        let ab = b.made;
        let img = |to: u8| {
            let mut w = [0u16; TRIG_LKI_WORDS];
            let rec = Lki {
                old: src,
                from: zone::battlefield(4),
                to,
                ..Lki::ZERO
            };
            assert!(bytes_to_words(&lki_to_bytes(&rec), &mut w));
            w
        };
        let ev = b.emit(
            |id| Event::new(K::SourceLki, id).with_a(0).with_b(ab),
            &img(zone::graveyard(0)),
        );
        let slot = usize::from(FREE as u16);
        assert_ne!(b.live.slots[slot].cast_flags & 0x1fff, 0, "a row is held");
        b.check(2, ev, &img(zone::exile(4)), "LKI image");
    });
}
