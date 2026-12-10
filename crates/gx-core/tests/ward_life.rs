//! "Ward - pay N life" codes (CR 702.21a, 119.4): the code carries N in its low
//! byte, it holds no mana, and its payment is one `leg::LIFE` leg of N life.
//!
//! Two ward-cost defects live here beside the code tests: a life cost paid for
//! zero life lost when a `class::CANT` loss replacement drops the loss
//! (CR 119.8, 118.12, 614.17c), and the ward replay applying a layer-6
//! `RemoveAll` that a newer one stripped (CR 613.8a).

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT, SORCERY};
use gx_core::control::activate;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, step};
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{class, code};
use gx_core::trigger::keyword::{
    WARD_BASE, WARD_LIFE_BASE, is_ward, ward_cost_ability, ward_life_n, ward_on_targets, ward_pips,
};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{GENERIC, Pips, Spell, Target, Timing, leg};
use gx_state::event::emit::stack_word;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{
    Face, Filter as PartFilter, Op as CeOp, Part, Program, Rel, Static, layer,
};
use gx_view::chars::kw;
use gx_view::repl_index::{self, stub};

/// A program with no ward table: a life ward needs none.
struct NoTable;

impl Program for NoTable {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
}

/// CR 702.21a: a life ward code carries N (1 to 15) in its low byte, is a ward
/// code to [`is_ward`], and answers no mana pips.
#[test]
fn a_life_ward_code_round_trips() {
    let prog = NoTable;
    for n in 1..=15u8 {
        let code = WARD_LIFE_BASE | u16::from(n);
        assert!(is_ward(code), "{code:#x} is a ward code");
        assert_eq!(ward_life_n(code), n, "{code:#x} carries {n}");
        assert_eq!(ward_pips(&prog, code), [0; 8], "a life ward holds no mana");
    }
    assert!(
        is_ward(WARD_BASE | u16::from(2u8)),
        "the mana base stays ward"
    );
    assert_eq!(
        ward_life_n(WARD_BASE | u16::from(2u8)),
        0,
        "no N in a mana code"
    );
    assert!(!is_ward(0), "0 is no ward code");
}

/// CR 119.4: paying a life ward is one `leg::LIFE` leg of N life, and a mana
/// ward keeps its pips and no legs.
#[test]
fn a_life_ward_pays_one_life_leg() {
    let prog = NoTable;
    let ab = ward_cost_ability(&prog, WARD_LIFE_BASE | 2).expect("a ward code");
    assert_eq!(ab.cost, [0; 8]);
    assert_eq!(ab.costs.len(), 1, "one leg");
    assert_eq!(ab.costs[0].kind, leg::LIFE);
    assert_eq!(ab.costs[0].n, 2, "two life");
    assert_eq!(ab.costs[0].filter, Filter::ANY);

    let mana = ward_cost_ability(&prog, WARD_BASE | u16::from(2u8)).expect("a ward code");
    assert!(mana.costs.is_empty(), "a mana ward pays pips, not a leg");
    assert_eq!(mana.cost[GENERIC], 2);

    assert!(
        ward_cost_ability(&prog, 0x0100).is_none(),
        "not a ward code"
    );
}

// ---------------------------------------------------------------- #1399 item 22
//
// CR 613.8a: a static whose source layer 6 stripped never applies. The strip
// set is built from the `RemoveAll` entries alone, before any ward entry is
// replayed, so an older `RemoveAll` a newer one stripped does not run.

const R_PLAIN: u16 = 1;
/// A 2/2 creature with printed ward {2}.
const R_WARDER: u16 = 2;
/// Enchantment: creatures lose all abilities (an older layer-6 `RemoveAll`).
const R_STRIP_CREATURES: u16 = 10;
/// Enchantment: other enchantments lose all abilities (a newer one, which
/// strips [`R_STRIP_CREATURES`]'s static).
const R_STRIP_ENCHANTMENTS: u16 = 11;
const R_STACK_BOLT: u16 = 20;

const R_STRIP_CREATURES_PART: u16 = 300;
const R_STRIP_ENCHANTMENTS_PART: u16 = 301;

const fn static_of(routine: u16) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones: 0,
    }]
}

const S_STRIP_CREATURES: [Static; 1] = static_of(R_STRIP_CREATURES_PART);
const S_STRIP_ENCHANTMENTS: [Static; 1] = static_of(R_STRIP_ENCHANTMENTS_PART);

fn generic(n: u8) -> Pips {
    let mut p = [0u8; 8];
    p[GENERIC] = n;
    p
}

struct Replay;

impl Program for Replay {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            R_PLAIN => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                ..Face::default()
            },
            R_WARDER => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                keywords: kw::WARD,
                ..Face::default()
            },
            R_STRIP_CREATURES | R_STRIP_ENCHANTMENTS => Face {
                types: ENCHANTMENT,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn ward_cost(&self, card: u16, _: u8) -> Pips {
        if card == R_WARDER { generic(2) } else { [0; 8] }
    }

    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            R_STRIP_CREATURES => &S_STRIP_CREATURES,
            R_STRIP_ENCHANTMENTS => &S_STRIP_ENCHANTMENTS,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if i != 0 {
            return None;
        }
        Some(match routine {
            R_STRIP_CREATURES_PART => Part {
                ext: 0,
                layer: layer::L6,
                op: CeOp::RemoveAll,
                arg: 0,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: PartFilter {
                    self_only: false,
                    types_any: CREATURE,
                    ctl: Rel::Any,
                    other: false,
                    attached: false,
                },
            },
            R_STRIP_ENCHANTMENTS_PART => Part {
                ext: 0,
                layer: layer::L6,
                op: CeOp::RemoveAll,
                arg: 0,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: PartFilter {
                    self_only: false,
                    types_any: ENCHANTMENT,
                    ctl: Rel::Any,
                    other: true,
                    attached: false,
                },
            },
            _ => return None,
        })
    }
}

/// A bare store and derived view: [`ward_on_targets`] needs no game frames.
struct ReplayWorld {
    g: Box<n4::Store>,
    d: Box<n4::Derived>,
    x: Box<Scratch>,
    prog: Replay,
    next_slot: u32,
}

impl ReplayWorld {
    fn new() -> Self {
        Self {
            g: Box::new(n4::Store::EMPTY),
            d: Box::new(n4::Derived::ZERO),
            x: Box::new(Scratch::ZERO),
            prog: Replay,
            next_slot: 0,
        }
    }

    fn with<R>(
        &mut self,
        f: impl FnOnce(&mut Ctx<'_, '_, NoJournal, (), n4::Store, StoreRng>) -> R,
    ) -> R {
        let mut src = StoreRng;
        let mut log = ();
        let mut env = Env::new(&mut src, &self.prog, &mut *self.x);
        let mut cx = Ctx::<NoJournal, (), n4::Store, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut log,
            &mut env,
        );
        f(&mut cx)
    }

    fn put_bf(&mut self, card: u16, seat: u8) -> ObjRef {
        let slot = self.next_slot;
        self.next_slot += 1;
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let to = pack_dest(zone::battlefield(4), Pos::Bottom);
            let ev = Event::zone_move(b, slot, to, Cause::Create).with_b(u32::from(card));
            cx.emit_with(&ev, &[]).unwrap()
        });
        if let Some(s) = self.g.slots.get_mut(usize::from(o.slot)) {
            s.set_controller(seat);
        }
        o
    }

    /// Pends the ward triggers for `target` as `caster`'s targeting spell, and
    /// returns each one's cost, in order.
    fn trigger_ward_on(&mut self, target: ObjRef, caster: u8) -> Vec<Pips> {
        let slot = self.next_slot;
        self.next_slot += 1;
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let to = pack_dest(zone::stack(4), Pos::Top);
            let ev = Event::zone_move(b, slot, to, Cause::Create).with_b(u32::from(R_STACK_BOLT));
            let o = cx.emit_with(&ev, &[]).unwrap();
            let tw = Event::new(K::StackWord, b)
                .with_a(o.to_u32())
                .with_b(target.to_u32())
                .with_c(stack_word::c(stack_word::TARGETS, 0, 1));
            cx.emit_with(&tw, &[]).unwrap();
            ward_on_targets(cx, o, caster).unwrap();
        });
        (0..self.g.pending.len())
            .filter(|&i| self.g.pending_free[i / 32] & (1 << (i % 32)) == 0)
            .map(|i| {
                let ab = self.g.pending[i].ability;
                assert!(is_ward(ab), "expected a ward trigger, got {ab:#x}");
                ward_pips(&self.prog, ab)
            })
            .collect()
    }
}

/// CR 613.8a (#1399 item 22): an older `RemoveAll` that a newer `RemoveAll`
/// stripped never applies, so it does not erase the target's printed ward. On
/// `origin/main` the older entry ran first and no ward trigger was collected.
#[test]
fn a_stripped_remove_all_does_not_erase_ward() {
    let mut w = ReplayWorld::new();
    let warden = w.put_bf(R_WARDER, 0);
    w.put_bf(R_STRIP_CREATURES, 0);
    w.put_bf(R_STRIP_ENCHANTMENTS, 0);
    assert_eq!(
        w.trigger_ward_on(warden, 1),
        vec![generic(2)],
        "the stripped RemoveAll kept its source's static from applying"
    );
}

/// CR 613.8a: guard — with no newer strip, the older `RemoveAll` still applies.
#[test]
fn an_unstripped_remove_all_erases_the_printed_ward() {
    let mut w = ReplayWorld::new();
    let warden = w.put_bf(R_WARDER, 0);
    w.put_bf(R_STRIP_CREATURES, 0);
    assert_eq!(w.trigger_ward_on(warden, 1), Vec::<Pips>::new());
}

// ---------------------------------------------------------------- #1459 item 30
//
// CR 119.8, 118.12, 614.17c: paying life is loss of life, so a player under a
// `class::CANT` loss replacement cannot pay a non-zero life cost at all: the
// payment is never offered, and a leg that somehow reaches the payment fails.

/// The spell every deck holds: `{0}`, "target permanent", destroys it.
const G_BOLT: u16 = 1;
/// A 2/2 creature with "ward - pay 2 life" (CR 702.21a, 119.4).
const G_WARDEN: u16 = 2;
/// `{0}`, "pay 2 life": no effect; and "if a source would cause you to lose
/// life, that loss is prevented", scoped to itself (a `class::CANT` drop the
/// sourceless listing probe cannot see, CR 614.17c).
const G_RITE: u16 = 3;
const G_ROUTINE: u16 = 7;
const G_RITE_ROUTINE: u16 = 8;
/// [`G_RITE`]'s own loss prevention: affected the controller, source itself.
const G_RITE_DEFS: [repl_index::ReplDef; 1] = [repl_index::ReplDef {
    kind: K::LoseLife,
    zq: 0,
    qualifier: 0,
    class: repl_index::class::CANT,
    flags: 0,
    routine: repl_index::routine::code(repl_index::routine::DROP, 0),
    affected: repl_index::filter::YOU,
    source: repl_index::filter::SELF,
}];
/// 02-signature's zone bit of the battlefield (library 0, hand 1, battlefield 2).
const G_BATTLEFIELD: u128 = 1 << 2;
const G_ONE_PERMANENT: [Target; 1] = [Target::plain(G_BATTLEFIELD as u8, 0, false)];
const G_DECK: [u16; 20] = [G_BOLT; 20];
/// The one cost leg: pay 2 life (CR 119.4).
const G_RITE_LEGS: [gx_prog::spell::Leg; 1] = [gx_prog::spell::Leg {
    kind: leg::LIFE,
    n: 2,
    filter: Filter::ANY,
}];

struct Book {
    ops: [Op; 4],
    n: usize,
    ret: [Op; 1],
}

impl Book {
    fn new() -> Self {
        let mut ops = [Op::ZERO; 4];
        let n = assemble("DESTROY r0\nRET", &mut ops).expect("assembles");
        let mut ret = [Op::ZERO; 1];
        assemble("RET", &mut ret).expect("assembles");
        Self { ops, n, ret }
    }

    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: [0; 8],
            targets: &G_ONE_PERMANENT,
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            routine: G_ROUTINE,
            regs: 0,
            ..Spell::EMPTY
        }
    }

    /// `{0}, pay 2 life`: the effect does nothing.
    fn rite(&self) -> gx_prog::spell::Ability<'_> {
        gx_prog::spell::Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: false,
            effect: Spell {
                cost: [0; 8],
                ops: &self.ret,
                routine: G_RITE_ROUTINE,
                timing: Timing::Instant,
                regs: 0,
                ..Spell::EMPTY
            },
            costs: &G_RITE_LEGS,
            identity: 0,
            zone: 0,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            G_BOLT => Face {
                types: SORCERY,
                ..Face::default()
            },
            G_WARDEN => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                keywords: kw::WARD,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    /// CR 702.21a, 119.4: "ward - pay 2 life".
    fn ward_life(&self, card: u16, _: u8) -> u8 {
        if card == G_WARDEN { 2 } else { 0 }
    }

    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == G_BOLT).then(|| self.spell())
    }

    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == G_ROUTINE).then(|| self.spell())
    }

    fn ability(&self, card: u16, _: u8, i: u8) -> Option<gx_prog::spell::Ability<'_>> {
        (card == G_RITE && i == 0).then(|| self.rite())
    }

    fn ability_by_routine(&self, r: u16) -> Option<gx_prog::spell::Ability<'_>> {
        (r == G_RITE_ROUTINE).then(|| self.rite())
    }

    fn has_repl_defs(&self) -> bool {
        true
    }

    fn repl_defs(&self, card: u16, _: u8) -> &[repl_index::ReplDef] {
        if card == G_RITE { &G_RITE_DEFS } else { &[] }
    }
}

struct Game {
    g: Box<n4::Store>,
    d: Box<n4::Derived>,
    x: Box<Scratch>,
    book: Book,
}

impl Game {
    /// A four-seat game at `life`, every seat holding bolts in its library.
    fn new(life: i32) -> Self {
        let mut w = Self {
            g: Box::new(n4::Store::EMPTY),
            d: Box::new(n4::Derived::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 4] = [&G_DECK; 4];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: life as u32,
                    format: 0,
                },
            )
            .unwrap();
        });
        w
    }

    fn with<R>(
        &mut self,
        f: impl FnOnce(&mut Ctx<'_, '_, Undo, (), n4::Store, StoreRng>) -> R,
    ) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<Undo, (), n4::Store, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut log,
            &mut env,
        );
        f(&mut cx)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<Undo, (), n4::Store, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<Undo, (), n4::Store, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut (),
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }

    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let posing = d.frame;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
        })
    }

    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        (0..d.count).map(|i| self.code(d, i)).collect()
    }

    fn life(&self, seat: u8) -> i32 {
        self.g.seats[usize::from(seat)].life
    }

    fn stack_len(&self) -> usize {
        self.g.zones[zone::stack(4) as usize].len as usize
    }

    fn zone_of(&self, o: ObjRef) -> u8 {
        self.g.slots[usize::from(o.slot)].zone
    }

    /// Puts `card` onto the battlefield controlled by `seat`.
    fn put(&mut self, card: u16, seat: u8) -> ObjRef {
        let bf = zone::battlefield(4);
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .expect("free slot");
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot as u32, pack_dest(bf, Pos::Bottom), Cause::Create)
                .with_b(u32::from(card));
            cx.emit_with(&ev, &[]).unwrap()
        });
        let s = &mut self.g.slots[usize::from(o.slot)];
        s.set_owner(seat);
        s.set_controller(seat);
        o
    }

    /// The first priority decision (entry `0` is answered until one is posed).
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

    /// Answers entry `0` until a priority decision that lists a cast.
    fn until_cast(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority && d.count > 1 {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no cast offered");
    }

    /// The candidate of `t` whose operand is `want` (`OBJECT_BASE` plus a slot).
    fn choose(&mut self, t: &Decision, want: u32) -> u16 {
        (0..t.count)
            .find(|&i| gx_core::legal::arg_of(self.code(t, i)) == want)
            .unwrap_or_else(|| panic!("no candidate {want}"))
    }

    /// Casts the offered spell at `target` and answers `0` until priority on an
    /// empty stack: the cast's resolution ended. No payment may be offered.
    fn cast_at(&mut self, d: Decision, target: ObjRef) {
        let t = decision(self.apply(&d, 1));
        let i = self.choose(&t, OBJECT_BASE + u32::from(target.slot));
        let mut o = self.apply(&t, i);
        for _ in 0..64 {
            let d = decision(o);
            assert!(
                !(d.kind == DecisionKind::Choose && d.topic == Topic::YesNo),
                "a life payment under a can't-lose replacement must not be offered"
            );
            if d.kind == DecisionKind::Priority && self.stack_len() == 0 {
                return;
            }
            o = self.apply(&d, 0);
        }
        panic!("the resolution never ended");
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        _ => panic!("{o:?}"),
    }
}

/// CR 119.8, 118.12, 614.17c, 702.21a (#1459 item 30): a player who cannot lose
/// life cannot pay a 2-life ward, so the payment is never offered and the ward
/// trigger counters the spell. On `origin/main` the payment was offered (and,
/// the `LoseLife` row dropped, cost 0 life), so the spell resolved.
#[test]
fn a_life_cost_is_not_payable_under_cant_lose_life() {
    let mut w = Game::new(5);
    // Every seat controls a warden and a "your opponents can't lose life"
    // permanent (CR 119.8), so whichever seat casts, the warded permanent it
    // targets belongs to a seat whose stand-in forbids the caster to lose life.
    let warden = [
        w.put(G_WARDEN, 0),
        w.put(G_WARDEN, 1),
        w.put(G_WARDEN, 2),
        w.put(G_WARDEN, 3),
    ];
    for seat in 0..4u8 {
        w.put(stub::OPPONENTS_CANT_LOSE, seat);
    }

    let d = w.until_cast();
    let caster = d.seat;
    let victim = (caster + 1) % 4;
    let target = warden[usize::from(victim)];
    w.cast_at(d, target);

    assert_eq!(w.life(caster), 5, "no life was lost, so none was paid");
    assert_eq!(
        w.zone_of(target),
        zone::battlefield(4),
        "the unpaid ward countered the spell: the warded permanent survives"
    );
}

/// CR 119.8, 118.12, 614.17c: the cost stage itself refuses a life leg whose
/// own `LoseLife` row is dropped, so the activation rolls back (CR 734.1)
/// instead of paying 0 life for it. `G_RITE`'s prevention is scoped to itself,
/// which the listing's sourceless probe cannot see: the ability is listed, and
/// only the payment's own row tells the leg it did not happen. On
/// `origin/main` the leg was marked paid and the ability reached the stack
/// with the life total unchanged.
#[test]
fn a_life_leg_whose_loss_is_replaced_is_not_paid() {
    let mut w = Game::new(5);
    let rites = [
        w.put(G_RITE, 0),
        w.put(G_RITE, 1),
        w.put(G_RITE, 2),
        w.put(G_RITE, 3),
    ];
    let d = w.priority();
    let seat = d.seat;
    let slot = rites[usize::from(seat)].slot;
    let act = code(class::ACTIVATE, activate::operand(slot, 0));
    assert!(
        w.codes(&d).contains(&act),
        "the sourceless listing probe cannot see the source-scoped drop"
    );

    // Begin it: the loss row is dropped, so the leg fails and rolls back.
    w.with(|cx| {
        cx.answer(d.frame, 0).unwrap();
        activate::begin(cx, seat, slot, 0).unwrap();
    });
    let p = decision(w.step());
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, seat));
    assert_eq!(w.life(seat), 5, "no life was lost, so none was paid");
    assert_eq!(
        w.stack_len(),
        0,
        "the unpayable cost rolled the ability back"
    );
}

/// CR 702.21a, 118.12: the payment a ward trigger asks for ("counter it unless
/// that player pays") is the "unless you pay" election: its `Choose` frame
/// carries the `UNLESS` bit a decision reader tells it by. The trigger's
/// source is the warded permanent (CR 113.7, 603.3a) and the targeting spell's
/// controller is asked (#3819: on `origin/main` the source was the spell).
#[test]
fn the_ward_payment_ask_is_marked_unless() {
    use gx_state::event::EmitStore as _;
    let mut w = Game::new(5);
    let warden = [
        w.put(G_WARDEN, 0),
        w.put(G_WARDEN, 1),
        w.put(G_WARDEN, 2),
        w.put(G_WARDEN, 3),
    ];
    let d = w.until_cast();
    let caster = d.seat;
    let target = warden[usize::from((caster + 1) % 4)];
    let t = decision(w.apply(&d, 1));
    let i = w.choose(&t, OBJECT_BASE + u32::from(target.slot));
    let mut o = w.apply(&t, i);
    for _ in 0..64 {
        let d = decision(o);
        if d.kind == DecisionKind::Choose && d.topic == Topic::YesNo {
            assert_eq!(d.seat, caster, "the targeting spell's controller pays");
            let ward = w.g.slots.iter().find(|s| {
                s.zone == zone::stack(4) && s.stack_source != 0 && is_ward(s.stack_ability)
            });
            assert_eq!(ward.map(|s| s.stack_source), Some(target.to_u32()));
            let r = w.g.regions();
            assert!(gx_core::control::choose::is_unless(
                r.frames,
                r.control.used,
                d.frame
            ));
            return;
        }
        o = w.apply(&d, 0);
    }
    panic!("the ward payment was never asked");
}
