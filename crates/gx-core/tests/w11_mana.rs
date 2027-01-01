//! Restricted mana pays only what its restriction allows, and mana of one
//! chosen type comes in several units (CR 106.1, 106.4, 106.6, 106.6a, 601.2g,
//! 602.2b, 605.1a; docs/hld/05-cast-resolve.md "Mana potential"). Invented
//! cards only: "Stub Beast Well" (`{T}`: add two colourless, spend only on
//! creature spells), "Stub Gear Well" (`{T}`: add two colourless, spend only
//! on artifact spells or to activate abilities of artifacts), "Stub Fen
//! Beast" (a creature spell, `{2}`), "Stub Quiet Rite" (an instant, `{2}`),
//! "Stub Gadget" and "Stub Gizmo" (an artifact and a creature, each with
//! "`{2}`: draw"), "Stub Herd Totem" (`{T}`: add three mana of one colour),
//! "Stub Triple Bloom" (`{G}{G}{G}`) and "Stub Twin Bloom" (`{G}{R}`).
//! Four seats; every engine call is armed: zero allocations.

gx_alloc::install!();

use gx_core::control::activate::operand;
use gx_core::control::cast;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::step::id as step_id;
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Flow, FrameKind, Outcome, StoreRng, Topic, apply, step,
};
use gx_core::legal::{self, class, class_of, code};
use gx_prog::costmod::{CostMod, flag as cm_flag};
use gx_prog::filter::{Atom, Clause, Filter, atom, cmp, patch, sig};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, GENERIC, Pips, Spell, Timing, mana_bit};
use gx_state::event::emit::cast_as;
use gx_state::event::{Event, EventKind as K, mana, open_mark, rollback};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static, layout};
use gx_view::chars::kw;

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const WELL: u16 = 2;
const GEAR_WELL: u16 = 3;
const BEAST: u16 = 4;
const RITE: u16 = 5;
const GADGET: u16 = 6;
const GIZMO: u16 = 7;
const TOTEM: u16 = 8;
const ANGEL_WELL: u16 = 11;
const ANGEL: u16 = 12;
const MORTAL: u16 = 13;
const SHRINE_WELL: u16 = 14;
const CHANGELING_SPELL: u16 = 15;
const MORPH_ANGEL: u16 = 16;
const ANGEL_PATRON: u16 = 17;
const ADV_ANGEL: u16 = 18;
const MDFC_ANGEL: u16 = 19;
const TRIPLE: u16 = 9;
const TWIN: u16 = 10;
const ROUTINES: u16 = 100;
const SPELLS: u16 = 60;

/// Card type bits (02-signature order).
use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT, INSTANT, SORCERY};

/// Restriction classes, as `gx-compile::routine::mana::class` codes them: the
/// spell use in bits 3 to 5, the ability use in bits 0 to 2 (creature 2,
/// artifact 3).
const WELL_KIND: u8 = 2 << 3;
const GEAR_KIND: u8 = 3 << 3 | 3;
/// The first subtype class (CR 106.6, 205.3): the subtype at index 0 of the
/// program's `mana_only` list, the Angel id below.
const ANGEL_KIND: u8 = 64;
/// The second subtype class: a non-creature enchantment subtype at index 1.
const SHRINE_KIND: u8 = 65;
/// Subtype ids: Angel (creature), Elf (creature), Shrine (enchantment).
const ANGEL_SUB: u16 = 1;
const OTHER_CREATURE_SUB: u16 = 2;
const SHRINE_SUB: u16 = 3;

const fn word(class: u8, ty: u8, n: u8) -> u32 {
    mana::word(mana::key(class, ty, mana::GENERIC), n)
}
const WELL_W: [u32; 1] = [word(WELL_KIND, 5, 2)];
const GEAR_W: [u32; 1] = [word(GEAR_KIND, 5, 2)];
const ANGEL_W: [u32; 1] = [word(ANGEL_KIND, 0, 1)];
const SHRINE_W: [u32; 1] = [word(SHRINE_KIND, 0, 1)];
const TOTEM_W: [[u32; 1]; 5] = [
    [word(0, 0, 3)],
    [word(0, 1, 3)],
    [word(0, 2, 3)],
    [word(0, 3, 3)],
    [word(0, 4, 3)],
];

fn pips(f: impl FnOnce(&mut Pips)) -> Pips {
    let mut p = [0u8; 8];
    f(&mut p);
    p
}

struct Book {
    add: [Op; 3],
    draw: [Op; 2],
    ret: [Op; 1],
    has_mods: bool,
    angel_mod: [CostMod; 1],
}

impl Book {
    fn new(has_mods: bool) -> Self {
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let mut draw = [Op::ZERO; 2];
        assemble("DRAW ctx.controller, #1\nRET", &mut draw).unwrap();
        let mut ret = [Op::ZERO; 1];
        assemble("RET", &mut ret).unwrap();
        let m = u128::from(CREATURE) << sig::TYPES;
        let mut f = Filter::ANY;
        f.clauses[0] = Clause {
            mask: m,
            want: m,
            patch: patch::NONE,
        };
        f.n = 1;
        f.atoms[0] = Atom {
            kind: atom::SUBTYPE,
            cmp: cmp::EQ,
            value: ANGEL_SUB as i16,
            clauses: 1,
        };
        f.atoms_n = 1;
        let angel_mod = [CostMod {
            flags: cm_flag::YOU,
            pips: pips(|p| p[GENERIC] = 1),
            filter: f.with_reads(),
            ..CostMod::NONE
        }];
        Self {
            add,
            draw,
            ret,
            has_mods,
            angel_mod,
        }
    }
    fn mana(&self, card: u16, i: u8, consts: &'static [u32]) -> Ability<'_> {
        Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add,
                consts,
                routine: ROUTINES + card * 8 + u16::from(i),
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        }
    }
    /// "`{2}`: draw".
    fn draw(&self, card: u16) -> Ability<'_> {
        Ability {
            any_player: false,
            cost: pips(|p| p[GENERIC] = 2),
            tap: false,
            mana: false,
            effect: Spell {
                ops: &self.draw,
                routine: ROUTINES + card * 8,
                timing: Timing::Instant,
                regs: 1,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        }
    }
    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        match (card, i) {
            (WELL, 0) => Some(self.mana(card, 0, &WELL_W)),
            (GEAR_WELL, 0) => Some(self.mana(card, 0, &GEAR_W)),
            (ANGEL_WELL, 0) => Some(self.mana(card, 0, &ANGEL_W)),
            (SHRINE_WELL, 0) => Some(self.mana(card, 0, &SHRINE_W)),
            (GADGET | GIZMO, 0) => Some(self.draw(card)),
            (TOTEM, 0..=4) => Some(self.mana(card, i, &TOTEM_W[usize::from(i)])),
            _ => None,
        }
    }
    fn spell_of(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        let (cost, timing) = match (card, face) {
            (BEAST | RITE, 0) => (pips(|p| p[GENERIC] = 2), Timing::Instant),
            (ANGEL | MORTAL | CHANGELING_SPELL, 0) | (ADV_ANGEL, 1) => {
                (pips(|p| p[GENERIC] = 1), Timing::Instant)
            }
            (MORPH_ANGEL | ADV_ANGEL | MDFC_ANGEL, 0) => {
                (pips(|p| p[GENERIC] = 5), Timing::Sorcery)
            }
            (MDFC_ANGEL, 1) => (pips(|p| p[GENERIC] = 1), Timing::Sorcery),
            (TRIPLE, 0) => (pips(|p| p[4] = 3), Timing::Instant),
            (TWIN, 0) => (
                pips(|p| {
                    p[4] = 1;
                    p[3] = 1;
                }),
                Timing::Instant,
            ),
            _ => return None,
        };
        Some(Spell {
            cost,
            timing,
            ops: &self.ret,
            regs: 1,
            routine: SPELLS + card * 2 + u16::from(face),
            ..Spell::EMPTY
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, face: u8) -> Face {
        let (types, keywords) = match (card, face) {
            (BEAST | GIZMO | ANGEL | MORTAL | MORPH_ANGEL | ANGEL_PATRON | ADV_ANGEL, 0)
            | (MDFC_ANGEL, 1) => (CREATURE, 0),
            (CHANGELING_SPELL, 0) => (CREATURE, kw::CHANGELING),
            (MDFC_ANGEL, 0) => (SORCERY, 0),
            (RITE | TRIPLE | TWIN, 0) | (ADV_ANGEL, 1) => (INSTANT, 0),
            (GADGET, 0) => (ARTIFACT, 0),
            _ => (0, 0),
        };
        Face {
            types,
            keywords,
            ..Face::default()
        }
    }
    fn layout(&self, card: u16) -> u8 {
        match card {
            ADV_ANGEL => layout::ADVENTURE,
            MDFC_ANGEL => layout::MODAL,
            _ => layout::NORMAL,
        }
    }
    fn features(&self) -> Features {
        Features {
            faces: true,
            flex_mana: true,
            ..Features::NONE
        }
    }
    fn has_face_down_cast(&self, card: u16) -> bool {
        card == MORPH_ANGEL
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        self.spell_of(card, face)
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        let k = r.checked_sub(SPELLS)?;
        self.spell_of(k / 2, (k % 2) as u8)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let k = r.checked_sub(ROUTINES)?;
        self.ability_of(k / 8, (k % 8) as u8)
    }
    fn has_restricted_mana(&self) -> bool {
        true
    }
    fn has_cost_mods(&self) -> bool {
        self.has_mods
    }
    fn cost_mods(&self, card: u16, _: u8) -> &[CostMod] {
        if self.has_mods && card == ANGEL_PATRON {
            &self.angel_mod
        } else {
            &[]
        }
    }
    fn subtypes(&self, card: u16, face: u8) -> gx_prog::filter::Subtypes {
        match (card, face) {
            (ANGEL | MORPH_ANGEL, 0) | (ADV_ANGEL, 0) | (MDFC_ANGEL, 1) => [ANGEL_SUB, 0, 0, 0, 0, 0],
            (CHANGELING_SPELL, 0) => [OTHER_CREATURE_SUB, 0, 0, 0, 0, 0],
            _ => [0; gx_prog::filter::SUBTYPE_CELLS],
        }
    }
    fn subtype_types(&self, id: u16) -> u16 {
        match id {
            ANGEL_SUB | OTHER_CREATURE_SUB => CREATURE,
            SHRINE_SUB => ENCHANTMENT,
            _ => 0,
        }
    }
    fn mana_only(&self) -> &[gx_prog::mana_only::Row] {
        use gx_prog::mana_only::{Row, of_subtype};
        const { &[Row::spells(of_subtype(ANGEL_SUB)), Row::spells(of_subtype(SHRINE_SUB))] }
    }
}

const DECK: [u16; 20] = [1; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

/// The slot of permanent `k` of `seat`, and of its hand card `k`.
fn at(seat: u8, k: u32) -> u32 {
    300 + 20 * u32::from(seat) + k
}
fn in_hand(seat: u8, k: u32) -> u32 {
    at(seat, 10 + k)
}

impl World {
    /// A started game whose seats each control `perms` and hold `hand`.
    fn new(perms: &[u16], hand: &[u16]) -> Self {
        Self::new_with_mods(perms, hand, false)
    }
    fn new_with_mods(perms: &[u16], hand: &[u16], has_mods: bool) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(has_mods),
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay: false }).unwrap();
        });
        for s in 0..4u8 {
            for (k, &card) in perms.iter().enumerate() {
                let to = pack_dest(zone::battlefield(4), Pos::Bottom);
                let o = w.create(at(s, k as u32), to, card);
                w.g.slots[o as usize].set_controller(s);
            }
            for (k, &card) in hand.iter().enumerate() {
                let to = pack_dest(zone::hand(usize::from(s)), Pos::Bottom);
                w.create(in_hand(s, k as u32), to, card);
            }
        }
        w
    }
    fn create(&mut self, slot: u32, to: u32, card: u16) -> u16 {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot, to, Cause::Create).with_b(u32::from(card));
            cx.emit_with(&ev, &[]).unwrap().slot
        })
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
    }
    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let posing = d.frame;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
        })
    }
    /// The first priority decision (entry 0 is answered until one is posed).
    fn priority(&mut self) -> Decision {
        self.priority_at(None)
    }
    /// The first main-phase priority decision for the active seat.
    fn main_priority(&mut self) -> Decision {
        self.priority_at(Some(step_id::MAIN1))
    }
    fn priority_at(&mut self, cursor: Option<u8>) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority
                && cursor.is_none_or(|c| self.g.turn_plan.cursor == c)
            {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no priority");
    }
    fn index(&mut self, d: &Decision, want: u32) -> Option<u16> {
        (0..d.count).find(|&i| self.code(d, i) == want)
    }
    /// How many casts `d` offers.
    fn casts(&mut self, d: &Decision) -> usize {
        (0..d.count)
            .filter(|&i| class_of(self.code(d, i)) == class::CAST)
            .count()
    }
    fn cast_at(&mut self, d: &Decision) -> u16 {
        (0..d.count)
            .find(|&i| class_of(self.code(d, i)) == class::CAST)
            .expect("a cast is offered")
    }
    fn add_mana(&mut self, seat: u8, w: u32) {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::new(K::AddMana, b).with_seat(seat).with_c(w);
            cx.emit_with(&ev, &[]).unwrap();
        });
    }
    fn pool_units(&self, seat: u8) -> u32 {
        (0..mana::CELLS)
            .map(|i| {
                u32::from(mana::count(mana::cell(
                    &self.g.seats[usize::from(seat)].mana_pool,
                    i,
                )))
            })
            .sum()
    }
    fn stack_len(&self) -> usize {
        self.g.zones[zone::stack(4) as usize].len as usize
    }
    fn tapped(&self, slot: u32) -> bool {
        self.g.slots[slot as usize].status & status::TAPPED != 0
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => {
            assert!(d.count > 0, "a decision with no option: {d:?}");
            d
        }
        other => panic!("{other:?}"),
    }
}

fn tap(slot: u32, i: u8) -> u32 {
    code(class::MANA, operand(slot as u16, i))
}

fn act(slot: u32, i: u8) -> u32 {
    code(class::ACTIVATE, operand(slot as u16, i))
}

/// CR 106.6, 601.2g: a creature spell is offered through a well whose mana
/// is for creature spells, the window lists the well, and the two units pay
/// the spell. A non-creature spell of the same cost is not offered: the
/// listing and the window agree, so no cast ends in a dead end (05 "no dead end").
#[test]
fn restricted_mana_pays_its_own_spells_only() {
    let mut w = World::new(&[WELL], &[BEAST]);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    assert_eq!(w.casts(&d), 1, "a creature spell, through the well");
    let at_cast = w.cast_at(&d);
    let win = decision(w.apply(&d, at_cast));
    assert_eq!((win.kind, win.topic), (DecisionKind::Choose, Topic::Mana));
    assert_eq!(win.count, 1, "the well");
    let p = decision(w.apply(&win, 0));
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, seat));
    assert!(w.tapped(at(seat, 0)));
    assert_eq!((w.stack_len(), w.pool_units(seat)), (1, 0));
    assert_eq!(armed.disarm(), 0);

    let mut w = World::new(&[WELL], &[RITE]);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    assert_eq!(w.casts(&d), 0, "the well's mana is not for an instant");
    assert!(
        w.index(&d, tap(at(d.seat, 0), 0)).is_some(),
        "the well taps"
    );
    assert_eq!(armed.disarm(), 0);
}

/// CR 106.6, 205.3: a unit restricted to one creature subtype pays an Angel
/// creature spell and not another creature spell of the same cost, nor an
/// instant.
#[test]
fn subtype_restricted_mana_pays_its_own_subtype_only() {
    let mut w = World::new(&[ANGEL_WELL], &[ANGEL]);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    assert_eq!(w.casts(&d), 1, "the well's unit pays an Angel spell");
    assert_eq!(armed.disarm(), 0);

    for other in [MORTAL, RITE] {
        let mut w = World::new(&[ANGEL_WELL], &[other]);
        let armed = gx_alloc::check::arm();
        let d = w.priority();
        assert_eq!(w.casts(&d), 0, "the well's unit is not for another spell");
        assert!(
            w.index(&d, tap(at(d.seat, 0), 0)).is_some(),
            "the well still taps"
        );
        assert_eq!(armed.disarm(), 0);
    }
}

/// CR 106.6: restricted units already in the pool pay a creature spell with
/// no window, and do not pay an instant, however many there are.
#[test]
fn pooled_restricted_units_pay_the_same() {
    // The well tapped with priority: two units of its class in the pool.
    let mut w = World::new(&[WELL], &[BEAST]);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    let pick = w.index(&d, tap(at(seat, 0), 0)).unwrap();
    let d = decision(w.apply(&d, pick));
    assert_eq!(w.pool_units(seat), 2);
    let pick = w.cast_at(&d);
    let p = decision(w.apply(&d, pick));
    assert_eq!(p.kind, DecisionKind::Priority, "no window: the pool pays");
    assert_eq!((w.stack_len(), w.pool_units(seat)), (1, 0));
    assert_eq!(armed.disarm(), 0);

    let mut w = World::new(&[WELL, WELL], &[RITE]);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    let pick = w.index(&d, tap(at(seat, 0), 0)).unwrap();
    let d = decision(w.apply(&d, pick));
    let pick = w.index(&d, tap(at(seat, 1), 0)).unwrap();
    let d = decision(w.apply(&d, pick));
    assert_eq!(w.pool_units(seat), 4);
    assert_eq!(
        w.casts(&d),
        0,
        "creature-only mana does not cast an instant"
    );
    assert_eq!(armed.disarm(), 0);
}

/// CR 106.6, 602.2b: mana for artifact spells or abilities of artifacts pays
/// an artifact's ability and not a creature's, though both cost `{2}`; the
/// source's types decide, not the ability's.
#[test]
fn restricted_mana_pays_an_ability_of_its_kind() {
    let mut w = World::new(&[GEAR_WELL, GADGET, GIZMO], &[]);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    let (well, gadget, gizmo) = (at(seat, 0), at(seat, 1), at(seat, 2));
    assert!(
        w.index(&d, act(gadget, 0)).is_some(),
        "an artifact's ability"
    );
    assert!(w.index(&d, act(gizmo, 0)).is_none(), "a creature's is not");
    let pick = w.index(&d, tap(well, 0)).unwrap();
    let d = decision(w.apply(&d, pick));
    assert_eq!(w.pool_units(seat), 2);
    assert!(w.index(&d, act(gadget, 0)).is_some());
    assert!(w.index(&d, act(gizmo, 0)).is_none());
    let pick = w.index(&d, act(gadget, 0)).unwrap();
    let p = decision(w.apply(&d, pick));
    assert_eq!(p.kind, DecisionKind::Priority, "the pool paid, no window");
    assert_eq!((w.stack_len(), w.pool_units(seat)), (1, 0));
    assert_eq!(armed.disarm(), 0);
}

/// CR 106.4: mana left in the pool, restricted or not, empties at the end of
/// the step.
#[test]
fn restricted_mana_empties_with_the_step() {
    let mut w = World::new(&[WELL], &[]);
    let armed = gx_alloc::check::arm();
    let mut d = w.priority();
    let seat = d.seat;
    let pick = w.index(&d, tap(at(seat, 0), 0)).unwrap();
    d = decision(w.apply(&d, pick));
    assert_eq!(w.pool_units(seat), 2);
    let mut emptied = false;
    for _ in 0..200 {
        d = decision(w.apply(&d, 0));
        if w.pool_units(seat) == 0 {
            emptied = true;
            break;
        }
    }
    assert!(emptied, "the pool emptied as the step ended");
    assert_eq!(armed.disarm(), 0);
}

/// CR 106.1, 106.4, 605.1a: a source that adds three mana of one type its
/// controller chooses is one ability per type. Chosen green, it pays
/// `{G}{G}{G}` and not `{G}{R}`.
#[test]
fn three_of_one_chosen_type_pays_one_type() {
    for (spell, offered) in [(TRIPLE, 1), (TWIN, 0)] {
        let mut w = World::new(&[TOTEM], &[spell]);
        let armed = gx_alloc::check::arm();
        let d = w.priority();
        let seat = d.seat;
        let pick = w.index(&d, tap(at(seat, 0), 4)).expect("the green ability");
        let d = decision(w.apply(&d, pick));
        assert_eq!(w.pool_units(seat), 3);
        assert!(w.tapped(at(seat, 0)));
        assert_eq!(w.casts(&d), offered, "spell {spell}");
        if offered == 1 {
            let pick = w.cast_at(&d);
            let p = decision(w.apply(&d, pick));
            assert_eq!(p.kind, DecisionKind::Priority);
            assert_eq!((w.stack_len(), w.pool_units(seat)), (1, 0));
        }
        assert_eq!(armed.disarm(), 0);
    }
}

/// CR 734.1: a restricted unit in the pool, rolled back to the mark before it,
/// leaves the store byte for byte as it was.
#[test]
fn rollback_restores_the_store_byte_for_byte() {
    let mut w = World::new(&[WELL], &[BEAST]);
    let d = w.priority();
    let snap = w.g.clone();
    let armed = gx_alloc::check::arm();
    let h = open_mark::<J, (), St>(&mut w.g, &()).unwrap();
    w.add_mana(d.seat, WELL_W[0]);
    assert_eq!(w.pool_units(d.seat), 2);
    let mut keeps = [Event::ZERO; 4];
    rollback::<J, (), St>(&mut w.g, &mut w.d, &mut (), h, &mut keeps, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.pool_units(d.seat), 0);
    assert!(*w.g == *snap, "the store is byte for byte as it was");
}

/// CR 702.73a, 604.3, 106.6: a Changeling spell whose printed face lacks the
/// restricted creature subtype is castable and payable with that mana; a
/// non-creature restricted subtype still rejects it.
#[test]
fn changeling_spell_is_castable_and_payable_with_subtype_restricted_mana() {
    let mut w = World::new(&[ANGEL_WELL], &[CHANGELING_SPELL]);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    assert_eq!(w.casts(&d), 1, "Changeling spell must be listed");
    let at_cast = w.cast_at(&d);
    let win = decision(w.apply(&d, at_cast));
    assert_eq!(
        (win.kind, win.topic, win.count),
        (DecisionKind::Choose, Topic::Mana, 1)
    );
    let p = decision(w.apply(&win, 0));
    assert_eq!(
        (p.kind, p.seat, w.stack_len(), w.pool_units(seat)),
        (DecisionKind::Priority, seat, 1, 0)
    );
    assert!(w.tapped(at(seat, 0)));
    assert_eq!(armed.disarm(), 0);

    let mut w = World::new(&[SHRINE_WELL], &[CHANGELING_SPELL]);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    assert_eq!(w.casts(&d), 0, "non-creature subtype rejects Changeling");
    assert_eq!(armed.disarm(), 0);
}

/// CR 708.2a, 708.4, 106.6: a face-down cast has no subtypes, so subtype-1
/// restricted mana neither lists nor pays `{3}` under `MODS == false` or `true`.
#[test]
fn face_down_cast_does_not_admit_front_face_subtype_mana() {
    for has_mods in [false, true] {
        let perms: &[u16] = if has_mods {
            &[ANGEL_WELL, ANGEL_WELL, ANGEL_WELL, ANGEL_PATRON]
        } else {
            &[ANGEL_WELL, ANGEL_WELL, ANGEL_WELL]
        };
        let mut w = World::new_with_mods(perms, &[MORPH_ANGEL], has_mods);
        let armed = gx_alloc::check::arm();
        let mut cur = w.main_priority();
        let seat = cur.seat;
        assert_eq!(w.casts(&cur), 0, "face-down listed (mods={has_mods})");
        for k in 0..3 {
            let pick = w.index(&cur, tap(at(seat, k), 0)).unwrap();
            cur = decision(w.apply(&cur, pick));
        }
        assert_eq!((w.pool_units(seat), w.casts(&cur)), (3, 0));
        let arg = cast::operand(in_hand(seat, 0) as u16, 0, cast_as::FACE_DOWN);
        w.with(|cx| {
            cast::begin(cx, seat, arg).unwrap();
            while let Some(top) = cx.top().filter(|f| f.kind == FrameKind::Cast) {
                assert!(matches!(cast::run(cx, top).unwrap(), Flow::Continue));
            }
        });
        assert_eq!(
            (w.stack_len(), w.pool_units(seat)),
            (0, 3),
            "stage::PAY (mods={has_mods})"
        );
        assert_eq!(armed.disarm(), 0);
    }
}

/// CR 712.8c, 716.3a, 106.6: multi-faced casts evaluate the candidate face.
#[test]
fn adventure_and_mdfc_back_face_use_candidate_face_for_restricted_mana() {
    let mut w = World::new(&[ANGEL_WELL], &[ADV_ANGEL]);
    let armed = gx_alloc::check::arm();
    let d = w.main_priority();
    assert_eq!(w.casts(&d), 0, "Adventure face 1 must not be listed");
    assert_eq!(armed.disarm(), 0);

    let mut w = World::new(&[ANGEL_WELL], &[MDFC_ANGEL]);
    let armed = gx_alloc::check::arm();
    let d = w.main_priority();
    let seat = d.seat;
    let op = cast::operand(in_hand(seat, 0) as u16, 1, cast_as::NORMAL);
    let pick = w
        .index(&d, code(class::CAST, op))
        .expect("MDFC face 1 listed");
    let win = decision(w.apply(&d, pick));
    assert_eq!((win.kind, win.topic), (DecisionKind::Choose, Topic::Mana));
    let p = decision(w.apply(&win, 0));
    assert_eq!(
        (p.kind, p.seat, w.stack_len(), w.pool_units(seat)),
        (DecisionKind::Priority, seat, 1, 0)
    );
    assert_eq!(armed.disarm(), 0);
}
