//! `XE-B1` (issue #3117): the block declaration is one pick list of
//! `BLOCK` (blocker, attacker) pairs plus `DONE`, as the engine lists it
//! (CR 509.1), never a per-blocker ask with a `NO_BLOCK` decline. A menace
//! attacker's pairs are listed like any other (CR 702.111b): the engine, not
//! the adapter, decides whether the declaration can close.
//!
//! The board is the stand-in book of `self_check.rs` plus one invented
//! 2/2 menace creature.

use gx_bench::transition::n4::{Dv, St};
use gx_core::control::{DecisionKind, Outcome};
use gx_oracle::canon::{act, kind, unpack};
use gx_prog::format::FormatId;
use gx_prog::spell::Spell;
use gx_state::event::EmitStore;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_view::ce::part::{Face, Program};
use gx_view::chars::kw;

use super::super::super::super::{CanonKind, CanonRunCfg, start_engine};
use super::super::test_session;
use super::{advance_to, create_permanent, decisions_of, options_of};
use crate::canon_state::{CountingRng, SeatDeck, snapshot_deal};
use crate::self_check::{StandInBook, standin_decks};

/// Invented 2/2 with menace; the stand-in deck's card 2 is a plain 2/2.
const CARD_MENACE: u16 = 27;
const CARD_PLAIN: u16 = 2;

struct MenaceBook(StandInBook);

impl Program for MenaceBook {
    fn face(&self, card: u16, face: u8) -> Face {
        if card != CARD_MENACE {
            return self.0.face(card, face);
        }
        Face {
            types: gx_compile::layout::types::CREATURE,
            power: 2,
            toughness: 2,
            keywords: kw::MENACE,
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

/// One menace attacker against defenders that each have exactly two plain
/// creatures (the attacker's seat has none). The fixed policy closes the
/// declaration at once: exactly one `BLOCK` decision is posed, whose options
/// are the pairs of several blockers and then `DONE`, with no `NO_BLOCK`.
#[test]
fn the_block_declaration_is_one_pick_list_of_pairs_and_done() {
    let book = MenaceBook(StandInBook::new());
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
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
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

    create_permanent(&mut sess, CARD_MENACE, first, 300);
    let mut at = 310;
    for seat in (0..4u8).filter(|&s| s != first) {
        create_permanent(&mut sess, CARD_PLAIN, seat, at);
        create_permanent(&mut sess, CARD_PLAIN, seat, at + 1);
        at += 2;
    }
    sess.refs.sync_created(sess.g);

    let dec = advance_to(&mut sess, o, |_, d| {
        d.kind == DecisionKind::DeclareAttackers
    });
    let o = sess.handle_attackers(dec).expect("handle attackers");
    let dec = advance_to(&mut sess, o, |_, d| d.kind == DecisionKind::DeclareBlockers);
    let before = decisions_of(&sess.out.trace, kind::BLOCK).len();
    let out = sess.handle_blockers(dec).expect("handle blockers");

    assert!(
        !sess.stopped,
        "the walk stopped, trace:\n{}",
        sess.out.trace
    );
    assert!(
        !matches!(out, Outcome::Decision(nd) if nd.kind == DecisionKind::DeclareBlockers),
        "the declaration must end"
    );
    let all = decisions_of(&sess.out.trace, kind::BLOCK);
    let posed = &all[before..];
    assert_eq!(posed.len(), 1, "one pick list, closed by DONE: {posed:?}");
    let opts = options_of(&sess.out.trace, posed[0].0);
    let mut blockers = Vec::new();
    for &o in &opts[..opts.len() - 1] {
        let u = unpack(o);
        assert_eq!(
            u.act,
            act::BLOCK,
            "a pair, not a per-blocker decline: {o:016x}"
        );
        if !blockers.contains(&u.a) {
            blockers.push(u.a);
        }
    }
    assert!(
        blockers.len() >= 2,
        "pairs of several blockers share the list"
    );
    assert_eq!(
        unpack(opts[opts.len() - 1]).act,
        act::DONE,
        "the list ends with DONE"
    );
    assert_eq!(
        unpack(posed[0].1).act,
        act::DONE,
        "the fixed policy closes the list"
    );
}
