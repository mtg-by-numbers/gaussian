//! A replacement entry whose affected or source filter names a compiled filter
//! row of its card (`gx_view::repl_index::program`; CR 614.1, 615.1), and the
//! player-only relations beside it. Hand-written definitions: the rows come from
//! `gx_compile::replace::ProgFilters`, the program serves them
//! (`Program::repl_filter`), and phase 1 runs one `DamageDealt` over them.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::types;
use gx_compile::replace::{self as c, ProgFilters};
use gx_core::replace::{self, Phase1, Rows, result};
use gx_ir::filter::{CardType, Filter, Relation};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;
use gx_view::repl_index::{self, ReplDef, program};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

/// The compiled codes are the view's (the bench holds the same asserts).
const _: () = {
    assert!(c::filter::PROGRAM == program::PROGRAM);
    assert!(c::filter::PLAYER_BIT == program::PLAYER_BIT);
    assert!(c::filter::PLAYER_YOU == program::PLAYER_YOU);
    assert!(c::filter::PLAYER_OPPONENT == program::PLAYER_OPPONENT);
    assert!(c::filter::PLAYER_ANY == program::PLAYER_ANY);
    assert!(gx_compile::replace::turn::PLAYER_YOU_ACTIVE == program::PLAYER_YOU_ACTIVE);
    assert!(gx_compile::replace::turn::SELF_ACTIVE == program::SELF_ACTIVE);
    assert!(gx_compile::replace::turn::COND_BASE == program::COND_BASE);
};

const SRC_ARTIFACT: u16 = 1;
const OBJ_YOURS: u16 = 2;
const PLAYER_YOURS: u16 = 3;
const PLAYER_THEIRS: u16 = 4;
const PLAYER_ALL: u16 = 5;
const NO_ROW: u16 = 6;
const UNIT: u16 = 7;
const PLATED_UNIT: u16 = 41;

/// A prevention row of all damage (CR 615.1a) over the two filter codes.
fn prevent(affected: u16, source: u16) -> Vec<ReplDef> {
    vec![ReplDef {
        kind: K::DamageDealt,
        zq: 0,
        qualifier: repl_index::qual::ANY,
        class: repl_index::class::OTHER,
        flags: repl_index::flags::PREVENTION,
        routine: repl_index::routine::code(repl_index::routine::PREVENT, repl_index::routine::ALL),
        affected,
        source,
    }]
}

struct Prog {
    rows: Vec<gx_prog::filter::Filter>,
    defs: [(u16, Vec<ReplDef>); 6],
}

impl Prog {
    fn new() -> Self {
        let st = Subtypes::default();
        let mut rows = Vec::new();
        let mut pf = ProgFilters::new(&st, &mut rows);
        let artifact = pf.code(&Filter::Type(CardType::Artifact)).expect("row");
        let yours = Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::You),
        ]);
        let yours = pf.code(&yours).expect("row");
        assert_eq!((artifact, yours), (program::PROGRAM, program::PROGRAM | 1));
        Self {
            rows,
            defs: [
                (SRC_ARTIFACT, prevent(repl_index::filter::ANY, artifact)),
                (OBJ_YOURS, prevent(yours, repl_index::filter::ANY)),
                (PLAYER_YOURS, prevent(program::PLAYER_YOU, 0)),
                (PLAYER_THEIRS, prevent(program::PLAYER_OPPONENT, 0)),
                (PLAYER_ALL, prevent(program::PLAYER_ANY, 0)),
                (NO_ROW, prevent(program::PROGRAM | 9, 0)),
            ],
        }
    }
}

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: if card == PLATED_UNIT {
                types::ARTIFACT | types::CREATURE
            } else {
                types::CREATURE
            },
            power: 2,
            toughness: 3,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn has_repl_defs(&self) -> bool {
        true
    }
    fn repl_defs(&self, card: u16, _: u8) -> &[ReplDef] {
        self.defs
            .iter()
            .find(|d| d.0 == card)
            .map_or(&[], |d| d.1.as_slice())
    }
    fn repl_filter(&self, _: u16, _: u8, k: u16) -> Option<&gx_prog::filter::Filter> {
        self.rows.get(usize::from(k))
    }
}

struct World {
    prog: Prog,
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    next_slot: u32,
}

impl World {
    fn new() -> Self {
        Self {
            prog: Prog::new(),
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            next_slot: 0,
        }
    }

    /// `card` on the battlefield under `seat`.
    fn create(&mut self, seat: u8, card: u16) -> ObjRef {
        let slot = self.next_slot;
        self.next_slot += 1;
        let to = pack_dest(zone::battlefield(4), Pos::Bottom);
        let b = u32::from(card) | u32::from(seat) << 24;
        let ev = Event::zone_move(0, slot, to, Cause::Create).with_b(b);
        let r = emit::<J, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).expect("emit");
        self.g.slots[usize::from(r.slot)].set_controller(seat);
        r
    }

    /// The amount of one noncombat damage event from `src` to `to` (an object
    /// or a seat number) that phase 1 leaves; `None` when prevented.
    fn deal(&mut self, src: ObjRef, to: u32) -> Option<u32> {
        let mut repl_ev = [Event::ZERO; replace::MAX_ROWS];
        let mut repl_app = [repl_index::EMPTY; replace::MAX_ROWS];
        let mut rows = Rows {
            ev: &mut repl_ev,
            applied: &mut repl_app,
            n: 0,
            result: 0,
        };
        let ev = Event::new(K::DamageDealt, 0)
            .with_a(src.to_u32())
            .with_b(to)
            .with_c(3);
        rows.push(ev).expect("push");
        let mut pcx = PullCx::new(&self.prog, &mut *self.x);
        let out = replace::phase1(&mut *self.g, &mut *self.d, &mut pcx, &mut rows, 0, None)
            .expect("phase1");
        assert!(matches!(out, Phase1::Done), "one replacement asks nothing");
        let prevented = rows.result & result::PREVENTED != 0;
        assert_eq!(prevented, rows.n == 0);
        (rows.n > 0).then(|| rows.ev[0].c())
    }
}

/// CR 615.1: a source filter naming a program row prevents the damage of the
/// sources that pass it and no other.
#[test]
fn a_program_source_row_prevents_only_the_sources_it_passes() {
    let mut w = World::new();
    w.create(0, SRC_ARTIFACT);
    let victim = w.create(1, UNIT);
    let art = w.create(1, PLATED_UNIT);
    let plain = w.create(1, UNIT);
    assert_eq!(w.deal(art, victim.to_u32()), None);
    assert_eq!(w.deal(plain, victim.to_u32()), Some(3));
    assert_eq!(w.deal(art, 0), None, "to a player too");
}

/// CR 615.1, 109.5: an affected filter naming a program row reads the entry's
/// controller as "you"; an object it fails, and a player, are not covered.
#[test]
fn a_program_affected_row_covers_the_objects_it_passes() {
    let mut w = World::new();
    w.create(0, OBJ_YOURS);
    let (mine, theirs) = (w.create(0, UNIT), w.create(1, UNIT));
    let hit = w.create(1, UNIT);
    assert_eq!(w.deal(hit, mine.to_u32()), None);
    assert_eq!(w.deal(hit, theirs.to_u32()), Some(3));
    assert_eq!(w.deal(hit, 0), Some(3), "an object row passes no player");
}

/// CR 615.1, 120.3: the player-only codes pass a seat and no object.
#[test]
fn the_player_only_codes_pass_players_and_no_object() {
    for (card, hit) in [
        (PLAYER_YOURS, [true, false]),
        (PLAYER_THEIRS, [false, true]),
        (PLAYER_ALL, [true, true]),
    ] {
        let mut w = World::new();
        w.create(0, card);
        let (obj, src) = (w.create(0, UNIT), w.create(1, UNIT));
        for (seat, prevented) in hit.iter().enumerate() {
            let left = w.deal(src, seat as u32);
            assert_eq!(left.is_none(), *prevented, "card {card} seat {seat}");
        }
        assert_eq!(w.deal(src, obj.to_u32()), Some(3), "card {card}: no object");
    }
}

/// A program code whose row the program does not serve passes nothing.
#[test]
fn a_program_code_without_a_row_passes_nothing() {
    let mut w = World::new();
    w.create(0, NO_ROW);
    let (a, b) = (w.create(0, UNIT), w.create(1, UNIT));
    assert_eq!(w.deal(a, b.to_u32()), Some(3));
    assert_eq!(w.deal(a, 1), Some(3));
}
