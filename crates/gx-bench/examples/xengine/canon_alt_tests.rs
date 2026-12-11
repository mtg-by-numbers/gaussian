//! Adapter tests for printed alternative-cost priority folding and silent
//! announce handling (CR 118.9, 601.2b, 702.74a, 702.109a; #3781).

use gx_bench::transition::n4::{Dv, St};
use gx_core::control::{DecisionKind, Outcome, Topic};
use gx_core::legal::operand::{Action, decode};
use gx_oracle::canon::{FLAG_KICKED, act, pack, unpack};
use gx_oracle::trace::{ExceptionClass, Record, parse_line, parse_options_into, parse_pay};
use gx_prog::casting::{Casting, flag, rider};
use gx_prog::format::FormatId;
use gx_prog::spell::{Ability, Spell};
use gx_state::event::EmitStore;
use gx_state::facts;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::zone::{self, status};
use gx_view::ce::part::{Face, Program};

use super::super::decisions::tests::{sync_tests::create_permanent, test_session};
use super::super::{CanonKind, CanonRunCfg, LsLog, PayLog, Script, play_canon, start_engine};
use crate::canon_state::{CountingRng, SeatDeck, snapshot_deal};
use crate::self_check::StandInBook;

const CARD_LAND: u16 = 1;
const CARD_SPELL: u16 = 2;
const CARD_FILLER: u16 = 99;

/// Wraps `StandInBook`, overriding card 2's printed cost and casting records.
struct AltBook {
    base: StandInBook,
    printed_generic: u8,
    castings: Vec<Casting>,
    alt_rider: u8,
}

fn alt_row(generic: u8) -> Casting {
    Casting {
        flags: flag::ALTERNATIVE,
        pips: [0, 0, 0, 0, 0, 0, 0, generic],
        ..Casting::NONE
    }
}

impl AltBook {
    fn new(printed_generic: u8, castings: Vec<Casting>, alt_rider: u8) -> Self {
        Self {
            base: StandInBook::new(),
            printed_generic,
            castings,
            alt_rider,
        }
    }
}

impl Program for AltBook {
    fn face(&self, card: u16, face: u8) -> Face {
        self.base.face(card, face)
    }

    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        let mut s = self.base.spell(card, face)?;
        if card == CARD_SPELL && face == 0 {
            s.cost = [0, 0, 0, 0, 0, 0, 0, self.printed_generic];
        }
        Some(s)
    }

    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        self.spell(routine, 0)
    }

    fn ability(&self, card: u16, face: u8, i: u8) -> Option<Ability<'_>> {
        self.base.ability(card, face, i)
    }

    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        self.base.ability_by_routine(routine)
    }

    fn has_casting(&self) -> bool {
        !self.castings.is_empty()
    }

    fn casting(&self, card: u16, face: u8) -> &[Casting] {
        if card == CARD_SPELL && face == 0 {
            &self.castings
        } else {
            &[]
        }
    }

    fn has_alt_riders(&self) -> bool {
        self.alt_rider != 0
    }

    fn alt_rider(&self, card: u16, face: u8) -> u8 {
        if card == CARD_SPELL && face == 0 {
            self.alt_rider
        } else {
            0
        }
    }
}

fn seats_of<'a>(s0: &'a [u16], other: &'a [u16], empty: &'a [u16]) -> [SeatDeck<'a>; 4] {
    let mk = |file_name, main: &'a [u16]| SeatDeck {
        file_name,
        main,
        commanders: empty,
        expanded: main,
    };
    [
        mk("s0.txt", s0),
        mk("s1.txt", other),
        mk("s2.txt", other),
        mk("s3.txt", other),
    ]
}

fn cfg_of<'a>(seats: &'a [SeatDeck<'a>], policy: CanonKind, max_turns: u32) -> CanonRunCfg<'a> {
    CanonRunCfg {
        game_idx: 0,
        seed: 42,
        policy,
        life: 40,
        format: FormatId::Commander as u8,
        record_trace: true,
        pay_trace: true,
        pay_follow: None,
        ls: None,
        lslog: false,
        verbose: true,
        max_turns,
        max_decisions: 2000,
        seats,
        facts: None,
    }
}

struct PriorityRun {
    opts: Vec<u64>,
    trace: String,
    stopped: bool,
    tapped: usize,
    alt_fact: u64,
    extra_chooses: usize,
    chosen: u64,
}

fn run_cast_priority(book: &AltBook, lands: usize, force_x: u16) -> PriorityRun {
    let (s0, other, empty) = (vec![CARD_SPELL; 20], vec![CARD_FILLER; 20], Vec::new());
    let seats = seats_of(&s0, &other, &empty);
    let cfg = cfg_of(&seats, CanonKind::Fixed, 10);
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    g.set_rng(&Xoshiro256::from_seed(cfg.seed));
    let mut rng = CountingRng::new(cfg.seed);
    let o = start_engine(&mut g, &mut d, &mut x, book, &mut rng, &cfg).expect("start_engine");
    let (sg, refs) = snapshot_deal(&mut g, 0, cfg.seed, &seats, 40).expect("snapshot");
    let mut sess = test_session(
        &mut g,
        &mut d,
        &mut x,
        book,
        CanonKind::Fixed,
        true,
        None,
        sg,
        refs,
    );
    sess.out.verbose = true;
    sess.kick.on = true;
    sess.pay = PayLog::new(true);

    let land_slots: Vec<u16> = (0..lands)
        .map(|k| create_permanent(&mut sess, CARD_LAND, 0, 300 + k as u32))
        .collect();
    sess.refs.sync_created(sess.g);

    let mut o = sess.keep_all_mulligans(o).expect("mulligans");
    let mut buf = [0u32; 1024];
    let prio = loop {
        let Outcome::Decision(dec) = o else {
            panic!("unexpected outcome: {o:?}")
        };
        let n = sess.list_codes(&dec, &mut buf);
        if dec.kind == DecisionKind::Priority
            && dec.seat == 0
            && buf[..n]
                .iter()
                .any(|&c| matches!(decode(c), Action::Cast { .. }))
        {
            break dec;
        }
        let pass = buf[..n]
            .iter()
            .position(|&c| matches!(decode(c), Action::Pass))
            .unwrap_or(0);
        o = sess.apply_native(&dec, pass as u16).expect("advance");
    };

    let n = sess.list_codes(&prio, &mut buf);
    let slot = buf[..n]
        .iter()
        .find_map(|&c| match decode(c) {
            Action::Cast { slot, .. } => Some(slot),
            _ => None,
        })
        .expect("castable slot");
    let chosen = pack(
        act::CAST,
        sess.refs.ref_of(sess.g, slot).expect("ref"),
        0,
        force_x,
        1,
    );
    let script =
        format!("D\t0\t0\t0\t0\t0000000000000000\t1\t0000000000000000\t0\t{chosen:016x}\n");
    sess.ls = LsLog::new(true, Script::parse(&script).expect("script"));

    let mut o = sess.handle_decision(prio).expect("handle priority");
    let mut extra_chooses = 0usize;
    for _ in 0..64 {
        let Outcome::Decision(dec) = o else { break };
        if sess.stopped || dec.kind == DecisionKind::Priority {
            break;
        }
        let before = sess.canon;
        o = sess.handle_decision(dec).expect("handle follow-up");
        if dec.topic != Topic::Mana && sess.canon > before {
            extra_chooses += (sess.canon - before) as usize;
        }
    }
    sess.pay_close();

    let mut obuf = [0u64; 64];
    let opts = sess
        .out
        .trace
        .lines()
        .find_map(|l| match parse_line(l) {
            Ok(Record::OptionsRaw { k: 0, raw, .. }) => {
                let n = parse_options_into(raw, &mut obuf).expect("parse opts");
                Some(obuf[..n].to_vec())
            }
            _ => None,
        })
        .unwrap_or_default();

    let r = EmitStore::regions(sess.g);
    let tapped = land_slots
        .iter()
        .filter(|&&sl| r.slots[usize::from(sl)].status & status::TAPPED != 0)
        .count();
    let alt_fact = zone::segment(r.order, r.zones, r.index, zone::stack(r.n))
        .first()
        .and_then(|&sl| r.facts.get(usize::from(sl)).copied())
        .map_or(0, |w| facts::get(w, facts::ALT));

    PriorityRun {
        opts,
        trace: sess.out.trace.clone(),
        stopped: sess.stopped,
        tapped,
        alt_fact,
        extra_chooses,
        chosen,
    }
}

fn cast_xs(opts: &[u64]) -> Vec<u16> {
    let mut xs: Vec<u16> = opts
        .iter()
        .copied()
        .filter(|&c| unpack(c).act == act::CAST && unpack(c).flags & FLAG_KICKED == 0)
        .map(|c| unpack(c).x)
        .collect();
    xs.sort_unstable();
    xs.dedup();
    xs
}

#[test]
fn only_alt_and_zero_alt_list_cast_x1_only() {
    let dash = AltBook::new(4, vec![alt_row(2)], rider::DASH);
    let r = run_cast_priority(&dash, 2, 1);
    assert!(!r.stopped, "dash must not stop: {}", r.trace);
    assert_eq!(
        (cast_xs(&r.opts), r.tapped, r.extra_chooses),
        (vec![1], 2, 0)
    );
    assert_ne!(r.alt_fact, 0);
    assert!(
        r.trace
            .lines()
            .any(|l| parse_pay(l).is_ok_and(|p| p.purpose == r.chosen))
    );

    let zero = AltBook::new(4, vec![alt_row(0)], 0);
    let z = run_cast_priority(&zero, 0, 1);
    assert!(!z.stopped, "zero alt must not stop: {}", z.trace);
    assert_eq!(cast_xs(&z.opts), vec![1]);
    assert_ne!(z.alt_fact, 0);
}

#[test]
fn both_costs_payable_lists_x0_and_x1_and_answers_alt_ask_unposed() {
    let book = AltBook::new(4, vec![alt_row(2)], rider::DASH);
    let p = run_cast_priority(&book, 4, 0);
    assert!(!p.stopped, "x=0 must not stop: {}", p.trace);
    assert_eq!(
        (cast_xs(&p.opts), p.tapped, p.extra_chooses, p.alt_fact),
        (vec![0, 1], 4, 0, 0)
    );

    let a = run_cast_priority(&book, 4, 1);
    assert!(!a.stopped, "x=1 must not stop: {}", a.trace);
    assert_eq!(
        (cast_xs(&a.opts), a.tapped, a.extra_chooses),
        (vec![0, 1], 2, 0)
    );
    assert_ne!(a.alt_fact, 0);
    assert!(
        a.trace
            .lines()
            .any(|l| parse_pay(l).is_ok_and(|m| m.purpose == a.chosen))
    );
}

#[test]
fn only_printed_kicker_and_random_game_encode_cleanly() {
    let dear = AltBook::new(2, vec![alt_row(4)], 0);
    let r = run_cast_priority(&dear, 2, 0);
    assert!(!r.stopped, "must not stop: {}", r.trace);
    assert_eq!((cast_xs(&r.opts), r.tapped, r.alt_fact), (vec![0], 2, 0));

    let kick = Casting {
        flags: flag::KICK,
        pips: [0, 0, 0, 0, 0, 0, 0, 1],
        ..Casting::NONE
    };
    let k = run_cast_priority(&AltBook::new(2, vec![alt_row(1), kick], 0), 3, 1);
    assert!(!k.stopped, "must not stop: {}", k.trace);
    assert_eq!(cast_xs(&k.opts), vec![0, 1]);
    assert!(!k.opts.iter().copied().any(|c| {
        unpack(c).act == act::CAST && unpack(c).flags & FLAG_KICKED != 0 && unpack(c).x != 0
    }));

    let dash = AltBook::new(4, vec![alt_row(2)], rider::DASH);
    let mut s0 = vec![CARD_LAND; 12];
    s0.extend(std::iter::repeat_n(CARD_SPELL, 8));
    let (other, empty) = (vec![CARD_FILLER; 20], Vec::new());
    let seats = seats_of(&s0, &other, &empty);
    let cfg = cfg_of(&seats, CanonKind::Random, 25);
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    let out = play_canon(&mut g, &mut d, &mut x, &dash, &cfg, None).expect("play");
    assert!(!out.trace_lines.lines().any(|l| matches!(
        parse_line(l),
        Ok(Record::Exception(e)) if e.class == ExceptionClass::Unencodable
    )));
}
