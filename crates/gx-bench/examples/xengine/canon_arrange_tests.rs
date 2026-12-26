//! Scry and surveil posed as the contract's `ARRANGE` sequence (CR 701.22,
//! 701.25; `gx_oracle::canon`, "Arrange, division and unless"): one decision
//! per card in ascending ref (`TOP` against `BOTTOM` for a scry, `GRAVEYARD`
//! for a surveil), then one `NEXT_ON_TOP` per position of the kept cards, the
//! last elided; and nothing at all for a scry of 0 or an empty library (CR
//! 701.22b). The harness casts an invented instant on the stand-in book from
//! the priority holder's hand and answers the engine's native decisions
//! itself, so the only decisions in the trace are the ones the adapter poses.

use std::collections::BTreeSet;

use gx_bench::transition::n4::{Dv, St};
use gx_compile::layout::types;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, Topic};
use gx_core::legal::{arg_of, class, class_of};
use gx_oracle::canon::{MAX_SEATS, StartGame, act, kind, unpack};
use gx_oracle::trace::{DecisionRec, Record, parse_line};
use gx_prog::format::FormatId;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Timing};
use gx_state::event::{EmitStore, Event, emit};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program};

use super::mana::ManaPlan;
use super::{
    CanonKind, CanonRunCfg, CanonSession, FollowLog, LsLog, PayLog, PayScript, Script, SeatPolicy,
    start_engine,
};
use crate::canon_state::{CountingRng, ProjBuffers, RefTable, SeatDeck, TraceOut, snapshot_deal};
use crate::canon_view::{FactsTable, ViewBuffers};
use crate::self_check::{StandInBook, standin_decks};

/// Invented instants: scry 2, scry 3, scry 0, surveil 2, top-vs-graveyard look,
/// top-vs-bottom look, single-top-card optional move, and 3-card look to hand.
const SCRY2: u16 = 421;
const SCRY3: u16 = 422;
const SCRY0: u16 = 423;
const SURVEIL2: u16 = 424;
const LOOK_TOP_GY: u16 = 425;
const LOOK_TOP_BOT: u16 = 426;
const LOOK_SINGLE_MAY: u16 = 427;
const LOOK_THREE_HAND: u16 = 428;
const ROUTINE: u16 = 21;

/// Decisions a drive answers before it gives up.
const MAX_DRIVE: usize = 400;

/// The stand-in book plus instants whose only effect is a scry, surveil, or
/// library look, castable for no mana.
pub(super) struct ScryBook {
    inner: StandInBook,
    ops: [Vec<Op>; 8],
    consts: Vec<u32>,
}

fn routine(text: &str) -> Vec<Op> {
    let mut ops = vec![Op::ZERO; 32];
    let n = assemble(text, &mut ops).expect("the routine assembles");
    ops.truncate(n + 1);
    ops
}

impl ScryBook {
    fn new() -> Self {
        let scry = |n: u8| {
            routine(&format!(
                "SCRY ctx.controller, #{n}, ctx.controller\nSET_OP s0, s0, #0\nRET"
            ))
        };
        let look_top = |rest_zone: u16| {
            routine(&format!(
                "TAKE_TOP s1, ctx.controller, #3\n\
                 LOAD r0, #32769\n\
                 SEARCH r0, #0, ctx.controller\n\
                 SET_OP s1, s0, #3\n\
                 MOVE_SET s0, #0, #0\n\
                 MOVE_SET s1, #{rest_zone}, #0\n\
                 RET"
            ))
        };
        Self {
            inner: StandInBook::new(),
            ops: [
                scry(2),
                scry(3),
                scry(0),
                routine("SURVEIL ctx.controller, #2\nSET_OP s0, s0, #0\nRET"),
                look_top(3),
                look_top(1024),
                routine(
                    "TAKE_TOP s1, ctx.controller, #1\n\
                     LOAD r0, #32769\n\
                     SEARCH r0, #0, ctx.controller\n\
                     SET_OP s1, s0, #3\n\
                     MOVE_SET s0, #1, #0\n\
                     LOAD r0, #32769\n\
                     SEARCH r0, #0, ctx.controller\n\
                     MOVE_SET s0, #3, #0\n\
                     RET",
                ),
                routine(
                    "TAKE_TOP s1, ctx.controller, #3\n\
                     LOAD r0, #32769\n\
                     SEARCH r0, #0, ctx.controller\n\
                     SET_OP s1, s0, #3\n\
                     MOVE_SET s0, #1, #0\n\
                     MOVE_SET s1, #1024, #0\n\
                     RET",
                ),
            ],
            // Filter::ANY encoded as a zero-atom filter constant at offset 0.
            consts: vec![0],
        }
    }

    fn effect(&self, card: u16) -> Option<Spell<'_>> {
        let ops = self.ops.get(usize::from(card.checked_sub(SCRY2)?))?;
        Some(Spell {
            timing: Timing::Instant,
            ops,
            consts: &self.consts,
            regs: 1 | 2 << 4,
            routine: ROUTINE + (card - SCRY2),
            ..Spell::EMPTY
        })
    }
}

impl Program for ScryBook {
    fn face(&self, card: u16, face: u8) -> Face {
        if self.effect(card).is_some() {
            Face {
                types: types::INSTANT,
                name: u32::from(card),
                ..Face::default()
            }
        } else {
            self.inner.face(card, face)
        }
    }
    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        self.effect(card).or_else(|| self.inner.spell(card, face))
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        match r.checked_sub(ROUTINE) {
            Some(i) if i < 8 => self.effect(SCRY2 + i),
            _ => self.inner.spell_by_routine(r),
        }
    }
    fn ability(&self, card: u16, face: u8, i: u8) -> Option<gx_prog::spell::Ability<'_>> {
        self.inner.ability(card, face, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<gx_prog::spell::Ability<'_>> {
        self.inner.ability_by_routine(r)
    }
    fn identity(&self, card: u16) -> u8 {
        self.inner.identity(card)
    }
}

#[allow(clippy::too_many_arguments)] // a test helper that wires one session by hand
fn test_session<'a, P: Program>(
    g: &'a mut St,
    d: &'a mut Dv,
    x: &'a mut Scratch,
    book: &'a P,
    cfg: (CanonKind, u64),
    facts: Option<&'a FactsTable>,
    start: StartGame,
    refs: RefTable,
) -> CanonSession<'a, P> {
    let (policy, seed) = cfg;
    CanonSession {
        g,
        d,
        x,
        book,
        rng: CountingRng::new(seed),
        policy,
        seats: 4,
        seed,
        pols: (0..4).map(|s| SeatPolicy::new(policy, seed, s)).collect(),
        refs,
        start,
        facts,
        mulligans: [0; MAX_SEATS],
        views: ViewBuffers::default(),
        sync_proj: ProjBuffers::default(),
        cands: Vec::new(),
        atk_rows: Vec::new(),
        atk_chosen: Vec::new(),
        blk_rows: Vec::new(),
        divide_plan: Vec::new(),
        shield_plan: Vec::new(),
        combat_plans: Vec::new(),
        trig_rows: Vec::new(),
        kick: Default::default(),
        gave: Default::default(),
        alt: Default::default(),
        commanders: [1, 1, 1, 1, 0, 0, 0, 0],
        k: 0,
        canon: 0,
        native: 0,
        elided: 0,
        lands: 0,
        casts: 0,
        attackers: 0,
        stopped: false,
        stalled: false,
        chance_noted: false,
        rng_seen: [0; 32],
        used_mana: Vec::new(),
        mana_plan: ManaPlan::empty(),
        pay: PayLog::new(false),
        last_answer: None,
        fallback_answer: None,
        follow: FollowLog::new(false, PayScript::default()),
        ls: LsLog::new(false, Script::default()),
        opts: Vec::new(),
        out: TraceOut::new(0, true, false),
        kinds: None,
    }
}

/// A four-seat session at its first decision under `policy` and `seed`.
pub(super) fn with_session<R>(
    policy: CanonKind,
    seed: u64,
    f: impl FnOnce(&mut CanonSession<'_, ScryBook>, Outcome) -> R,
) -> R {
    let book = ScryBook::new();
    let (cmd, main, expanded) = standin_decks();
    let names = ["s0.txt", "s1.txt", "s2.txt", "s3.txt"];
    let seats: Vec<SeatDeck<'_>> = names
        .iter()
        .map(|&file_name| SeatDeck {
            file_name,
            main: &main,
            commanders: &cmd,
            expanded: &expanded,
        })
        .collect();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let cfg = CanonRunCfg {
        game_idx: 0,
        seed,
        policy,
        life: 40,
        format: FormatId::Commander as u8,
        record_trace: true,
        pay_trace: false,
        pay_follow: None,
        ls: None,
        lslog: false,
        verbose: false,
        max_turns: 2,
        max_decisions: 2000,
        seats: &seats,
        facts: None,
    };
    g.set_rng(&Xoshiro256::from_seed(seed));
    let mut rng = CountingRng::new(seed);
    let o = start_engine(&mut g, &mut d, &mut x, &book, &mut rng, &cfg).expect("start_engine");
    let (sg, refs) = snapshot_deal(&mut g, 0, seed, &seats, 40).expect("snapshot");
    let mut sess = test_session(
        &mut g,
        &mut d,
        &mut x,
        &book,
        (policy, seed),
        None,
        sg,
        refs,
    );
    let o = sess.keep_all_mulligans(o).expect("mulligans");
    f(&mut sess, o)
}

/// Puts `card` in every seat's hand (slots 300 and up), passes priority from
/// `d0`, and returns the next holder's copy with its fresh decision.
fn deal_to_hand(
    sess: &mut CanonSession<'_, ScryBook>,
    card: u16,
    d0: &Decision,
) -> (u16, Decision) {
    let mut held = [0u16; 4];
    for seat in 0..4u8 {
        let to = pack_dest(zone::hand(usize::from(seat)), Pos::Bottom);
        let owner_card = u32::from(card) | u32::from(seat) << 24;
        let ev = Event::zone_move(0, 300 + u32::from(seat), to, Cause::Create).with_b(owner_card);
        let slot = emit::<NoJournal, (), St>(sess.g, sess.d, &mut (), &ev, &[])
            .expect("create the card in hand")
            .slot;
        EmitStore::regions(sess.g).slots[usize::from(slot)].set_controller(seat);
        held[usize::from(seat)] = slot;
    }
    sess.refs.sync_created(sess.g);
    let mut buf = [0u32; 1024];
    let n = sess.list_codes(d0, &mut buf);
    let pass = buf[..n]
        .iter()
        .position(|&c| class_of(c) == class::PASS)
        .expect("pass is listed");
    match sess.apply_native(d0, pass as u16).expect("pass") {
        Outcome::Decision(d) => (held[usize::from(d.seat)], d),
        other => panic!("expected a decision, got {other:?}"),
    }
}

/// Casts the card in `slot` from the priority decision `d`.
fn cast(sess: &mut CanonSession<'_, ScryBook>, d: &Decision, slot: u16) -> Outcome {
    let mut buf = [0u32; 1024];
    let n = sess.list_codes(d, &mut buf);
    let i = buf[..n]
        .iter()
        .position(|&c| {
            class_of(c) == class::CAST && gx_core::control::cast::split(arg_of(c)).0 == slot
        })
        .unwrap_or_else(|| {
            panic!(
                "the spell is castable: slot {slot} kind {:?} codes {:x?}",
                d.kind,
                &buf[..n]
            )
        });
    sess.apply_native(d, i as u16).expect("cast")
}

/// Answers every native decision itself (pass at priority, else the first
/// option) until a `LIBRARY` choice, the first priority decision with an empty
/// stack after the spell resolved, or the game ending.
fn drive(sess: &mut CanonSession<'_, ScryBook>, mut o: Outcome) -> Outcome {
    for _ in 0..MAX_DRIVE {
        let Outcome::Decision(d) = o else { return o };
        if d.kind == DecisionKind::Choose && d.topic == Topic::Library {
            return o;
        }
        if d.kind == DecisionKind::Priority && stack_len(sess) == 0 {
            return o;
        }
        let mut buf = [0u32; 1024];
        let n = sess.list_codes(&d, &mut buf);
        let i = buf[..n]
            .iter()
            .position(|&c| class_of(c) == class::PASS)
            .unwrap_or(0);
        o = sess.apply_native(&d, i as u16).expect("apply");
    }
    panic!("no stop within {MAX_DRIVE} decisions");
}

fn stack_len(sess: &mut CanonSession<'_, ScryBook>) -> usize {
    let r = EmitStore::regions(sess.g);
    zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).len()
}

pub(super) fn library(sess: &mut CanonSession<'_, ScryBook>, seat: u8) -> Vec<u16> {
    let r = EmitStore::regions(sess.g);
    zone::segment(r.order, r.zones, r.index, zone::library(usize::from(seat))).to_vec()
}

fn graveyard(sess: &mut CanonSession<'_, ScryBook>, seat: u8) -> BTreeSet<u16> {
    let r = EmitStore::regions(sess.g);
    zone::segment(
        r.order,
        r.zones,
        r.index,
        zone::graveyard(usize::from(seat)),
    )
    .iter()
    .copied()
    .collect()
}

fn refs_of(sess: &mut CanonSession<'_, ScryBook>, slots: &[u16]) -> Vec<u16> {
    slots
        .iter()
        .map(|&s| sess.refs.ref_of(sess.g, s).expect("a ref"))
        .collect()
}

/// The posed `D` records of the session's trace.
fn posed(sess: &CanonSession<'_, ScryBook>) -> Vec<DecisionRec> {
    sess.out
        .trace
        .lines()
        .filter_map(|l| match parse_line(l) {
            Ok(Record::Decision(r)) => Some(r),
            _ => None,
        })
        .collect()
}

/// One answered scry or surveil of `n` cards: what was posed, answered and left.
struct Case {
    n: usize,
    surveil: bool,
    seat: u8,
    recs: Vec<DecisionRec>,
    top: Vec<u16>,
    refs_top: Vec<u16>,
    refs_before: Vec<u16>,
    refs_lib: Vec<u16>,
    yard: Vec<u16>,
}

/// Casts `card` from the priority holder's hand and answers the scry or
/// surveil through the adapter's own handler.
fn run(card: u16, n: usize, policy: CanonKind, seed: u64) -> Case {
    with_session(policy, seed, |sess, o| {
        let Outcome::Decision(d0) = o else {
            panic!("{o:?}")
        };
        let (slot, d) = deal_to_hand(sess, card, &d0);
        let seat = d.seat;
        let before = library(sess, seat);
        let o = cast(sess, &d, slot);
        let o = drive(sess, o);
        let Outcome::Decision(q) = o else {
            panic!("{o:?}")
        };
        assert_eq!(q.topic, Topic::Library, "the ask is a library choice");
        let o = sess.handle_decision(q).expect("handle");
        assert!(
            !sess.stopped,
            "stopped: {:?}",
            sess.out.trace.lines().last()
        );
        let after = drive(sess, o);
        assert!(matches!(after, Outcome::Decision(_)), "{after:?}");
        let top: Vec<u16> = before[..n].to_vec();
        let lib = library(sess, seat);
        let yard = graveyard(sess, seat).into_iter().collect();
        Case {
            n,
            surveil: card == SURVEIL2,
            seat,
            refs_top: refs_of(sess, &top),
            refs_before: refs_of(sess, &before),
            refs_lib: refs_of(sess, &lib),
            recs: posed(sess),
            top,
            yard,
        }
    })
}

/// Everything the contract says about one case, and the engine's end state.
/// Returns how many cards were kept on top.
fn check(c: &Case) -> usize {
    let leave = if c.surveil {
        act::GRAVEYARD
    } else {
        act::BOTTOM
    };
    assert_eq!(
        c.recs.first().map(|r| r.kind),
        Some(kind::ARRANGE),
        "a scry or surveil is posed as ARRANGE (kind 6), not CHOOSE (kind 4): {:?}",
        c.recs
    );
    assert!(
        c.recs.len() >= c.n,
        "phase one poses a decision per card: {:?}",
        c.recs
    );
    let (one, two) = c.recs.split_at(c.n);
    let mut last = 0;
    let mut kept = Vec::new();
    for r in one {
        let a = unpack(r.action);
        assert_eq!(r.kind, kind::ARRANGE, "a scry or surveil is an ARRANGE");
        assert_eq!(r.purpose, 0, "an ARRANGE's purpose is 0");
        assert_eq!(r.n, 2, "TOP and one destination");
        assert!(a.act == act::TOP || a.act == leave, "destination {a:?}");
        assert!(a.a > last, "ascending canonical ref: {a:?} after {last}");
        assert_eq!(a.b, 0);
        assert_eq!(a.flags, c.seat + 1, "the card's owner is in flags");
        last = a.a;
        if a.act == act::TOP {
            kept.push(a.a);
        }
    }
    let cards: BTreeSet<u16> = c.refs_top.iter().copied().collect();
    let seen: BTreeSet<u16> = one.iter().map(|r| unpack(r.action).a).collect();
    assert_eq!(seen, cards, "every looked-at card is asked once");
    // Phase two: one NEXT_ON_TOP per position, the last elided.
    assert_eq!(two.len(), kept.len().saturating_sub(1), "{two:?}");
    let mut order = Vec::new();
    for (i, r) in two.iter().enumerate() {
        let a = unpack(r.action);
        assert_eq!(r.kind, kind::ARRANGE);
        assert_eq!(a.act, act::NEXT_ON_TOP);
        assert_eq!(usize::from(r.n), kept.len() - i, "unplaced kept cards");
        assert!(kept.contains(&a.a) && !order.contains(&a.a));
        order.push(a.a);
    }
    let rest_kept: Vec<u16> = kept
        .iter()
        .copied()
        .filter(|r| !order.contains(r))
        .collect();
    order.extend(rest_kept);
    // The result: the kept cards on top in the answered order, the rest of
    // the library untouched, the scry's other cards beneath it in the order
    // they had; a surveil's in the graveyard.
    let away: Vec<u16> = c
        .refs_top
        .iter()
        .copied()
        .filter(|r| !kept.contains(r))
        .collect();
    let mut want: Vec<u16> = order.clone();
    want.extend(&c.refs_before[c.n..]);
    if c.surveil {
        for r in &away {
            let slot = c.top[c.refs_top.iter().position(|x| x == r).unwrap()];
            assert!(c.yard.contains(&slot), "surveil sends {r} to the graveyard");
        }
    } else {
        want.extend(&away);
    }
    assert_eq!(c.refs_lib, want, "the library after the answers");
    kept.len()
}

/// CR 701.22a: scry 2, every answer under a spread of seeds. Both cards kept
/// poses one `NEXT_ON_TOP`; none kept poses none.
#[test]
fn scry_two_poses_top_or_bottom_then_the_order() {
    let mut kept = BTreeSet::new();
    for seed in 1..=24 {
        kept.insert(check(&run(SCRY2, 2, CanonKind::Random, seed)));
    }
    assert_eq!(kept, BTreeSet::from([0, 1, 2]), "all three splits seen");
}

/// CR 701.22a: scry 3 asks the kept cards' order one position at a time.
#[test]
fn scry_three_orders_the_kept_cards() {
    let mut kept = BTreeSet::new();
    for seed in 1..=24 {
        kept.insert(check(&run(SCRY3, 3, CanonKind::Random, seed)));
    }
    assert!(kept.contains(&3), "three kept poses two NEXT_ON_TOP");
}

/// CR 701.25a: surveil 2 offers the graveyard, never the bottom.
#[test]
fn surveil_two_poses_top_or_graveyard_then_the_order() {
    let mut kept = BTreeSet::new();
    for seed in 1..=24 {
        kept.insert(check(&run(SURVEIL2, 2, CanonKind::Random, seed)));
    }
    assert_eq!(kept, BTreeSet::from([0, 1, 2]), "all three splits seen");
}

/// The fixed policy answers through the same sequence.
#[test]
fn fixed_policy_answers_the_arrange_sequence() {
    check(&run(SCRY2, 2, CanonKind::Fixed, 7));
    check(&run(SURVEIL2, 2, CanonKind::Fixed, 7));
}

/// CR 701.22b: a scry of 0 looks at nothing and poses nothing.
#[test]
fn scry_zero_poses_nothing() {
    with_session(CanonKind::Random, 3, |sess, o| {
        let Outcome::Decision(d0) = o else {
            panic!("{o:?}")
        };
        let (slot, d) = deal_to_hand(sess, SCRY0, &d0);
        let o = cast(sess, &d, slot);
        let o = drive(sess, o);
        let Outcome::Decision(q) = o else {
            panic!("{o:?}")
        };
        assert_eq!(q.kind, DecisionKind::Priority, "no library choice is asked");
        assert!(posed(sess).is_empty(), "nothing is posed");
    });
}

/// CR 701.22b: a scry of an empty library poses nothing either.
#[test]
fn scry_of_an_empty_library_poses_nothing() {
    with_session(CanonKind::Random, 3, |sess, o| {
        let Outcome::Decision(d0) = o else {
            panic!("{o:?}")
        };
        let (slot, d) = deal_to_hand(sess, SCRY2, &d0);
        let seat = d.seat;
        for s in library(sess, seat) {
            let obj = {
                let sl = &EmitStore::regions(sess.g).slots[usize::from(s)];
                gx_state::store::ObjRef {
                    slot: s,
                    incarnation: sl.incarnation,
                }
            };
            let mut env = Env::new(&mut sess.rng, sess.book, &mut *sess.x);
            let mut log = ();
            let mut cx =
                Ctx::<NoJournal, (), St, CountingRng>::new(sess.g, sess.d, &mut log, &mut env);
            let b = cx.batch().expect("batch");
            let to = pack_dest(zone::exile(4), Pos::Top);
            cx.emit_with(&Event::zone_move(b, obj.to_u32(), to, Cause::Exile), &[])
                .expect("exile");
        }
        assert!(library(sess, seat).is_empty());
        let o = cast(sess, &d, slot);
        let o = drive(sess, o);
        let Outcome::Decision(q) = o else {
            panic!("{o:?}")
        };
        assert_eq!(q.kind, DecisionKind::Priority, "no library choice is asked");
        assert!(posed(sess).is_empty(), "nothing is posed");
    });
}

/// Grain rule 3: a destination the bounds force is the only option. With the
/// engine's bounds (0 to every card) neither is; at a maximum already met
/// only `TOP` remains, and when the cards left cannot reach the minimum only
/// the leaving destination does.
#[test]
fn a_forced_destination_is_elided() {
    use super::arrange::destinations;
    assert_eq!(destinations(0, 1, 0, 2), (true, true));
    assert_eq!(
        destinations(2, 1, 0, 2),
        (true, false),
        "maximum met: TOP only"
    );
    assert_eq!(destinations(0, 0, 1, 2), (false, true), "minimum needs it");
    assert_eq!(destinations(0, 1, 1, 2), (true, true));
}

fn opts_of(sess: &CanonSession<'_, ScryBook>, k: u32) -> Vec<u64> {
    let prefix = format!("O\t0\t{k}\t");
    sess.out
        .trace
        .lines()
        .find_map(|l| l.strip_prefix(&prefix))
        .expect("O record")
        .split(',')
        .map(|s| u64::from_str_radix(s, 16).expect("hex"))
        .collect()
}

/// CR 701.20e, 401.4: top-3 look with up to 1 on top and rest to graveyard/bottom -> `ARRANGE`.
#[test]
fn look_top_against_graveyard_or_bottom_is_posed_as_arrange() {
    for (card, leave) in [(LOOK_TOP_GY, act::GRAVEYARD), (LOOK_TOP_BOT, act::BOTTOM)] {
        let mut saw = [false; 2];
        for seed in 1u64..40 {
            with_session(CanonKind::Random, seed, |sess, o| {
                sess.out.verbose = true;
                let Outcome::Decision(d0) = o else {
                    panic!("{o:?}")
                };
                let (slot, d) = deal_to_hand(sess, card, &d0);
                let seat = d.seat;
                let lib3 = library(sess, seat);
                let before = refs_of(sess, &lib3[..3]);
                let cast_o = cast(sess, &d, slot);
                let Outcome::Decision(ld) = drive(sess, cast_o) else {
                    panic!("no library")
                };
                let _ = sess.handle_library(ld).expect("handle_library");
                let ds = posed(sess);
                assert!(!ds.is_empty() && ds.len() <= 3, "{ds:?}");
                let mut picked_top = None;
                for rec in &ds {
                    assert_eq!((rec.kind, rec.purpose, rec.n), (kind::ARRANGE, 0, 2));
                    let o = opts_of(sess, rec.k);
                    assert_eq!([unpack(o[0]).act, unpack(o[1]).act], [act::TOP, leave]);
                    if unpack(rec.action).act == act::TOP {
                        picked_top = Some(unpack(rec.action).a);
                    }
                }
                let top_slot = library(sess, seat)[0];
                let top_after = sess.refs.ref_of(sess.g, top_slot);
                if let Some(top_ref) = picked_top {
                    assert_eq!(top_after, Some(top_ref));
                    saw[0] = true;
                } else {
                    assert_eq!(ds.len(), 3);
                    assert!(leave != act::GRAVEYARD || !before.contains(&top_after.unwrap()));
                    saw[1] = true;
                }
            });
            if saw == [true, true] {
                break;
            }
        }
        assert_eq!(saw, [true, true], "card {card}");
    }
}

/// CR 701.20e, 608.2d: single top-card look optional move -> `YES`/`NO`; 3-card look -> `PICK`/`DONE`.
#[test]
fn single_top_card_look_optional_move_is_posed_as_yes_no() {
    let mut saw = [false; 2];
    for seed in 1u64..40 {
        with_session(CanonKind::Random, seed, |sess, o| {
            sess.out.verbose = true;
            let Outcome::Decision(d0) = o else {
                panic!("{o:?}")
            };
            let (slot, d) = deal_to_hand(sess, LOOK_SINGLE_MAY, &d0);
            let cast_o = cast(sess, &d, slot);
            let mut cur = drive(sess, cast_o);
            while let Outcome::Decision(ld) = cur
                && ld.kind == DecisionKind::Choose
                && ld.topic == Topic::Library
            {
                cur = sess.handle_library(ld).expect("handle_library");
            }
            let ds = posed(sess);
            assert!(!ds.is_empty() && ds.len() <= 2, "{ds:?}");
            for rec in &ds {
                assert_eq!((rec.kind, rec.purpose, rec.n), (kind::CHOOSE, 0, 2));
                let o = opts_of(sess, rec.k);
                assert_eq!([unpack(o[0]).act, unpack(o[1]).act], [act::YES, act::NO]);
            }
            let yes = unpack(ds[0].action).act == act::YES;
            assert_eq!(ds.len(), if yes { 1 } else { 2 });
            saw[usize::from(!yes)] = true;
        });
        if saw == [true, true] {
            break;
        }
    }
    assert_eq!(saw, [true, true]);
    with_session(CanonKind::Fixed, 7, |sess, o| {
        sess.out.verbose = true;
        let Outcome::Decision(d0) = o else {
            panic!("{o:?}")
        };
        let (slot, d) = deal_to_hand(sess, LOOK_THREE_HAND, &d0);
        let cast_o = cast(sess, &d, slot);
        let Outcome::Decision(ld) = drive(sess, cast_o) else {
            panic!("no library")
        };
        let _ = sess.handle_library(ld).expect("handle_library");
        let o = opts_of(sess, posed(sess)[0].k);
        assert_eq!(
            (o.len(), unpack(o[0]).act, unpack(o[3]).act),
            (4, act::PICK, act::DONE)
        );
    });
}
