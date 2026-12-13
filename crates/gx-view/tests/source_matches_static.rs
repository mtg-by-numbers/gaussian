//! CR 611.3a, 110.5: a static gated on its own source passing a filter ("as
//! long as this is tapped") applies while the source passes it and stops when
//! it does not, in the pull that follows the event; another permanent
//! tapping changes nothing, and "as long as this is equipped" follows an
//! Equipment attaching and leaving (CR 700.9). Nothing allocates.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE};
use gx_prog::filter::{self as pf, Clause, atom, sig, status};
use gx_state::event::{Event, EventKind, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, N, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{
    Face, Filter, Op, Part, Program, Rel, Static, attach, layer, static_cond,
};
use gx_view::chars;
use gx_view::derive::{self, Buffer, Pull, ViewId};

/// A 2/2 creature.
const BEAR: u16 = 1;
/// An artifact: your creatures get +1/+1 as long as it is tapped.
const TOTEM: u16 = 20;

/// An artifact: your creatures get +1/+1 as long as it is equipped.
const LAMP: u16 = 21;
/// An Equipment.
const BLADE: u16 = 22;
/// The subtype ids of Equipment and Aura.
const SUB_EQUIPMENT: u16 = 7;
const SUB_AURA: u16 = 8;

const S_TOTEM: [Static; 1] = [Static {
    routine: 20,
    parts: 1,
    zones: 0,
}];
const S_LAMP: [Static; 1] = [Static {
    routine: 21,
    parts: 1,
    zones: 0,
}];

struct Prog {
    tapped: pf::Filter,
    equipped: pf::Filter,
}

/// The filter "an Equipment is attached to it" (CR 700.9).
fn is_equipped() -> pf::Filter {
    let mut f = pf::Filter::ANY;
    f.atoms[0] = pf::Atom {
        kind: atom::WORN,
        cmp: pf::cmp::EQ,
        value: i16::from(atom::worn::EQUIPPED),
        clauses: 0,
    };
    f.atoms_n = 1;
    f.with_reads()
}

/// The filter "the signature has the tapped status".
fn is_tapped() -> pf::Filter {
    let bit = 1u128 << (sig::STATUS + status::TAPPED);
    let mut f = pf::Filter::ANY;
    f.clauses[0] = Clause {
        mask: bit,
        want: bit,
        patch: pf::patch::NONE,
    };
    f.n = 1;
    f.with_reads()
}

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: if card == BEAR { CREATURE } else { ARTIFACT },
            attach: if card == BLADE { attach::EQUIPMENT } else { 0 },
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn subtypes(&self, card: u16, _face: u8) -> gx_prog::filter::Subtypes {
        let mut s = [0; gx_prog::filter::SUBTYPE_CELLS];
        if card == BLADE {
            s[0] = SUB_EQUIPMENT;
        }
        s
    }
    fn attachment_subtypes(&self) -> [u16; 2] {
        [SUB_EQUIPMENT, SUB_AURA]
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            TOTEM => &S_TOTEM,
            LAMP => &S_LAMP,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if !matches!((routine, i), (20 | 21, 0)) {
            return None;
        }
        Some(Part {
            ext: 0,
            layer: layer::L7C,
            op: Op::ModPt,
            arg: 0,
            p: 1,
            t: 1,
            from_regs: false,
            cda: false,
            filter: Filter {
                types_any: CREATURE,
                ctl: Rel::You,
                ..Filter::default()
            },
        })
    }
    fn has_static_conds(&self) -> bool {
        true
    }
    fn has_dynamic_static_conds(&self) -> bool {
        true
    }
    fn static_cond(&self, card: u16, _face: u8, _i: u8) -> u8 {
        if matches!(card, TOTEM | LAMP) {
            static_cond::SOURCE_MATCHES
        } else {
            static_cond::NONE
        }
    }
    fn static_cond_filter(&self, card: u16, _face: u8, _i: u8) -> Option<&pf::Filter> {
        match card {
            TOTEM => Some(&self.tapped),
            LAMP => Some(&self.equipped),
            _ => None,
        }
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    w: Box<Scratch>,
    prog: Prog,
}

impl World {
    fn em(&mut self, ev: Event) {
        emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).expect("emit");
    }

    fn create(&mut self, slot: u32, card: u16) {
        let to = pack_dest(zone::battlefield(N), Pos::Bottom);
        self.em(Event::zone_move(0, slot, to, Cause::Create).with_b(u32::from(card)));
    }

    fn flip(&mut self, kind: EventKind, slot: u16) {
        let o = self.g.obj(slot).expect("live").to_u32();
        self.em(Event::new(kind, 0).with_a(o));
    }

    fn attach(&mut self, att: u16, host: u16) {
        let a = self.g.obj(att).expect("att live").to_u32();
        let h = self.g.obj(host).expect("host live").to_u32();
        self.em(Event::new(EventKind::Attach, 0).with_a(a).with_b(h));
    }

    fn pt(&mut self, slot: usize) -> (i16, i16) {
        let armed = gx_alloc::check::arm();
        chars::pull(&*self.g, &mut *self.d, &self.prog, &mut *self.w).expect("chars");
        assert_eq!(armed.disarm(), 0, "a pull allocated");
        let ch = chars::get(&self.d.view(), slot).expect("slot");
        (ch.power, ch.toughness)
    }
}

/// Slots: 0 and 1 are bears, 2 the totem.
fn board() -> World {
    let mut w = World {
        g: Box::new(St::EMPTY),
        d: Box::new(Dv::ZERO),
        w: Box::new(Scratch::ZERO),
        prog: Prog {
            tapped: is_tapped(),
            equipped: is_equipped(),
        },
    };
    w.create(0, BEAR);
    w.create(1, BEAR);
    w.create(2, TOTEM);
    w
}

/// CR 611.3a: the bonus comes with the source's tapping and goes with its
/// untapping; a bear tapping changes nothing.
#[test]
fn it_follows_the_sources_own_status() {
    let mut w = board();
    assert_eq!(w.pt(0), (2, 2), "the source is untapped");
    w.flip(EventKind::Tap, 2);
    assert_eq!(w.pt(0), (3, 3), "the source is tapped");
    assert_eq!(w.pt(1), (3, 3));
    w.flip(EventKind::Tap, 1);
    assert_eq!(w.pt(0), (3, 3), "another permanent tapping is no read");
    w.flip(EventKind::Untap, 2);
    assert_eq!(w.pt(0), (2, 2), "the source untapped");
    assert_eq!(w.pt(1), (2, 2));
}

/// CR 700.9, 611.3a: an Equipment attaching to the source turns it on, and
/// unattaching turns it off; an Equipment on another permanent changes nothing.
#[test]
fn it_follows_the_sources_attachments() {
    let mut w = World {
        g: Box::new(St::EMPTY),
        d: Box::new(Dv::ZERO),
        w: Box::new(Scratch::ZERO),
        prog: Prog {
            tapped: is_tapped(),
            equipped: is_equipped(),
        },
    };
    w.create(0, BEAR);
    w.create(1, LAMP);
    w.create(2, BLADE);
    assert_eq!(w.pt(0), (2, 2), "nothing is equipped");
    w.attach(2, 0);
    assert_eq!(w.pt(0), (2, 2), "another permanent is equipped");
    w.flip(EventKind::Unattach, 2);
    w.attach(2, 1);
    assert_eq!(w.pt(0), (3, 3), "the source is equipped");
    w.flip(EventKind::Unattach, 2);
    assert_eq!(w.pt(0), (2, 2), "the source is bare again");
}

/// Entries `ce` tested in a pull of `ce` alone: `0` for a quiet refresh.
fn tested(w: &mut World) -> u32 {
    match derive::pull(&*w.g, &mut *w.d, &w.prog, &mut *w.w, ViewId::Ce).expect("ce") {
        Pull::Refreshed { entries, .. } => entries,
        Pull::Fresh => 0,
    }
}

/// A refresh from zero holds what the pulled views hold.
fn matches_zero(w: &mut World, what: &str) {
    let _ = w.pt(0);
    let mut full = Box::new(Dv::ZERO);
    derive::pull(&*w.g, &mut *full, &w.prog, &mut *w.w, ViewId::Chars).expect("full");
    let (a, b) = (w.d.view(), full.view());
    for s in 0..gx_state::store::n4::S {
        let z = gx_state::store::d06_layers::ChEntry::ZERO;
        let mut x = chars::get(&a, s).unwrap_or(z);
        let mut y = chars::get(&b, s).unwrap_or(z);
        (x.r#gen, x.changed, y.r#gen, y.changed) = (0, 0, 0, 0);
        assert_eq!(x, y, "{what}: chars of slot {s}");
    }
    assert_eq!(w.d.ce_entries, full.ce_entries, "{what}: ce entries");
    assert_eq!(w.d.ce_orders, full.ce_orders, "{what}: ce header");
}

/// CR 611.3a: the walk decides this condition, so its source keeps its entry
/// tapped or not: the source tapping changes the size and no entry, and `ce`
/// tests none. (A condition decided at the build rebuilds, as its entry comes
/// and goes: `only_its_own_source_tapping_rebuilds_an_untapped_gate`.)
#[test]
fn a_tapped_source_whose_condition_the_walk_decides() {
    let mut w = board();
    assert_eq!(w.pt(0), (2, 2));
    for (kind, want) in [(EventKind::Tap, (3, 3)), (EventKind::Untap, (2, 2))] {
        w.flip(kind, 2);
        assert_eq!(tested(&mut w), 0, "{kind:?}: ce is quiet");
        assert_eq!(w.pt(0), want, "{kind:?}");
        matches_zero(&mut w, &format!("{kind:?}"));
    }
}
