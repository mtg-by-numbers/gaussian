//! The CR 616.1 replacement order as the contract's `REPLACE` decision
//! (`canon_replace.rs`): two draw replacements of two sources on one seat.

use gx_bench::transition::n4::{Dv, St};
use gx_compile::layout::types;
use gx_oracle::canon::{act, kind, owner_flag, unpack};
use gx_oracle::trace::{ExceptionClass, Record, parse_line, parse_options_into};
use gx_prog::format::FormatId;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Timing};
use gx_state::scratch::n4::Scratch;
use gx_view::ce::part::{Face, Program};
use gx_view::repl_index::stub as repl_stub;

use super::super::{CanonKind, CanonRunCfg, play_canon};
use crate::canon_state::SeatDeck;

/// Free sorcery-speed artifacts: the two draw stubs, and a filler.
struct DrawBook {
    ret: Vec<Op>,
}

impl Program for DrawBook {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: types::ARTIFACT,
            name: u32::from(card),
            ..Face::default()
        }
    }

    fn spell(&self, card: u16, _face: u8) -> Option<Spell<'_>> {
        matches!(card, repl_stub::DRAW_TWO | repl_stub::DRAW_TO_LIFE).then_some(Spell {
            timing: Timing::Sorcery,
            ops: &self.ret,
            routine: card,
            ..Spell::EMPTY
        })
    }

    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        self.spell(routine, 0)
    }
}

/// Seat 0 casts "draw two instead" and "gain 1 life instead" (CR 614.1a, 616.1):
/// its next draw poses `REPLACE`, one option per effect in ascending source
/// ref, the drawing seat in `b`, purpose 0, and no replacement choice stops the
/// game.
#[test]
fn two_draw_replacements_pose_replace_by_source() {
    let mut ret = vec![Op::ZERO; 8];
    let n = gx_prog::op::assemble("RET", &mut ret).expect("assemble");
    ret.truncate(n);
    let book = DrawBook { ret };
    let s0: Vec<u16> = (0..20)
        .map(|i| [repl_stub::DRAW_TWO, repl_stub::DRAW_TO_LIFE][i % 2])
        .collect();
    let other = [15u16; 20];
    let seat = |file_name, main| SeatDeck {
        file_name,
        main,
        commanders: &[],
        expanded: main,
    };
    let seats = [
        seat("s0.txt", &s0[..]),
        seat("s1.txt", &other[..]),
        seat("s2.txt", &other[..]),
        seat("s3.txt", &other[..]),
    ];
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
        max_turns: 9,
        max_decisions: 600,
        seats: &seats,
        facts: None,
    };
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    let out = play_canon(&mut g, &mut d, &mut x, &book, &cfg, None).expect("play");
    let mut orders = Vec::new();
    let mut last = None;
    for l in out.trace_lines.lines() {
        match parse_line(l) {
            Ok(Record::Exception(e)) => assert!(
                e.class != ExceptionClass::Unencodable,
                "no unencodable stop expected: {l}"
            ),
            Ok(Record::Decision(r)) => last = Some(r),
            Ok(Record::OptionsRaw { k, raw, .. }) => {
                if let Some(r) = last.take().filter(|r| r.k == k && r.kind == kind::REPLACE) {
                    let mut buf = [0u64; 64];
                    let n = parse_options_into(raw, &mut buf).expect("options");
                    orders.push((r, buf[..n].to_vec()));
                }
            }
            _ => {}
        }
    }
    assert!(
        !orders.is_empty(),
        "expected a REPLACE decision:\n{}",
        out.trace_lines
    );
    for (r, opts) in orders {
        assert_eq!(r.purpose, 0, "a replacement order has purpose 0");
        assert!(opts.len() >= 2, "a posed order has two effects or more");
        let mut prev = None;
        for &o in &opts {
            let u = unpack(o);
            assert_eq!(u.act, act::REPLACE);
            assert_eq!(u.b, 0, "the draw affects seat 0, who orders it");
            assert_eq!(u.flags, owner_flag(Some(0)), "seat 0 owns each source");
            assert!(
                prev.is_none_or(|p| u.a > p),
                "one option per source, ascending"
            );
            prev = Some(u.a);
        }
    }
}
