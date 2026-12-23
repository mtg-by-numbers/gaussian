//! Rollback against a rebuild, for every event kind (03 "Undo marks", 06, 14
//! "Incremental behaviour"; D4, D6, D11). For each
//! folded kind in the catalogue, on a board whose cards carry statics and
//! triggered and replacement stubs, and on the same board loaded with
//! tapped, damaged, countered, attached and face-down permanents: pull the
//! views fresh, open an `Undo` mark, emit one event of that kind, pull
//! again, roll back to the mark and pull once more. The store must be
//! byte-equal to the one before the mark, and the incrementally pulled
//! views must equal a full rebuild from a zeroed `derived` (a dirty or
//! owed bit the fold or the rollback forgot leaves a stale view). A kind
//! no case can emit fails the test, so a new kind cannot land without one.
//! Events come from a grid of operands plus the hand cases the kinds with
//! a payload or a prior state need (the same cases `write_sets.rs` in
//! gx-state drives). Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_prog::spell::{Ability, Spell};
use gx_state::event::emit::{
    COLLECT_NONE, NO_BODY, NO_LKI, RECORD_WORDS, RESOLVE_KIND, RESOLVE_OBJ, SHIELD_WORDS,
    TRIG_LKI_WORDS, TRIG_RECORD_WORDS, bytes_to_words, delayed_to_bytes, frame_bytes, frame_set,
    mana, pending_to_bytes, record_to_words, set_tail, shield_to_words,
};
use gx_state::event::{
    EmitError, Event, EventKind as K, FOLDED, Purpose, SEAT_NONE, SourceFlag, counter, emit,
    open_mark, rollback,
};
use gx_state::journal::{NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::d07_replacement::Shield;
use gx_state::store::d08_triggers::{Delayed, Pending};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, attach, layer};
use gx_view::derive::{self, Buffer, ViewId};
use gx_view::{repl_index, trig_index};

type St = n4::Store;
type Dv = n4::Derived;

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
const AURA: u16 = 90;

/// Every card a 1/1 creature; card 2 a lord (613.4c), whose static the
/// `ce` view reads. The stubs the indexes know (a death watcher, a draw
/// replacement) supply triggers and replacements. Plain cards with an even
/// id have an activated ability, and a mana ability when divisible by four,
/// so `act_sets` (the head of `mana_potential`, kept by `sba_cand`) has
/// members to roll back.
struct Prog;

/// An activated ability with no cost: a mana ability when `mana`.
fn ability(mana: bool) -> Ability<'static> {
    Ability {
        any_player: false,
        cost: [0; 8],
        tap: false,
        mana,
        effect: Spell::EMPTY,
        costs: &[],
        identity: 0,
        zone: 0,
    }
}

const LORD: [Static; 1] = [Static {
    routine: 2,
    parts: 1,
    zones: 0,
}];

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        if card == AURA {
            // An Aura (704.5m): illegal once nothing hosts it, so an
            // `Unattach` changes what `sba_cand` flags.
            return Face {
                types: ENCHANTMENT,
                name: u32::from(card),
                attach: attach::AURA,
                enchant: CREATURE,
                ..Face::default()
            };
        }
        Face {
            types: CREATURE,
            power: 1,
            toughness: 1,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        if card == 2 { &LORD } else { &[] }
    }
    fn ability(&self, card: u16, _face: u8, i: u8) -> Option<Ability<'_>> {
        (i == 0 && card >= 100 && card.is_multiple_of(2)).then(|| ability(card.is_multiple_of(4)))
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == 2 && i == 0).then_some(Part {
            ext: 0,
            layer: layer::L7C,
            op: Op::ModPt,
            arg: 0,
            p: 1,
            t: 1,
            from_regs: false,
            cda: false,
            filter: Filter {
                self_only: false,
                types_any: CREATURE,
                ctl: Rel::You,
                other: true,
                attached: false,
            },
        })
    }
}

/// The card slot `slot` holds: watchers and a lord among plain cards, so
/// the indexes and `ce` have sources to rebuild.
fn card_of(slot: u32) -> u32 {
    match slot % 8 {
        0 => 2,
        1 => u32::from(trig_index::stub::DEATH_WATCH),
        2 => u32::from(repl_index::stub::DRAW_TWO),
        3 => u32::from(trig_index::stub::ENTER_WATCH),
        5 => u32::from(AURA),
        _ => 100 + slot,
    }
}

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
            .with_b(card_of(slot) | owner << 24);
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
    let (mut g, d, objs) = board();
    for i in 20..28usize {
        let st = if i % 2 == 0 {
            status::TAPPED | status::FACE_DOWN
        } else {
            status::PHASED_OUT | status::TRANSFORMED
        };
        g.slots[i].status |= st;
        g.slots[i].damage = 3;
        g.slots[i].counters_0 = 1 | 2 << 8;
        g.slots[i].known = 0b1111;
    }
    g.slots[22].status |= status::DEATHTOUCHED;
    // The damage written above outside a fold: the header's count follows
    // it, as the damage folds keep it (D-P3).
    g.header.damaged = gx_state::event::verify::damaged_of(&g.slots, n4::N);
    g.slots[21].attached = objs[0];
    g.slots[20].attach_head = 22;
    g.seats[1].poison = 2;
    g.seats[1].designations = 1;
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
        K::Unattach => Event::new(K::Unattach, 1).with_a(g.obj(21).unwrap().to_u32()),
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
        K::Tally => Event::new(K::Tally, 1)
            .with_seat(0)
            .with_c(gx_state::event::tally::FIRST as u32 | 1 << 8),
        K::PushAbility => Event::new(K::PushAbility, 1)
            .with_seat(2)
            .with_a(31)
            .with_b(objs[1])
            .with_c(3),
        // CR 707.10: a copy of the spell on the stack, in a free slot.
        K::CopyStack => Event::new(K::CopyStack, 1)
            .with_seat(1)
            .with_a(32)
            .with_b(objs[4]),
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
        K::ShieldEnd => {
            g.shields_free[0] &= !1;
            g.shields[0].remaining = 5;
            Event::new(K::ShieldEnd, 1).with_c(0)
        }
        // 704.5b: a flag the check read, cleared in its batch.
        K::SbaChecked => {
            g.seats[0].flags |= gx_state::zone::DREW_EMPTY;
            Event::new(K::SbaChecked, 1).with_a(1)
        }
        K::LinkClear => {
            let owner = g.obj(17).unwrap().to_u32();
            pre(g, d, Event::new(K::LinkSet, 1).with_a(owner).with_b(5), &[]);
            Event::new(K::LinkClear, 1).with_c(0)
        }
        K::DelayedEnd => {
            let n = payload(K::DelayedAdd, w);
            pre(g, d, Event::new(K::DelayedAdd, 1), &w[..n]);
            Event::new(K::DelayedEnd, 1).with_c(0)
        }
        K::TriggerPut => {
            let n = payload(K::TriggerPend, w);
            pre(g, d, Event::new(K::TriggerPend, 1).with_cause(1), &w[..n]);
            Event::new(K::TriggerPut, 1).with_c(0)
        }
        K::PendingLki => {
            let n = payload(K::TriggerPend, w);
            pre(g, d, Event::new(K::TriggerPend, 1), &w[..n]);
            Event::new(K::PendingLki, 1).with_c(0)
        }
        K::SetLki => Event::new(K::SetLki, 1).with_a(0).with_b(0).with_c(1),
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
            (w[0], w[1]) = (src as u16, (src >> 16) as u16);
            Event::new(K::SourceLki, 1).with_a(0).with_b(objs[5])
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

const VIEWS: [ViewId; 3] = [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand];

fn pull_all(g: &St, d: &mut Dv, w: &mut Scratch) {
    for v in VIEWS {
        derive::pull(g, d, &Prog, w, v).expect("built");
    }
}

/// Every view's bytes, `chars`' per-slot `gen` and `changed` aside (they
/// count this buffer's history, 06 "Data"): `chars` and its spill, the `ce`
/// entries, member sets and orders, both indexes, `sba_cand` and the
/// activation sets in `mana_potential`.
fn same(a: &Dv, b: &Dv) -> bool {
    let (va, vb) = (a.view(), b.view());
    let chars = (0..n4::S).all(|s| {
        let mut x =
            gx_view::chars::get(&va, s).unwrap_or(gx_state::store::d06_layers::ChEntry::ZERO);
        let mut y =
            gx_view::chars::get(&vb, s).unwrap_or(gx_state::store::d06_layers::ChEntry::ZERO);
        (x.r#gen, x.changed, y.r#gen, y.changed) = (0, 0, 0, 0);
        x == y
    });
    chars
        && a.chars_spill == b.chars_spill
        && a.ce_entries == b.ce_entries
        && a.ce_members == b.ce_members
        && a.ce_orders == b.ce_orders
        && a.trig_index == b.trig_index
        && a.repl_index == b.repl_index
        && a.sba_cand == b.sba_cand
        && a.mana_potential == b.mana_potential
}

/// What one emitted event did.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Seen {
    /// The fold refused it; nothing to check.
    Refused,
    /// Accepted, and the rollback restored the store and the views.
    Restored,
    /// Accepted, and the store after rollback differs from the one at the mark.
    StoreDiffers,
    /// Accepted, and a view after rollback differs from a rebuild.
    ViewDiffers,
}

/// Emits `ev` under a mark on a copy of `(g, d)` and checks the rollback.
fn rolls_back(g: &St, d: &Dv, ev: Event, p: &[u16], w: &mut Scratch, full: &mut Dv) -> Seen {
    let (mut g, mut d) = (Box::new(*g), Box::new(*d));
    pull_all(&g, &mut d, w);
    let before = Box::new(*g);
    let armed = gx_alloc::check::arm();
    let Ok(m) = open_mark::<Undo, (), St>(&mut g, &()) else {
        return Seen::Refused;
    };
    let ok = emit::<Undo, (), St>(&mut g, &mut d, &mut (), &ev, p).is_ok();
    assert_eq!(armed.disarm(), 0, "{ev:?} allocated");
    pull_all(&g, &mut d, w);
    let armed = gx_alloc::check::arm();
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).expect("rollback");
    assert_eq!(armed.disarm(), 0, "rollback of {ev:?} allocated");
    if *g != *before {
        return Seen::StoreDiffers;
    }
    pull_all(&g, &mut d, w);
    *full = Dv::ZERO;
    pull_all(&g, full, w);
    // A refused emit leaves the views alone too: they still equal a rebuild.
    match (ok, same(&d, full)) {
        (false, true) => Seen::Refused,
        (true, true) => Seen::Restored,
        (_, false) => Seen::ViewDiffers,
    }
}

/// How many accepted events of each kind to check on each board.
const PER_KIND: usize = 4;

/// Checks `k` on `base`: its hand case first, then the operand grid; the
/// outcomes of up to [`PER_KIND`] accepted events, and every failure.
fn check_kind(
    k: K,
    base: &(Box<St>, Box<Dv>, [u32; 8]),
    w: &mut Scratch,
    full: &mut Dv,
    out: &mut Vec<Seen>,
) {
    let (bg, bd, objs) = base;
    let mut words = [0u16; 64];
    let n = payload(k, &mut words);
    let p = words[..n].to_vec();
    let mut ok = 0;
    let mut note = |s: Seen, ok: &mut usize| {
        if s != Seen::Refused {
            *ok += 1;
            out.push(s);
        }
    };
    let (mut g, mut d) = (Box::new(**bg), Box::new(**bd));
    let mut rw = [0u16; 64];
    if let Some(ev) = extra(k, &mut g, &mut d, objs, &mut rw) {
        let p = if k == K::CeAdd {
            &rw[..RECORD_WORDS]
        } else if matches!(k, K::GroupLki | K::SourceLki) {
            &rw[..TRIG_LKI_WORDS]
        } else {
            &p[..]
        };
        note(rolls_back(&g, &d, ev, p, w, full), &mut ok);
    }
    let b_s = [0, 1, 2, objs[1]];
    let c_s = [
        0,
        1,
        0x101,
        pack_dest(zone::graveyard(0), Pos::Top),
        pack_dest(zone::exile(4), Pos::Top),
    ];
    for &a in objs {
        for &b in &b_s {
            for &c in &c_s {
                for cause in 0..2u8 {
                    for seat in 0..2u8 {
                        if ok >= PER_KIND {
                            return;
                        }
                        let ev = Event::new(k, 1)
                            .with_a(a)
                            .with_b(b)
                            .with_c(c)
                            .with_cause(cause)
                            .with_seat(seat);
                        note(rolls_back(&g, &d, ev, &p, w, full), &mut ok);
                    }
                }
            }
        }
    }
}

fn outcomes(k: K, w: &mut Scratch, full: &mut Dv) -> Vec<Seen> {
    let mut out = Vec::new();
    for b in [board(), loaded()] {
        check_kind(k, &b, w, full, &mut out);
    }
    out
}

#[test]
fn every_folded_kind_rolls_back_to_a_rebuild() {
    let mut w = Box::new(Scratch::ZERO);
    let mut full = Box::new(Dv::ZERO);
    let mut bad: Vec<(K, Seen)> = Vec::new();
    for k in K::ALL {
        if FOLDED & k.mask() == 0 {
            continue;
        }
        let seen = outcomes(k, &mut w, &mut full);
        assert!(
            !seen.is_empty(),
            "{k:?}: no case the fold accepts, so none was rolled back"
        );
        if let Some(&s) = seen.iter().find(|&&s| s != Seen::Restored) {
            bad.push((k, s));
        }
    }
    assert!(bad.is_empty(), "rollback differs from a rebuild: {bad:?}");
}

/// CR 103.1: a `GameSetup` rolled back leaves every view equal to a rebuild.
#[test]
fn game_setup_rolls_back_to_a_rebuild() {
    let mut w = Box::new(Scratch::ZERO);
    let mut full = Box::new(Dv::ZERO);
    let seen = outcomes(K::GameSetup, &mut w, &mut full);
    assert!(!seen.is_empty());
    assert!(seen.iter().all(|&s| s == Seen::Restored), "{seen:?}");
}

/// Hand cases for the second fold branch of kinds the grid reaches only
/// through its first (CR 122.1, 506.4, 613.1b, 701.12, 704.5c, 704.5g): an
/// event that names a seat adds to a seat's counters, not an object's; a
/// control change of a combatant also removes it from combat; a permanent
/// moves to a graveyard, to a hand and out of the game. Each is rolled back
/// on both boards and must equal a rebuild.
#[test]
fn the_second_fold_branches_roll_back_to_a_rebuild() {
    let mut w = Box::new(Scratch::ZERO);
    let mut full = Box::new(Dv::ZERO);
    let mut bad: Vec<(usize, usize, Seen)> = Vec::new();
    for (b, (bg, bd, objs)) in [board(), loaded()].into_iter().enumerate() {
        let host = objs[0];
        let attack = Event::new(K::DeclareAttacker, 1).with_a(host).with_b(1);
        let cnt = |k, seat, id: u8, n: u32| {
            Event::new(k, 1)
                .with_seat(seat)
                .with_a(if seat == SEAT_NONE { host } else { 0 })
                .with_c(u32::from(id) | n << 8)
        };
        let to = |z| {
            Event::new(K::ZoneMove, 1)
                .with_a(host)
                .with_c(pack_dest(z, Pos::Top))
        };
        let cases: [(Option<Event>, Event); 12] = [
            (None, cnt(K::AddCounters, SEAT_NONE, 5, 2)),
            (
                None,
                cnt(K::AddCounters, SEAT_NONE, counter::KEYWORD_FROM, 1),
            ),
            (None, cnt(K::RemoveCounters, SEAT_NONE, 1, 1)),
            (None, cnt(K::AddCounters, 1, counter::POISON, 3)),
            (None, cnt(K::RemoveCounters, 1, counter::POISON, 1)),
            (None, cnt(K::AddCounters, 2, counter::ENERGY, 4)),
            // CR 107.14: paying energy removes counters the seat holds.
            (
                Some(cnt(K::AddCounters, 3, counter::ENERGY, 5)),
                cnt(K::RemoveCounters, 3, counter::ENERGY, 2),
            ),
            (
                Some(attack),
                Event::new(K::ControlChange, 1).with_a(host).with_seat(2),
            ),
            (
                None,
                Event::new(K::ControlChange, 1).with_a(host).with_seat(2),
            ),
            (None, to(zone::graveyard(0))),
            (None, to(zone::hand(0))),
            (None, to(zone::exile(4))),
        ];
        for (i, (pre, ev)) in cases.into_iter().enumerate() {
            let (mut g, mut d) = (Box::new(*bg), Box::new(*bd));
            if let Some(pre) = pre {
                em(&mut g, &mut d, pre, &[]).unwrap();
            }
            let seen = rolls_back(&g, &d, ev, &[], &mut w, &mut full);
            if seen != Seen::Restored {
                bad.push((b, i, seen));
            }
        }
    }
    assert!(bad.is_empty(), "(board, case, outcome): {bad:?}");
}
