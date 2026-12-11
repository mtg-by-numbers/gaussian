//! Static ability program scope with `atom::ATTACHED_TO_SOURCE` (CR 301.5,
//! 303.4, 611.3a): grants hexproof only to permanents attached to the static's
//! source and updates incrementally on `Attach` and `Unattach`.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_prog::filter::{self as pf, Atom, Clause, atom, cmp};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::chars::{self, kw};
use gx_view::derive::{Buffer, PullCx, ViewId};

const STATICS: [Static; 1] = [Static { routine: 10, parts: 1, zones: 0 }];

struct Prog(pf::Filter);

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        if card == 3 {
            Face { types: ENCHANTMENT, ..Face::default() }
        } else {
            Face { types: CREATURE, power: 2, toughness: 2, ..Face::default() }
        }
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        if card == 1 { &STATICS } else { &[] }
    }
    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        (routine == 10 && part == 0).then_some(Part {
            ext: 0,
            layer: layer::L6,
            op: Op::AddKeywords,
            arg: kw::HEXPROOF,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter { self_only: false, types_any: 0, ctl: Rel::Any, other: false, attached: false },
        })
    }
    fn has_part_filters(&self) -> bool {
        true
    }
    fn part_filter(&self, routine: u16, part: u8) -> Option<&pf::Filter> {
        (routine == 10 && part == 0).then_some(&self.0)
    }
}

#[test]
fn static_scope_attached_to_source_follows_attach_and_unattach() {
    let mut g = Box::new(n4::Store::EMPTY);
    let mut d = Box::new(n4::Derived::ZERO);
    let mut scratch = Box::new(gx_state::scratch::n4::Scratch::ZERO);
    let to_bf = pack_dest(zone::battlefield(4), Pos::Bottom);
    let mut spawn = |slot: u16, card: u16, batch: u16| -> ObjRef {
        let ev = Event::zone_move(batch, u32::from(slot), to_bf, Cause::Create).with_b(u32::from(card));
        emit::<NoJournal, (), _>(&mut *g, &mut *d, &mut (), &ev, &[]).unwrap();
        ObjRef { slot, incarnation: g.slots[usize::from(slot)].incarnation }
    };

    let (host, other, aura_a, aura_b, aura_free) = (
        spawn(0, 1, 2),
        spawn(1, 2, 3),
        spawn(2, 3, 4),
        spawn(3, 3, 5),
        spawn(4, 3, 6),
    );
    let attach = |a: ObjRef, h: ObjRef, b: u16| Event::new(K::Attach, b).with_a(a.to_u32()).with_b(h.to_u32());
    emit::<NoJournal, (), _>(&mut *g, &mut *d, &mut (), &attach(aura_a, host, 7), &[]).unwrap();
    emit::<NoJournal, (), _>(&mut *g, &mut *d, &mut (), &attach(aura_b, other, 8), &[]).unwrap();

    let mut f = pf::Filter::ANY;
    (f.clauses[0], f.n) = (Clause::default(), 1);
    (f.atoms[0], f.atoms_n) = (Atom { kind: atom::ATTACHED_TO_SOURCE, cmp: cmp::EQ, value: 1, clauses: 1 }, 1);
    let prog = Prog(f.with_reads());
    let mut pull = PullCx::new(&prog, &mut *scratch);
    pull.pull(&*g, &mut *d, ViewId::Chars).unwrap();

    let hex = |d: &n4::Derived, o: ObjRef| {
        chars::get(&d.view(), usize::from(o.slot)).is_some_and(|e| chars::keywords(&e) & kw::HEXPROOF != 0)
    };
    assert_eq!((hex(&d, aura_a), hex(&d, aura_b), hex(&d, aura_free), hex(&d, host)), (true, false, false, false));

    // Re-attach aura_b onto host and unattach aura_a: incremental refresh must track both.
    emit::<NoJournal, (), _>(&mut *g, &mut *d, &mut (), &attach(aura_b, host, 9), &[]).unwrap();
    emit::<NoJournal, (), _>(&mut *g, &mut *d, &mut (), &Event::new(K::Unattach, 10).with_a(aura_a.to_u32()), &[]).unwrap();
    pull.pull(&*g, &mut *d, ViewId::Chars).unwrap();
    assert_eq!((hex(&d, aura_a), hex(&d, aura_b), hex(&d, aura_free)), (false, true, false));
}
