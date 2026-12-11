//! Adapter tests for priority special actions (CR 116.2b turn face up,
//! CR 116.2k plot, CR 116.2h foretell; #3880).

use gx_bench::transition::n4::{Dv, St};
use gx_compile::layout::types;
use gx_oracle::canon::{act, flag_owner, is_dealt_ref, kind, special, unpack};
use gx_oracle::trace::{ExceptionClass, Record, parse_line, parse_options_into, parse_pay};
use gx_prog::format::FormatId;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Pips, Spell, Timing};
use gx_state::event::mana;
use gx_state::scratch::n4::Scratch;
use gx_view::ce::part::{Face, Program};

use super::super::{CanonKind, CanonRunCfg, play_canon};
use crate::canon_state::SeatDeck;

const CARD_LAND: u16 = 1;
const CARD_MORPH: u16 = 11;
const CARD_PLOT: u16 = 12;
const CARD_FORETELL: u16 = 13;
const CARD_FILLER: u16 = 14;
const RT_MANA: u16 = 0x5400;

struct SpecialBook {
    ret_ops: Vec<Op>,
    mana_ops: Vec<Op>,
    mana_consts: Vec<u32>,
}

fn asm(src: &str) -> Vec<Op> {
    let mut ops = vec![Op::ZERO; 4];
    let n = gx_prog::op::assemble(src, &mut ops).expect("assemble");
    ops.truncate(n);
    ops
}

impl SpecialBook {
    fn new() -> Self {
        Self {
            ret_ops: asm("RET"),
            mana_ops: asm("ADD_MANA ctx.controller, k0\nRET"),
            mana_consts: vec![mana::word(mana::key(0, 0, mana::GENERIC), 1)],
        }
    }
}

impl Program for SpecialBook {
    fn face(&self, card: u16, _face: u8) -> Face {
        let name = u32::from(card);
        match card {
            CARD_LAND => Face {
                types: types::LAND,
                name,
                ..Face::default()
            },
            CARD_MORPH => Face {
                types: types::CREATURE,
                power: 2,
                toughness: 2,
                mana_value: 9,
                name,
                ..Face::default()
            },
            CARD_PLOT | CARD_FORETELL => Face {
                types: types::SORCERY,
                mana_value: 9,
                name,
                ..Face::default()
            },
            _ => Face {
                types: types::ARTIFACT,
                mana_value: 9,
                name,
                ..Face::default()
            },
        }
    }

    fn spell(&self, card: u16, _face: u8) -> Option<Spell<'_>> {
        match card {
            CARD_MORPH | CARD_PLOT | CARD_FORETELL => Some(Spell {
                cost: [0, 0, 0, 0, 0, 0, 0, 9],
                timing: Timing::Sorcery,
                ops: &self.ret_ops,
                routine: card,
                ..Spell::EMPTY
            }),
            _ => None,
        }
    }

    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        self.spell(routine, 0)
    }

    fn ability(&self, card: u16, _face: u8, i: u8) -> Option<Ability<'_>> {
        (card == CARD_LAND && i == 0).then_some(Ability {
            tap: true,
            mana: true,
            effect: Spell {
                ops: &self.mana_ops,
                consts: &self.mana_consts,
                routine: RT_MANA,
                ..Spell::EMPTY
            },
            ..Ability::default()
        })
    }

    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        (routine == RT_MANA)
            .then(|| self.ability(CARD_LAND, 0, 0))
            .flatten()
    }

    fn has_faces(&self) -> bool {
        true
    }

    fn has_face_down_cast(&self, card: u16) -> bool {
        card == CARD_MORPH
    }

    fn morph_cost(&self, card: u16) -> Option<Pips> {
        (card == CARD_MORPH).then_some([0, 0, 0, 0, 0, 0, 0, 1])
    }

    fn has_plot(&self) -> bool {
        true
    }

    fn plot_cost(&self, card: u16) -> Option<Pips> {
        (card == CARD_PLOT).then_some([0, 0, 0, 0, 0, 0, 0, 1])
    }

    fn has_foretell(&self) -> bool {
        true
    }

    fn foretell_cost(&self, card: u16) -> Option<Pips> {
        (card == CARD_FORETELL).then_some([0, 0, 0, 0, 0, 0, 0, 1])
    }
}

fn run_game(s0_main: &[u16], policy: CanonKind, max_turns: u32, pay_trace: bool) -> String {
    let book = SpecialBook::new();
    let other_main = vec![CARD_FILLER; 20];
    let empty_cmd: Vec<u16> = Vec::new();
    let seats = [
        SeatDeck {
            file_name: "s0.txt",
            main: s0_main,
            commanders: &empty_cmd,
            expanded: s0_main,
        },
        SeatDeck {
            file_name: "s1.txt",
            main: &other_main,
            commanders: &empty_cmd,
            expanded: &other_main,
        },
        SeatDeck {
            file_name: "s2.txt",
            main: &other_main,
            commanders: &empty_cmd,
            expanded: &other_main,
        },
        SeatDeck {
            file_name: "s3.txt",
            main: &other_main,
            commanders: &empty_cmd,
            expanded: &other_main,
        },
    ];
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let cfg = CanonRunCfg {
        game_idx: 0,
        seed: 42,
        policy,
        life: 40,
        format: FormatId::Commander as u8,
        record_trace: true,
        pay_trace,
        pay_follow: None,
        ls: None,
        lslog: false,
        verbose: true,
        max_turns,
        max_decisions: 1000,
        seats: &seats,
        facts: None,
    };
    let out = play_canon(&mut g, &mut d, &mut x, &book, &cfg, None).expect("play");
    out.trace_lines
}

fn unencodable_lines(trace: &str) -> Vec<&str> {
    trace
        .lines()
        .filter(|l| {
            matches!(
                parse_line(l),
                Ok(Record::Exception(e)) if e.class == ExceptionClass::Unencodable
            )
        })
        .collect()
}

fn special_options(trace: &str, want_ord: u16) -> Vec<u64> {
    let mut out = Vec::new();
    let mut in_priority = false;
    for line in trace.lines() {
        match parse_line(line) {
            Ok(Record::Decision(rec)) => in_priority = rec.kind == kind::PRIORITY,
            Ok(Record::OptionsRaw { raw, .. }) if in_priority => {
                let mut buf = [0u64; 64];
                let n = parse_options_into(raw, &mut buf).expect("parse opts");
                for &code in &buf[..n] {
                    let u = unpack(code);
                    if u.act == act::SPECIAL && u.x == want_ord {
                        assert_eq!(u.b, 0, "SPECIAL leaves b zero");
                        assert!(is_dealt_ref(u.a), "SPECIAL names the object ref");
                        assert_eq!(flag_owner(u.flags), Some(0), "SPECIAL carries owner");
                        out.push(code);
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn chosen_special_with_pay_purpose(trace: &str, want_ord: u16) -> bool {
    let mut chosen = Vec::new();
    let mut pay_purposes = Vec::new();
    for line in trace.lines() {
        if let Ok(Record::Decision(rec)) = parse_line(line)
            && rec.kind == kind::PRIORITY
            && unpack(rec.action).act == act::SPECIAL
            && unpack(rec.action).x == want_ord
        {
            chosen.push(rec.action);
        } else if let Ok(pay) = parse_pay(line) {
            pay_purposes.push(pay.purpose);
        }
    }
    !chosen.is_empty() && chosen.iter().all(|c| pay_purposes.contains(c))
}

#[test]
fn priority_turn_face_up_encodes_instead_of_stopping_unencodable() {
    let mut deck = vec![CARD_LAND; 14];
    deck.extend(std::iter::repeat_n(CARD_MORPH, 6));
    let trace = run_game(&deck, CanonKind::Fixed, 20, false);
    let bad = unencodable_lines(&trace);
    assert!(
        bad.is_empty(),
        "turn face up must encode, not stop unencodable: {bad:?}"
    );
    assert!(
        !special_options(&trace, special::TURN_UP).is_empty(),
        "expected a PRIORITY decision listing SPECIAL TURN_UP"
    );

    let rand_trace = run_game(&deck, CanonKind::Random, 40, true);
    assert!(
        unencodable_lines(&rand_trace).is_empty(),
        "random turn face up must not stop unencodable"
    );
    assert!(
        chosen_special_with_pay_purpose(&rand_trace, special::TURN_UP),
        "expected a chosen SPECIAL TURN_UP to pay with its own M purpose"
    );
}

#[test]
fn priority_plot_encodes_instead_of_stopping_unencodable() {
    let mut deck = vec![CARD_LAND; 10];
    deck.extend(std::iter::repeat_n(CARD_PLOT, 10));
    let trace = run_game(&deck, CanonKind::Fixed, 4, false);
    let bad = unencodable_lines(&trace);
    assert!(
        bad.is_empty(),
        "plot must encode, not stop unencodable: {bad:?}"
    );
    assert!(
        !special_options(&trace, special::PLOT).is_empty(),
        "expected a PRIORITY decision listing SPECIAL PLOT"
    );

    let rand_trace = run_game(&deck, CanonKind::Random, 20, true);
    assert!(
        unencodable_lines(&rand_trace).is_empty(),
        "random plot must not stop unencodable"
    );
    assert!(
        chosen_special_with_pay_purpose(&rand_trace, special::PLOT),
        "expected a chosen SPECIAL PLOT to pay with its own M purpose"
    );
}

#[test]
fn priority_foretell_encodes_instead_of_stopping_unencodable() {
    let mut deck = vec![CARD_LAND; 10];
    deck.extend(std::iter::repeat_n(CARD_FORETELL, 10));
    let trace = run_game(&deck, CanonKind::Fixed, 8, false);
    let bad = unencodable_lines(&trace);
    assert!(
        bad.is_empty(),
        "foretell must encode, not stop unencodable: {bad:?}"
    );
    assert!(
        !special_options(&trace, special::FORETELL).is_empty(),
        "expected a PRIORITY decision listing SPECIAL FORETELL"
    );

    let rand_trace = run_game(&deck, CanonKind::Random, 24, true);
    assert!(
        unencodable_lines(&rand_trace).is_empty(),
        "random foretell must not stop unencodable"
    );
    assert!(
        chosen_special_with_pay_purpose(&rand_trace, special::FORETELL),
        "expected a chosen SPECIAL FORETELL to pay with its own M purpose"
    );
}
