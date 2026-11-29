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
//! at eight seats, and nothing allocates.

gx_alloc::install!();

use gx_state::event::emit::{
    COLLECT_NONE, NO_BODY, NO_LKI, RECORD_WORDS, RESOLVE_KIND, TRIG_LKI_WORDS, TRIG_RECORD_WORDS,
    bytes_to_words, delayed_to_bytes, frame_bytes, frame_set, mana, pending_to_bytes,
    record_to_words, set_tail,
};
use gx_state::event::{
    Event, EventKind as K, FOLDED, Purpose, SourceFlag, emit, open_mark, rollback,
};
use gx_state::journal::{Journal, NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::d08_triggers::{Delayed, Pending};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, attach, layer};
use gx_view::derive::{self, Buffer, ViewId};

const ARTIFACT: u16 = 1;
const CREATURE: u16 = 1 << 3;
const ENCHANTMENT: u16 = 1 << 5;

/// Cards: 1 a bear; 2 a lord (other creatures you control get +1/+1,
/// 613.4c); 5 an Aura that gives +2/+2; 6 an Equipment that gives +1/+0;
/// 8 an anthem; 9 a type changer (613.1d); 14 an Aura whose controller
/// controls the enchanted creature (613.1b). Routines 100 on are effect
/// records: a pump from regs, a control change to regs' seat, a switch.
struct Prog;

const fn st(routine: u16) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones: 0,
    }]
}
const LORD: [Static; 1] = st(2);
const PUMP: [Static; 1] = st(10);
const EQUIP: [Static; 1] = st(11);
const ANTHEM: [Static; 1] = st(12);
const TYPER: [Static; 1] = st(13);
const CTL_AURA: [Static; 1] = st(14);
const CREATURES: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::Any,
    other: false,
    attached: false,
};
const YOURS: Filter = Filter {
    ctl: Rel::You,
    ..CREATURES
};

const fn part(layer: u8, op: Op, p: i16, t: i16, filter: Filter) -> Part {
    Part {
        layer,
        op,
        arg: 0,
        p,
        t,
        from_regs: false,
        cda: false,
        filter,
    }
}

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        let name = u32::from(card);
        match card {
            5 | 14 => Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                enchant: CREATURE,
                name,
                ..Face::default()
            },
            6 => Face {
                types: ARTIFACT,
                attach: attach::EQUIPMENT,
                name,
                ..Face::default()
            },
            _ => Face {
                types: CREATURE,
                power: 1,
                toughness: 1,
                name,
                ..Face::default()
            },
        }
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            2 => &LORD,
            5 => &PUMP,
            6 => &EQUIP,
            8 => &ANTHEM,
            9 => &TYPER,
            14 => &CTL_AURA,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if i != 0 {
            return None;
        }
        Some(match routine {
            2 => part(
                layer::L7C,
                Op::ModPt,
                1,
                1,
                Filter {
                    other: true,
                    ..YOURS
                },
            ),
            10 => part(layer::L7C, Op::ModPt, 2, 2, Filter::ATTACHED),
            11 => part(layer::L7C, Op::ModPt, 1, 0, Filter::ATTACHED),
            12 => part(layer::L7C, Op::ModPt, 1, 1, YOURS),
            13 => Part {
                arg: 1,
                ..part(layer::L4, Op::AddTypes, 0, 0, YOURS)
            },
            14 => Part {
                arg: Part::EFFECT_CONTROLLER,
                ..part(layer::L2, Op::Control, 0, 0, Filter::ATTACHED)
            },
            100 => Part {
                from_regs: true,
                ..part(layer::L7C, Op::ModPt, 0, 0, Filter::SELF)
            },
            101 => Part {
                from_regs: true,
                ..part(layer::L2, Op::Control, 0, 0, Filter::SELF)
            },
            102 => part(layer::L7D, Op::Switch, 0, 0, Filter::SELF),
            _ => return None,
        })
    }
}

/// The views a pull of these three reaches: `ce`, `chars`, both indexes,
/// `sba_cand` and the activation sets it keeps (D4 order).
const TOP: [ViewId; 3] = [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand];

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
            fn board(ctl: bool) -> (Box<St>, Box<Dv>, [u32; 10]) {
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
                    .with_b(o(&g, 5 * N + 2))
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
                let body = FrameResolve::SIZE + 8 + 2 * (S / 8);
                em::<NoJournal>(&mut g, &mut d, push(body, RESOLVE_KIND), &[]).expect("frame");
                let t = 16 + FrameResolve::SIZE;
                set(&mut g, &mut d, t + set_tail::K, 1, 2);
                set(&mut g, &mut d, t + set_tail::COLLECT, 1, u64::from(COLLECT_NONE));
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
                    K::DelayedAdd => {
                        let rec = Delayed {
                            named_lki: NO_LKI,
                            ..Delayed::ZERO
                        };
                        assert!(bytes_to_words(&delayed_to_bytes(&rec), out));
                        TRIG_RECORD_WORDS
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
                    K::DeclareBlocker | K::RemoveFromCombat => {
                        pre(g, attack, &[]);
                        if k == K::RemoveFromCombat {
                            Event::new(k, 1).with_a(objs[0])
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
                    K::DropTurn => {
                        pre(g, Event::new(K::AddTurn, 1).with_seat(1), &[]);
                        Event::new(K::DropTurn, 1).with_seat(1)
                    }
                    // The Equipment that is not its host's chain head moves to
                    // the other creature; the Aura to the host.
                    K::Attach => Event::new(K::Attach, 1)
                        .with_a([objs[1], objs[2]][i % 2])
                        .with_b([objs[7], objs[0]][i % 2]),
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
            ) -> bool {
                let (g, d, full, w) = bufs;
                *g = *base.0;
                *d = *base.1;
                pull_all(g, d, w);
                let h = open_mark::<Undo, (), St>(g, &()).expect("mark");
                if em::<Undo>(g, d, ev, p).is_none() {
                    rollback::<Undo, (), St>(g, d, &mut (), h, &mut [], &[]).expect("rollback");
                    return false;
                }
                if pull_between {
                    pull_all(g, d, w);
                    if std::env::var("FWD").is_ok() {
                        *full = Dv::ZERO;
                        pull_all(g, full, w);
                        let df = diff(d, full);
                        if !df.is_empty() {
                            println!("FORWARD {ev:?}: {df}");
                        }
                    }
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
                true
            }

            /// Failures: the event, the view that differs, whether pulled between.
            type Bad = [Option<(Event, &'static str, bool)>; 32];

            #[test]
            fn $name() {
                // Whole-store copies sit on the stack in an unoptimised build.
                let run = || {
                    for ctl in [false, true] {
                        every_kind(ctl);
                    }
                };
                std::thread::Builder::new()
                    .stack_size(1 << 28)
                    .spawn(run)
                    .expect("thread")
                    .join()
                    .expect("every kind");
            }

            /// Each folded kind on the board with (or without) a control Aura.
            fn every_kind(ctl: bool) {
                let (base, base_d, objs) = board(ctl);
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                let mut full = Box::new(Dv::ZERO);
                let mut w = Box::new(Scratch::ZERO);
                let mut words = [0u16; 192];
                let mut missing = [None; 128];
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
                    let mut ok = 0;
                    for i in 0..3 {
                        (*sg, *sd) = (*base, *base_d);
                        let mut xw = [0u16; 192];
                        if let Some((ev, n)) = extra(k, i, &mut sg, &mut sd, &objs, &mut xw) {
                            let p = if n > 0 {
                                &xw[..n]
                            } else {
                                let m = payload(k, &mut words);
                                &words[..m]
                            };
                            for between in [true, false] {
                                let bufs = (&mut *g, &mut *d, &mut *full, &mut *w);
                                ok += usize::from(check(ev, p, between, (&sg, &sd), bufs, &mut bad));
                            }
                        }
                    }
                    let n = payload(k, &mut words);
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
                                        here += usize::from(check(ev, &words[..n], between, base, bufs, &mut bad));
                                    }
                                }
                            }
                        }
                        ok += here;
                    }
                    if ok == 0 {
                        missing[k as usize] = Some(k);
                    }
                }
                assert_eq!(armed.disarm(), 0, "nothing allocates");
                for (ev, df, between) in bad.iter().flatten() {
                    println!("{:?} {ev:?} (pull between: {between}): {df} differs from a rebuild after its rollback", ev.event_kind());
                }
                assert!(bad[0].is_none(), "views differ from a rebuild after a rollback");
                let missing: Vec<K> = missing.iter().flatten().copied().collect();
                assert!(missing.is_empty(), "no event reached: {missing:?}");
            }
        }
    };
}

rollback_oracle!(n4, rollback_of_every_kind_matches_a_rebuild_at_four_seats);
rollback_oracle!(n8, rollback_of_every_kind_matches_a_rebuild_at_eight_seats);
