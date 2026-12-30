//! The priority listing's cast and land codes, and activations whose source
//! leaves (fx8-after-w7-mana; docs/hld/04-control-stack.md "Data",
//! canonical legal order, 11 "Built decisions (second build)"):
//!
//! - B-F17: a cast code is in canonical order across faces and zones: face 1
//!   of a card sorts before the next slot (CR 601.2a, 712.8b), and a card on
//!   an adventure in exile sorts by its slot among the hand's (716.3d);
//!   `legal::operand::decode` gives back the face and the cast-as mode.
//! - B-F23 (a): an activation resolves the ability it began with, read by
//!   its routine id after the costs stage sacrifices the source: a
//!   transformed permanent's back face (CR 712.6d) and a copy's copied
//!   ability (707.2) (CR 113.7a, 602.2).
//! - B-F24 part: an Adventure resolves into exile on its controller's
//!   adventure, not its owner's (CR 716.3d).
//!
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_core::control::activate::operand;
use gx_core::control::cast;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::operand::{Action, decode};
use gx_core::legal::{Sink, arg_of, class, class_of, code};
use gx_prog::filter::Filter as Fits;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Ability, Leg, Spell, Timing, leg};
use gx_state::event::emit::{RECORD_WORDS, cast_as, ce_flag, dur, enter_face, face_change, record_to_words};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, copy_val, layer};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

/// The deck's filler card: no spell, no ability.
const FILL: u16 = 1;
/// A modal double-faced card: an instant on each face (CR 712.8b).
const MODAL: u16 = 10;
/// A one-face instant.
const PLAIN: u16 = 11;
/// An Adventurer card: face 0 a creature, face 1 the Adventure (CR 716.3).
const ADV: u16 = 12;
/// A transforming permanent: no ability in front, "sacrifice this: gain 1
/// life" on its back face (CR 712.6d).
const TFORM: u16 = 13;
/// A permanent with "sacrifice this: gain 1 life".
const SAGE: u16 = 14;
/// A permanent with no ability.
const BEAR: u16 = 15;

/// Spell routines: card `c` face `f` resolves routine `100 + 4c + f`.
const fn spell_routine(card: u16, face: u8) -> u16 {
    100 + 4 * card + face as u16
}
/// The back face's ability routine.
const BACK_R: u16 = 60;
/// The sage's ability routine.
const SAGE_R: u16 = 61;
/// The copy effect's routine (part 0: sublayer 1a, CR 707.2, 613.2a).
const COPY: u16 = 70;

const SAC_SELF: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE_SELF,
    n: 1,
    filter: Fits::ANY,
}];

struct Book {
    ret: [Instr; 2],
    gain: [Instr; 3],
}

impl Book {
    fn new() -> Self {
        let mut ret = [Instr::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let mut gain = [Instr::ZERO; 3];
        assemble("GAIN_LIFE ctx.controller, #1\nRET", &mut gain).unwrap();
        Self { ret, gain }
    }
    fn spell_of(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        let ok = matches!((card, face), (MODAL | ADV, 0 | 1) | (PLAIN, 0));
        ok.then(|| Spell {
            ops: &self.ret,
            routine: spell_routine(card, face),
            timing: Timing::Instant,
            regs: 1,
            ..Spell::EMPTY
        })
    }
    fn sac_gain(&self, routine: u16) -> Ability<'_> {
        Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: false,
            effect: Spell {
                ops: &self.gain,
                routine,
                timing: Timing::Instant,
                regs: 1,
                ..Spell::EMPTY
            },
            costs: &SAC_SELF,
            identity: 0,
            zone: 0,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, face: u8) -> Face {
        let types = match (card, face) {
            (ADV, 0) | (BEAR | SAGE, _) => 1 << 3,
            (TFORM, _) => 1,
            _ => 0,
        };
        Face {
            types,
            power: 2,
            toughness: 2,
            name: u32::from(card) * 4 + u32::from(face) + 1,
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn layout(&self, card: u16) -> u8 {
        use gx_view::ce::part::layout;
        match card {
            MODAL => layout::MODAL,
            ADV => layout::ADVENTURE,
            TFORM => layout::TRANSFORMING,
            _ => layout::NORMAL,
        }
    }
    fn features(&self) -> Features {
        Features {
            faces: true,
            ..Features::NONE
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == COPY && i == 0).then_some(Part {
            ext: 0,
            layer: layer::L1A,
            op: Op::Copy,
            arg: 0,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        })
    }
    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        self.spell_of(card, face)
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        let k = r.checked_sub(100)?;
        self.spell_of(k / 4, (k % 4) as u8)
    }
    fn ability(&self, card: u16, face: u8, i: u8) -> Option<Ability<'_>> {
        match (card, face, i) {
            (TFORM, 1, 0) => Some(self.sac_gain(BACK_R)),
            (SAGE, 0, 0) => Some(self.sac_gain(SAGE_R)),
            _ => None,
        }
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        matches!(r, BACK_R | SAGE_R).then(|| self.sac_gain(r))
    }
}

const DECK: [u16; 20] = [FILL; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

/// The slot of card `k` placed for `seat`.
fn at(seat: u8, k: u32) -> u32 {
    300 + 20 * u32::from(seat) + k
}

impl World {
    /// A started four-seat game; nothing placed yet.
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(5));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay: false }).unwrap();
        });
        w
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    /// One row, in a batch of its own; the object it names afterwards.
    fn em(&mut self, ev: impl FnOnce(u16) -> Event, payload: &[u16]) -> ObjRef {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            cx.emit_with(&ev(b), payload).unwrap()
        })
    }
    /// Card `card` of `owner` created in slot `slot` of zone `z`.
    fn put(&mut self, slot: u32, card: u16, owner: u8, z: u8) -> ObjRef {
        let to = pack_dest(z, Pos::Bottom);
        self.em(
            |b| {
                Event::zone_move(b, slot, to, Cause::Create)
                    .with_b(u32::from(card) | u32::from(owner) << 24)
            },
            &[],
        )
    }
    /// `seat` casts the Adventurer card `o` as its Adventure and it resolves
    /// into exile (the folds of `PushSpell` and the `Resolve` move, CR
    /// 716.3, 716.3d); the card's object in exile.
    fn adventure(&mut self, o: ObjRef, seat: u8) -> ObjRef {
        let inset = u32::from(cast_as::INSET) << 8 | 1;
        let o = self.em(
            |b| {
                Event::new(K::PushSpell, b)
                    .with_seat(seat)
                    .with_a(o.to_u32())
                    .with_b(u32::from(spell_routine(ADV, 1)))
                    .with_c(inset)
            },
            &[],
        );
        let to = pack_dest(zone::exile(4), Pos::Top);
        self.em(|b| Event::zone_move(b, o.to_u32(), to, Cause::Resolve).with_b(enter_face::ON_ADVENTURE), &[])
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
    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        let posing = d.frame;
        (0..d.count)
            .map(|i| {
                self.with(|cx| {
                    let f = cx.frame(posing).unwrap();
                    gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
                })
            })
            .collect()
    }
    /// The whole list's (count, codes out of canonical order).
    fn check(&mut self, d: &Decision) -> (u32, u32) {
        let posing = d.frame;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            gx_core::legal::check(cx, f, d.kind)
        })
    }
    /// The first priority decision (entry 0 answers until one is posed).
    fn priority(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no priority");
    }
    /// `seat`'s cast codes from `cast::list`, armed, and the disorder.
    fn casts_of(&mut self, seat: u8) -> (Vec<u32>, u32) {
        let mut out = [0u32; 16];
        let armed = gx_alloc::check::arm();
        let (n, bad) = self.with(|cx| {
            let mut sink = Sink::all(&mut out);
            gx_core::control::cast::list(cx, seat, &mut sink);
            (sink.count() as usize, sink.disorder())
        });
        assert_eq!(armed.disarm(), 0);
        (out[..n.min(16)].to_vec(), bad)
    }
    fn on_stack(&self) -> usize {
        self.g
            .slots
            .iter()
            .filter(|s| s.zone == zone::stack(4))
            .count()
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

fn casts(codes: &[u32]) -> Vec<u32> {
    codes
        .iter()
        .copied()
        .filter(|&c| class_of(c) == class::CAST)
        .collect()
}

/// B-F17 (CR 601.2a, 712.8b, 716.3; 04 "Data"): a modal card in slot `s`
/// lists both faces, then the one-face card in slot `s + 1`, then an
/// Adventurer card in `s + 2` as its creature and as its Adventure: the
/// cast codes are strictly ascending, so face 1 of `s` sorts before `s + 1`,
/// and `decode` gives back each code's slot, face and mode.
#[test]
fn a_cards_faces_list_before_the_next_slot() {
    let mut w = World::new();
    for s in 0..4u8 {
        w.put(at(s, 0), MODAL, s, zone::hand(usize::from(s)));
        w.put(at(s, 1), PLAIN, s, zone::hand(usize::from(s)));
        w.put(at(s, 2), ADV, s, zone::hand(usize::from(s)));
    }
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let (n, disorder) = w.check(&d);
    assert_eq!(armed.disarm(), 0);
    let listed = w.codes(&d);
    assert_eq!(n as usize, listed.len());
    assert_eq!(disorder, 0, "canonical order: {listed:x?}");
    let slot = at(d.seat, 0) as u16;
    let as_cast = |slot: u16, face: u8, mode: u8| Action::Cast { slot, face, mode };
    let want = [
        as_cast(slot, 0, cast_as::NORMAL),
        as_cast(slot, 1, cast_as::NORMAL),
        as_cast(slot + 1, 0, cast_as::NORMAL),
        as_cast(slot + 2, 0, cast_as::NORMAL),
        as_cast(slot + 2, 1, cast_as::INSET),
    ];
    let got: Vec<Action> = casts(&listed).into_iter().map(decode).collect();
    assert_eq!(got, want, "{listed:x?}");
    for (&c, a) in casts(&listed).iter().zip(want) {
        let Action::Cast { slot, face, mode } = a else {
            unreachable!()
        };
        assert_eq!(c, code(class::CAST, cast::operand(slot, face, mode)));
        assert_eq!(cast::split(arg_of(c)), (slot, face, mode));
    }
}

/// B-F17 (CR 716.3d): a card on an adventure in exile in a slot below a
/// hand card's lists first: one ascending walk over hand and exile.
#[test]
fn an_adventure_in_exile_lists_by_its_slot() {
    let mut w = World::new();
    for s in 0..4u8 {
        let card = w.put(at(s, 0), ADV, s, zone::hand(usize::from(s)));
        let away = w.adventure(card, s);
        assert_eq!(w.g.slots[away.slot as usize].cast_as, cast_as::ON_ADVENTURE);
        w.put(at(s, 1), PLAIN, s, zone::hand(usize::from(s)));
    }
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let (_, disorder) = w.check(&d);
    assert_eq!(armed.disarm(), 0);
    let listed = w.codes(&d);
    assert_eq!(disorder, 0, "canonical order: {listed:x?}");
    let slot = at(d.seat, 0) as u16;
    let want = [
        code(class::CAST, cast::operand(slot, 0, cast_as::NORMAL)),
        code(class::CAST, cast::operand(slot + 1, 0, cast_as::NORMAL)),
    ];
    assert_eq!(
        casts(&listed),
        want,
        "the creature from exile, then the hand"
    );
    let (own, bad) = w.casts_of(d.seat);
    assert_eq!(bad, 0);
    assert_eq!(own, want);
}

/// Activates ability 0 of `seat`'s permanent `k` from priority `d`, armed,
/// and passes until the stack is empty.
fn activate_and_resolve(w: &mut World, d: &Decision, k: u32) {
    let want = code(class::ACTIVATE, operand(at(d.seat, k) as u16, 0));
    let codes = w.codes(d);
    let pick = codes
        .iter()
        .position(|&c| c == want)
        .unwrap_or_else(|| panic!("listed: {codes:x?}")) as u16;
    let armed = gx_alloc::check::arm();
    let mut o = w.apply(d, pick);
    for _ in 0..16 {
        if w.on_stack() == 0 {
            break;
        }
        o = w.apply(&decision(o), 0);
    }
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.on_stack(), 0, "resolved");
}

/// B-F23 (a) (CR 712.6d, 113.7a, 602.2): a transformed permanent's back
/// face has "sacrifice this: gain 1 life". Activated, the sacrifice turns
/// the card front face up in the graveyard; the activation still finishes
/// and its ability resolves.
#[test]
fn a_back_face_ability_survives_its_sacrifice() {
    let mut w = World::new();
    for s in 0..4u8 {
        let o = w.put(at(s, 0), TFORM, s, zone::battlefield(4));
        w.g.slots[o.slot as usize].set_controller(s);
        w.em(
            |b| {
                Event::new(K::SetFace, b)
                    .with_a(o.to_u32())
                    .with_c(1)
                    .with_cause(face_change::TRANSFORM)
            },
            &[],
        );
    }
    let d = w.priority();
    let seat = usize::from(d.seat);
    activate_and_resolve(&mut w, &d, 0);
    assert_eq!(
        w.g.slots[at(d.seat, 0) as usize].zone,
        zone::graveyard(seat)
    );
    assert_eq!(w.g.seats[seat].life, 21, "the back face's ability resolved");
}

/// B-F23 (a) (CR 707.2, 113.7a, 602.2): a permanent that is a copy of a
/// card with "sacrifice this: gain 1 life" activates the copied ability;
/// the copy effect ends with the sacrifice, and the ability still resolves.
#[test]
fn a_copied_ability_survives_its_sacrifice() {
    let mut w = World::new();
    for s in 0..4u8 {
        let o = w.put(at(s, 0), BEAR, s, zone::battlefield(4));
        w.g.slots[o.slot as usize].set_controller(s);
        let mut r = CeRecord {
            src: o.to_u32(),
            scope: o.to_u32(),
            routine: COPY,
            regs: copy_val::to_regs(copy_val::pack(SAGE, 0, 0)),
            dur_kind: dur::END_OF_TURN,
            ..CeRecord::ZERO
        };
        r.set_flags(ce_flag::LOCKED);
        let mut p = [0u16; RECORD_WORDS];
        assert!(record_to_words(&r, &mut p));
        w.em(|b| Event::new(K::CeAdd, b).with_c(u32::from(s)), &p);
    }
    let d = w.priority();
    let seat = usize::from(d.seat);
    activate_and_resolve(&mut w, &d, 0);
    assert_eq!(
        w.g.slots[at(d.seat, 0) as usize].zone,
        zone::graveyard(seat)
    );
    assert_eq!(w.g.seats[seat].life, 21, "the copied ability resolved");
}

/// B-F24 part (CR 716.3d): seat `q` controls seat `p`'s Adventure spell
/// (a `ControlChange` on the stack object) as it resolves into exile: `q`,
/// not the owner, may cast the creature from exile, and `q`'s adventure
/// count holds it; cast from there, the count drops again (400.7).
#[test]
fn an_adventure_is_cast_by_its_controller() {
    let mut w = World::new();
    let (p, q) = (0u8, 2u8);
    let card = w.put(at(p, 0), ADV, p, zone::hand(usize::from(p)));
    let inset = u32::from(cast_as::INSET) << 8 | 1;
    let on = w.em(
        |b| {
            Event::new(K::PushSpell, b)
                .with_seat(p)
                .with_a(card.to_u32())
                .with_b(u32::from(spell_routine(ADV, 1)))
                .with_c(inset)
        },
        &[],
    );
    w.em(
        |b| {
            Event::new(K::ControlChange, b)
                .with_a(on.to_u32())
                .with_seat(q)
        },
        &[],
    );
    let to = pack_dest(zone::exile(4), Pos::Top);
    let armed = gx_alloc::check::arm();
    let away = w.em(
        |b| Event::zone_move(b, on.to_u32(), to, Cause::Resolve).with_b(enter_face::ON_ADVENTURE),
        &[],
    );
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.g.slots[away.slot as usize].cast_as, cast_as::ON_ADVENTURE);
    assert_eq!(w.g.seats[usize::from(q)].adventures, 1, "the controller's");
    assert_eq!(w.g.seats[usize::from(p)].adventures, 0, "not the owner's");
    let (theirs, bad) = w.casts_of(q);
    let creature = code(class::CAST, cast::operand(away.slot, 0, cast_as::NORMAL));
    assert_eq!((theirs, bad), (vec![creature], 0));
    let (owners, _) = w.casts_of(p);
    assert!(owners.is_empty(), "{owners:x?}");
    // Cast from exile as the creature, it leaves its adventure.
    let armed = gx_alloc::check::arm();
    w.em(
        |b| {
            Event::new(K::PushSpell, b)
                .with_seat(q)
                .with_a(away.to_u32())
                .with_b(u32::from(spell_routine(ADV, 0)))
        },
        &[],
    );
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.g.seats[usize::from(q)].adventures, 0);
    assert_eq!(w.g.seats[usize::from(p)].adventures, 0);
}
