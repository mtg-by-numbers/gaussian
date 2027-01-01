//! Granted protection from a quality (CR 702.16a, 702.16b, 613.1f, 113.10b):
//! a layer-6 `AddKeywords` part that names a filter id records it in the
//! `chars` walk beside the granted triggers, the walk rewrites the spill pool
//! canonically (an incremental walk and a rebuild agree), and
//! `chars::protected_from` tests the granted quality on its cold path.
//! Invented cards; the quality is "artifacts".

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT};
use gx_prog::filter::{Atom, Filter as Quality, FilterCx, atom, cmp};
use gx_prog::spell::{On, Spell, Trigger, this};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::n4::{Derived as Dv, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, attach, layer};
use gx_view::chars::{
    self, PROTECTION_ARG, PROTECTION_CHOSEN, PROTECTION_FILTERED, PROTECTION_ID_ARG, kw,
};
use gx_view::derive::{self, Buffer, ViewId};
use gx_view::trig_index::{self, NIL};

const CARD_BEAR: u16 = 1; // 2/2 creature
const CARD_GADGET: u16 = 2; // artifact creature, the source
const CARD_VEIL: u16 = 3; // Aura: the enchanted creature has protection from artifacts
const CARD_STRIP: u16 = 4; // Aura: the enchanted creature loses protection
const CARD_BANNER: u16 = 5; // every creature has routine R_TRIG's trigger
const CARD_CHOSEN_COL: u16 = 6; // every creature has protection from the chosen colour
const CARD_CHOSEN_TY: u16 = 7; // every creature has protection from creatures of the chosen type
const CARD_GOBLIN: u16 = 8; // red Goblin creature (subtype 9, colour R)

const R_VEIL: u16 = 30;
const R_STRIP: u16 = 31;
const R_BANNER: u16 = 32;
const R_CHOSEN_COL: u16 = 33;
const R_CHOSEN_TY: u16 = 34;
const R_TRIG: u16 = 200;

/// The id the program serves "artifacts" under.
const ID: u8 = 3;
/// The id the program serves "creatures of the chosen type" under.
const ID_CHOSEN: u8 = 4;
const SUB_GOBLIN: u16 = 9;

const ALL_CREATURES: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::Any,
    other: false,
    attached: false,
};

const fn part(layer: u8, op: Op, arg: u64, filter: Filter) -> Part {
    Part {
        ext: 0,
        layer,
        op,
        arg,
        p: 0,
        t: 0,
        from_regs: false,
        cda: false,
        filter,
    }
}

const fn st1(routine: u16) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones: 0,
    }]
}

const S_VEIL: [Static; 1] = st1(R_VEIL);
const S_STRIP: [Static; 1] = st1(R_STRIP);
const S_BANNER: [Static; 1] = st1(R_BANNER);
const S_CHOSEN_COL: [Static; 1] = st1(R_CHOSEN_COL);
const S_CHOSEN_TY: [Static; 1] = st1(R_CHOSEN_TY);

struct Prog {
    artifacts: Quality,
    chosen_type: Quality,
}

fn atom_filter(kind: u8, value: i16) -> Quality {
    let mut f = Quality::ANY;
    (f.atoms[0], f.atoms_n) = (Atom { kind, cmp: cmp::EQ, value, clauses: 0 }, 1);
    f.with_reads()
}

impl Prog {
    fn new() -> Self {
        Self {
            artifacts: atom_filter(atom::TYPE_ANY, ARTIFACT as i16),
            chosen_type: atom_filter(atom::CHOSEN_TYPE, 1),
        }
    }
}

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        let name = u32::from(card);
        match card {
            CARD_VEIL | CARD_STRIP => Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                enchant: CREATURE,
                name,
                ..Face::default()
            },
            CARD_BANNER => Face {
                types: ENCHANTMENT,
                name,
                ..Face::default()
            },
            CARD_GADGET => Face {
                types: CREATURE | ARTIFACT,
                power: 2,
                toughness: 2,
                name,
                ..Face::default()
            },
            _ => Face {
                types: CREATURE,
                colours: if card == CARD_GOBLIN { 1 << 3 } else { 0 },
                power: 2,
                toughness: 2,
                name,
                ..Face::default()
            },
        }
    }

    fn subtypes(&self, card: u16, _face: u8) -> gx_prog::filter::Subtypes {
        [if card == CARD_GOBLIN { SUB_GOBLIN } else { 0 }, 0, 0, 0, 0, 0]
    }

    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            CARD_VEIL => &S_VEIL,
            CARD_STRIP => &S_STRIP,
            CARD_BANNER => &S_BANNER,
            CARD_CHOSEN_COL => &S_CHOSEN_COL,
            CARD_CHOSEN_TY => &S_CHOSEN_TY,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let grant = kw::PROTECTION
            | u64::from(PROTECTION_FILTERED) << PROTECTION_ARG
            | u64::from(ID) << PROTECTION_ID_ARG;
        let grant_col = kw::PROTECTION | u64::from(PROTECTION_CHOSEN) << PROTECTION_ARG;
        let grant_ty = kw::PROTECTION
            | u64::from(PROTECTION_FILTERED | PROTECTION_CHOSEN) << PROTECTION_ARG
            | u64::from(ID_CHOSEN) << PROTECTION_ID_ARG;
        Some(match (routine, i) {
            (R_VEIL, 0) => part(layer::L6, Op::AddKeywords, grant, Filter::ATTACHED),
            (R_STRIP, 0) => part(
                layer::L6,
                Op::RemoveKeywords,
                kw::PROTECTION,
                Filter::ATTACHED,
            ),
            (R_BANNER, 0) => part(
                layer::L6,
                Op::GrantTrigger,
                u64::from(R_TRIG),
                ALL_CREATURES,
            ),
            (R_CHOSEN_COL, 0) => part(layer::L6, Op::AddKeywords, grant_col, ALL_CREATURES),
            (R_CHOSEN_TY, 0) => part(layer::L6, Op::AddKeywords, grant_ty, ALL_CREATURES),
            _ => return None,
        })
    }

    fn granted_protection_filter(&self, id: u8) -> Option<&Quality> {
        match id {
            ID => Some(&self.artifacts),
            ID_CHOSEN => Some(&self.chosen_type),
            _ => None,
        }
    }

    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        (routine == R_TRIG).then_some(Trigger {
            on: On::Attacks,
            seat: gx_prog::spell::seat::ANY,
            this: this::SOURCE,
            filter: Quality::ANY,
            effect: Spell {
                ops: &[],
                routine,
                regs: 0,
                ..Spell::EMPTY
            },
        })
    }

    fn features(&self) -> Features {
        Features { triggers: true, ..Features::NONE }
    }
}

const TOP: [ViewId; 3] = [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand];

fn em(g: &mut St, d: &mut Dv, ev: Event) -> ObjRef {
    match emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]) {
        Ok(o) => o,
        Err(e) => panic!("{ev:?}: {e:?}"),
    }
}

fn pull_all(g: &St, d: &mut Dv, w: &mut Scratch) {
    for v in TOP {
        derive::pull(g, d, &Prog::new(), w, v).expect("pull");
    }
}

fn create(g: &mut St, d: &mut Dv, slot: u32, card: u16, seat: u8) -> ObjRef {
    let ev = Event::zone_move(
        0,
        slot,
        pack_dest(zone::battlefield(4), Pos::Bottom),
        Cause::Create,
    )
    .with_b(u32::from(card) | u32::from(seat) << 24);
    em(g, d, ev)
}

fn attach_to(g: &mut St, d: &mut Dv, a: ObjRef, b: ObjRef) {
    em(
        g,
        d,
        Event::new(K::Attach, 0)
            .with_a(a.to_u32())
            .with_b(b.to_u32()),
    );
}

fn entry(d: &Dv, si: usize) -> ChEntry {
    let mut e = chars::get(&d.view(), si).expect("entry");
    (e.r#gen, e.changed) = (0, 0);
    e
}

/// The abilities `trig_index` links to slot `si`.
fn routines_of(d: &Dv, si: usize) -> Vec<u16> {
    let ti = trig_index::read(d).expect("index");
    let mut out = Vec::new();
    let mut i = ti.by_object(si);
    while i != NIL {
        out.push(ti.entry(usize::from(i)).ability);
        i = ti.next(usize::from(i));
    }
    out
}

/// Whether `d` matches a full rebuild's `chars` and `chars_spill` bytes.
fn same_as_rebuild(g: &St, d: &Dv, w: &mut Scratch) -> bool {
    let mut full = Box::new(Dv::ZERO);
    pull_all(g, &mut full, w);
    (0..S).all(|s| entry(d, s) == entry(&full, s)) && d.chars_spill == full.chars_spill
}

/// Whether the bear (slot `bear`) is protected from the object in `src`.
fn protected(d: &Dv, bear: usize, src: usize) -> bool {
    let v = d.view();
    let (p, s) = (
        chars::get(&v, bear).expect("bear"),
        chars::get(&v, src).expect("source"),
    );
    chars::protected_from(&Prog::new(), (v.chars_spill, &[]), &p, &s, 0, &FilterCx::default())
}

struct Board {
    g: Box<St>,
    d: Box<Dv>,
    w: Box<Scratch>,
    bear: ObjRef,
    gadget: ObjRef,
    elf: ObjRef,
}

/// A bear, an artifact creature and another bear.
fn board() -> Board {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let w = Box::new(Scratch::ZERO);
    let bear = create(&mut g, &mut d, 0, CARD_BEAR, 0);
    let gadget = create(&mut g, &mut d, 1, CARD_GADGET, 1);
    let elf = create(&mut g, &mut d, 2, CARD_BEAR, 1);
    Board {
        g,
        d,
        w,
        bear,
        gadget,
        elf,
    }
}

/// CR 702.16a, 702.16b, 613.1f: with the granting Aura on it the bear is
/// protected from the artifact source and not from the plain one.
#[test]
fn a_granted_quality_protects_from_what_it_matches() {
    let mut b = board();
    let veil = create(&mut b.g, &mut b.d, 3, CARD_VEIL, 0);
    attach_to(&mut b.g, &mut b.d, veil, b.bear);
    pull_all(&b.g, &mut b.d, &mut b.w);
    let (bear, gadget, elf) = (b.bear.slot.into(), b.gadget.slot.into(), b.elf.slot.into());
    assert_eq!(chars::protection(&entry(&b.d, bear)), PROTECTION_FILTERED);
    assert!(protected(&b.d, bear, gadget));
    assert!(!protected(&b.d, bear, elf));
    // The Aura's grant does not reach the other creatures.
    assert!(!protected(&b.d, elf, gadget));
}

/// CR 613.7, 613.1f: a creature that holds a granted trigger and a granted
/// quality keeps both in one chain; each reader sees only its own kind, and
/// an incremental walk equals a rebuild byte for byte.
#[test]
fn the_pool_holds_both_kinds_canonically() {
    let mut b = board();
    pull_all(&b.g, &mut b.d, &mut b.w);
    let banner = create(&mut b.g, &mut b.d, 4, CARD_BANNER, 0);
    let veil = create(&mut b.g, &mut b.d, 3, CARD_VEIL, 0);
    attach_to(&mut b.g, &mut b.d, veil, b.bear);
    pull_all(&b.g, &mut b.d, &mut b.w);
    let _ = banner;
    let bear = usize::from(b.bear.slot);
    let e = entry(&b.d, bear);
    assert_eq!(e.granted, 2, "one trigger and one quality");
    // Its trigger index lists the routine once, and the quality is no routine.
    assert_eq!(routines_of(&b.d, bear), [R_TRIG]);
    assert!(protected(&b.d, bear, b.gadget.slot.into()));
    assert!(same_as_rebuild(&b.g, &b.d, &mut b.w));
}

/// CR 113.10b, 702.16a: a part that removes protection drops the quality a
/// grant earlier in the walk recorded, and the creature is no longer
/// protected.
#[test]
fn losing_protection_drops_the_granted_quality() {
    let mut b = board();
    let veil = create(&mut b.g, &mut b.d, 3, CARD_VEIL, 0);
    attach_to(&mut b.g, &mut b.d, veil, b.bear);
    pull_all(&b.g, &mut b.d, &mut b.w);
    let (bear, gadget) = (usize::from(b.bear.slot), usize::from(b.gadget.slot));
    assert!(protected(&b.d, bear, gadget));
    let strip = create(&mut b.g, &mut b.d, 5, CARD_STRIP, 1);
    attach_to(&mut b.g, &mut b.d, strip, b.bear);
    pull_all(&b.g, &mut b.d, &mut b.w);
    assert_eq!(entry(&b.d, bear).granted, 0);
    assert!(!protected(&b.d, bear, gadget));
    assert!(same_as_rebuild(&b.g, &b.d, &mut b.w));
}

fn mark_link(g: &mut St, d: &mut Dv, owner: ObjRef, link: u16, val: u16) {
    let ev = Event::new(K::LinkSet, 0)
        .with_a(owner.to_u32())
        .with_b(u32::from(link) | u32::from(val) << 16);
    em(g, d, ev);
}

/// CR 607.2d, 702.16a, 613.1f: chosen colour resolves inline (no spill);
/// chosen type records the granter's mark in spill and strips on loss.
#[test]
fn granted_chosen_colour_and_type_read_granter_mark() {
    let mut b = board();
    let goblin = create(&mut b.g, &mut b.d, 3, CARD_GOBLIN, 1);
    let _none = create(&mut b.g, &mut b.d, 4, CARD_CHOSEN_COL, 0);
    pull_all(&b.g, &mut b.d, &mut b.w);
    let (bear, gob, elf) = (usize::from(b.bear.slot), usize::from(goblin.slot), usize::from(b.elf.slot));
    assert_eq!(chars::protection(&entry(&b.d, bear)), 0);
    let g_col = create(&mut b.g, &mut b.d, 5, CARD_CHOSEN_COL, 0);
    mark_link(&mut b.g, &mut b.d, g_col, gx_prog::chosen::link(gx_prog::chosen::kind::COLOUR), 3);
    pull_all(&b.g, &mut b.d, &mut b.w);
    assert_eq!((chars::protection(&entry(&b.d, bear)), entry(&b.d, bear).granted), (1 << 3, 0));
    assert!(protected(&b.d, bear, gob) && !protected(&b.d, bear, elf) && same_as_rebuild(&b.g, &b.d, &mut b.w));

    let mut b = board();
    let _goblin = create(&mut b.g, &mut b.d, 3, CARD_GOBLIN, 1);
    let g_ty = create(&mut b.g, &mut b.d, 4, CARD_CHOSEN_TY, 0);
    mark_link(&mut b.g, &mut b.d, g_ty, gx_prog::chosen::link(gx_prog::chosen::kind::TYPE), SUB_GOBLIN);
    pull_all(&b.g, &mut b.d, &mut b.w);
    assert_eq!(chars::protection(&entry(&b.d, bear)), PROTECTION_FILTERED);
    assert!(protected(&b.d, bear, gob) && !protected(&b.d, bear, elf) && same_as_rebuild(&b.g, &b.d, &mut b.w));
    let strip = create(&mut b.g, &mut b.d, 5, CARD_STRIP, 1);
    attach_to(&mut b.g, &mut b.d, strip, b.bear);
    pull_all(&b.g, &mut b.d, &mut b.w);
    assert_eq!(entry(&b.d, bear).granted, 0);
    assert!(!protected(&b.d, bear, gob) && same_as_rebuild(&b.g, &b.d, &mut b.w));
}

/// CR 702.16a, 202.3e: a granted quality that compares a mana value, plain or with the
/// granter's choice, is one the X of a spell can change; any other quality is not.
#[test]
fn a_granted_mana_value_is_told_from_other_qualities() {
    let value = Prog {
        artifacts: atom_filter(atom::MANA_VALUE, 3),
        chosen_type: atom_filter(atom::MANA_VALUE, 3),
    };
    for (granter, attached) in [(CARD_VEIL, true), (CARD_CHOSEN_TY, false)] {
        let mut b = board();
        let by = |b: &Board, p: &Prog| {
            chars::protected_by_value(p, (b.d.view().chars_spill, &[]), &entry(&b.d, b.bear.slot.into()))
        };
        pull_all(&b.g, &mut b.d, &mut b.w);
        assert!(!by(&b, &value), "nothing granted yet");
        let from = create(&mut b.g, &mut b.d, 3, granter, 0);
        if attached {
            attach_to(&mut b.g, &mut b.d, from, b.bear);
        }
        pull_all(&b.g, &mut b.d, &mut b.w);
        assert!(by(&b, &value), "a mana value granted by {granter}");
        assert!(!by(&b, &Prog::new()), "another quality granted by {granter}");
    }
}
