//! Rollback sets dirty what the forward event set dirty, for every event
//! kind (03 "Undo marks", 06 "Incremental behaviour"; D4, D6, D11; CR 734.1;
//! AUDIT-w6 W6-1): on a board with attachments (a host with two Equipment,
//! a control Aura), layered statics, a spell and an ability on the stack and
//! a `Resolve` frame whose set registers hold every slot, each folded kind is
//! emitted under an undo mark over a grid of operands; the views are pulled
//! (so the forward event's dirty bits are taken), the mark is rolled back,
//! the views are pulled again and every one must equal a rebuild from a
//! zeroed `derived`. The same is checked with no pull between the event and
//! the rollback. Every folded kind must succeed at least once, at four and
//! at eight seats, and nothing allocates. A kind that journals no byte across
//! every operand tried proves nothing, so it fails unless `NO_OP` names it;
//! `extra` gives the kinds that are no-ops on the plain board the state they
//! change (a face-down, tapped or damaged permanent, a pool, a commander).

gx_alloc::install!();

use gx_state::event::emit::DEALT_COMBAT;
use gx_state::event::emit::{
    COLLECT_NONE, NO_BODY, NO_LKI, RECORD_WORDS, RESOLVE_KIND, RESOLVE_OBJ, SHIELD_WORDS,
    TRIG_LKI_WORDS, TRIG_RECORD_WORDS, bytes_to_words, delayed_to_bytes, frame_bytes, frame_set,
    mana, pending_to_bytes, record_to_words, set_tail, shield_to_words,
};
use gx_state::event::verify::GAME_OVER;
use gx_state::event::{
    EmitDerived, EmitStore, Event, EventKind as K, FOLDED, Purpose, SEAT_NONE, SourceFlag, counter,
    designation, emit, open_mark, rollback,
};
use gx_state::journal::{Journal, NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::d07_replacement::Shield;
use gx_state::store::d08_triggers::{Delayed, Pending};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{self, Buffer, ViewId};

#[path = "rollback_oracle/prog.rs"]
mod prog;
use prog::*;

/// The views a pull of these three reaches: `ce`, `chars`, both indexes,
/// `sba_cand` and the activation sets it keeps (D4 order).
const TOP: [ViewId; 3] = [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand];

/// Kinds that journal nothing on this board, each with its reason (the
/// vacuous guard in `every_kind` fails on any other).
const NO_OP: [(K, &str); 5] = [
    (
        K::FramePush,
        "bytes above the mark's frame line are restored by `used`, not journalled",
    ),
    (
        K::SetDecision,
        "the control record is restored from the mark's saved state",
    ),
    (
        K::StepEnd,
        "writes no store bytes (the step lives in its frame)",
    ),
    (
        K::EmptyBatch,
        "names a batch id `next_batch` already took; writes no store bytes (#486)",
    ),
    (
        K::Act,
        "notification with no store state of its own (CR 701.62b)",
    ),
];

macro_rules! rollback_oracle {
    ($m:ident, $name:ident) => {
        mod $m {
            use super::*;
            use gx_state::scratch::$m::Scratch;
            use gx_state::store::$m::{Derived as Dv, N, S, Store as St};

            fn em<J: Journal>(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> Option<ObjRef> {
                emit::<J, (), St>(g, d, &mut (), &ev, p).ok()
            }

            fn pull_all(g: &St, d: &mut Dv, w: &mut Scratch) {
                for v in TOP {
                    derive::pull(g, d, &Prog, w, v).expect("pull");
                }
                assert!(gx_view::repl_index::numbering_in_order(g, d, &Prog));
            }

            /// The view regions that differ ("" when none); `chars`' `gen`
            /// and `changed` count the buffer's history (06 "Data").
            fn diff(a: &Dv, b: &Dv) -> &'static str {
                let (va, vb) = (a.view(), b.view());
                let z = gx_state::store::d06_layers::ChEntry::ZERO;
                let chars = (0..S).all(|s| {
                    let mut x = gx_view::chars::get(&va, s).unwrap_or(z);
                    let mut y = gx_view::chars::get(&vb, s).unwrap_or(z);
                    (x.r#gen, x.changed, y.r#gen, y.changed) = (0, 0, 0, 0);
                    x == y
                });
                let act = gx_view::act_sets::bytes(N, S);
                match () {
                    () if !chars => "chars",
                    () if a.ce_entries != b.ce_entries => "ce_entries",
                    () if a.ce_orders != b.ce_orders => "ce_orders",
                    () if a.trig_index != b.trig_index => "trig_index",
                    () if a.repl_index != b.repl_index => "repl_index",
                    () if a.sba_cand != b.sba_cand => "sba_cand",
                    () if a.mana_potential[..act] != b.mana_potential[..act] => "act_sets",
                    () => "",
                }
            }

            fn set(g: &mut St, d: &mut Dv, at: usize, width: usize, v: u64) {
                let ev = Event::new(K::FrameSet, 0)
                    .with_b(v as u32)
                    .with_a((v >> 32) as u32)
                    .with_c(frame_set(at as u16, width));
                em::<NoJournal>(g, d, ev, &[]).expect("frame set");
            }

            fn mk(g: &mut St, d: &mut Dv, slot: usize, z: u8, card: u32, owner: usize) -> u32 {
                let ev = Event::zone_move(0, slot as u32, pack_dest(z, Pos::Bottom), Cause::Create)
                    .with_b(card | (owner as u32) << 24);
                em::<NoJournal>(g, d, ev, &[]).expect("create").to_u32()
            }

            fn attach(g: &mut St, d: &mut Dv, a: u32, b: u32) {
                let ev = Event::new(K::Attach, 0).with_a(a).with_b(b);
                em::<NoJournal>(g, d, ev, &[]).expect("attach");
            }

            /// Libraries of 4 for every seat, a hand card each, two
            /// permanents each (lords, anthems, type changers, bears), a host
            /// with two Equipment and a pump Aura, a creature enchanted by a
            /// control Aura of seat 1, a spell and an ability on the stack,
            /// and a `Resolve` frame with k = 2 whose registers hold every
            /// slot. Operands: the host, the Equipment that is not its
            /// chain's head, the control Aura, a library card, a hand card,
            /// the spell, the ability, a creature, and the raw words 1 and 0.
            fn board(ctl: bool, over: bool) -> (Box<St>, Box<Dv>, [u32; 10]) {
                let mut g = Box::new(St::EMPTY);
                g.set_rng(&Xoshiro256::from_seed(11));
                g.header.seat_fields[0] = N as u8;
                let mut d = Box::new(Dv::ZERO);
                let bf = zone::battlefield(N);
                for s in 0..N {
                    for k in 0..4 {
                        mk(&mut g, &mut d, 4 * s + k, zone::library(s), 1, s);
                    }
                    mk(&mut g, &mut d, 4 * N + s, zone::hand(s), 1, s);
                    let card = [2, 8, 9, 1][s % 4];
                    mk(&mut g, &mut d, 5 * N + 2 * s, bf, card, s);
                    mk(&mut g, &mut d, 5 * N + 2 * s + 1, bf, 1, s);
                }
                let at = 7 * N;
                let host = mk(&mut g, &mut d, at, bf, 1, 0);
                let eq = [
                    mk(&mut g, &mut d, at + 1, bf, 6, 0),
                    mk(&mut g, &mut d, at + 2, bf, 6, 0),
                ];
                let pump = mk(&mut g, &mut d, at + 3, bf, 5, 0);
                let held = mk(&mut g, &mut d, at + 4, bf, 1, 2);
                // A control effect widens most refreshes to every slot (06
                // "Incremental behaviour"), which hides a missing dirty bit:
                // the board without one holds a pump Aura there instead.
                let aura = mk(&mut g, &mut d, at + 5, bf, if ctl { 14 } else { 5 }, 1);
                for x in [eq[0], eq[1], pump] {
                    attach(&mut g, &mut d, x, host);
                }
                attach(&mut g, &mut d, aura, held);
                let o = |g: &St, s: usize| g.obj(s as u16).expect("live").to_u32();
                let spell = Event::new(K::PushSpell, 1)
                    .with_a(o(&g, 4 * N + 1))
                    .with_seat(1);
                let spell = em::<NoJournal>(&mut g, &mut d, spell, &[]).expect("spell").to_u32();
                let ability = Event::new(K::PushAbility, 1)
                    .with_seat(2)
                    .with_a((at + 6) as u32)
                    .with_b(host)
                    .with_c(3);
                let ability = em::<NoJournal>(&mut g, &mut d, ability, &[])
                    .expect("ability")
                    .to_u32();
                let push = |size: usize, kind: u8| {
                    Event::new(K::FramePush, 1)
                        .with_a(NO_BODY)
                        .with_c(frame_bytes(kind, size, 0))
                };
                em::<NoJournal>(&mut g, &mut d, push(16, 0), &[]).expect("frame");
                let body = FrameResolve::SIZE + 8 + 2 * (S / 8) + gx_state::store::d01_store_identity_zones::Lki::SIZE;
                em::<NoJournal>(&mut g, &mut d, push(body, RESOLVE_KIND), &[]).expect("frame");
                let t = 16 + FrameResolve::SIZE;
                set(&mut g, &mut d, 16 + RESOLVE_OBJ, 4, u64::from(spell));
                set(&mut g, &mut d, t + set_tail::K, 1, 2);
                set(&mut g, &mut d, t + set_tail::COLLECT, 1, u64::from(COLLECT_NONE));
                set(&mut g, &mut d, t + set_tail::LKI_N, 1, 1);
                for at in (t + set_tail::SETS..t + set_tail::SETS + 2 * (S / 8)).step_by(8) {
                    set(&mut g, &mut d, at, 8, u64::MAX);
                }
                assert_eq!(usize::from(g.slots[at].attach_head), at + 3 + 1, "pump heads");
                let objs = [
                    host,
                    eq[0],
                    aura,
                    o(&g, 0),
                    o(&g, 4 * N),
                    spell,
                    ability,
                    o(&g, 5 * N + 3),
                    1,
                    0,
                ];
                if over {
                    // A game that ended: the header's flags byte holds GAME_OVER.
                    let end = Event::new(K::GameOver, 1).with_b(1);
                    em::<NoJournal>(&mut g, &mut d, end, &[]).expect("game over");
                }
                (g, d, objs)
            }

            /// The payload: a pending record with no LKI, a delayed record,
            /// or a library order (whichever the kind reads at `a` = 0).
            fn payload(k: K, out: &mut [u16; 192]) -> usize {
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
                        out[TRIG_RECORD_WORDS..TRIG_RECORD_WORDS + TRIG_LKI_WORDS].fill(7);
                        TRIG_RECORD_WORDS + TRIG_LKI_WORDS
                    }
                    K::PendingLki => {
                        out[..TRIG_LKI_WORDS].fill(7);
                        TRIG_LKI_WORDS
                    }
                    K::TargetLki | K::GroupLki | K::SourceLki => {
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

            /// A control or pump record on `src` (layer 2 or 7c).
            fn record(src: u32, routine: u16, w: &mut [u16; 192]) -> usize {
                let r = CeRecord {
                    src,
                    scope: src,
                    routine,
                    regs: [3, 1, 0],
                    ..CeRecord::ZERO
                };
                assert!(record_to_words(&r, w));
                RECORD_WORDS
            }

            /// The explicit events for kinds the grid cannot reach, after
            /// any setup they need (applied to `g` unjournalled), and their
            /// payload length in `w`.
            fn extra(
                k: K,
                i: usize,
                g: &mut St,
                d: &mut Dv,
                objs: &[u32; 10],
                w: &mut [u16; 192],
            ) -> Option<(Event, usize)> {
                let mut pre = |g: &mut St, ev: Event, p: &[u16]| {
                    if let Err(e) = emit::<NoJournal, (), St>(g, d, &mut (), &ev, p) {
                        panic!("setup {ev:?}: {e:?}");
                    }
                };
                let attack = Event::new(K::DeclareAttacker, 1).with_a(objs[0]).with_b(1);
                let ev = match k {
                    K::StackWord => Event::new(K::StackWord, 1)
                        .with_a(objs[5])
                        .with_b(objs[7])
                        .with_c(1 << 8),
                    K::Chance => Event::chance(1, Purpose::Die, 1, 0, SourceFlag::Rng),
                    K::Draw => Event::draw(1, 2, g.obj(8).expect("top").to_u32()),
                    K::AddMana => Event::new(k, 1)
                        .with_seat(1 + i as u8)
                        .with_c(mana::word(mana::key(0, 1, mana::GENERIC), 1 + i as u8)),
                    K::SpendMana => {
                        let key = mana::key(0, 1, mana::GENERIC);
                        let add = Event::new(K::AddMana, 1).with_seat(1).with_c(mana::word(key, 2));
                        pre(g, add, &[]);
                        Event::new(K::SpendMana, 1).with_seat(1).with_c(mana::word(key, 1))
                    }
                    K::PushAbility => Event::new(K::PushAbility, 1)
                        .with_seat(2)
                        .with_a((7 * N + 7) as u32)
                        .with_b(objs[1])
                        .with_c(3),
                    K::CopyStack => Event::new(K::CopyStack, 1)
                        .with_seat(1)
                        .with_a((7 * N + 8) as u32)
                        .with_b(objs[5]),
                    K::PopStack => Event::new(K::PopStack, 1)
                        .with_a(objs[6])
                        .with_cause(Cause::Resolve as u8),
                    K::DeclareBlocker | K::RemoveFromCombat | K::ReselectAttack => {
                        pre(g, attack, &[]);
                        if k == K::RemoveFromCombat {
                            Event::new(k, 1).with_a(objs[0])
                        } else if k == K::ReselectAttack {
                            Event::new(k, 1).with_a(objs[0]).with_b(2) // CR 508.7a
                        } else {
                            Event::new(k, 1).with_a(objs[7]).with_b(objs[0])
                        }
                    }
                    // A control record on the enchanted creature, and on the
                    // control Aura itself (613.1b), then a pump.
                    K::CeAdd => {
                        let (src, routine) = [(objs[2], 101), (objs[0], 101), (objs[0], 100)][i % 3];
                        return Some((Event::new(K::CeAdd, 1).with_c(0), record(src, routine, w)));
                    }
                    K::CeEnd => {
                        let n = record(objs[2], 101, w);
                        pre(g, Event::new(K::CeAdd, 1).with_c(0), &w[..n]);
                        Event::new(K::CeEnd, 1).with_c(0)
                    }
                    K::ShieldUse => {
                        g.shields_free[0] &= !1;
                        g.shields[0].remaining = 5;
                        Event::new(K::ShieldUse, 1).with_b(2).with_c(0)
                    }
                    // A shield in use (its row taken from the free mask), ended
                    // at cleanup or when its recipient leaves (CR 514.2).
                    K::ShieldEnd => {
                        g.shields_free[0] &= !1;
                        g.shields[0].remaining = 5;
                        Event::new(K::ShieldEnd, 1).with_c(0)
                    }
                    // 704.5b: a flag the check read, cleared in its batch.
                    K::SbaChecked => {
                        g.seats[0].flags |= zone::DREW_EMPTY;
                        Event::new(K::SbaChecked, 1).with_a(1)
                    }
                    K::LinkClear => {
                        let owner = g.obj(17).unwrap().to_u32();
                        pre(g, Event::new(K::LinkSet, 1).with_a(owner).with_b(5), &[]);
                        Event::new(K::LinkClear, 1).with_c(0)
                    }
                    K::DelayedEnd => {
                        let n = payload(K::DelayedAdd, w);
                        pre(g, Event::new(K::DelayedAdd, 1), &w[..n]);
                        Event::new(K::DelayedEnd, 1).with_c(0)
                    }
                    K::TriggerPut => {
                        let n = payload(K::TriggerPend, w);
                        pre(g, Event::new(K::TriggerPend, 1).with_cause(1), &w[..n]);
                        Event::new(K::TriggerPut, 1).with_c(0)
                    }
                    K::PendingLki => {
                        let n = payload(K::TriggerPend, w);
                        pre(g, Event::new(K::TriggerPend, 1), &w[..n]);
                        Event::new(K::PendingLki, 1).with_c(0)
                    }
                    K::TargetLki => Event::new(K::TargetLki, 1)
                        .with_a(0)
                        .with_b(objs[5])
                        .with_c(0),
                    K::GroupLki => {
                        let _ = payload(K::TriggerPend, w);
                        let (lo, hi) = (objs[0] as u16, (objs[0] >> 16) as u16);
                        w[TRIG_RECORD_WORDS..TRIG_RECORD_WORDS + 3].copy_from_slice(&[1, lo, hi]);
                        pre(g, Event::new(K::TriggerPend, 1).with_cause(8), &w[..TRIG_RECORD_WORDS + 3]);
                        w[..TRIG_LKI_WORDS].fill(7);
                        (w[0], w[1]) = (lo, hi);
                        return Some((Event::new(K::GroupLki, 1).with_c(0), TRIG_LKI_WORDS));
                    }
                    K::SourceLki => {
                        (w[0], w[1]) = (objs[0] as u16, (objs[0] >> 16) as u16);
                        return Some((Event::new(K::SourceLki, 1).with_b(objs[6]), TRIG_LKI_WORDS));
                    }
                    K::DropTurn => {
                        pre(g, Event::new(K::AddTurn, 1).with_seat(1), &[]);
                        Event::new(K::DropTurn, 1).with_seat(1)
                    }
                    K::LibraryRandomBottom => {
                        pre(g, Event::new(K::Reveal, 1).with_a(objs[3]).with_b(0b1111), &[]);
                        g.slots[0].status |= zone::status::REVEALED;
                        Event::new(K::LibraryRandomBottom, 1).with_seat(0).with_c(0)
                    }
                    // The Equipment that is not its host's chain head moves to
                    // the other creature; the Aura to the host.
                    K::Attach => Event::new(K::Attach, 1)
                        .with_a([objs[1], objs[2]][i % 2])
                        .with_b([objs[7], objs[0]][i % 2]),
                    // Each of these kinds is a no-op on the plain board: the setup
                    // gives it bytes to change (the vacuous guard checks it).
                    K::TurnFaceUp => {
                        let a = [objs[7], objs[0]][i % 2];
                        pre(g, Event::new(K::TurnFaceDown, 1).with_a(a), &[]);
                        Event::new(k, 1).with_a(a)
                    }
                    K::Untap => {
                        pre(g, Event::new(K::Tap, 1).with_a(objs[7]), &[]);
                        Event::new(k, 1).with_a(objs[7])
                    }
                    K::ClearDamage => {
                        let hit = Event::new(K::MarkDamage, 1).with_a(objs[7]).with_c(2);
                        pre(g, hit.with_flags(1), &[]);
                        Event::new(k, 1).with_a(objs[7]).with_b([0, 1, 5][i])
                    }
                    // Inline cell, partly then wholly removed; a spill cell.
                    K::RemoveCounters => {
                        let id = [0x10, 0x10, 0x80][i] as u32;
                        let add = Event::new(K::AddCounters, 1).with_a(objs[7]);
                        pre(g, add.with_c(id | 3 << 8), &[]);
                        Event::new(k, 1).with_a(objs[7]).with_c(id | [1, 3, 3][i] << 8)
                    }
                    K::Undesignate => {
                        let c = [0, 1, designation::SPEED as u32 | 2 << 8][i];
                        pre(g, Event::new(K::Designate, 1).with_seat(1).with_c(c), &[]);
                        Event::new(k, 1).with_seat(1).with_c(c)
                    }
                    K::EmptyPool => {
                        let key = mana::key(0, 1, mana::GENERIC);
                        let add = Event::new(K::AddMana, 1).with_seat(1).with_c(mana::word(key, 2));
                        pre(g, add, &[]);
                        Event::new(k, 1).with_seat(1)
                    }
                    K::Restart => {
                        if g.header.seat_fields[7] & GAME_OVER == 0 {
                            pre(g, Event::new(K::GameOver, 1).with_b(1), &[]);
                        }
                        Event::new(k, 1)
                    }
                    // A commander permanent (CR 903.10a) dealt combat damage.
                    K::DamageDealt => {
                        let mark = Event::new(K::Designate, 1)
                            .with_a(objs[7])
                            .with_seat(SEAT_NONE)
                            .with_c(designation::COMMANDER as u32 | 1 << 8);
                        pre(g, mark, &[]);
                        Event::new(k, 1)
                            .with_a(objs[7])
                            .with_b([0, 2, 3][i])
                            .with_c([7, 21, 300][i])
                            .with_flags(DEALT_COMBAT)
                    }
                    // Create into a free slot; Cease of a host and of a creature.
                    K::ZoneMove => {
                        let to = |z: u8| pack_dest(z, Pos::Bottom);
                        match i {
                            0 => Event::zone_move(1, (7 * N + 10) as u32, to(zone::battlefield(N)), Cause::Create)
                                .with_b(2 | 1 << 24),
                            _ => Event::zone_move(1, [objs[0], objs[7]][i - 1], to(zone::NONE), Cause::Cease),
                        }
                    }
                    _ => return None,
                };
                Some((ev, 0))
            }

            /// Emits `ev` under a mark, pulls (or not), rolls back, pulls,
            /// and compares every view with a rebuild. True when it emitted.
            fn check(
                ev: Event,
                p: &[u16],
                pull_between: bool,
                base: (&St, &Dv),
                bufs: (&mut St, &mut Dv, &mut Dv, &mut Scratch),
                bad: &mut Bad,
            ) -> Option<usize> {
                let (g, d, full, w) = bufs;
                *g = *base.0;
                *d = *base.1;
                pull_all(g, d, w);
                let h = open_mark::<Undo, (), St>(g, &()).expect("mark");
                let at = g.regions().mb.head();
                if em::<Undo>(g, d, ev, p).is_none() {
                    rollback::<Undo, (), St>(g, d, &mut (), h, &mut [], &[]).expect("rollback");
                    return None;
                }
                // Bytes the event journalled: 0 means it changed nothing.
                let used = g.regions().mb.head() - at;
                if pull_between {
                    pull_all(g, d, w);
                }
                rollback::<Undo, (), St>(g, d, &mut (), h, &mut [], &[]).expect("rollback");
                pull_all(g, d, w);
                *full = Dv::ZERO;
                pull_all(g, full, w);
                let df = diff(d, full);
                if !df.is_empty() {
                    if let Some(at) = bad.iter_mut().find(|x| x.is_none()) {
                        *at = Some((ev, df, pull_between));
                    }
                }
                Some(used)
            }

            /// Failures: the event, the view that differs, whether pulled between.
            type Bad = [Option<(Event, &'static str, bool)>; 32];

            #[test]
            fn $name() {
                // Whole-store copies sit on the stack in an unoptimised build.
                let run = || {
                    // The plain board, the control-Aura board, a finished game.
                    for (ctl, over) in [(false, false), (true, false), (false, true)] {
                        every_kind(ctl, over);
                    }
                };
                std::thread::Builder::new()
                    .stack_size(1 << 28)
                    .spawn(run)
                    .expect("thread")
                    .join()
                    .expect("every kind");
            }

            /// `GameSetup` of two seats rolled back to a header with `N_SEATS`
            /// 0, which the views read as all N seats (CR 103.1): seats 2 and
            /// up hold poison and a drew-from-empty flag (CR 704.5c, 704.5b),
            /// which the forward setup drops and the rollback must restore.
            #[test]
            fn game_setup_rolls_back_from_zero_seats() {
                let run = || {
                    let (mut g, mut d, _) = board(false, false);
                    g.header.seat_fields[0] = 0;
                    let mut w = Box::new(Scratch::ZERO);
                    pull_all(&g, &mut d, &mut w);
                    for s in 2..N {
                        let poison = Event::new(K::AddCounters, 1)
                            .with_seat(s as u8)
                            .with_c(counter::POISON as u32 | 10 << 8);
                        em::<NoJournal>(&mut g, &mut d, poison, &[]).expect("poison");
                        for k in 0..4 {
                            let o = g.obj((4 * s + k) as u16).expect("library").to_u32();
                            let to = pack_dest(zone::graveyard(s), Pos::Top);
                            let mv = Event::new(K::ZoneMove, 1).with_a(o).with_c(to).with_cause(0);
                            em::<NoJournal>(&mut g, &mut d, mv, &[]).expect("mill");
                        }
                        let empty = Event::draw(1, s as u8, 0);
                        em::<NoJournal>(&mut g, &mut d, empty, &[]).expect("drew empty");
                        assert!(g.seats[s].flags & zone::DREW_EMPTY != 0, "drew empty");
                    }
                    let mut full = Box::new(Dv::ZERO);
                    let mut sc = Box::new(*g);
                    let mut bad: Bad = [None; 32];
                    let ev = Event::new(K::GameSetup, 1).with_seat(0).with_c(2);
                    // Not vacuous: the forward setup changes a view of this board.
                    let (mut g2, mut d2, mut d0) = (Box::new(*g), Box::new(*d), Box::new(*d));
                    pull_all(&g, &mut d0, &mut w);
                    em::<NoJournal>(&mut g2, &mut d2, ev, &[]).expect("setup");
                    pull_all(&g2, &mut d2, &mut w);
                    assert!(!diff(&d0, &d2).is_empty(), "the forward setup changes nothing");
                    let base = (&*g, &*d);
                    let mut ran = Box::new(*d);
                    for between in [true, false] {
                        let bufs = (&mut *sc, &mut *ran, &mut *full, &mut *w);
                        assert!(check(ev, &[], between, base, bufs, &mut bad).is_some());
                    }
                    for (ev, df, between) in bad.iter().flatten() {
                        println!("{ev:?} (pull between: {between}): {df} differs from a rebuild");
                    }
                    assert!(bad[0].is_none(), "views differ from a rebuild after a rollback");
                };
                std::thread::Builder::new()
                    .stack_size(1 << 28)
                    .spawn(run)
                    .expect("thread")
                    .join()
                    .expect("game setup");
            }

            /// #1375 item 15: the forward `GameSetup` dirties every seat the
            /// prior count covered, not only the new one (rollback already
            /// unions both `setup_seats`, `marks.rs`), and an incremental pull
            /// then equals a rebuild from zero (03, F8). Seats 2 and up hold
            /// poison and a drew-from-empty flag (CR 704.5c, 704.5b) that the
            /// setup drops.
            #[test]
            fn game_setup_forward_dirties_every_prior_seat() {
                let run = || {
                    let mut w = Box::new(Scratch::ZERO);
                    for prev in [0u8, N as u8] {
                        let (mut g, mut d, _) = board(false, false);
                        g.header.seat_fields[0] = prev;
                        pull_all(&g, &mut d, &mut w);
                        for s in 2..N {
                            let poison = Event::new(K::AddCounters, 1)
                                .with_seat(s as u8)
                                .with_c(counter::POISON as u32 | 10 << 8);
                            em::<NoJournal>(&mut g, &mut d, poison, &[]).expect("poison");
                            for k in 0..4 {
                                let o = g.obj((4 * s + k) as u16).expect("library").to_u32();
                                let to = pack_dest(zone::graveyard(s), Pos::Top);
                                let mv = Event::new(K::ZoneMove, 1).with_a(o).with_c(to);
                                em::<NoJournal>(&mut g, &mut d, mv, &[]).expect("mill");
                            }
                            let empty = Event::draw(1, s as u8, 0);
                            em::<NoJournal>(&mut g, &mut d, empty, &[]).expect("drew empty");
                        }
                        pull_all(&g, &mut d, &mut w);
                        let before = gx_view::sba_cand::recompute(&*g).masks;
                        assert_ne!(before[1] & 4, 0, "seat 2 drew from an empty library");
                        assert_ne!(before[2] & 4, 0, "seat 2 has ten poison counters");
                        let ev = Event::new(K::GameSetup, 1).with_seat(0).with_c(2);
                        em::<NoJournal>(&mut g, &mut d, ev, &[]).expect("setup");
                        for s in 2..N {
                            let at = gx_state::event::facet::GAME;
                            assert_ne!(d.regions().dirty_seat(s) & at, 0, "seat {s}, prev {prev}");
                        }
                        pull_all(&g, &mut d, &mut w);
                        let mut full = Box::new(Dv::ZERO);
                        pull_all(&g, &mut full, &mut w);
                        let df = diff(&d, &full);
                        assert!(df.is_empty(), "prev {prev}: {df} differs from a rebuild");
                        assert_eq!(gx_view::sba_cand::recompute(&*g).masks[1] & 4, 0);
                    }
                };
                std::thread::Builder::new()
                    .stack_size(1 << 28)
                    .spawn(run)
                    .expect("thread")
                    .join()
                    .expect("game setup forward");
            }

            /// Each folded kind on the board with (or without) a control Aura.
            fn every_kind(ctl: bool, over: bool) {
                let (base, base_d, objs) = board(ctl, over);
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                let mut full = Box::new(Dv::ZERO);
                let mut w = Box::new(Scratch::ZERO);
                let mut words = [0u16; 192];
                let mut missing = [None; 128];
                let mut vacuous = [None; 128];
                let mut bad: Bad = [None; 32];
                let (mut sg, mut sd) = (Box::new(*base), Box::new(*base_d));
                let b_s = [0, 1, 2, objs[0], objs[7]];
                let c_s = [
                    0,
                    1,
                    0x101,
                    pack_dest(zone::graveyard(0), Pos::Top),
                    pack_dest(zone::exile(N), Pos::Top),
                ];
                let armed = gx_alloc::check::arm();
                for k in K::ALL {
                    if FOLDED & k.mask() == 0 {
                        continue;
                    }
                    // The finished game only needs the kinds that read its flags.
                    if over && !matches!(k, K::Restart | K::GameSetup) {
                        continue;
                    }
                    let (mut ok, mut bytes) = (0, 0);
                    let n = payload(k, &mut words);
                    for i in 0..3 {
                        (*sg, *sd) = (*base, *base_d);
                        let mut xw = [0u16; 192];
                        if let Some((ev, len)) = extra(k, i, &mut sg, &mut sd, &objs, &mut xw) {
                            let p = if len > 0 { &xw[..len] } else { &words[..n] };
                            for between in [true, false] {
                                let bufs = (&mut *g, &mut *d, &mut *full, &mut *w);
                                let r = check(ev, p, between, (&sg, &sd), bufs, &mut bad);
                                ok += usize::from(r.is_some());
                                bytes += r.unwrap_or(0);
                            }
                        }
                    }
                    // Each `a` operand in turn, up to two successes each (an
                    // object's role, not the count, is what differs).
                    for &a in &objs {
                        let mut here = 0;
                        'a: for &b in &b_s {
                            for &c in &c_s {
                                for (cause, seat) in [(0, 0), (0, 1), (1, 0), (1, 2)] {
                                    if here >= 4 {
                                        break 'a;
                                    }
                                    let ev = Event::new(k, 1)
                                        .with_a(a)
                                        .with_b(b)
                                        .with_c(c)
                                        .with_cause(cause)
                                        .with_seat(seat);
                                    for between in [true, false] {
                                        let bufs = (&mut *g, &mut *d, &mut *full, &mut *w);
                                        let base = (&*base, &*base_d);
                                        let r = check(ev, &words[..n], between, base, bufs, &mut bad);
                                        here += usize::from(r.is_some());
                                        bytes += r.unwrap_or(0);
                                    }
                                }
                            }
                        }
                        ok += here;
                    }
                    if ok == 0 {
                        missing[k as usize] = Some(k);
                    }
                    // No bytes journalled across every operand: the comparison
                    // proves nothing (a no-op the board never gives work).
                    if ok > 0 && bytes == 0 && !NO_OP.iter().any(|&(n, _)| n == k) {
                        vacuous[k as usize] = Some(k);
                    }
                }
                assert_eq!(armed.disarm(), 0, "nothing allocates");
                for (ev, df, between) in bad.iter().flatten() {
                    println!("{:?} {ev:?} (pull between: {between}): {df} differs from a rebuild after its rollback", ev.event_kind());
                }
                assert!(bad[0].is_none(), "views differ from a rebuild after a rollback");
                let missing: Vec<K> = missing.iter().flatten().copied().collect();
                assert!(missing.is_empty(), "no event reached: {missing:?}");
                let vacuous: Vec<K> = vacuous.iter().flatten().copied().collect();
                assert!(vacuous.is_empty(), "journalled nothing, so proved nothing: {vacuous:?}");
            }
        }
    };
}

rollback_oracle!(n4, rollback_of_every_kind_matches_a_rebuild_at_four_seats);
rollback_oracle!(n8, rollback_of_every_kind_matches_a_rebuild_at_eight_seats);
