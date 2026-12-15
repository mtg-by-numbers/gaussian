//! Modal spells with a target of their own per mode, at four seats
//! (docs/hld/05-cast-resolve.md "Modes and their targets"; CR 700.2,
//! 700.2a, 700.2c, 601.2b, 601.2c, 608.2b, 707.10c, 734). Invented cards:
//!
//! - "Stub Fork Charm", cost nothing, choose one: deal 2 damage to target
//!   creature; target player draws a card; destroy target artifact and
//!   you gain 1 life; you gain 3 life.
//! - "Stub Narrow Charm": choose one: deal 2 damage to target creature;
//!   destroy target artifact.
//! - "Stub Echo": copy target spell; its controller may choose new targets.
//! - "Stub Bear" (a 2/5 creature) and "Stub Relic" (an artifact).
//!
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_core::control::cast;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::exec::zone_code;
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{class, class_of, code};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Target, Timing};
use gx_state::event::{Event, open_mark, rollback};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const FILL: u16 = 1;
const CHARM: u16 = 2;
const NARROW: u16 = 3;
const ECHO: u16 = 4;
const BEAR: u16 = 5;
const RELIC: u16 = 6;
const WARD_CHARM: u16 = 7;
const SEAL: u16 = 8;

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT, INSTANT};

/// The charm's targets, one per mode that has one: a creature, a player,
/// an artifact.
const CHARM_TARGETS: [Target; 3] = [
    Target::plain(1 << zone_code::BATTLEFIELD, CREATURE, false),
    Target::plain(0, 0, true),
    Target::plain(1 << zone_code::BATTLEFIELD, ARTIFACT, false),
];
/// The first target of each mode, then one past the last (CR 700.2a).
const CHARM_OFFSETS: [u8; 5] = [0, 1, 2, 3, 3];
const NARROW_TARGETS: [Target; 2] = [CHARM_TARGETS[0], CHARM_TARGETS[2]];
const NARROW_OFFSETS: [u8; 3] = [0, 1, 2];
const A_SPELL: [Target; 1] = [Target::plain(1 << zone_code::STACK, 0, false)];

/// The routine id of a card's spell.
const fn routine(card: u16) -> u16 {
    100 + card
}

struct Book {
    charm: [Op; 24],
    narrow: [Op; 12],
    echo: [Op; 4],
    ward: gx_compile::layout::Row,
}

impl Book {
    fn new() -> Self {
        let mut charm = [Op::ZERO; 24];
        assemble(
            "MODE r3\nEQ r4, r3, #1\nJUMP_IF_NOT r4, #5\nDEAL_DAMAGE ctx.self, r0, #2\nJUMP #17\n\
             EQ r4, r3, #2\nJUMP_IF_NOT r4, #9\nDRAW r1, #1\nJUMP #17\n\
             EQ r4, r3, #4\nJUMP_IF_NOT r4, #14\nDESTROY r2\nGAIN_LIFE ctx.controller, #1\nJUMP #17\n\
             EQ r4, r3, #8\nJUMP_IF_NOT r4, #17\nGAIN_LIFE ctx.controller, #3\nRET",
            &mut charm,
        )
        .unwrap();
        let mut narrow = [Op::ZERO; 12];
        assemble(
            "MODE r2\nEQ r3, r2, #1\nJUMP_IF_NOT r3, #5\nDEAL_DAMAGE ctx.self, r0, #2\nJUMP #8\n\
             EQ r3, r2, #2\nJUMP_IF_NOT r3, #8\nDESTROY r1\nRET",
            &mut narrow,
        )
        .unwrap();
        let mut echo = [Op::ZERO; 4];
        assemble("COPY_STACK_OBJECT r1, r0, ctx.controller\nRET", &mut echo).unwrap();
        Self {
            charm,
            narrow,
            echo,
            ward: compile_ward_charm().1,
        }
    }
    fn spell_of(&self, card: u16) -> Option<Spell<'_>> {
        let one = |ops: &'static [Op], _: ()| ops;
        let _ = one;
        Some(match card {
            CHARM => Spell {
                targets: &CHARM_TARGETS,
                timing: Timing::Instant,
                ops: &self.charm,
                regs: 5,
                routine: routine(CHARM),
                modes: 4,
                ..Spell::EMPTY
            },
            NARROW => Spell {
                targets: &NARROW_TARGETS,
                timing: Timing::Instant,
                ops: &self.narrow,
                regs: 4,
                routine: routine(NARROW),
                modes: 2,
                ..Spell::EMPTY
            },
            ECHO => Spell {
                targets: &A_SPELL,
                timing: Timing::Instant,
                ops: &self.echo,
                regs: 2,
                routine: routine(ECHO),
                ..Spell::EMPTY
            },
            WARD_CHARM => Spell {
                cost: self.ward.cost,
                targets: &self.ward.targets,
                timing: Timing::Instant,
                ops: &self.ward.ops,
                consts: &self.ward.words,
                regs: self.ward.regs,
                routine: routine(WARD_CHARM),
                modes: self.ward.modes,
                ..Spell::EMPTY
            },
            _ => return None,
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let (types, toughness) = match card {
            BEAR => (CREATURE, 5),
            RELIC => (ARTIFACT, 1),
            SEAL => (ENCHANTMENT, 1),
            WARD_CHARM => (INSTANT, 1),
            _ => (0, 1),
        };
        Face {
            types,
            power: 2,
            toughness,
            name: u32::from(card) + 1,
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        self.spell_of(card)
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell_of(r.checked_sub(100)?)
    }
    fn mode_targets(&self, r: u16) -> &[u8] {
        match r {
            x if x == routine(CHARM) => &CHARM_OFFSETS,
            x if x == routine(NARROW) => &NARROW_OFFSETS,
            x if x == routine(WARD_CHARM) => &self.ward.mode_targets,
            _ => &[],
        }
    }
    fn up_to_targets(&self, r: u16) -> u16 {
        if r == routine(WARD_CHARM) {
            self.ward.up_to
        } else {
            0
        }
    }
}

const DECK: [u16; 20] = [FILL; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    placed: u32,
}

fn in_hand(seat: u8) -> u32 {
    480 + 10 * u32::from(seat)
}

fn cast_code(slot: u32) -> u32 {
    code(class::CAST, cast::operand(slot as u16, 0, 0))
}

/// The `CHOOSE` code of mode or target `v`.
fn pick(v: u32) -> u32 {
    code(class::CHOOSE, v)
}

/// The `CHOOSE` code of the object in `o`'s slot.
fn object(o: ObjRef) -> u32 {
    pick(OBJECT_BASE + u32::from(o.slot))
}

impl World {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
            placed: 0,
        };
        w.g.set_rng(&Xoshiro256::from_seed(5));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 40,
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
    /// Card `card` of `seat`, created in slot `slot` of zone `z`.
    fn put(&mut self, slot: u32, card: u16, seat: u8, z: u8) -> ObjRef {
        let to = pack_dest(z, Pos::Bottom);
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot, to, Cause::Create)
                .with_b(u32::from(card) | u32::from(seat) << 24);
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[usize::from(o.slot)].set_controller(seat);
        o
    }
    /// `card` on the battlefield under `seat`.
    fn board(&mut self, seat: u8, card: u16) -> ObjRef {
        self.placed += 1;
        let at = 300 + self.placed;
        self.put(at, card, seat, zone::battlefield(4))
    }
    /// `card` in `seat`'s hand; its slot.
    fn hand(&mut self, seat: u8, card: u16) -> u32 {
        let slot = in_hand(seat) + u32::from(card);
        u32::from(
            self.put(slot, card, seat, zone::hand(usize::from(seat)))
                .slot,
        )
    }
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        decision(
            apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i)
                .unwrap(),
        )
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
    /// Answers `d` with the entry whose code is `want`, armed.
    fn answer(&mut self, d: &Decision, want: u32) -> Decision {
        let codes = self.codes(d);
        let i = codes
            .iter()
            .position(|&c| c == want)
            .unwrap_or_else(|| panic!("{want:#x} not in {codes:x?}"));
        let armed = gx_alloc::check::arm();
        let next = self.apply(d, i as u16);
        assert_eq!(armed.disarm(), 0, "armed");
        next
    }
    /// The first priority decision that lists a cast.
    fn until_cast(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority
                && self.codes(&d).iter().any(|&c| class_of(c) == class::CAST)
            {
                return d;
            }
            o = Outcome::Decision(self.apply(&d, 0));
        }
        panic!("no cast offered");
    }
    /// Casts `card` from `seat`'s hand at the first priority that lists it;
    /// the mode decision.
    fn cast(&mut self, card: u16, seat: u8) -> Decision {
        let slot = self.hand(seat, card);
        let d = self.until_cast();
        assert_eq!(d.seat, seat);
        self.answer(&d, cast_code(slot))
    }
    /// Every seat passes until the stack is empty.
    fn resolve_all(&mut self, mut d: Decision) {
        for _ in 0..64 {
            if self.stack() == 0 {
                return;
            }
            d = self.apply(&d, 0);
        }
        panic!("the stack never emptied");
    }
    fn stack(&self) -> u16 {
        self.g.zones[zone::stack(4) as usize].len
    }
    fn hand_len(&self, seat: usize) -> u16 {
        self.g.zones[zone::hand(seat) as usize].len
    }
    fn grave_len(&self, seat: usize) -> u16 {
        self.g.zones[zone::graveyard(seat) as usize].len
    }
    fn life(&self, seat: usize) -> i32 {
        self.g.seats[seat].life
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// A world with a bear for seat 1 and for seat 2, and a relic for seat 3.
fn table() -> (World, [ObjRef; 3]) {
    let mut w = World::new();
    let bears = [w.board(1, BEAR), w.board(2, BEAR)];
    let relic = w.board(3, RELIC);
    (w, [bears[0], bears[1], relic])
}

/// CR 700.2a, 601.2b: the charm is cast with mode `m`; the mode decision is
/// the list of its four modes. Returns the world and the decision after the
/// mode is chosen.
fn cast_in_mode(w: &mut World, m: u32) -> Decision {
    let modes = w.cast(CHARM, 0);
    assert_eq!(modes.kind, DecisionKind::Choose);
    w.answer(&modes, pick(m))
}

/// CR 700.2c, 601.2c, 608.2b: cast in each mode, the charm asks only that
/// mode's target and does only that mode.
#[test]
fn each_mode_asks_its_own_target_and_does_only_that() {
    let (mut w, [bear1, bear2, _]) = table();
    let t = cast_in_mode(&mut w, 0);
    assert_eq!((t.kind, t.seat), (DecisionKind::Choose, 0));
    assert_eq!(
        w.codes(&t),
        [object(bear1), object(bear2)],
        "mode 0: creatures only"
    );
    let p = w.answer(&t, object(bear2));
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, 0), "601.2i");
    w.resolve_all(p);
    assert_eq!(w.g.slots[usize::from(bear2.slot)].damage, 2);
    assert_eq!(w.g.slots[usize::from(bear1.slot)].damage, 0);
    assert_eq!(w.grave_len(3), 0, "the relic stays: mode 2 did not run");
    assert_eq!((1..4).map(|s| w.life(s)).sum::<i32>(), 120);

    let (mut w, _) = table();
    let t = cast_in_mode(&mut w, 1);
    let hands: Vec<u16> = (0..4).map(|s| w.hand_len(s)).collect();
    assert_eq!(
        w.codes(&t),
        [pick(0), pick(1), pick(2), pick(3)],
        "mode 1: a player"
    );
    let p = w.answer(&t, pick(2));
    w.resolve_all(p);
    assert_eq!(w.hand_len(2), hands[2] + 1, "seat 2 drew");
    assert_eq!(w.hand_len(1), hands[1], "no other seat did");
    assert_eq!(w.life(0), 40);
    assert_eq!(w.grave_len(3), 0, "the relic stays");

    let (mut w, [bear1, _, relic]) = table();
    let t = cast_in_mode(&mut w, 2);
    let hand1 = w.hand_len(1);
    assert_eq!(w.codes(&t), [object(relic)], "mode 2: artifacts only");
    let p = w.answer(&t, object(relic));
    w.resolve_all(p);
    assert_eq!(w.grave_len(3), 1, "the relic was destroyed");
    assert_eq!(w.life(0), 41);
    assert_eq!(w.g.slots[usize::from(bear1.slot)].damage, 0);
    assert_eq!(w.hand_len(1), hand1, "no seat drew");
}

/// CR 700.2c: a mode with no target chooses none and goes straight to
/// priority, and it resolves: its spell has targets, but not this mode.
#[test]
fn a_mode_without_a_target_asks_none_and_resolves() {
    let (mut w, _) = table();
    let p = cast_in_mode(&mut w, 3);
    assert_eq!(
        (p.kind, p.seat),
        (DecisionKind::Priority, 0),
        "no target asked"
    );
    w.resolve_all(p);
    assert_eq!(w.life(0), 43, "608.2b: no target to be illegal");
    assert_eq!(w.grave_len(0), 1, "the charm is in its owner's graveyard");
}

/// CR 700.2a, 601.2c: a mode whose target does not exist is not offered.
#[test]
fn a_mode_whose_target_does_not_exist_is_not_offered() {
    let mut w = World::new();
    w.board(1, BEAR);
    let modes = w.cast(CHARM, 0);
    assert_eq!(
        w.codes(&modes),
        [pick(0), pick(1), pick(3)],
        "no artifact: mode 2 is not listed"
    );
    let mut w = World::new();
    let modes = w.cast(CHARM, 0);
    assert_eq!(
        w.codes(&modes),
        [pick(1), pick(3)],
        "no creature and no artifact"
    );
}

/// CR 601.2c, 601.3: a spell none of whose modes can have its targets is
/// not listed at all (a listed cast reaches stage 8).
#[test]
fn a_spell_with_no_mode_that_can_be_completed_is_not_castable() {
    let mut w = World::new();
    let slot = w.hand(0, NARROW);
    let armed = gx_alloc::check::arm();
    let ok = w.with(|cx| cast::castable(cx, 0, slot as u16));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(ok, Ok(false), "no creature, no artifact");
    let relic = w.board(2, RELIC);
    let armed = gx_alloc::check::arm();
    let ok = w.with(|cx| cast::castable(cx, 0, slot as u16));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(ok, Ok(true), "the artifact mode can be completed");
    let d = w.until_cast();
    let modes = w.answer(&d, cast_code(slot));
    assert_eq!(w.codes(&modes), [pick(1)], "only the second mode");
    let t = w.answer(&modes, pick(1));
    assert_eq!(w.codes(&t), [object(relic)]);
}

/// CR 608.2b: the spell is countered on resolution only if its chosen mode's
/// target is illegal; the other modes' targets do not decide it.
#[test]
fn it_is_countered_only_if_the_chosen_modes_target_is_illegal() {
    // Mode 2's relic leaves: the spell does nothing, not even the life.
    let (mut w, [_, _, relic]) = table();
    let t = cast_in_mode(&mut w, 2);
    let p = w.answer(&t, object(relic));
    let gy = pack_dest(zone::graveyard(3), Pos::Top);
    w.with(|cx| {
        let b = cx.batch().unwrap();
        cx.emit_with(&Event::zone_move(b, relic.to_u32(), gy, Cause::Effect), &[])
            .unwrap();
    });
    let armed = gx_alloc::check::arm();
    w.resolve_all(p);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.life(0), 40, "countered: no life gained");
    assert_eq!(w.grave_len(0), 1, "the charm went to its owner's graveyard");

    // Mode 0's creature stays while the artifact, another mode's target,
    // is not there at all: it resolves.
    let mut w = World::new();
    let bear = w.board(1, BEAR);
    let modes = w.cast(CHARM, 0);
    let t = w.answer(&modes, pick(0));
    let p = w.answer(&t, object(bear));
    w.resolve_all(p);
    assert_eq!(w.g.slots[usize::from(bear.slot)].damage, 2);
}

/// CR 707.10, 707.10c: a copy of a modal spell keeps the mode; its
/// controller may choose new targets in the same mode's range, here a
/// player, not the creature of mode 0.
#[test]
fn a_copy_keeps_the_mode_and_may_choose_new_targets_in_its_range() {
    let (mut w, _) = table();
    let echo_slot = w.hand(1, ECHO);
    let modes = w.cast(CHARM, 0);
    let t = w.answer(&modes, pick(1));
    let p = w.answer(&t, pick(2));
    let hands: Vec<u16> = (0..4).map(|s| w.hand_len(s)).collect();
    // Seat 0 passes; seat 1 is offered the echo.
    let d = w.apply(&p, 0);
    assert_eq!((d.kind, d.seat), (DecisionKind::Priority, 1));
    let charm = w.codes(&d).into_iter().find(|&c| c == cast_code(echo_slot));
    assert!(charm.is_some(), "the echo is listed");
    let t = w.answer(&d, cast_code(echo_slot));
    assert_eq!(t.kind, DecisionKind::Choose, "the echo's target: a spell");
    let mut d = w.apply(&t, 0);
    // Everyone passes; the echo resolves and its copy poses the choice.
    for _ in 0..8 {
        if d.kind == DecisionKind::Choose {
            break;
        }
        d = w.apply(&d, 0);
    }
    assert_eq!((d.kind, d.seat), (DecisionKind::Choose, 1), "707.10c");
    assert_eq!(
        w.codes(&d),
        [pick(0), pick(1), pick(2), pick(3)],
        "mode 1's range: players, not creatures"
    );
    let armed = gx_alloc::check::arm();
    let back = w.apply(&d, 3);
    assert_eq!(armed.disarm(), 0);
    w.resolve_all(back);
    assert_eq!(w.hand_len(3), hands[3] + 1, "the copy drew for seat 3");
    assert_eq!(w.hand_len(2), hands[2] + 1, "the original drew for seat 2");
    assert_eq!(w.hand_len(1), hands[1] - 1, "seat 1 cast the echo");
}

/// D6, CR 734: a cast abandoned mid-way, after its mode and before its
/// target, rolls back to a byte-equal store: the mode word and the cursor go
/// with the frame.
#[test]
fn rollback_of_an_abandoned_cast_restores_the_frame() {
    let (mut w, _) = table();
    let slot = w.hand(0, CHARM);
    let d = w.until_cast();
    let i = w
        .codes(&d)
        .iter()
        .position(|&c| c == cast_code(slot))
        .unwrap() as u16;
    let snap = w.g.clone();
    let armed = gx_alloc::check::arm();
    let h = open_mark::<J, (), St>(&mut w.g, &()).unwrap();
    let modes = w.apply(&d, i);
    let t = w.apply(&modes, 1);
    assert_eq!(t.kind, DecisionKind::Choose, "the player's target");
    let mut keeps = [];
    rollback::<J, (), St>(&mut w.g, &mut w.d, &mut (), h, &mut keeps, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*w.g == *snap, "store differs after rollback");
}

/// Invented 3-mode instant ("Ward Charm"): mode 0 deals 2x creatures you control
/// to target creature; mode 1 destroys target enchantment; mode 2 exiles any
/// number of target players' graveyards (CR 115.1, 601.2c, 608.2b, 608.2f, 700.2c).
const WARD_CHARM_JSON: &str = concat!(
    r#"{"kind":"Spell","args":{"announcement":{"modes":{"budget":null,"#,
    r#""count":{"maximum":{"args":1,"kind":"Constant"},"minimum":{"args":1,"kind":"Constant"}},"#,
    r#""mechanism":{"Announced":{"chooser":"Controller","method":"PlayerChoice"}},"options":["#,
    r#"{"announcement":{"modes":null,"targets":[{"chooser":null,"constraints":[],"#,
    r#""count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"#,
    r#""filter":{"args":"Creature","kind":"CardType"},"#,
    r#""kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},"players":null,"slot":0}]},"#,
    r#""body":{"instructions":[{"args":{"operation":{"args":{"additional":[],"preventable":true,"#,
    r#""rider":null,"source":{"kind":"Source"},"amount":{"args":[{"args":2,"kind":"Constant"},"#,
    r#"{"args":{"args":{"filter":{"args":[{"args":"Creature","kind":"CardType"},"#,
    r#"{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}],"#,
    r#""kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"},"#,
    r#""kind":"CountObjects"}],"kind":"Multiply"},"recipients":{"args":{"args":{"args":"#,
    r#"{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"kind":"Objects"}},"#,
    r#""kind":"DealDamage"},"result":4294967295},"kind":"Effect"}]},"requires":null,"weight":1},"#,
    r#"{"announcement":{"modes":null,"targets":[{"chooser":null,"constraints":[],"#,
    r#""count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"#,
    r#""filter":{"args":"Enchantment","kind":"CardType"},"#,
    r#""kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},"players":null,"slot":0}]},"#,
    r#""body":{"instructions":[{"args":{"operation":{"args":{"objects":{"args":{"args":"#,
    r#"{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"regeneration":true},"kind":"Destroy"},"#,
    r#""result":4294967294},"kind":"Effect"}]},"requires":null,"weight":1},"#,
    r#"{"announcement":{"modes":null,"targets":[{"chooser":null,"constraints":[],"#,
    r#""count":"AnyNumber","distribute":null,"filter":{"kind":"Any"},"kind":"Player","#,
    r#""players":{"kind":"All"},"slot":0}]},"body":{"instructions":[{"args":{"operation":{"args":"#,
    r#"{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"#,
    r#""objects":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":"#,
    r#"{"players":{"args":0,"kind":"Targets"},"zone":"Graveyard"}}},"kind":"Zone"},"#,
    r#""qualifiers":[]},"kind":"Move"},"result":4294967293},"kind":"Effect"}]},"#,
    r#""requires":null,"weight":1}],"rules":{"acceptance":"Required","availability":"Any","#,
    r#""repetition":"OnceEach","surcharge":null,"targets":"MayShare"}},"targets":[]},"#,
    r#""body":{"instructions":[]}}}"#,
);

fn compile_ward_charm() -> (gx_ir::card::Card, gx_compile::layout::Row) {
    let val = gx_front::json::parse(WARD_CHARM_JSON.as_bytes()).expect("valid json");
    let ab = gx_front::lower::ability::ability(&val).expect("Ward Charm lowers");
    let card = gx_ir::card::Card {
        types: vec![gx_ir::filter::CardType::Instant],
        abilities: vec![ab],
        ..gx_ir::card::Card::default()
    };
    let row = gx_compile::layout::compile(&card, &gx_compile::filter::Subtypes::default())
        .expect("Ward Charm compiles");
    (card, row)
}

/// CR 601.2c, 608.2b, 608.2f, 700.2c: a modal spell with an `AnyNumber` player
/// target lowers, compiles, and resolves mode 2 cleanly when exiling 0, 1, or 2
/// players' graveyards (plus modes 0 and 1).
#[test]
fn ward_charm_modal_any_number_player_graveyards() {
    let (card, row) = compile_ward_charm();
    let gx_ir::ability::Ability::Spell(body) = &card.abilities[0] else {
        panic!("not a spell");
    };
    assert_eq!(body.targets.len(), 5);
    assert!(matches!(
        body.targets[2].kind,
        gx_ir::effect::TargetKind::UpTo(_, 0)
    ));
    assert!(matches!(
        body.targets[3].kind,
        gx_ir::effect::TargetKind::UpTo(_, 1)
    ));
    assert!(matches!(
        body.targets[4].kind,
        gx_ir::effect::TargetKind::UpTo(_, 2)
    ));
    assert_eq!(
        (row.modes, row.mode_targets.as_slice(), row.up_to, row.regs),
        (3, &[0, 1, 2, 5][..], 0x181c, 8)
    );

    let done = code(class::DONE, 0);
    for (chosen, expect_gy, expect_exile) in [
        (&[][..], [2u16, 1, 1], 0u16),
        (&[1u32][..], [2, 0, 1], 1),
        (&[0u32, 1u32][..], [0, 0, 1], 3),
    ] {
        let mut w = World::new();
        for (seat, n) in [(0u8, 2u32), (1, 1), (2, 1)] {
            for k in 0..n {
                w.put(
                    350 + u32::from(seat) * 4 + k,
                    FILL,
                    seat,
                    zone::graveyard(usize::from(seat)),
                );
            }
        }
        let modes = w.cast(WARD_CHARM, 0);
        let mut d = w.answer(&modes, pick(2));
        for &seat in chosen {
            d = w.answer(&d, pick(seat));
        }
        let p = w.answer(&d, done);
        w.resolve_all(p);
        assert_eq!(w.grave_len(0), expect_gy[0] + 1, "chosen={chosen:?}");
        assert_eq!(w.grave_len(1), expect_gy[1], "chosen={chosen:?}");
        assert_eq!(w.grave_len(2), expect_gy[2], "chosen={chosen:?}");
        assert_eq!(
            w.g.zones[zone::exile(4) as usize].len,
            expect_exile,
            "chosen={chosen:?}"
        );
    }

    // Mode 0 (2 * creatures you control) and mode 1 (destroy target enchantment).
    let mut w = World::new();
    w.board(0, BEAR);
    w.board(0, BEAR);
    let foe = w.board(1, BEAR);
    let modes = w.cast(WARD_CHARM, 0);
    let t = w.answer(&modes, pick(0));
    let p = w.answer(&t, object(foe));
    w.resolve_all(p);
    assert_eq!(w.g.slots[usize::from(foe.slot)].damage, 4);

    let mut w = World::new();
    let ward = w.board(1, SEAL);
    let modes = w.cast(WARD_CHARM, 0);
    let t = w.answer(&modes, pick(1));
    let p = w.answer(&t, object(ward));
    w.resolve_all(p);
    assert_eq!(w.g.slots[usize::from(ward.slot)].zone, zone::graveyard(1));
}
