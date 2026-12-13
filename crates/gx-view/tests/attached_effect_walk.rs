//! CR 611.3a, 613.6: an attachment's one static of several parts, gated on its
//! host, names the host and nothing else, so a change anywhere on the board puts
//! that one object in the layer walk, not every permanent (06 "A counted
//! size's reach"). An effect with one part on a filter still walks the board:
//! its members are fixed inside the walk (CR 613.6). Every step compares the
//! incremental `chars` with a refresh from zero. Nothing allocates.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_prog::filter::{self as pf, Clause, sig};
use gx_state::event::{Event, EventKind, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::n4::{Derived as Dv, N, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, attach, layer, static_cond};
use gx_view::chars::{self, kw};
use gx_view::derive::{Buffer, Pull};

/// WUBRG colour bits (CR 105.2).
const BLUE: u8 = 1 << 1;
const RED: u8 = 1 << 2;
const GREEN: u8 = 1 << 4;

/// A red 2/2, a green 2/2 and a plain colourless 1/1 bystander.
const RED_HOST: u16 = 1;
const GREEN_HOST: u16 = 2;
const BYSTANDER: u16 = 3;
/// An Aura of two parts, flying (layer 6) and +2/+2 (layer 7c), on its host,
/// while the host is red.
const BOOST: u16 = 20;
/// An Aura: its host becomes green (layer 5).
const PAINT: u16 = 21;
/// An enchantment that removes the abilities of other enchantments (layer 6).
const STRIP: u16 = 22;
/// Like `BOOST` with a first part in layer 5 (blue): it has started before layer 6.
const EARLY: u16 = 24;
/// An Aura whose first part is on its host and whose second is on every creature.
const MIXED: u16 = 23;

const fn one(routine: u16, parts: u8) -> [Static; 1] {
    [Static {
        routine,
        parts,
        zones: 0,
    }]
}
const S_BOOST: [Static; 1] = one(20, 2);
const S_EARLY: [Static; 1] = one(24, 2);
const S_PAINT: [Static; 1] = one(21, 1);
const S_STRIP: [Static; 1] = one(22, 1);
const S_MIXED: [Static; 1] = one(23, 2);

const fn part(layer: u8, op: Op, arg: u64, p: i16, filter: Filter) -> Part {
    Part {
        ext: 0,
        layer,
        op,
        arg,
        p,
        t: p,
        from_regs: false,
        cda: false,
        filter,
    }
}

struct Prog {
    red: pf::Filter,
}

/// The filter "the signature has colour bit `bits`".
fn has_colour(bits: u128) -> pf::Filter {
    let mut f = pf::Filter::ANY;
    f.clauses[0] = Clause {
        mask: bits << sig::COLOURS,
        want: bits << sig::COLOURS,
        patch: pf::patch::NONE,
    };
    f.n = 1;
    f.with_reads()
}

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        match card {
            RED_HOST | GREEN_HOST | BYSTANDER => Face {
                types: CREATURE,
                colours: match card {
                    RED_HOST => RED,
                    GREEN_HOST => GREEN,
                    _ => 0,
                },
                power: if card == BYSTANDER { 1 } else { 2 },
                toughness: if card == BYSTANDER { 1 } else { 2 },
                name: u32::from(card),
                ..Face::default()
            },
            _ => Face {
                types: ENCHANTMENT,
                attach: if card == STRIP {
                    attach::NONE
                } else {
                    attach::AURA
                },
                name: u32::from(card),
                ..Face::default()
            },
        }
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            BOOST => &S_BOOST,
            PAINT => &S_PAINT,
            STRIP => &S_STRIP,
            MIXED => &S_MIXED,
            EARLY => &S_EARLY,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let creatures = Filter {
            types_any: CREATURE,
            attached: false,
            ..Filter::ATTACHED
        };
        let enchantments = Filter {
            types_any: ENCHANTMENT,
            other: true,
            attached: false,
            ..Filter::ATTACHED
        };
        Some(match (routine, i) {
            (20 | 23, 0) => part(layer::L6, Op::AddKeywords, kw::FLYING, 0, Filter::ATTACHED),
            (20 | 24, 1) => part(layer::L7C, Op::ModPt, 0, 2, Filter::ATTACHED),
            (24, 0) => part(layer::L5, Op::AddColors, u64::from(BLUE), 0, Filter::ATTACHED),
            (21, 0) => part(layer::L5, Op::SetColors, u64::from(GREEN), 0, Filter::ATTACHED),
            (22, 0) => part(layer::L6, Op::RemoveAll, 0, 0, enchantments),
            (23, 1) => part(layer::L7C, Op::ModPt, 0, 1, creatures),
            _ => return None,
        })
    }
    fn has_static_conds(&self) -> bool {
        true
    }
    fn has_dynamic_static_conds(&self) -> bool {
        true
    }
    fn static_cond(&self, card: u16, _face: u8, _i: u8) -> u8 {
        if matches!(card, BOOST | MIXED | EARLY) {
            static_cond::HOST_MATCHES
        } else {
            static_cond::NONE
        }
    }
    fn static_cond_filter(&self, card: u16, _face: u8, _i: u8) -> Option<&pf::Filter> {
        matches!(card, BOOST | MIXED | EARLY).then_some(&self.red)
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    full: Box<Dv>,
    w: Box<Scratch>,
    prog: Prog,
    next: u32,
}

impl World {
    fn new() -> Self {
        Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            full: Box::new(Dv::ZERO),
            w: Box::new(Scratch::ZERO),
            prog: Prog {
                red: has_colour(u128::from(RED)),
            },
            next: 0,
        }
    }

    fn em(&mut self, ev: Event) {
        emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).expect("emit");
    }

    /// Creates `card` for seat 0 in the next free slot and returns the slot.
    fn create(&mut self, card: u16) -> u16 {
        let slot = self.next;
        self.next += 1;
        let to = pack_dest(zone::battlefield(N), Pos::Bottom);
        self.em(Event::zone_move(0, slot, to, Cause::Create).with_b(u32::from(card)));
        slot as u16
    }

    fn obj(&self, slot: u16) -> u32 {
        self.g.obj(slot).expect("live").to_u32()
    }

    fn attach(&mut self, att: u16, host: u16) {
        let (a, h) = (self.obj(att), self.obj(host));
        self.em(Event::new(EventKind::Attach, 0).with_a(a).with_b(h));
    }

    fn unattach(&mut self, att: u16) {
        let a = self.obj(att);
        self.em(Event::new(EventKind::Unattach, 0).with_a(a));
    }

    fn event(&mut self, kind: EventKind, slot: u16) {
        let o = self.obj(slot);
        self.em(Event::new(kind, 0).with_a(o));
    }

    /// Pulls `chars` incrementally and from zero, armed, and requires equal
    /// entries (`gen` and `changed` count a buffer's own history). Returns the
    /// entries the incremental pull re-tested.
    fn pull(&mut self) -> u32 {
        *self.full = Dv::ZERO;
        let armed = gx_alloc::check::arm();
        let p = chars::pull(&*self.g, &mut *self.d, &self.prog, &mut *self.w).expect("chars");
        chars::pull(&*self.g, &mut *self.full, &self.prog, &mut *self.w).expect("full");
        assert_eq!(armed.disarm(), 0, "a pull allocated");
        for s in 0..self.next as usize {
            let (a, b) = (self.entry(&self.d, s), self.entry(&self.full, s));
            assert_eq!(a, b, "slot {s}: incremental differs from a rebuild");
        }
        match p {
            Pull::Refreshed { entries, .. } => entries,
            Pull::Fresh => 0,
        }
    }

    fn entry(&self, d: &Dv, s: usize) -> ChEntry {
        let mut e = chars::get(&d.view(), s).unwrap_or(ChEntry::ZERO);
        (e.r#gen, e.changed) = (0, 0);
        e
    }

    /// Power, toughness and flying of `slot`, after a checked pull.
    fn show(&mut self, slot: u16) -> (i16, i16, bool) {
        self.pull();
        let e = chars::get(&self.d.view(), usize::from(slot)).expect("an entry");
        (e.power, e.toughness, chars::has(&e, kw::FLYING))
    }
}

const BOOSTED: (i16, i16, bool) = (4, 4, true);
const PLAIN: (i16, i16, bool) = (2, 2, false);

/// Slots 0 the red host, 1 the green host, 2 the boost Aura on the red host.
fn board() -> (World, u16) {
    let mut w = World::new();
    let red = w.create(RED_HOST);
    w.create(GREEN_HOST);
    let aura = w.create(BOOST);
    w.attach(aura, red);
    (w, aura)
}

/// CR 611.3a, 613.6: a creature entering on a board of bystanders walks few
/// entries, and the host keeps both parts.
#[test]
fn an_attached_effect_walks_its_host_only() {
    let (mut w, _) = board();
    for _ in 0..40 {
        w.create(BYSTANDER);
    }
    assert_eq!(w.show(0), BOOSTED);
    w.create(BYSTANDER);
    let walked = w.pull();
    assert!(walked < 5, "the pull walked {walked} entries");
    assert_eq!(w.show(0), BOOSTED, "the host keeps its parts");
    assert_eq!(w.show(1), PLAIN);
}

/// CR 301.5c, 701.3: the Aura moves; the first host loses both parts and the
/// second gains them.
#[test]
fn the_old_host_and_the_new_host_are_both_walked() {
    let (mut w, aura) = board();
    for _ in 0..10 {
        w.create(BYSTANDER);
    }
    let other = w.create(RED_HOST);
    assert_eq!(w.show(0), BOOSTED);
    w.unattach(aura);
    w.attach(aura, other);
    assert_eq!(w.show(0), PLAIN, "the old host");
    assert_eq!(w.show(other), BOOSTED, "the new host");
}

/// CR 611.3a, 613.6: the gate turns false when the host is recoloured, and true
/// again when the recolouring leaves.
#[test]
fn a_host_that_stops_matching_loses_every_part() {
    let (mut w, _) = board();
    for _ in 0..10 {
        w.create(BYSTANDER);
    }
    assert_eq!(w.show(0), BOOSTED);
    let paint = w.create(PAINT);
    w.attach(paint, 0);
    assert_eq!(w.show(0), PLAIN, "no flying, no bonus");
    w.unattach(paint);
    assert_eq!(w.show(0), BOOSTED);
}

/// CR 613.6: a part that started keeps applying after a later effect removes
/// the attachment's abilities.
#[test]
fn an_attachment_that_loses_its_abilities_before_its_later_part() {
    let mut w = World::new();
    let red = w.create(RED_HOST);
    let aura = w.create(EARLY);
    w.attach(aura, red);
    for _ in 0..10 {
        w.create(BYSTANDER);
    }
    assert_eq!(w.show(red).0, 4);
    w.create(STRIP);
    assert_eq!(w.show(red).0, 4, "the later part still applies");
}

/// CR 613.6: a second part on a filter fixes its members inside the walk, so the
/// board is walked.
#[test]
fn an_effect_with_one_filtered_part_walks_the_board() {
    let mut w = World::new();
    for _ in 0..40 {
        w.create(BYSTANDER);
    }
    let red = w.create(RED_HOST);
    let aura = w.create(MIXED);
    w.attach(aura, red);
    w.pull();
    w.create(BYSTANDER);
    let walked = w.pull();
    assert!(walked >= 40, "the pull walked only {walked} entries");
    assert_eq!(w.show(red), (3, 3, true), "own part and the creature part");
    assert_eq!(w.show(5), (1, 1, false), "the first part fixed the set");
}

/// CR 702.26: the host phases out with its Aura and in again.
#[test]
fn an_attachment_that_phases_out_with_its_host() {
    let (mut w, aura) = board();
    for _ in 0..10 {
        w.create(BYSTANDER);
    }
    assert_eq!(w.show(0), BOOSTED);
    w.event(EventKind::PhaseOut, 0);
    w.event(EventKind::PhaseOut, aura);
    w.pull();
    w.event(EventKind::PhaseIn, 0);
    w.event(EventKind::PhaseIn, aura);
    assert_eq!(w.show(0), BOOSTED);
}

/// CR 613.1b: the host changes controller; the gate reads the host, so the
/// parts stay.
#[test]
fn a_host_that_changes_controller() {
    let (mut w, _) = board();
    for _ in 0..10 {
        w.create(BYSTANDER);
    }
    assert_eq!(w.show(0), BOOSTED);
    let o = w.obj(0);
    w.em(Event::new(EventKind::ControlChange, 0)
        .with_a(o)
        .with_seat(1));
    assert_eq!(w.show(0), BOOSTED);
}
