//! CR 113.10, 613.1f, 305.6, 122.1b: a static ability whose scope is "creatures with no
//! abilities" follows a granted ability or keyword, a loss of all abilities and a basic land
//! type, each as it comes and goes, and agrees with a view built anew.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT, LAND};
use gx_prog::filter::{self as pf, Atom, Clause, atom, cmp};
use gx_prog::op::{Opcode, d02_ir_program_filters::Op as ProgOp};
use gx_prog::spell::{Ability, Spell};
use gx_state::event::{Event, EventKind, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4 as lay;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::chars::{self, kw};
use gx_view::derive::Buffer;
use gx_view::sba_cand;

const RET: [ProgOp; 1] = [ProgOp::new(Opcode::Ret, 0, 0, 0, 0)];
const fn row(routine: u16) -> [Static; 1] {
    [Static { routine, parts: 1, zones: 0 }]
}
const S: [[Static; 1]; 4] = [row(1), row(2), row(3), row(4)];

const BEAR: u16 = 1;
const WOODS: u16 = 2;
const GLYPHS: u16 = 3;
const RITE: u16 = 4;
const WINGS: u16 = 5;
const HUSH: u16 = 6;
const TAPPER: u16 = 7;

struct Prog(pf::Filter);
impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = match card {
            BEAR | TAPPER => CREATURE,
            WOODS => LAND | CREATURE,
            _ => ENCHANTMENT,
        };
        Face { types, power: 2, toughness: 2, ..Face::default() }
    }
    fn subtypes(&self, card: u16, _: u8) -> gx_prog::filter::Subtypes {
        [if card == WOODS { 5 } else { 0 }, 0, 0, 0, 0, 0]
    }
    fn subtype_types(&self, id: u16) -> u16 {
        if (1..=5).contains(&id) { LAND } else { 0 }
    }
    fn basic_land_subtypes(&self) -> [u16; 5] {
        [1, 2, 3, 4, 5]
    }
    fn printed_abilities(&self, card: u16, _: u8) -> u8 {
        if card >= GLYPHS { atom::printed::ANY } else { 0 }
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            GLYPHS..=HUSH => &S[usize::from(card - GLYPHS)],
            _ => &[],
        }
    }
    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        let mk = |layer, op, arg, p| Part {
            ext: 0,
            layer,
            op,
            arg,
            p,
            t: p,
            from_regs: false,
            cda: false,
            filter: Filter { types_any: CREATURE, ctl: Rel::Any, ..Filter::default() },
        };
        Some(match (routine, part) {
            (1, 0) => mk(layer::L7C, Op::ModPt, 0, 2),
            (2, 0) => mk(layer::L6, Op::GrantActivated, 100, 0),
            (3, 0) => mk(layer::L6, Op::AddKeywords, kw::FLYING, 0),
            (4, 0) => mk(layer::L6, Op::RemoveAll, 0, 0),
            _ => return None,
        })
    }
    fn has_part_filters(&self) -> bool {
        true
    }
    fn part_filter(&self, routine: u16, part: u8) -> Option<&pf::Filter> {
        (routine == 1 && part == 0).then_some(&self.0)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (card == TAPPER && i == 0).then(|| self.ability_by_routine(100)).flatten()
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (r == 100).then(|| Ability {
            tap: true,
            effect: Spell { ops: &RET, routine: r, ..Spell::EMPTY },
            ..Ability::default()
        })
    }
}

fn spawn(g: &mut lay::Store, d: &mut lay::Derived, card: u16) -> u16 {
    let slot = gx_state::free_scan::first_set_from(&g.free, 0, g.slots.len()).unwrap() as u16;
    let to = pack_dest(zone::battlefield(lay::N), Pos::Bottom);
    let ev = Event::zone_move(0, u32::from(slot), to, Cause::Create).with_b(u32::from(card));
    emit::<NoJournal, (), _>(g, d, &mut (), &ev, &[]).unwrap();
    slot
}

fn leave(g: &mut lay::Store, d: &mut lay::Derived, slot: u16) {
    let ev = Event::new(EventKind::ZoneMove, 0)
        .with_a(g.obj(slot).unwrap().to_u32())
        .with_c(pack_dest(zone::graveyard(0), Pos::Bottom))
        .with_cause(Cause::Destroy as u8);
    emit::<NoJournal, (), _>(g, d, &mut (), &ev, &[]).unwrap();
}

#[test]
fn no_abilities_follows_grants_losses_and_basic_land_types() {
    let mut f = pf::Filter::ANY;
    (f.clauses[0], f.n) = (Clause::default(), 1);
    let none = Atom { kind: atom::PRINTED, cmp: cmp::NE, value: i16::from(atom::printed::ANY), clauses: 1 };
    (f.atoms[0], f.atoms_n) = (none, 1);
    let prog = Prog(f.with_reads());
    let (mut g, mut d) = (Box::new(lay::Store::EMPTY), Box::new(lay::Derived::ZERO));
    let mut sc = Box::new(Scratch::ZERO);
    let own = [BEAR, WOODS, TAPPER].map(|c| spawn(&mut g, &mut d, c));
    // The sizes of the three, as the view follows its events and as one built anew has them.
    let mut sizes = |g: &lay::Store, d: &mut lay::Derived| {
        sba_cand::pull(g, d, &prog, &mut *sc).unwrap();
        let mut anew = Box::new(lay::Derived::ZERO);
        sba_cand::pull(g, &mut *anew, &prog, &mut *sc).unwrap();
        let of = |d: &lay::Derived| own.map(|s| chars::power(&d.view(), usize::from(s)).unwrap());
        assert_eq!(of(d), of(&anew));
        of(d)
    };
    assert_eq!(sizes(&g, &mut d), [2, 2, 2]);
    let glyphs = spawn(&mut g, &mut d, GLYPHS);
    assert_eq!(sizes(&g, &mut d), [4, 2, 2]);
    for giver in [RITE, WINGS] {
        let s = spawn(&mut g, &mut d, giver);
        assert_eq!(sizes(&g, &mut d), [2, 2, 2]);
        leave(&mut g, &mut d, s);
        assert_eq!(sizes(&g, &mut d), [4, 2, 2]);
    }
    let older = spawn(&mut g, &mut d, WINGS);
    let hush = spawn(&mut g, &mut d, HUSH);
    assert_eq!(sizes(&g, &mut d), [4, 4, 4]);
    let newer = spawn(&mut g, &mut d, RITE);
    assert_eq!(sizes(&g, &mut d), [2, 2, 2]);
    leave(&mut g, &mut d, newer);
    leave(&mut g, &mut d, hush);
    assert_eq!(sizes(&g, &mut d), [2, 2, 2]);
    leave(&mut g, &mut d, older);
    assert_eq!(sizes(&g, &mut d), [4, 2, 2]);
    leave(&mut g, &mut d, glyphs);
    assert_eq!(sizes(&g, &mut d), [2, 2, 2]);
}
