//! Every fold writes only its declared write-set (03 "Read-sets and
//! write-sets", D5): for each folded
//! kind, events over a grid of operands are emitted on a board with a
//! `Resolve` frame whose set registers hold every slot (so the set sweep
//! writes too); every success may change only `WRITES[kind]`, every
//! failure nothing, and every folded kind must succeed at least once. The
//! grid runs on two boards (the second holds tapped, damaged, countered,
//! attached and face-down permanents) and every emit runs armed with zero
//! allocations. The other direction is a ratchet: the facets the cases
//! changed, over all cases of a kind, must equal its write-set less
//! `UNREACHED`, so a write-set widened past what any case changes, or a new
//! kind, cannot land without a case or a stated gap.

gx_alloc::install!();

use gx_state::event::emit::{
    COLLECT_NONE, NO_BODY, NO_LKI, RECORD_WORDS, RESOLVE_KIND, RESOLVE_OBJ, SHIELD_WORDS,
    TRIG_LKI_WORDS, TRIG_RECORD_WORDS, bytes_to_words, delayed_to_bytes, frame_bytes, frame_set,
    mana, pending_to_bytes, record_to_words, set_tail, shield_add, shield_flag, shield_to_words,
};
use gx_state::event::facet;
use gx_state::event::verify::{StoreFacets, damaged_of};
use gx_state::event::{
    EmitError, Event, EventKind as K, FOLDED, Purpose, SEAT_NONE, SourceFlag, WRITES, counter,
    designation, emit,
};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::d07_replacement::Shield;
use gx_state::store::d08_triggers::{Delayed, Pending};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};

thread_local! {
    static REACHED: std::cell::RefCell<[u64; 128]> = const { std::cell::RefCell::new([0; 128]) };
}

type St = n4::Store;
type Dv = n4::Derived;

fn em(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> Result<ObjRef, EmitError> {
    let armed = gx_alloc::check::arm();
    let r = emit::<NoJournal, (), St>(g, d, &mut (), &ev, p);
    assert_eq!(armed.disarm(), 0, "{ev:?} allocated");
    r
}

fn set(g: &mut St, d: &mut Dv, at: usize, width: usize, v: u64) {
    let ev = Event::new(K::FrameSet, 0)
        .with_b(v as u32)
        .with_a((v >> 32) as u32)
        .with_c(frame_set(at as u16, width));
    em(g, d, ev, &[]).unwrap();
}

/// Libraries of 4 for every seat (slots 0 to 15), a hand card each (16 to
/// 19), two permanents each (20 to 27), a spell and an ability on the
/// stack; a `Resolve` frame with k = 2 whose registers hold every slot.
fn board() -> (Box<St>, Box<Dv>, [u32; 8]) {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(11));
    g.header.seat_fields[0] = 4;
    let mut d = Box::new(Dv::ZERO);
    let mk = |g: &mut St, d: &mut Dv, slot: u32, z: u8, owner: u32| {
        let ev = Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b((100 + slot) | owner << 24);
        em(g, d, ev, &[]).unwrap().to_u32()
    };
    for s in 0..4u32 {
        for k in 0..4 {
            mk(&mut g, &mut d, 4 * s + k, zone::library(s as usize), s);
        }
        mk(&mut g, &mut d, 16 + s, zone::hand(s as usize), s);
        mk(&mut g, &mut d, 20 + 2 * s, zone::battlefield(4), s);
        mk(&mut g, &mut d, 21 + 2 * s, zone::battlefield(4), s);
    }
    let spell = Event::new(K::PushSpell, 1)
        .with_a(g.obj(17).unwrap().to_u32())
        .with_seat(1);
    let spell = em(&mut g, &mut d, spell, &[]).unwrap().to_u32();
    let ability = Event::new(K::PushAbility, 1)
        .with_seat(2)
        .with_a(30)
        .with_b(g.obj(22).unwrap().to_u32())
        .with_c(3);
    let ability = em(&mut g, &mut d, ability, &[]).unwrap().to_u32();
    let s = g.slots.len();
    let push = |size: usize, kind: u8| {
        Event::new(K::FramePush, 1)
            .with_a(NO_BODY)
            .with_c(frame_bytes(kind, size, 0))
    };
    em(&mut g, &mut d, push(16, 0), &[]).unwrap();
    em(
        &mut g,
        &mut d,
        push(
            FrameResolve::SIZE + set_tail::SETS + 2 * (s / 8) + Lki::SIZE,
            RESOLVE_KIND,
        ),
        &[],
    )
    .unwrap();
    let t = 16 + FrameResolve::SIZE;
    set(&mut g, &mut d, 16 + RESOLVE_OBJ, 4, u64::from(spell));
    set(&mut g, &mut d, t + set_tail::K, 1, 2);
    set(
        &mut g,
        &mut d,
        t + set_tail::COLLECT,
        1,
        u64::from(COLLECT_NONE),
    );
    set(&mut g, &mut d, t + set_tail::LKI_N, 1, 1);
    for at in (t + set_tail::SETS..t + set_tail::SETS + 2 * (s / 8)).step_by(8) {
        set(&mut g, &mut d, at, 8, u64::MAX);
    }
    let o = |g: &St, s: u16| g.obj(s).unwrap().to_u32();
    let objs = [
        o(&g, 20),
        o(&g, 23),
        o(&g, 0),
        o(&g, 16),
        spell,
        ability,
        1,
        0,
    ];
    (g, d, objs)
}

/// The same board with state for every fold to change: tapped, face-down,
/// phased-out and damaged permanents, counters, an attachment, known cards.
fn loaded() -> (Box<St>, Box<Dv>, [u32; 8]) {
    let (mut g, mut d, objs) = board();
    // The ability on the stack holds an LKI row: its pending record's,
    // handed over by `TriggerPut` (D17), so a copy of it (`CopyStack`, CR
    // 707.10) and its leaving (`PopStack`) change LKI references (#535).
    let mut w = [0u16; 64];
    let n = payload(K::TriggerPend, &mut w);
    em(
        &mut g,
        &mut d,
        Event::new(K::TriggerPend, 1).with_cause(1),
        &w[..n],
    )
    .unwrap();
    let put = Event::new(K::TriggerPut, 1).with_a(objs[5]).with_c(0);
    em(&mut g, &mut d, put, &[]).unwrap();
    for i in 20..28usize {
        let st = if i % 2 == 0 {
            status::TAPPED | status::FACE_DOWN
        } else {
            status::PHASED_OUT | status::FLIPPED
        };
        g.slots[i].status |= st;
        g.slots[i].damage = 3;
        g.slots[i].counters_0 = 1 | 2 << 8;
        g.slots[i].known = 0b1111;
    }
    g.slots[22].status |= status::DEATHTOUCHED;
    // The damage written above outside a fold: the header's count follows
    // it, as the damage folds keep it (D-P3).
    g.header.damaged = damaged_of(&g.slots, n4::N);
    g.slots[21].attached = objs[0];
    g.slots[20].attach_head = 22;
    // The ability on the stack has a facts word: a copy of it takes
    // `COPY_MASK` (CR 707.10, D-ARCH1) and a pop clears it (CR 400.7), the
    // board's DESIGNATION change for CopyStack and PopStack.
    g.facts[usize::from(ObjRef::from_u32(objs[5]).slot)] = 1 << 8;
    g.seats[1].poison = 2;
    g.seats[1].designations = 1;
    // The first set register holds all but slot 0, so a shuffle of that
    // library carries the gap to another slot (CR 701.24a), the board's
    // CONTROL change for Shuffle.
    let t = 16 + FrameResolve::SIZE;
    set(&mut g, &mut d, t + set_tail::SETS, 8, u64::MAX - 1);
    (g, d, objs)
}

/// The payload: a pending record with no LKI, a delayed record, or a
/// library order (whichever the kind reads at `a` = 0).
fn payload(k: K, out: &mut [u16; 64]) -> usize {
    match k {
        K::TriggerPend => {
            let p = Pending {
                source: 1,
                subject: 1,
                ability: 1,
                source_lki: NO_LKI,
                subject_lki: NO_LKI,
                ..Pending::ZERO
            };
            assert!(bytes_to_words(&pending_to_bytes(&p), out));
            // One LKI image, read with `cause` SUBJECT_LKI (1).
            out[TRIG_RECORD_WORDS..TRIG_RECORD_WORDS + TRIG_LKI_WORDS].fill(7);
            TRIG_RECORD_WORDS + TRIG_LKI_WORDS
        }
        K::PendingLki => {
            out[..TRIG_LKI_WORDS].fill(7);
            TRIG_LKI_WORDS
        }
        K::TargetLki | K::GroupLki | K::SourceLki | K::SetLki => {
            out[..TRIG_LKI_WORDS].fill(7);
            TRIG_LKI_WORDS
        }
        K::DelayedAdd => {
            let rec = Delayed {
                named_lki: NO_LKI,
                ..Delayed::ZERO
            };
            assert!(bytes_to_words(&delayed_to_bytes(&rec), out));
            TRIG_RECORD_WORDS
        }
        K::ShieldAdd => {
            let sh = Shield {
                recipient: 1,
                remaining: 5,
                ..Shield::ZERO
            };
            assert!(shield_to_words(&sh, out));
            SHIELD_WORDS
        }
        _ => {
            for (i, w) in out.iter_mut().enumerate() {
                *w = (3 - i as u16 % 4) % 4;
            }
            4
        }
    }
}

/// The explicit events for kinds the grid cannot reach, after any setup
/// they need (applied to `g` unchecked).
fn extra(k: K, g: &mut St, d: &mut Dv, objs: &[u32; 8], w: &mut [u16; 64]) -> Option<Event> {
    let pre = |g: &mut St, d: &mut Dv, ev: Event, p: &[u16]| {
        em(g, d, ev, p).unwrap();
    };
    let attack = Event::new(K::DeclareAttacker, 1).with_a(objs[0]).with_b(1);
    Some(match k {
        K::StackWord => Event::new(K::StackWord, 1)
            .with_a(objs[4])
            .with_b(objs[0])
            .with_c(1 << 8),
        K::LinkClear => {
            let set = Event::new(K::LinkSet, 1)
                .with_a(objs[0])
                .with_b(5 | 9 << 16);
            pre(g, d, set, &[]);
            Event::new(K::LinkClear, 1).with_c(0)
        }
        K::Chance => Event::chance(1, Purpose::Die, 1, 0, SourceFlag::Rng),
        K::Draw => Event::draw(1, 2, g.obj(8).unwrap().to_u32()),
        K::SpendMana => {
            let add = Event::new(K::AddMana, 1)
                .with_seat(1)
                .with_c(mana::word(mana::key(0, 1, mana::GENERIC), 2));
            pre(g, d, add, &[]);
            Event::new(K::SpendMana, 1)
                .with_seat(1)
                .with_c(mana::word(mana::key(0, 1, mana::GENERIC), 1))
        }
        K::AddMana | K::EmptyPool => {
            let add = Event::new(K::AddMana, 1)
                .with_seat(1)
                .with_c(mana::word(mana::key(0, 1, mana::GENERIC), 2));
            if k == K::EmptyPool {
                pre(g, d, add, &[]);
                Event::new(K::EmptyPool, 1).with_seat(1)
            } else {
                add
            }
        }
        K::GameOver => {
            let down = Event::new(K::TurnFaceDown, 1).with_a(objs[0]);
            pre(g, d, down, &[]);
            Event::new(K::GameOver, 1).with_b(1)
        }
        K::Tally => Event::new(K::Tally, 1)
            .with_seat(0)
            .with_c(gx_state::event::tally::FIRST as u32 | 1 << 8),
        K::PushAbility => Event::new(K::PushAbility, 1)
            .with_seat(2)
            .with_a(31)
            .with_b(objs[1])
            .with_c(3),
        // CR 707.10: a copy, in a free slot, of the spell on the stack, or
        // on the loaded board of the ability holding an LKI row (D17).
        K::CopyStack => {
            let ab = ObjRef::from_u32(objs[5]).slot as usize;
            let of = if g.slots[ab].cast_x != 0 {
                objs[5]
            } else {
                objs[4]
            };
            Event::new(K::CopyStack, 1)
                .with_seat(1)
                .with_a(32)
                .with_b(of)
        }
        K::PopStack => Event::new(K::PopStack, 1)
            .with_a(objs[5])
            .with_cause(Cause::Resolve as u8),
        // CR 508.7a: the attacker of seat 1 now attacks seat 2.
        K::ReselectAttack => {
            pre(g, d, attack, &[]);
            Event::new(k, 1).with_a(objs[0]).with_b(2)
        }
        // CR 506.4d: the attacked permanent that blocks stops blocking.
        K::StopBlock => {
            let hit = Event::new(K::DeclareAttacker, 1)
                .with_a(objs[0])
                .with_b(objs[1]);
            pre(g, d, hit, &[]);
            let block = Event::new(K::DeclareBlocker, 1)
                .with_a(objs[1])
                .with_b(objs[0]);
            pre(g, d, block, &[]);
            Event::new(k, 1).with_a(objs[1])
        }
        // CR 508.1e: the attacker joins band 1.
        K::BandJoin => {
            pre(g, d, attack, &[]);
            Event::new(k, 1).with_a(objs[0]).with_b(1)
        }
        K::DeclareBlocker | K::RemoveFromCombat => {
            pre(g, d, attack, &[]);
            if k == K::RemoveFromCombat {
                Event::new(k, 1).with_a(objs[0])
            } else {
                Event::new(k, 1).with_a(objs[1]).with_b(objs[0])
            }
        }
        // CR 800.4a: the left row of an attack on seat 1 goes with that seat.
        K::SeatLeaves => {
            pre(g, d, attack.with_c(2), &[]);
            let gone = Event::new(K::RemoveFromCombat, 1).with_a(objs[0]);
            pre(g, d, gone, &[]);
            Event::new(k, 1).with_b(1 << 1)
        }
        K::CeAdd | K::CeEnd => {
            let r = CeRecord {
                src: objs[0],
                scope: objs[0],
                routine: 1,
                ..CeRecord::ZERO
            };
            assert!(record_to_words(&r, w));
            let add = Event::new(K::CeAdd, 1).with_c(0);
            if k == K::CeAdd {
                return Some(add);
            }
            pre(g, d, add, &w[..RECORD_WORDS]);
            Event::new(K::CeEnd, 1).with_c(0)
        }
        K::ShieldUse => {
            g.shields_free[0] &= !1;
            g.shields[0].remaining = 5;
            Event::new(K::ShieldUse, 1).with_b(2).with_c(0)
        }
        // 704.5b: a flag the check read, cleared in its batch.
        K::SbaChecked => {
            g.seats[0].flags |= gx_state::zone::DREW_EMPTY;
            Event::new(K::SbaChecked, 1).with_a(1)
        }
        // The row an object made takes that object's last-known row as it leaves, and its end
        // gives it back (CR 608.2h, 615.5).
        K::ShieldAdd | K::ShieldEnd => {
            let made = Shield {
                recipient: 1,
                source: objs[0],
                remaining: 5,
                flags: shield_flag::BODY,
                ..Shield::ZERO
            };
            assert!(shield_to_words(&made, w));
            let add = Event::new(K::ShieldAdd, 1).with_c(0);
            pre(g, d, add, &w[..SHIELD_WORDS]);
            w[..TRIG_LKI_WORDS].fill(7);
            w[0] = objs[0] as u16;
            w[1] = (objs[0] >> 16) as u16;
            let keep = add.with_cause(shield_add::SOURCE);
            if k == K::ShieldAdd {
                return Some(keep);
            }
            pre(g, d, keep, &w[..TRIG_LKI_WORDS]);
            Event::new(K::ShieldEnd, 1).with_c(0)
        }
        K::DelayedEnd => {
            let n = payload(K::DelayedAdd, w);
            pre(g, d, Event::new(K::DelayedAdd, 1), &w[..n]);
            Event::new(K::DelayedEnd, 1).with_c(0)
        }
        K::TriggerPend => {
            let n = payload(K::TriggerPend, w);
            w[n] = 1;
            w[n + 1] = objs[0] as u16;
            w[n + 2] = (objs[0] >> 16) as u16;
            Event::new(K::TriggerPend, 1).with_cause(
                gx_state::event::emit::pend::SUBJECT_LKI | gx_state::event::emit::pend::GROUP,
            )
        }
        K::TriggerPut => {
            let n = payload(K::TriggerPend, w);
            // A put that names a defending player keeps it in its facts word.
            w[11] = 2 << 4;
            pre(g, d, Event::new(K::TriggerPend, 1).with_cause(1), &w[..n]);
            Event::new(K::TriggerPut, 1).with_c(0)
        }
        K::PendingLki => {
            let n = payload(K::TriggerPend, w);
            pre(g, d, Event::new(K::TriggerPend, 1), &w[..n]);
            Event::new(K::PendingLki, 1).with_c(0)
        }
        K::TargetLki => Event::new(K::TargetLki, 1)
            .with_a(0)
            .with_b(objs[4])
            .with_c(0),
        K::GroupLki => {
            let _ = payload(K::TriggerPend, w);
            w[TRIG_RECORD_WORDS] = 1;
            w[TRIG_RECORD_WORDS + 1] = objs[0] as u16;
            w[TRIG_RECORD_WORDS + 2] = (objs[0] >> 16) as u16;
            pre(
                g,
                d,
                Event::new(K::TriggerPend, 1).with_cause(gx_state::event::emit::pend::GROUP),
                &w[..TRIG_RECORD_WORDS + 3],
            );
            w[..TRIG_LKI_WORDS].fill(7);
            w[0] = objs[0] as u16;
            w[1] = (objs[0] >> 16) as u16;
            Event::new(K::GroupLki, 1).with_c(0)
        }
        // The stack ability's own source image: `old` is its `stack_source`,
        // so the fold takes the row (CR 113.7a, 608.2h).
        K::SourceLki => {
            let src = g.obj(22).unwrap().to_u32();
            w[..TRIG_LKI_WORDS].fill(7);
            w[0] = src as u16;
            w[1] = (src >> 16) as u16;
            Event::new(K::SourceLki, 1).with_a(0).with_b(objs[5])
        }
        K::Unattach => Event::new(K::Unattach, 1).with_a(g.obj(21).unwrap().to_u32()),
        K::AddCounters => Event::new(K::AddCounters, 1)
            .with_a(objs[0])
            .with_c(u32::from(counter::KEYWORD_FROM) | 1 << 8),
        // Object branches (`SEAT_NONE`): commander on `board()`, protector on `loaded()`.
        K::Designate | K::Undesignate => {
            let c = if g.slots[20].damage == 0 {
                u32::from(designation::COMMANDER) | 1 << 8 | 1 << 16
            } else {
                u32::from(designation::PROTECTOR) | 1 << 8
            };
            let set = Event::new(K::Designate, 1).with_a(objs[0]).with_c(c);
            if k == K::Designate {
                set
            } else {
                pre(g, d, set, &[]);
                Event::new(K::Undesignate, 1)
                    .with_a(objs[0])
                    .with_c(c & 0xff)
            }
        }
        K::DropTurn => {
            pre(g, d, Event::new(K::AddTurn, 1).with_seat(1), &[]);
            Event::new(K::DropTurn, 1).with_seat(1)
        }
        K::LibraryRandomBottom => {
            pre(
                g,
                d,
                Event::new(K::Reveal, 1)
                    .with_a(g.obj(0).unwrap().to_u32())
                    .with_b(0b1111),
                &[],
            );
            g.slots[0].status |= status::REVEALED;
            Event::new(K::LibraryRandomBottom, 1).with_seat(0).with_c(0)
        }
        _ => return None,
    })
}

/// Emits `ev`: 1 on a success that wrote only `WRITES[kind]` (then undone
/// by copy), 0 on a failure that wrote nothing.
fn tries(ev: Event, p: &[u16], g: &mut St, d: &mut Dv) -> usize {
    let k = ev.event_kind().unwrap();
    let before = *g;
    let dbefore = *d;
    match em(g, d, ev, p) {
        Ok(_) => {
            let t = before.touched(g);
            assert_eq!(t & !WRITES[k as usize], 0, "{k:?} {ev:?} wrote {t:#x}");
            REACHED.with(|r| r.borrow_mut()[k as usize] |= t);
            *g = before;
            *d = dbefore;
            1
        }
        Err(_) => {
            assert!(before == *g, "{k:?} {ev:?}: a failed emit wrote");
            *d = dbefore;
            0
        }
    }
}

/// What the grid cannot make a fold change: the kind's write-set is the
/// union of its paths, and these facets belong to paths the grid does not
/// drive (a move to a zone the board has no card for, a damage source with
/// a commander, a turn with a history). A ratchet in both directions: a
/// facet the grid starts to change must leave this table, and a write-set
/// facet no case changes must be listed here, so a widened write-set or a
/// new kind cannot land without a case or a stated reason.
const UNREACHED: &[(K, &[&str])] = &[
    (
        K::ZoneMove,
        &[
            "LKI",
            "CONTROL_SINCE",
            "ATTACH",
            "PILE",
            "TALLY",
            "COMBAT",
            "CE",
            "SHIELDS",
            "PENDING",
            "STICKERS",
            "SEAT_MARKS",
        ],
    ),
    (
        K::Draw,
        &[
            "LKI",
            "CONTROLLER",
            "CONTROL_SINCE",
            "TAPPED",
            "PHASING",
            "FACE_DOWN",
            "CHARS_BASE",
            "COUNTERS",
            "DAMAGE",
            "DEATHTOUCHED",
            "ATTACH",
            "DESIGNATION",
            "PILE",
            "TALLY",
            "STACK",
            "COMBAT",
            "CE",
            "SEAT_STATUS",
            "STICKERS",
            "SEAT_MARKS",
        ],
    ),
    // The seat's pending-return bit (`CMDR_RETURN`) is covered by gx-view's `sba_marks_fresh`.
    (K::SeatLeaves, &["SEAT_MARKS"]),
    (K::Undesignate, &["SEAT_MARKS"]),
    (K::Shuffle, &["ORDER", "KNOWN", "DESIGNATION"]),
    // The order only: a reorder changes no card's `known` mask.
    (K::LibraryOrder, &["KNOWN"]),
    (K::TurnFaceUp, &["KNOWN", "CHARS_BASE"]),
    (K::TurnFaceDown, &["CHARS_BASE"]),
    (K::SetFace, &["DESIGNATION", "PILE"]),
    (K::ControlChange, &["TIMESTAMP", "CONTROL_SINCE", "COMBAT"]),
    (K::DamageDealt, &["CMDR_DAMAGE"]),
    (
        K::PushSpell,
        &[
            "LKI",
            "CONTROL_SINCE",
            "ATTACH",
            "PILE",
            "TALLY",
            "COMBAT",
            "CE",
            "PENDING",
            "STICKERS",
            "SEAT_MARKS",
        ],
    ),
    (K::PushAbility, &["ACT_LOG"]),
    (K::PopStack, &["PENDING"]),
    (
        K::TurnBegin,
        &[
            "CONTROL_SINCE",
            "LIFE_TALLY",
            "DRAW_TALLY",
            "CAST_TALLY",
            "TALLY",
            "COMBAT",
            "PENDING",
        ],
    ),
    (K::StepBegin, &["TURN", "COMBAT"]),
    (K::StepEnd, &["TURN"]),
    (K::DeclareAttacker, &["HISTORY"]),
    (K::DeclareBlocker, &["HISTORY"]),
    (K::DelayedAdd, &["LKI"]),
    (K::DelayedEnd, &["LKI"]),
    (K::GameOver, &["SEAT_STATUS"]),
    (K::Restart, &["GAME"]),
    (K::CopyStack, &["CONTROL"]),
    // The row names a batch id `next_batch` already took (its `batch_next`
    // is a `CONTROL` field); the fold itself changes nothing (#486).
    (K::EmptyBatch, &["CONTROL"]),
    // Notification with no store state of its own (CR 701.62b).
    (K::Act, &["HISTORY"]),
    (K::DeathtouchSeen, &["DEATHTOUCHED"]),
];

#[test]
fn every_fold_writes_only_its_write_set() {
    let mut oks = [0usize; 128];
    for (base, base_d, objs) in [board(), loaded()] {
        let mut words = [0u16; 64];
        let a_s = objs;
        let b_s = [0, 1, 2, objs[1]];
        let c_s = [
            0,
            1,
            0x101,
            pack_dest(zone::graveyard(0), Pos::Top),
            pack_dest(zone::exile(4), Pos::Top),
        ];
        for k in K::ALL {
            if FOLDED & k.mask() == 0 {
                continue;
            }
            let n = payload(k, &mut words);
            let p = &words[..n];
            let mut ok = 0;
            let (mut g, mut d) = (Box::new(*base), Box::new(*base_d));
            let mut w = [0u16; 64];
            if let Some(ev) = extra(k, &mut g, &mut d, &objs, &mut w) {
                let p = if k == K::CeAdd {
                    &w[..RECORD_WORDS]
                } else if k == K::TriggerPend {
                    &w[..TRIG_RECORD_WORDS + TRIG_LKI_WORDS + 3]
                } else if matches!(k, K::GroupLki | K::SourceLki | K::ShieldAdd) {
                    &w[..TRIG_LKI_WORDS]
                } else {
                    p
                };
                ok += tries(ev, p, &mut g, &mut d);
            }
            for &a in &a_s {
                for &b in &b_s {
                    for &c in &c_s {
                        for cause in 0..2u8 {
                            for seat in [0u8, 1, SEAT_NONE] {
                                let ev = Event::new(k, 1)
                                    .with_a(a)
                                    .with_b(b)
                                    .with_c(c)
                                    .with_cause(cause)
                                    .with_seat(seat);
                                ok += tries(ev, p, &mut g, &mut d);
                            }
                        }
                    }
                }
            }
            oks[k as usize] += ok;
        }
    }
    let missing: Vec<K> = K::ALL
        .into_iter()
        .filter(|k| FOLDED & k.mask() != 0 && oks[*k as usize] == 0)
        .collect();
    assert!(missing.is_empty(), "no event reached: {missing:?}");
    let names = facet::NAMES;
    for k in K::ALL {
        if FOLDED & k.mask() == 0 {
            continue;
        }
        let r = REACHED.with(|r| r.borrow()[k as usize]);
        let u = WRITES[k as usize] & !r;
        let got: Vec<&str> = names
            .iter()
            .enumerate()
            .filter(|(i, _)| u >> i & 1 != 0)
            .map(|(_, n)| *n)
            .collect();
        let want: &[&str] = UNREACHED
            .iter()
            .find(|(q, _)| *q == k)
            .map_or(&[], |(_, w)| w);
        assert_eq!(got, want, "{k:?}: write-set facets no case changed");
    }
}

/// `StepBegin` of the beginning of combat step clears an earlier combat's
/// header (CR 507.1): `COMBAT` is in its write-set and its generation moves
/// then; a `StepBegin` that clears nothing leaves `COMBAT`'s generation where
/// it was, so views keyed on it do not recompute every step (D4, D5).
#[test]
fn step_begin_writes_combat_only_when_it_clears_the_header() {
    use gx_state::event::EmitDerived;
    use gx_state::event::emit::combat_at;
    let (mut g, mut d, _) = board();
    let bit = facet::bit::COMBAT as usize;
    let gen_of = |d: &mut Dv| EmitDerived::regions(d).generation(bit);
    let quiet = gen_of(&mut d);
    let ev = Event::new(K::StepBegin, 1).with_c(4);
    assert_eq!(tries(ev, &[], &mut g, &mut d), 1);
    em(&mut g, &mut d, ev, &[]).unwrap();
    assert_eq!(gen_of(&mut d), quiet, "nothing cleared: COMBAT untouched");
    g.combat[combat_at::DEFENDING] = 1;
    g.combat[combat_at::FLAGS] = 1;
    assert_eq!(tries(ev, &[], &mut g, &mut d), 1);
    em(&mut g, &mut d, ev, &[]).unwrap();
    assert_eq!(gen_of(&mut d), quiet + 1, "the clear bumps COMBAT");
}

/// `StackWord` pool 3 (`FLAGS`) writes only `cast_flags` (`STACK` facet) of a
/// stack spell and refuses a non-stack object.
#[test]
fn stack_word_flags_writes_only_stack_facet() {
    use gx_state::event::stack_word;
    let (mut g, mut d, objs) = board();
    let ev = Event::new(K::StackWord, 1)
        .with_a(objs[4])
        .with_b(0b01)
        .with_c(stack_word::c(stack_word::FLAGS, 0, 1));
    assert_eq!(tries(ev, &[], &mut g, &mut d), 1);
    em(&mut g, &mut d, ev, &[]).unwrap();
    let slot = ObjRef::from_u32(objs[4]).slot as usize;
    assert_eq!(g.slots[slot].cast_flags, 1);
    let non_stack = Event::new(K::StackWord, 1)
        .with_a(objs[0])
        .with_b(0b01)
        .with_c(stack_word::c(stack_word::FLAGS, 0, 1));
    assert_eq!(tries(non_stack, &[], &mut g, &mut d), 0);
}
