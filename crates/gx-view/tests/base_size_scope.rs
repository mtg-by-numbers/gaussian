//! CR 208.4b, 613.4b: a static ability whose scope is "creatures with base power 2" takes what the
//! copied face prints or a layer 7b effect sets, and not what layer 7c adds; it follows both as
//! they come and go, and agrees with a view built anew.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_prog::filter::{self as pf, Atom, Clause, atom, cmp};
use gx_state::event::{Event, EventKind, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4 as lay;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::chars;
use gx_view::derive::Buffer;
use gx_view::sba_cand;

const fn row(routine: u16) -> [Static; 1] {
    [Static { routine, parts: 1, zones: 0 }]
}
const S: [[Static; 1]; 3] = [row(1), row(2), row(3)];

const BEAR: u16 = 1;
const GIANT: u16 = 2;
const HYMN: u16 = 3;
const SHRINK: u16 = 4;
const BANNER: u16 = 5;

struct Prog(pf::Filter);
impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        let (types, p) = match card {
            BEAR => (CREATURE, 2),
            GIANT => (CREATURE, 4),
            _ => (ENCHANTMENT, 0),
        };
        Face { types, power: p, toughness: p, ..Face::default() }
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            HYMN..=BANNER => &S[usize::from(card - HYMN)],
            _ => &[],
        }
    }
    /// The hymn gives +1/+0 to what its filter takes, the shrink sets base sizes to 2/2 and the
    /// banner gives +2/+0 to all.
    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        let (layer, op, p, t) = match (routine, part) {
            (1, 0) => (layer::L7C, Op::ModPt, 1, 0),
            (2, 0) => (layer::L7B, Op::SetPt, 2, 2),
            (3, 0) => (layer::L7C, Op::ModPt, 2, 0),
            _ => return None,
        };
        let filter = Filter { types_any: CREATURE, ctl: Rel::Any, ..Filter::default() };
        Some(Part { ext: 0, layer, op, arg: 0, p, t, from_regs: false, cda: false, filter })
    }
    fn has_part_filters(&self) -> bool {
        true
    }
    fn part_filter(&self, routine: u16, part: u8) -> Option<&pf::Filter> {
        (routine == 1 && part == 0).then_some(&self.0)
    }
    fn reads_base_size(&self) -> bool {
        self.0.reads_base_size()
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
fn a_scope_by_base_power_ignores_what_layer_7c_adds() {
    let mut f = pf::Filter::ANY;
    (f.clauses[0], f.n) = (Clause::default(), 1);
    let two = Atom { kind: atom::BASE_POWER, cmp: cmp::EQ, value: 2, clauses: 1 };
    (f.atoms[0], f.atoms_n) = (two, 1);
    let prog = Prog(f.with_reads());
    let (mut g, mut d) = (Box::new(lay::Store::EMPTY), Box::new(lay::Derived::ZERO));
    let mut sc = Box::new(Scratch::ZERO);
    let own = [BEAR, GIANT].map(|c| spawn(&mut g, &mut d, c));
    // The powers of the two, as the view follows its events and as one built anew has them.
    let mut powers = |g: &lay::Store, d: &mut lay::Derived| {
        sba_cand::pull(g, d, &prog, &mut *sc).unwrap();
        let mut anew = Box::new(lay::Derived::ZERO);
        sba_cand::pull(g, &mut *anew, &prog, &mut *sc).unwrap();
        let of = |d: &lay::Derived| own.map(|s| chars::power(&d.view(), usize::from(s)).unwrap());
        assert_eq!(of(d), of(&anew));
        of(d)
    };
    assert_eq!(powers(&g, &mut d), [2, 4]);
    let banner = spawn(&mut g, &mut d, BANNER);
    let hymn = spawn(&mut g, &mut d, HYMN);
    assert_eq!(powers(&g, &mut d), [5, 6]);
    // Set to 2/2 in layer 7b, the giant is one of them as long as that lasts.
    let shrink = spawn(&mut g, &mut d, SHRINK);
    assert_eq!(powers(&g, &mut d), [5, 5]);
    leave(&mut g, &mut d, banner);
    assert_eq!(powers(&g, &mut d), [3, 3]);
    leave(&mut g, &mut d, shrink);
    assert_eq!(powers(&g, &mut d), [3, 4]);
    leave(&mut g, &mut d, hymn);
    assert_eq!(powers(&g, &mut d), [2, 4]);
}
