//! Driver tests for `#1314` items 25, 27 and 31: every eligible attacker is
//! posed in ascending ref (CR 508.1d, grain rule 7), an `S` record carries the
//! layer-2 `chars` controller of every battlefield permanent (CR 613.1b), and
//! the perf-mode decision path allocates nothing after warm-up.
//!
//! The board is the stand-in book of `self_check.rs` plus one invented card
//! (21) that attacks each combat if able.

use gx_bench::transition::n4::{Dv, St};
use gx_compile::layout::types;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome};
use gx_oracle::canon::{act, kind, unpack};
use gx_oracle::trace::{Record, parse_hex_bytes_into, parse_line, parse_options_into};
use gx_prog::combat::{Check, Kind as CheckKind, Scope as CheckScope};
use gx_prog::format::FormatId;
use gx_prog::spell::{Ability, Spell};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, emit, record_to_words};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::CeRecord;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::BUILTIN_CONTROL_ROUTINE;
use gx_view::ce::part::{Face, Filter, Op as PartOp, Part, Program, Static, layer};
use gx_view::chars::ch_flag;

use super::super::super::{CanonKind, CanonRunCfg, start_engine};
use super::test_session;
use crate::canon_adapter::CanonSession;
use crate::canon_state::{CountingRng, SeatDeck, snapshot_deal};
use crate::canon_view::FactsTable;
use crate::self_check::{StandInBook, standin_decks};

/// Invented card id of the 2/2 that attacks each combat if able.
const CARD_MUST_ATK: u16 = 21;
/// Invented card id of a plain 2/2 (the stand-in deck's card 2 is one too).
const CARD_PLAIN: u16 = 2;
/// Invented card id of a 2/2 that blocks each combat if able (CR 509.1c).
const CARD_MUST_BLOCK: u16 = 22;
const SEATS: u16 = 4;
const MUST_ATK_ROUTINE: u16 = 0x5A00;
const MUST_ATK_STATIC: [Static; 1] = [Static {
    routine: MUST_ATK_ROUTINE,
    parts: 1,
    zones: 0,
}];
/// CR 509.1c: the creature itself blocks each combat if able.
const MUST_BLOCK_CHECK: [Check; 1] = [Check {
    kind: CheckKind::BlockRequire,
    scope: CheckScope::SelfOnly,
    ..Check::NONE
}];

/// The stand-in book plus [`CARD_MUST_ATK`].
struct CombatBook {
    base: StandInBook,
}

impl CombatBook {
    fn new() -> Self {
        Self {
            base: StandInBook::new(),
        }
    }
}

impl Program for CombatBook {
    fn face(&self, card: u16, face: u8) -> Face {
        if card == CARD_MUST_ATK || card == CARD_MUST_BLOCK {
            Face {
                types: types::CREATURE,
                power: 2,
                toughness: 2,
                mana_value: 9,
                name: u32::from(card),
                ..Face::default()
            }
        } else {
            self.base.face(card, face)
        }
    }

    fn statics(&self, card: u16, face: u8) -> &[Static] {
        if card == CARD_MUST_ATK {
            &MUST_ATK_STATIC
        } else {
            self.base.statics(card, face)
        }
    }

    fn has_combat_checks(&self) -> bool {
        true
    }

    fn combat_checks(&self, card: u16, face: u8) -> &[Check] {
        if card == CARD_MUST_BLOCK {
            &MUST_BLOCK_CHECK
        } else {
            self.base.combat_checks(card, face)
        }
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        (routine == MUST_ATK_ROUTINE && part == 0).then_some(Part {
            layer: layer::RULES,
            op: PartOp::Rule,
            arg: u64::from(ch_flag::MUST_ATTACK >> ch_flag::RULE_SHIFT),
            ext: 0,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        })
    }

    fn has_rules(&self) -> bool {
        true
    }

    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        self.base.spell(card, face)
    }

    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        self.base.spell_by_routine(routine)
    }

    fn ability(&self, card: u16, face: u8, i: u8) -> Option<Ability<'_>> {
        self.base.ability(card, face, i)
    }

    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        self.base.ability_by_routine(routine)
    }

    fn identity(&self, card: u16) -> u8 {
        self.base.identity(card)
    }
}

/// Puts `card` on the battlefield under `owner`, not summoning sick, stamped
/// `at`, and returns its slot.
pub(in crate::canon_adapter) fn create_permanent<P: Program>(
    sess: &mut CanonSession<'_, P>,
    card: u16,
    owner: u8,
    at: u32,
) -> u16 {
    let mut env = Env::new(&mut sess.rng, sess.book, &mut *sess.x);
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, CountingRng>::new(sess.g, sess.d, &mut log, &mut env);
    let b = cx.batch().expect("batch");
    let to = pack_dest(zone::battlefield(usize::from(SEATS)), Pos::Bottom);
    let ev =
        Event::zone_move(b, at, to, Cause::Create).with_b(u32::from(card) | u32::from(owner) << 24);
    let created = cx.emit_with(&ev, &[]).expect("create permanent");
    let sl = &mut EmitStore::regions(sess.g).slots[usize::from(created.slot)];
    sl.set_controller(owner);
    sl.status &= !status::SICK;
    created.slot
}

/// Runs the driver's own handler for every decision until `stop` holds, and
/// returns that decision.
fn advance_to<P: Program>(
    sess: &mut CanonSession<'_, P>,
    mut o: Outcome,
    mut stop: impl FnMut(&mut CanonSession<'_, P>, &Decision) -> bool,
) -> Decision {
    for _ in 0..2000 {
        let Outcome::Decision(d) = o else {
            panic!("game ended before the wanted decision: {o:?}");
        };
        if stop(sess, &d) {
            return d;
        }
        o = sess.handle_decision(d).expect("handle decision");
        assert!(
            !sess.stopped,
            "session stopped: {:?}",
            sess.out.trace.lines().last()
        );
    }
    panic!("no wanted decision within 2000 decisions");
}

/// The `k`s of the trace's `D` records of kind `dec_kind`, with their chosen
/// action.
fn decisions_of(trace: &str, dec_kind: u8) -> Vec<(u32, u64)> {
    let mut out = Vec::new();
    for line in trace.lines() {
        if let Ok(Record::Decision(r)) = parse_line(line)
            && r.kind == dec_kind
        {
            out.push((r.k, r.action));
        }
    }
    out
}

/// The options of the trace's `O` record for decision `k`.
fn options_of(trace: &str, k: u32) -> Vec<u64> {
    let mut buf = [0u64; 64];
    for line in trace.lines() {
        if let Ok(Record::OptionsRaw { k: rk, raw, .. }) = parse_line(line)
            && rk == k
        {
            let n = parse_options_into(raw, &mut buf).expect("options");
            return buf[..n].to_vec();
        }
    }
    panic!("no options record for k={k}");
}

/// `#1314` item 25 (CR 508.1d, grain rule 7): under `canon-fixed`, a
/// must-attack creature in the lower slot and an optional one above it are
/// both posed, ascending ref; the required one is never offered `NO_ATTACK`,
/// and every attack the policy chose is applied before the declaration ends.
#[test]
fn every_eligible_attacker_is_posed_and_applied_ascending_ref() {
    let book = CombatBook::new();
    let (cmd, main, expanded) = standin_decks();
    let names = ["s0.txt", "s1.txt", "s2.txt", "s3.txt"];
    let seats: Vec<SeatDeck<'_>> = names
        .iter()
        .map(|&name| SeatDeck {
            file_name: name,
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
        seed: 42,
        policy: CanonKind::Fixed,
        life: 40,
        format: FormatId::Commander as u8,
        record_trace: true,
        pay_trace: false,
        pay_follow: None,
        ls: None,
        lslog: false,
        verbose: false,
        max_turns: 2,
        max_decisions: 10_000,
        seats: &seats,
        facts: None,
    };
    g.set_rng(&Xoshiro256::from_seed(cfg.seed));
    let mut rng = CountingRng::new(cfg.seed);
    let o = start_engine(&mut g, &mut d, &mut x, &book, &mut rng, &cfg).expect("start_engine");
    let (sg, refs) = snapshot_deal(&mut g, 0, cfg.seed, &seats, 40).expect("snapshot");
    let mut sess = test_session(
        &mut g,
        &mut d,
        &mut x,
        &book,
        CanonKind::Fixed,
        true,
        None,
        sg,
        refs,
    );
    sess.out.verbose = true;
    let o = sess.keep_all_mulligans(o).expect("mulligans");
    let first = EmitStore::regions(sess.g).header.seat_fields[1];

    // The required attacker in the lower slot, the optional one above it.
    let must = create_permanent(&mut sess, CARD_MUST_ATK, first, 300);
    let opt = create_permanent(&mut sess, CARD_PLAIN, first, 301);
    sess.refs.sync_created(sess.g);
    assert!(must < opt, "the required creature must sit in a lower slot");
    let must_ref = sess.refs.ref_of(sess.g, must).expect("required ref");
    let opt_ref = sess.refs.ref_of(sess.g, opt).expect("optional ref");

    let dec = advance_to(&mut sess, o, |_, d| {
        d.kind == DecisionKind::DeclareAttackers && d.answerer == first
    });
    let _ = sess.handle_attackers(dec).expect("handle attackers");

    let posed = decisions_of(&sess.out.trace, kind::ATTACK);
    assert_eq!(
        posed.len(),
        2,
        "both creatures must be posed, trace:\n{}",
        sess.out.trace
    );
    let first_opts = options_of(&sess.out.trace, posed[0].0);
    assert!(
        !first_opts.iter().any(|&c| unpack(c).act == act::NO_ATTACK),
        "the required attacker must not be offered NO_ATTACK, options {first_opts:016x?}"
    );
    assert_eq!(
        unpack(posed[0].1).act,
        act::ATTACK,
        "the required attacker must attack"
    );
    assert_eq!(unpack(posed[0].1).a, must_ref);
    let second_opts = options_of(&sess.out.trace, posed[1].0);
    assert!(
        second_opts.iter().any(|&c| unpack(c).act == act::NO_ATTACK),
        "the optional attacker is offered NO_ATTACK, options {second_opts:016x?}"
    );
    assert_eq!(unpack(posed[1].1).a, opt_ref, "posed ascending ref");

    // Every attack the policy chose is in the store when the declaration ends.
    let chosen: Vec<u16> = posed
        .iter()
        .map(|&(_, a)| unpack(a))
        .filter(|u| u.act == act::ATTACK)
        .map(|u| u.a)
        .collect();
    let mut attacking: Vec<u16> = Vec::new();
    for &sl in &[must, opt] {
        let live =
            EmitStore::regions(sess.g).slots[usize::from(sl)].status & status::ATTACKING != 0;
        if live {
            attacking.push(sess.refs.ref_of(sess.g, sl).expect("ref"));
        }
    }
    assert_eq!(
        attacking, chosen,
        "chosen attacks {chosen:?} must all be attacking, store has {attacking:?}"
    );
}

/// The controller byte of every battlefield entry in a projection's `P` bytes,
/// walking the documented layout (turn, step, active, priority, seats, the
/// three zone lists, then 14-byte battlefield entries).
fn bf_controllers(bytes: &[u8]) -> Vec<u8> {
    let u16_at = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
    let mut at = 2 + 1 + 1 + 1;
    let n_seats = usize::from(u16_at(at));
    at += 2;
    for _ in 0..n_seats {
        at += 4 + 1 + 1 + 2 + 2 + 1;
        let dmg = usize::from(u16_at(at));
        at += 2 + dmg * 2;
    }
    for _ in 0..3 {
        let n = usize::from(u16_at(at));
        at += 2 + n * 2;
    }
    let n = usize::from(u16_at(at));
    at += 2;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        out.push(bytes[at + 2]);
        at += 14;
    }
    out
}

/// `#1314` item 27 (CR 613.1b): an `S` record's projection carries the layer-2
/// `chars` controller of a permanent whose control changed without
/// `follow::sync`, exactly as the bot view does.
#[test]
fn sync_record_carries_the_layer2_controller() {
    let book = CombatBook::new();
    let (cmd, main, expanded) = standin_decks();
    let names = ["s0.txt", "s1.txt", "s2.txt", "s3.txt"];
    let seats: Vec<SeatDeck<'_>> = names
        .iter()
        .map(|&name| SeatDeck {
            file_name: name,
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
        seed: 42,
        policy: CanonKind::Fixed,
        life: 40,
        format: FormatId::Commander as u8,
        record_trace: true,
        pay_trace: false,
        pay_follow: None,
        ls: None,
        lslog: false,
        verbose: true,
        max_turns: 2,
        max_decisions: 10_000,
        seats: &seats,
        facts: None,
    };
    g.set_rng(&Xoshiro256::from_seed(cfg.seed));
    let mut rng = CountingRng::new(cfg.seed);
    let _o = start_engine(&mut g, &mut d, &mut x, &book, &mut rng, &cfg).expect("start_engine");
    let (sg, refs) = snapshot_deal(&mut g, 0, cfg.seed, &seats, 40).expect("snapshot");
    let mut sess = test_session(
        &mut g,
        &mut d,
        &mut x,
        &book,
        CanonKind::Fixed,
        true,
        None,
        sg,
        refs,
    );
    sess.out.verbose = true;
    let slot = create_permanent(&mut sess, CARD_PLAIN, 0, 300);
    sess.refs.sync_created(sess.g);
    let obj = {
        let r = EmitStore::regions(sess.g);
        ObjRef {
            slot,
            incarnation: r.slots[usize::from(slot)].incarnation,
        }
    };

    // A Layer-2 control-changing effect giving the permanent to seat 1,
    // emitted without running `follow::sync`.
    let mut rec = CeRecord {
        src: obj.to_u32(),
        scope: obj.to_u32(),
        routine: BUILTIN_CONTROL_ROUTINE,
        part: 0,
        layer: layer::L2,
        dur_kind: dur::INDEFINITE,
        ..CeRecord::ZERO
    };
    rec.set_controller(1);
    rec.set_flags(ce_flag::LOCKED);
    let mut payload = [0u16; RECORD_WORDS];
    assert!(record_to_words(&rec, &mut payload));
    let ce_ev = Event::new(K::CeAdd, 0).with_a(0).with_c(0);
    emit::<NoJournal, (), St>(sess.g, sess.d, &mut (), &ce_ev, &payload).expect("ce add");

    sess.emit_sync();
    let raw = sess
        .out
        .trace
        .lines()
        .find_map(|line| match parse_line(line) {
            Ok(Record::ProjectionRaw { raw, .. }) => Some(raw),
            _ => None,
        })
        .expect("P record");
    let mut bytes = [0u8; 4096];
    let n = parse_hex_bytes_into(raw, &mut bytes).expect("P bytes");
    assert_eq!(
        bf_controllers(&bytes[..n]),
        vec![1],
        "the S record's projection must carry the layer-2 controller, trace:\n{}",
        sess.out.trace
    );
}

/// The first decision of `kind` from `o`, driven through the session's own
/// handlers.
fn next_decision<P: Program>(
    sess: &mut CanonSession<'_, P>,
    o: Outcome,
    kind: DecisionKind,
) -> Decision {
    advance_to(sess, o, |_, d| d.kind == kind)
}

/// The first `DecisionKind::Priority` decision with two or more options from
/// `o`.
fn next_wide_priority<P: Program>(sess: &mut CanonSession<'_, P>, o: Outcome) -> Decision {
    let mut buf = [0u32; 1024];
    advance_to(sess, o, |s, d| {
        d.kind == DecisionKind::Priority && s.list_codes(d, &mut buf) >= 2
    })
}

/// `#1314` item 31: in perf mode (`record_trace == false`) a whole decision
/// handler allocates nothing once the session's buffers are warm -- the
/// candidate list, the attacker and blocker rows and the `asked` set are
/// session scratch, not per-call `Vec`s and `BTreeMap`s.
#[test]
fn decision_handlers_allocate_nothing_after_warmup() {
    let book = CombatBook::new();
    let (cmd, main, expanded) = standin_decks();
    let names = ["s0.txt", "s1.txt", "s2.txt", "s3.txt"];
    let seats: Vec<SeatDeck<'_>> = names
        .iter()
        .map(|&name| SeatDeck {
            file_name: name,
            main: &main,
            commanders: &cmd,
            expanded: &expanded,
        })
        .collect();
    let facts = FactsTable::from_decks(
        &names
            .iter()
            .map(|&n| (n, expanded.as_slice()))
            .collect::<Vec<_>>(),
        &book,
    );
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let cfg = CanonRunCfg {
        game_idx: 0,
        seed: 42,
        policy: CanonKind::Heuristic,
        life: 40,
        format: FormatId::Commander as u8,
        record_trace: false,
        pay_trace: false,
        pay_follow: None,
        ls: None,
        lslog: false,
        verbose: false,
        max_turns: 4,
        max_decisions: 10_000,
        seats: &seats,
        facts: Some(&facts),
    };
    g.set_rng(&Xoshiro256::from_seed(cfg.seed));
    let mut rng = CountingRng::new(cfg.seed);
    let o = start_engine(&mut g, &mut d, &mut x, &book, &mut rng, &cfg).expect("start_engine");
    let (sg, refs) = snapshot_deal(&mut g, 0, cfg.seed, &seats, 40).expect("snapshot");
    let mut sess = test_session(
        &mut g,
        &mut d,
        &mut x,
        &book,
        CanonKind::Heuristic,
        false,
        Some(&facts),
        sg,
        refs,
    );
    // Two creatures for every seat: two attackers for the active seat and two
    // blockers for each defender.
    let mut at = 300;
    for seat in 0..4u8 {
        for _ in 0..2 {
            create_permanent(&mut sess, CARD_PLAIN, seat, at);
            at += 1;
        }
    }
    sess.refs.sync_created(sess.g);

    // Priority: warm up on one wide decision, arm the next.
    let dec = next_wide_priority(&mut sess, o);
    let o = sess.handle_priority(dec).expect("warm priority");
    assert!(!sess.stopped, "session stopped: {:?}", sess.out.trace);
    let dec = next_wide_priority(&mut sess, o);
    let armed = gx_alloc::check::arm();
    let res = sess.handle_priority(dec);
    let allocs = armed.disarm();
    assert!(res.is_ok(), "priority decision posed");
    assert_eq!(
        allocs, 0,
        "handle_priority performed {allocs} heap allocation(s) after warm-up"
    );
    let o = res.expect("priority");

    // Attackers: warm up on the first declaration, arm the next one.
    let dec = next_decision(&mut sess, o, DecisionKind::DeclareAttackers);
    let o = sess.handle_attackers(dec).expect("warm attackers");
    assert!(!sess.stopped, "session stopped: {:?}", sess.out.trace);

    // Blockers: warm up on the first defence, arm the next one.
    let dec = next_decision(&mut sess, o, DecisionKind::DeclareBlockers);
    let o = sess.handle_blockers(dec).expect("warm blockers");
    assert!(!sess.stopped, "session stopped: {:?}", sess.out.trace);
    let dec = next_decision(&mut sess, o, DecisionKind::DeclareBlockers);
    let armed = gx_alloc::check::arm();
    let res = sess.handle_blockers(dec);
    let allocs = armed.disarm();
    assert!(res.is_ok(), "blockers handled");
    assert_eq!(
        allocs, 0,
        "handle_blockers performed {allocs} heap allocation(s) after warm-up"
    );
    let o = res.expect("blockers");

    // The next declaration is a later turn's: arm it too.
    let dec = next_decision(&mut sess, o, DecisionKind::DeclareAttackers);
    let armed = gx_alloc::check::arm();
    let res = sess.handle_attackers(dec);
    let allocs = armed.disarm();
    assert!(res.is_ok(), "attackers handled");
    assert_eq!(
        allocs, 0,
        "handle_attackers performed {allocs} heap allocation(s) after warm-up"
    );
}

/// A `DeclareBlockers` walk whose seat still owes a block: the engine
/// withholds `DONE` until the required creature blocks (CR 509.1c), and lists
/// only the blocks that keep that requirement reachable. The walk must reach
/// the engine's `DONE` rather than abandon the declaration when the first
/// blocker it asks declines.
#[test]
fn the_blocker_walk_reaches_the_engines_done() {
    let book = CombatBook::new();
    let (cmd, main, expanded) = standin_decks();
    let names = ["s0.txt", "s1.txt", "s2.txt", "s3.txt"];
    let seats: Vec<SeatDeck<'_>> = names
        .iter()
        .map(|&name| SeatDeck {
            file_name: name,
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
        seed: 42,
        policy: CanonKind::Fixed,
        life: 40,
        format: FormatId::Commander as u8,
        record_trace: true,
        pay_trace: false,
        pay_follow: None,
        ls: None,
        lslog: false,
        verbose: false,
        max_turns: 2,
        max_decisions: 10_000,
        seats: &seats,
        facts: None,
    };
    g.set_rng(&Xoshiro256::from_seed(cfg.seed));
    let mut rng = CountingRng::new(cfg.seed);
    let o = start_engine(&mut g, &mut d, &mut x, &book, &mut rng, &cfg).expect("start_engine");
    let (sg, refs) = snapshot_deal(&mut g, 0, cfg.seed, &seats, 40).expect("snapshot");
    let mut sess = test_session(
        &mut g,
        &mut d,
        &mut x,
        &book,
        CanonKind::Fixed,
        true,
        None,
        sg,
        refs,
    );
    let o = sess.keep_all_mulligans(o).expect("mulligans");
    let first = EmitStore::regions(sess.g).header.seat_fields[1];

    // One attacker for the active seat, and two blockers for every seat: the
    // lower slot must block, the higher one need not.
    let attacker = create_permanent(&mut sess, CARD_PLAIN, first, 300);
    let mut required = [u16::MAX; 4];
    let mut at = 310;
    for seat in 0..4u8 {
        required[usize::from(seat)] = create_permanent(&mut sess, CARD_MUST_BLOCK, seat, at);
        create_permanent(&mut sess, CARD_PLAIN, seat, at + 1);
        at += 2;
    }
    sess.refs.sync_created(sess.g);

    let dec = advance_to(&mut sess, o, |_, d| {
        d.kind == DecisionKind::DeclareAttackers
    });
    let o = sess.handle_attackers(dec).expect("handle attackers");
    let dec = advance_to(&mut sess, o, |_, d| d.kind == DecisionKind::DeclareBlockers);
    let seat = dec.answerer;
    let out = sess.handle_blockers(dec).expect("handle blockers");

    assert!(
        !sess.stopped,
        "the walk must reach the engine's DONE, trace:\n{}",
        sess.out.trace
    );
    assert!(
        !matches!(out, Outcome::Decision(nd) if nd.kind == DecisionKind::DeclareBlockers),
        "the declaration must end, not pose another blocker"
    );
    let blocking = {
        let r = EmitStore::regions(sess.g);
        r.slots[usize::from(required[usize::from(seat)])].status & status::BLOCKING != 0
    };
    assert!(
        blocking,
        "the required creature must be the one that blocks (seat {seat}, attacker slot {attacker})"
    );
}

#[path = "canon_attackers_tests.rs"]
mod attackers_tests;

#[path = "canon_ceased_tests.rs"]
mod ceased_tests;

#[path = "canon_ls_tests.rs"]
mod ls_tests;

#[path = "canon_unless_tests.rs"]
mod unless_tests;

#[path = "canon_kick_tests.rs"]
mod kick_tests;

#[path = "canon_combat_division_tests.rs"]
mod combat_division_tests;

#[path = "canon_menace_tests.rs"]
mod menace_tests;
