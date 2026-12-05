//! `XE-A4`: a blocked attacker's combat damage (CR 510.1c, 702.19b) is the
//! contract's `DIVISION` sequence, one `ASSIGN` per point of damage, the
//! recipient's ref in `b`, purpose 0, instead of the engine's sequential
//! per-blocker amount asks (`CHOOSE`).
//!
//! The board is made by hand on the stand-in book of `self_check.rs` plus
//! three invented creatures: a 3/3, a 6/6 trampler and an 8/8 trampler.

use gx_bench::transition::n4::{Dv, St};
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, Topic};
use gx_core::legal::{class, class_of};
use gx_oracle::canon::{act, kind, unpack};
use gx_oracle::trace::{Record, parse_line};
use gx_prog::format::FormatId;
use gx_prog::spell::Spell;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Program};
use gx_view::chars::kw;

use super::super::super::super::{CanonKind, CanonRunCfg, start_engine};
use super::super::test_session;
use crate::canon_adapter::CanonSession;
use crate::canon_state::{CountingRng, SeatDeck, snapshot_deal};
use crate::self_check::{StandInBook, standin_decks};

/// Invented creatures: a 3/3, a 6/6 trampler, an 8/8 trampler. The stand-in
/// deck's card 2 is the plain 2/2 blocker.
const CARD_THREE: u16 = 21;
const CARD_STOMP: u16 = 22;
const CARD_HUGE: u16 = 23;
const CARD_BEAR: u16 = 2;

struct CombatBook(StandInBook);

impl Program for CombatBook {
    fn face(&self, card: u16, face: u8) -> Face {
        let (power, toughness, keywords) = match card {
            CARD_THREE => (3, 3, 0),
            CARD_STOMP => (6, 6, kw::TRAMPLE),
            CARD_HUGE => (8, 8, kw::TRAMPLE),
            _ => return self.0.face(card, face),
        };
        Face {
            types: gx_compile::layout::types::CREATURE,
            power,
            toughness,
            keywords,
            name: u32::from(card),
            ..Face::default()
        }
    }

    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        self.0.spell(card, face)
    }

    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        self.0.spell_by_routine(routine)
    }

    fn ability(&self, card: u16, face: u8, i: u8) -> Option<gx_prog::spell::Ability<'_>> {
        self.0.ability(card, face, i)
    }

    fn ability_by_routine(&self, routine: u16) -> Option<gx_prog::spell::Ability<'_>> {
        self.0.ability_by_routine(routine)
    }

    fn identity(&self, card: u16) -> u8 {
        self.0.identity(card)
    }
}

fn with_session<R>(
    policy: CanonKind,
    f: impl FnOnce(&mut CanonSession<'_, CombatBook>, Outcome) -> R,
) -> R {
    let book = CombatBook(StandInBook::new());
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
    let cfg = CanonRunCfg {
        game_idx: 0,
        seed: 42,
        policy,
        life: 40,
        format: FormatId::Commander as u8,
        record_trace: true,
        pay_trace: false,
        pay_follow: None,
        ls: None,
        lslog: false,
        verbose: true,
        max_turns: 8,
        max_decisions: 4000,
        seats: &seats,
        facts: None,
    };
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    g.set_rng(&Xoshiro256::from_seed(cfg.seed));
    let mut rng = CountingRng::new(cfg.seed);
    let o = start_engine(&mut g, &mut d, &mut x, &book, &mut rng, &cfg).expect("start_engine");
    let (sg, refs) = snapshot_deal(&mut g, 0, cfg.seed, &seats, 40).expect("snapshot");
    let mut sess = test_session(&mut g, &mut d, &mut x, &book, policy, true, None, sg, refs);
    sess.out.verbose = true;
    let o = sess.keep_all_mulligans(o).expect("mulligans");
    f(&mut sess, o)
}

/// Puts `card` on the battlefield under `owner`, not summoning sick; its slot.
fn create(sess: &mut CanonSession<'_, CombatBook>, card: u16, owner: u8, at: u32) -> u16 {
    let mut env = Env::new(&mut sess.rng, sess.book, &mut *sess.x);
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, CountingRng>::new(sess.g, sess.d, &mut log, &mut env);
    let b = cx.batch().expect("batch");
    let to = pack_dest(zone::battlefield(4), Pos::Bottom);
    let ev =
        Event::zone_move(b, at, to, Cause::Create).with_b(u32::from(card) | u32::from(owner) << 24);
    let slot = cx.emit_with(&ev, &[]).expect("create").slot;
    let sl = &mut EmitStore::regions(sess.g).slots[usize::from(slot)];
    sl.set_controller(owner);
    sl.status &= !status::SICK;
    slot
}

/// Destroys the permanent in `slot` into `seat`'s graveyard.
fn destroy(sess: &mut CanonSession<'_, CombatBook>, slot: u16, seat: u8) {
    let inc = EmitStore::regions(sess.g).slots[usize::from(slot)].incarnation;
    let obj = gx_state::store::ObjRef {
        slot,
        incarnation: inc,
    };
    let mut env = Env::new(&mut sess.rng, sess.book, &mut *sess.x);
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, CountingRng>::new(sess.g, sess.d, &mut log, &mut env);
    let b = cx.batch().expect("batch");
    let to = pack_dest(zone::graveyard(usize::from(seat)), Pos::Top);
    cx.emit_with(&Event::zone_move(b, obj.to_u32(), to, Cause::Destroy), &[])
        .expect("destroy");
}

/// What one combat left behind.
struct Run {
    trace: String,
    /// The blockers' slots, the attacker's, and the defending seat.
    blockers: Vec<u16>,
    def: u8,
    life: i32,
    dead: Vec<bool>,
    elided: u32,
    /// Canonical refs of the live blockers and the defending seat's own ref.
    refs: Vec<u16>,
}

/// Plays one combat: `attacker` (seat `a`'s) attacks the next seat, blocked by
/// `blockers` (declared in order), then every damage ask is answered through
/// the driver. `leave`: a blocker destroyed after blocks, before damage.
fn run(attacker: u16, blockers: &[u16], policy: CanonKind, leave: Option<usize>) -> Run {
    with_session(policy, |sess, o| {
        let a = gx_core::control::step::active(sess.g);
        let def = (a + 1) % 4;
        let atk = create(sess, attacker, a, 400);
        let slots: Vec<u16> = (0..blockers.len())
            .map(|i| create(sess, blockers[i], def, 410 + i as u32))
            .collect();
        // Refs are numbered as first seen: fix the blockers' now.
        let refs: Vec<u16> = slots
            .iter()
            .map(|&s| sess.refs.ref_of(sess.g, s).expect("ref"))
            .collect();
        let (mut declared, mut blocked, mut blocks_done, mut o) = (false, 0, false, o);
        let elided0 = sess.elided;
        for _ in 0..3000 {
            let Outcome::Decision(d) = o else {
                panic!("game ended")
            };
            // The first priority after the blocks: the chosen blocker leaves.
            if blocked == slots.len() && d.kind == DecisionKind::Priority && !blocks_done {
                blocks_done = true;
                if let Some(i) = leave {
                    destroy(sess, slots[i], def);
                }
            }
            if d.kind == DecisionKind::Choose && d.topic == Topic::Plain {
                let mut next = Outcome::Decision(d);
                while let Outcome::Decision(d) = next {
                    if !(d.kind == DecisionKind::Choose && d.topic == Topic::Plain) {
                        break;
                    }
                    next = sess.handle_decision(d).expect("damage ask");
                    assert!(!sess.stopped, "stopped: {}", sess.out.trace);
                }
                return finish(sess, (slots, refs), def, elided0, leave);
            }
            let mut buf = [0u32; 1024];
            let n = sess.list_codes(&d, &mut buf);
            let find = |f: &dyn Fn(u32) -> bool| buf[..n].iter().position(|&c| f(c));
            let pick = match d.kind {
                DecisionKind::DeclareAttackers if !declared => {
                    declared = true;
                    find(&|c| {
                        class_of(c) == class::ATTACK
                            && (c & 0xFF_FFFF) == (u32::from(atk) << 12 | u32::from(def))
                    })
                    .expect("attack offered")
                }
                DecisionKind::DeclareBlockers if blocked < slots.len() => {
                    let s = slots[blocked];
                    blocked += 1;
                    find(&|c| class_of(c) == class::BLOCK && (c & 0xFF_FFFF) >> 12 == u32::from(s))
                        .expect("block offered")
                }
                DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers => {
                    find(&|c| class_of(c) == class::DONE).expect("done")
                }
                DecisionKind::Priority => find(&|c| class_of(c) == class::PASS).expect("pass"),
                _ => 0,
            };
            o = sess.apply_native(&d, pick as u16).expect("apply");
        }
        panic!("no damage ask")
    })
}

fn finish(
    sess: &mut CanonSession<'_, CombatBook>,
    (slots, refs): (Vec<u16>, Vec<u16>),
    def: u8,
    elided0: u32,
    leave: Option<usize>,
) -> Run {
    let dead = slots
        .iter()
        .map(|&s| sess.g.slots[usize::from(s)].zone != zone::battlefield(4))
        .collect();
    let refs = refs
        .into_iter()
        .enumerate()
        .filter(|(i, _)| Some(*i) != leave)
        .map(|(_, r)| r)
        .collect();
    Run {
        trace: sess.out.trace.clone(),
        blockers: slots,
        def,
        life: sess.g.seats[usize::from(def)].life,
        dead,
        elided: sess.elided - elided0,
        refs,
    }
}

fn divisions(trace: &str) -> Vec<gx_oracle::trace::DecisionRec> {
    trace
        .lines()
        .filter_map(|l| match parse_line(l) {
            Ok(Record::Decision(r)) if r.kind == kind::DIVISION => Some(r),
            _ => None,
        })
        .collect()
}

fn options_of(trace: &str, k: u32) -> Vec<u64> {
    let mut buf = [0u64; 64];
    for line in trace.lines() {
        if let Ok(Record::OptionsRaw { k: rk, raw, .. }) = parse_line(line)
            && rk == k
        {
            let n = gx_oracle::trace::parse_options_into(raw, &mut buf).expect("options");
            return buf[..n].to_vec();
        }
    }
    Vec::new()
}

/// CR 510.1c: 3 damage over 2 blockers, no trample: three points, both
/// blockers offered each time in ascending ref, purpose 0; the fixed policy
/// takes the first option each time, so the first blocker takes all 3 and the
/// engine's amount asks are answered from that share.
#[test]
fn three_over_two_blockers_poses_three_assigns() {
    let r = run(CARD_THREE, &[CARD_BEAR, CARD_BEAR], CanonKind::Fixed, None);
    let ds = divisions(&r.trace);
    assert_eq!(ds.len(), 3, "three points: {}", r.trace);
    for d in &ds {
        assert_eq!(d.purpose, 0);
        let opts = options_of(&r.trace, d.k);
        assert_eq!(opts.len(), 2, "both blockers: {opts:016x?}");
        assert!(opts.iter().all(|&c| unpack(c).act == act::ASSIGN));
        assert!(unpack(opts[0]).b < unpack(opts[1]).b, "ascending refs");
    }
    assert_eq!(r.dead, [true, false], "3 on the first, none on the second");
    assert_eq!(r.life, 40);
}

/// CR 702.19b: a trampler over one blocker: the first two points can only go
/// to the blocker (forced, elided), then the attacked player is offered next
/// to it; the fixed policy takes the first option (the seat sorts first).
#[test]
fn a_trampler_offers_the_player_only_after_lethal() {
    let r = run(CARD_STOMP, &[CARD_BEAR], CanonKind::Fixed, None);
    let ds = divisions(&r.trace);
    assert_eq!(ds.len(), 4, "points 3 to 6: {}", r.trace);
    assert_eq!(r.elided, 2, "points 1 and 2 are forced");
    for d in &ds {
        let opts = options_of(&r.trace, d.k);
        assert_eq!(opts.len(), 2, "the blocker and the player: {opts:016x?}");
        assert_eq!(u32::from(unpack(opts[0]).b), u32::from(r.def));
    }
    assert_eq!(r.life, 36, "4 trample over");
    assert_eq!(r.dead, [true]);
}

/// CR 702.19b over two blockers, random picks: the attacked player is offered
/// at a point only when both blockers already hold lethal (2 each), and is
/// offered at some point.
#[test]
fn the_player_is_offered_only_when_every_blocker_has_lethal() {
    let mut offered = 0;
    for _ in 0..1 {
        let r = run(CARD_HUGE, &[CARD_BEAR, CARD_BEAR], CanonKind::Random, None);
        let mut held = [0u32; 2];
        for d in divisions(&r.trace) {
            let opts = options_of(&r.trace, d.k);
            let seat = opts
                .iter()
                .any(|&c| u32::from(unpack(c).b) == u32::from(r.def));
            if seat {
                offered += 1;
                assert!(held.iter().all(|&h| h >= 2), "offered early at {held:?}");
            }
            let pick = unpack(d.action).b;
            if let Some(i) = r.refs.iter().position(|&x| x == pick) {
                held[i] += 1;
            }
        }
    }
    assert!(offered > 0, "the player is offered once both have lethal");
}

/// CR 510.1c: a blocker that left before damage is no recipient.
#[test]
fn a_blocker_that_left_is_not_offered() {
    let r = run(
        CARD_THREE,
        &[CARD_BEAR, CARD_BEAR, CARD_BEAR],
        CanonKind::Fixed,
        Some(1),
    );
    let ds = divisions(&r.trace);
    assert_eq!(ds.len(), 3, "{}", r.trace);
    for d in &ds {
        let mut got: Vec<u16> = options_of(&r.trace, d.k)
            .iter()
            .map(|&c| unpack(c).b)
            .collect();
        got.sort_unstable();
        let mut want = r.refs.clone();
        want.sort_unstable();
        assert_eq!(got, want, "the two live blockers");
    }
    assert_eq!(r.blockers.len(), 3);
}
