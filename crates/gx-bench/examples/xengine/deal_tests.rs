//! Unit tests for `xengine`'s `--deal ordered` flag and ordered dealing path.

use gx_bench::transition::n4::{Dv, St};
use gx_compile::layout::types;
use gx_oracle::canon::StartGame;
use gx_policy::ViewMode;
use gx_prog::format::FormatId;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Spell, Timing};
use gx_state::event::EmitStore;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::zone;
use gx_view::ce::part::{Face, Program};

use crate::canon_adapter::{CanonKind, CanonRunCfg, play_canon, play_canon_with};
use crate::canon_state::{CountingRng, SeatDeck};
use crate::deal::{DealMode, start_canon_game};
use crate::native::{NativeRunCfg, play_native_game, play_native_game_with};
use crate::parse;
use crate::self_check::StandInBook;

/// `StandInBook` (1=land, 2=2/2 creature, 3=3/3 commander, 4=burn sorcery) plus
/// card 5: a 0-mana sorcery that shuffles its controller's library.
struct ShuffleBook {
    base: StandInBook,
    shuf_ops: Vec<Op>,
}

impl ShuffleBook {
    fn new() -> Self {
        let mut shuf_ops = vec![Op::ZERO; 4];
        let n = gx_prog::op::assemble("SHUFFLE ctx.controller\nRET", &mut shuf_ops)
            .expect("assemble shuffle");
        shuf_ops.truncate(n);
        Self {
            base: StandInBook::new(),
            shuf_ops,
        }
    }
}

impl Program for ShuffleBook {
    fn face(&self, card: u16, face: u8) -> Face {
        if card == 5 {
            Face {
                types: types::SORCERY,
                colours: 1,
                name: 5,
                ..Face::default()
            }
        } else {
            self.base.face(card, face)
        }
    }

    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        if card == 5 {
            Some(Spell {
                cost: [0; 8],
                timing: Timing::Sorcery,
                ops: &self.shuf_ops,
                routine: 5,
                ..Spell::EMPTY
            })
        } else {
            self.base.spell(card, face)
        }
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

    fn identity(&self, card: u16) -> u8 {
        self.base.identity(card)
    }
}

fn zone_cards(g: &mut St, z: u8) -> Vec<u16> {
    let r = EmitStore::regions(g);
    zone::segment(r.order, r.zones, r.index, z)
        .iter()
        .map(|&slot| r.slots[usize::from(slot)].card)
        .collect()
}

fn canon_cfg<'a>(
    seed: u64,
    life: i32,
    format: FormatId,
    seats: &'a [SeatDeck<'a>],
) -> CanonRunCfg<'a> {
    CanonRunCfg {
        game_idx: 0,
        seed,
        policy: CanonKind::Fixed,
        life,
        format: format as u8,
        record_trace: true,
        verbose: false,
        pay_trace: false,
        pay_follow: None,
        ls: None,
        lslog: false,
        max_turns: 12,
        max_decisions: crate::MAX_DECISIONS,
        seats,
        facts: None,
    }
}

#[test]
fn parse_deal_flag() {
    let p = |xs: &[&str]| parse(&xs.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
    assert_eq!(p(&[]).expect("default").deal, DealMode::Shuffle);
    assert_eq!(
        p(&["--deal", "shuffle"]).expect("shuffle").deal,
        DealMode::Shuffle
    );
    assert_eq!(
        p(&["--deal=shuffle"]).expect("=shuffle").deal,
        DealMode::Shuffle
    );
    assert_eq!(
        p(&["--deal", "ordered"]).expect("ordered").deal,
        DealMode::Ordered
    );
    assert_eq!(
        p(&["--deal=ordered"]).expect("=ordered").deal,
        DealMode::Ordered
    );
    for bad in [
        &["--deal"][..],
        &["--deal", "bogus"],
        &["--deal=random"],
        &["--start", "start.jsonl"],
    ] {
        assert!(p(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn ordered_deal_matches_deck_order_and_is_byte_equal() {
    let book = ShuffleBook::new();
    let d0: Vec<u16> = vec![1, 2, 4, 1, 2, 1, 4, 2, 2, 1, 4, 1, 2, 1, 4, 2, 1, 2, 1, 4];
    let d1: Vec<u16> = vec![4, 2, 1, 2, 1, 4, 1, 1, 2, 4, 2, 1, 1, 2, 4, 1, 2, 2, 1, 4];
    let seats = [
        SeatDeck {
            file_name: "a.txt",
            main: &d0,
            commanders: &[],
            expanded: &d0,
        },
        SeatDeck {
            file_name: "b.txt",
            main: &d1,
            commanders: &[],
            expanded: &d1,
        },
    ];
    let cfg = canon_cfg(42, 20, FormatId::Legacy, &seats);
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );

    g.set_rng(&Xoshiro256::from_seed(cfg.seed));
    let mut rng = CountingRng::new(cfg.seed);
    start_canon_game(
        (&mut g, &mut d, &mut x),
        &book,
        &mut rng,
        &cfg,
        DealMode::Ordered,
    )
    .expect("start ordered");
    assert_eq!(zone_cards(&mut g, zone::hand(0)), d0[..7]);
    assert_eq!(zone_cards(&mut g, zone::library(0)), d0[7..]);
    assert_eq!(zone_cards(&mut g, zone::hand(1)), d1[..7]);
    assert_eq!(zone_cards(&mut g, zone::library(1)), d1[7..]);

    let r1 = play_canon_with(&mut g, &mut d, &mut x, &book, &cfg, DealMode::Ordered, None)
        .expect("ordered run 1");
    let r2 = play_canon_with(&mut g, &mut d, &mut x, &book, &cfg, DealMode::Ordered, None)
        .expect("ordered run 2");
    assert_eq!(r1.start_line, r2.start_line);
    assert_eq!(r1.trace_lines, r2.trace_lines);
    assert_eq!(r1.rolling, r2.rolling);
    assert!(r1.canon > 0);

    let sg = StartGame::parse(&r1.start_line).expect("parse start_line");
    let want_hand: Vec<u16> = (0..7).collect();
    let want_lib: Vec<u16> = (7..d0.len() as u16).collect();
    for s in 0..2 {
        assert_eq!(sg.seats()[s].hand(), want_hand.as_slice());
        assert_eq!(sg.seats()[s].library(), want_lib.as_slice());
    }

    let def1 = play_canon(&mut g, &mut d, &mut x, &book, &cfg, None).expect("default run");
    let def2 = play_canon_with(&mut g, &mut d, &mut x, &book, &cfg, DealMode::Shuffle, None)
        .expect("explicit shuffle run");
    assert_eq!(def1.start_line, def2.start_line);
    assert_eq!(def1.trace_lines, def2.trace_lines);
    assert_eq!(def1.rolling, def2.rolling);
    assert_ne!(def1.start_line, r1.start_line);
    assert_eq!(
        sg.first,
        StartGame::parse(&def1.start_line).expect("def").first
    );
}

#[test]
fn ordered_deal_commander_native_and_post_deal_shuffle() {
    let book = ShuffleBook::new();
    let cmd = vec![3u16];
    let main: Vec<u16> = vec![1, 2, 4, 1, 2, 1, 4, 2, 2, 1, 4, 1, 2, 1, 4, 2, 1, 2, 1, 4];
    let expanded: Vec<u16> = cmd.iter().chain(&main).copied().collect();
    let seats: Vec<SeatDeck<'_>> = ["s0.txt", "s1.txt", "s2.txt", "s3.txt"]
        .iter()
        .map(|&name| SeatDeck {
            file_name: name,
            main: &main,
            commanders: &cmd,
            expanded: &expanded,
        })
        .collect();
    let cfg = canon_cfg(7, 40, FormatId::Commander, &seats);
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    let r = play_canon_with(&mut g, &mut d, &mut x, &book, &cfg, DealMode::Ordered, None)
        .expect("commander ordered");
    let sg = StartGame::parse(&r.start_line).expect("parse commander start");
    let want_hand: Vec<u16> = (1..8).collect();
    let want_lib: Vec<u16> = (8..expanded.len() as u16).collect();
    for s in 0..4 {
        assert_eq!(sg.seats()[s].commanders(), &[0]);
        assert_eq!(sg.seats()[s].hand(), want_hand.as_slice());
        assert_eq!(sg.seats()[s].library(), want_lib.as_slice());
    }

    let ncfg = NativeRunCfg {
        game_idx: 0,
        seed: 7,
        life: 40,
        format: FormatId::Commander as u8,
        policy_name: "fixed",
        view: ViewMode::Masked,
        seats: &seats,
    };
    let nr = play_native_game_with(
        &mut g,
        &mut d,
        &mut x,
        &book,
        &ncfg,
        DealMode::Ordered,
        None,
    )
    .expect("native ordered");
    let nsg = StartGame::parse(&nr.start_line).expect("parse native start");
    for s in 0..4 {
        assert_eq!(nsg.seats()[s].commanders(), &[0]);
        assert_eq!(nsg.seats()[s].hand(), want_hand.as_slice());
        assert_eq!(nsg.seats()[s].library(), want_lib.as_slice());
    }
    let ndef1 = play_native_game(&mut g, &mut d, &mut x, &book, &ncfg, None).expect("native def");
    let ndef2 = play_native_game_with(
        &mut g,
        &mut d,
        &mut x,
        &book,
        &ncfg,
        DealMode::Shuffle,
        None,
    )
    .expect("native shuffle");
    assert_eq!(ndef1.start_line, ndef2.start_line);

    // Post-deal shuffle (card 5 in opening hand) still travels as an R record.
    let sdeck: Vec<u16> = vec![5, 1, 2, 1, 4, 2, 1, 2, 4, 1, 2, 1, 4, 2, 1, 2, 4, 1, 2, 1];
    let sseats = [
        SeatDeck {
            file_name: "a.txt",
            main: &sdeck,
            commanders: &[],
            expanded: &sdeck,
        },
        SeatDeck {
            file_name: "b.txt",
            main: &sdeck,
            commanders: &[],
            expanded: &sdeck,
        },
    ];
    let scfg = canon_cfg(19, 20, FormatId::Legacy, &sseats);
    let sr1 = play_canon_with(
        &mut g,
        &mut d,
        &mut x,
        &book,
        &scfg,
        DealMode::Ordered,
        None,
    )
    .expect("post-deal shuffle 1");
    let sr2 = play_canon_with(
        &mut g,
        &mut d,
        &mut x,
        &book,
        &scfg,
        DealMode::Ordered,
        None,
    )
    .expect("post-deal shuffle 2");
    assert_eq!(sr1.start_line, sr2.start_line);
    assert_eq!(sr1.trace_lines, sr2.trace_lines);
    assert!(sr1.trace_lines.lines().any(|l| l.starts_with("R\t")));
    assert!(
        !sr1.trace_lines
            .lines()
            .any(|l| l.starts_with("X\t") && l.contains("\tchance\t"))
    );
}
