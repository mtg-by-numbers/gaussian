//! The mana window lists a `{T}` mana ability of a source that has another
//! only while the locked total stays payable after it, and accepts exactly
//! what it lists (CR 601.2g, 601.2h, 605.3a, 508.1i, 734.1;
//! docs/hld/05-cast-resolve.md "Mana potential").
//!
//! Tapping a source for one of its mana abilities gives its others up. A
//! window that lists them all offers dead ends: the payer taps for the wrong
//! one, the total can no longer be paid, the cast or the declaration rolls
//! back to its mark, and the same decision is posed over the same store.
//!
//! Invented cards only: "Twin" (`{T}`: add `{G}`; `{T}`: add `{G}{G}`, only
//! while its controller controls a permanent, which it always does), "Lone"
//! (the same two, the second only with nine permanents, which it never has),
//! "Prism" (`{T}`: add one mana of any colour, as five abilities), "Grove"
//! (`{T}`: add `{G}`), a plain 2/2, an attack tax of `{2}`, and a library of
//! instants whose cost each case sets. Every engine call runs armed: zero
//! allocations.

gx_alloc::install!();

use gx_compile::layout::types as ty;
use gx_core::control::activate::{self, Bar, operand};
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StepError, StoreRng, apply, cast, combat, step,
};
use gx_core::legal::{Sink, class, class_of, code};
use gx_prog::combat::{Check, Kind, Scope};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, GENERIC, Leg, Pips, Spell, Timing, leg, mana_bit};
use gx_state::event::{Event, mana as emana};
use gx_state::journal::Undo;
// The engine compares each count of a payment window with the search that it saves.
use gx_state::mutant::compared;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type Cx<'a, 'e> = Ctx<'a, 'e, Undo, (), St, StoreRng>;

/// The library's instant.
const SPELL: u16 = 1;
const GROVE: u16 = 2;
const TWIN: u16 = 3;
const LONE: u16 = 4;
const PRISM: u16 = 5;
const RAIDER: u16 = 6;
const TOLL: u16 = 7;
const CANOPY: u16 = 8; // `{T}, Pay 1 life: Add {W} or {G}`
const FILTER: u16 = 9; // `{1}, {T}: Add {U}{B}`
const PRISM_COST: u16 = 10; // `{1}: Add one mana of any colour`
const BLOOD: u16 = 11; // `Pay 2 life: Add {R}` (no `{T}`)
const BLOOD_ONCE: u16 = 12; // the same, activated only once each turn
const DRAIN: u16 = 13; // `{T}, Pay 2 life: Add {C}`
const SPRIG: u16 = 14; // `{T}, Pay 2 life: Add {G}`, spent only on a subtype's spells

const SPELL_ROUTINE: u16 = 50;
const ROUTINES: u16 = 100;

const fn green(n: u8) -> u32 {
    emana::word(emana::key(0, 4, emana::GENERIC), n)
}
const fn colour(t: u8) -> u32 {
    emana::word(emana::key(0, t, emana::GENERIC), 1)
}
const ONE_G: [u32; 1] = [green(1)];
const TWO_G: [u32; 1] = [green(2)];
const COLOURS: [[u32; 1]; 5] = [
    [colour(0)],
    [colour(1)],
    [colour(2)],
    [colour(3)],
    [colour(4)],
];
const U_AND_B: [u32; 2] = [colour(1), colour(2)];
/// One colourless unit.
const ONE_C: [u32; 1] = [colour(5)];
/// One green unit of the first subtype class (CR 106.6): no spell here pays with it.
const ONE_G_SUBTYPE: [u32; 1] = [emana::word(emana::key(64, 4, emana::GENERIC), 1)];
const PAY_1_LIFE: [Leg; 1] = [Leg {
    kind: leg::LIFE,
    n: 1,
    filter: Filter::ANY,
}];

const PAY_2_LIFE: [Leg; 1] = [Leg {
    kind: leg::LIFE,
    n: 2,
    filter: Filter::ANY,
}];
const PAY_2_LIFE_ONCE: [Leg; 2] = [
    PAY_2_LIFE[0],
    Leg {
        kind: leg::ONCE_PER_TURN,
        n: 1,
        filter: Filter::ANY,
    },
];

/// "Activate only if you control a permanent": always true of its own source.
const HOLDS: [Leg; 1] = [Leg {
    kind: leg::REQUIRES_CONTROL,
    n: 1,
    filter: Filter::ANY,
}];
/// "Activate only if you control nine permanents": never true here.
const FAILS: [Leg; 1] = [Leg {
    kind: leg::REQUIRES_CONTROL,
    n: 9,
    filter: Filter::ANY,
}];

const fn pips(generic: u8, red: u8, green: u8) -> Pips {
    let mut p = [0u8; 8];
    p[GENERIC] = generic;
    p[3] = red;
    p[4] = green;
    p
}

/// "Creatures can't attack you unless their controller pays {2} for each of
/// those creatures" (CR 508.1g-508.1h).
const TOLL_2: [Check; 1] = [Check {
    kind: Kind::AttackCost,
    scope: Scope::AttackingYou,
    flags: 0,
    pips: pips(2, 0, 0),
    who: Filter::ANY,
    by: Filter::ANY,
    ..Check::NONE
}];

struct Book {
    ret: [Op; 2],
    add: [Op; 3],
    add2: [Op; 4],
    cost: Pips,
    flex: bool,
}

impl Book {
    fn new(cost: Pips, flex: bool) -> Self {
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let mut add2 = [Op::ZERO; 4];
        assemble(
            "ADD_MANA ctx.controller, k0\nADD_MANA ctx.controller, k1\nRET",
            &mut add2,
        )
        .unwrap();
        Self {
            ret,
            add,
            add2,
            cost,
            flex,
        }
    }

    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: self.cost,
            timing: Timing::Instant,
            ops: &self.ret,
            regs: 1,
            routine: SPELL_ROUTINE,
            ..Spell::EMPTY
        }
    }

    /// `{T}: add` the word of `consts`, with the legs `costs`.
    fn mana<'a>(&'a self, routine: u16, consts: &'a [u32], costs: &'static [Leg]) -> Ability<'a> {
        Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add,
                consts,
                routine,
                ..Spell::EMPTY
            },
            costs,
            identity: 0,
            zone: 0,
        }
    }

    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let r = ROUTINES + 8 * card + u16::from(i);
        match (card, i) {
            (GROVE, 0) | (TWIN, 0) | (LONE, 0) => Some(self.mana(r, &ONE_G, &[])),
            (TWIN, 1) => Some(self.mana(r, &TWO_G, &HOLDS)),
            (LONE, 1) => Some(self.mana(r, &TWO_G, &FAILS)),
            (PRISM, 0..=4) => Some(self.mana(r, COLOURS.get(usize::from(i))?, &[])),
            (CANOPY, 0 | 1) => {
                Some(self.mana(r, &COLOURS[if i == 0 { 0 } else { 4 }], &PAY_1_LIFE))
            }
            (FILTER, 0) => Some(Ability {
                cost: pips(1, 0, 0),
                effect: Spell {
                    ops: &self.add2,
                    consts: &U_AND_B,
                    routine: r,
                    ..Spell::EMPTY
                },
                ..self.mana(r, &U_AND_B, &[])
            }),
            (BLOOD | BLOOD_ONCE, 0) => Some(Ability {
                tap: false,
                ..self.mana(
                    r,
                    &COLOURS[3],
                    if card == BLOOD { &PAY_2_LIFE } else { &PAY_2_LIFE_ONCE },
                )
            }),
            (DRAIN, 0) => Some(self.mana(r, &ONE_C, &PAY_2_LIFE)),
            (SPRIG, 0) => Some(self.mana(r, &ONE_G_SUBTYPE, &PAY_2_LIFE)),
            (PRISM_COST, 0..=4) => Some(Ability {
                cost: pips(1, 0, 0),
                tap: false,
                ..self.mana(r, COLOURS.get(usize::from(i))?, &[])
            }),
            _ => None,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = match card {
            GROVE | CANOPY | FILTER | DRAIN | SPRIG => ty::LAND,
            TWIN | LONE | PRISM | PRISM_COST | BLOOD | BLOOD_ONCE => ty::ARTIFACT,
            RAIDER => ty::CREATURE,
            TOLL => ty::ENCHANTMENT,
            _ => return Face::default(),
        };
        let pt = if card == RAIDER { 2 } else { 0 };
        Face {
            types,
            power: pt,
            toughness: pt,
            name: u32::from(card),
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
        (card == SPELL).then(|| self.spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == SPELL_ROUTINE).then(|| self.spell())
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let k = r.checked_sub(ROUTINES)?;
        self.ability_of(k / 8, (k % 8) as u8)
    }
    fn features(&self) -> Features {
        Features {
            flex_mana: self.flex,
            ..Features::NONE
        }
    }
    fn has_combat_checks(&self) -> bool {
        true
    }
    fn combat_checks(&self, card: u16, _: u8) -> &[Check] {
        if card == TOLL { &TOLL_2 } else { &[] }
    }
}

const DECK: [u16; 20] = [SPELL; 20];

/// A started four-seat game at its first priority decision.
struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    next: u16,
}

impl W {
    /// A game whose library spells cost `cost`.
    fn new(cost: Pips, flex: bool) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(7));
        let mut w = Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(cost, flex),
            next: 400,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start(cx, &setup).unwrap();
        });
        // The active seat is known once the game has reached a decision.
        let _ = w.to(DecisionKind::Priority);
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Cx<'_, '_>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Cx::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        let armed = gx_alloc::check::arm();
        let r = compared(|| f(&mut cx));
        assert_eq!(armed.disarm(), 0, "the engine allocated");
        r
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let r =
            compared(|| step::<Undo, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env)).unwrap();
        assert_eq!(armed.disarm(), 0, "step allocated");
        r
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let r =
            compared(|| apply::<Undo, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i))
                .unwrap();
        assert_eq!(armed.disarm(), 0, "apply allocated");
        decision(r)
    }

    /// The first decision of `kind` (entry 0 is answered until then).
    fn to(&mut self, kind: DecisionKind) -> Decision {
        let mut d = decision(self.step());
        for _ in 0..2000 {
            if d.kind == kind {
                return d;
            }
            d = self.apply(&d, 0);
        }
        panic!("no {kind:?}");
    }

    fn active(&mut self) -> u8 {
        gx_core::control::step::active(&mut *self.g)
    }

    /// Puts `card` on the battlefield under `owner`, untapped and not
    /// summoning sick.
    fn create(&mut self, card: u16, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            u32::from(slot),
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24);
        let r = gx_state::event::emit::<Undo, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[])
            .unwrap();
        self.g.slots[usize::from(r.slot)].set_controller(owner);
        self.g.slots[usize::from(r.slot)].status &= !status::SICK;
        r
    }

    /// The codes the engine lists for decision `d`.
    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        let (frame, kind, count) = (d.frame, d.kind, d.count);
        let mut out = Vec::new();
        for i in 0..count {
            out.push(self.with(|cx| {
                let f = cx.frame(frame).unwrap();
                gx_core::legal::nth(cx, f, kind, u32::from(i)).unwrap()
            }));
        }
        out
    }

    fn pick(&mut self, d: &Decision, want: u32) -> Decision {
        let codes = self.codes(d);
        let i = codes
            .iter()
            .position(|&c| c == want)
            .unwrap_or_else(|| panic!("code {want:#x} not in {codes:#x?}"));
        self.apply(d, i as u16)
    }

    /// Picks the first code of class `cls`.
    fn pick_class(&mut self, d: &Decision, cls: u8) -> Decision {
        let codes = self.codes(d);
        let i = codes
            .iter()
            .position(|&c| class_of(c) == cls)
            .unwrap_or_else(|| panic!("no class {cls:#x} in {codes:#x?}"));
        self.apply(d, i as u16)
    }

    /// The active seat's next priority decision: the pending one was listed
    /// before the case put its permanents down, so it is passed.
    fn priority(&mut self) -> Decision {
        let a = self.active();
        let mut d = decision(self.step());
        for _ in 0..2000 {
            d = self.apply(&d, 0);
            if d.kind == DecisionKind::Priority && d.seat == a {
                return d;
            }
        }
        panic!("no priority");
    }

    /// The window a cast of the library spell opens.
    fn cast_window(&mut self) -> Decision {
        let d = self.priority();
        let win = self.pick_class(&d, class::CAST);
        assert_eq!(win.kind, DecisionKind::Choose, "the mana window");
        win
    }

    /// What `list_paying_for` lists for `seat` and the locked total `total`.
    fn listed(&mut self, seat: u8, total: Pips) -> Vec<u32> {
        let mut out = [0u32; 32];
        let n = self.with(|cx| {
            let mut sink = Sink::all(&mut out);
            activate::list_paying_for(cx, seat, Bar::NONE, &total, 0, &mut sink);
            sink.count()
        });
        out[..n as usize].to_vec()
    }

    fn tapped(&self, o: ObjRef) -> bool {
        self.g.slots[usize::from(o.slot)].status & status::TAPPED != 0
    }

    fn stack_len(&self) -> usize {
        self.g.zones[zone::stack(4) as usize].len as usize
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

fn mana(o: ObjRef, i: u8) -> u32 {
    code(class::MANA, operand(o.slot, i))
}

/// CR 601.2g, 601.2h: a two-mana cast payable only by the ability that adds
/// two. The window lists that ability and not the one-mana one (after which
/// nothing could pay); activating it pays, and the spell is on the stack.
fn the_cast_window_lists_only_the_ability_that_pays(flex: bool) {
    let mut w = W::new(pips(1, 0, 1), flex);
    let a = w.active();
    let twin = w.create(TWIN, a);
    let win = w.cast_window();
    assert_eq!(
        w.codes(&win),
        [mana(twin, 1)],
        "tapping for one mana leaves {{1}}{{G}} unpayable: a dead end"
    );
    let after = w.pick(&win, mana(twin, 1));
    assert_eq!(after.kind, DecisionKind::Priority, "paid: no window again");
    assert!(w.tapped(twin));
    assert_eq!(w.stack_len(), 1, "the spell is on the stack");
}

#[test]
fn the_cast_window_omits_the_one_mana_ability_of_a_two_mana_cast() {
    the_cast_window_lists_only_the_ability_that_pays(true);
}

#[test]
fn the_cast_window_omits_it_with_the_flexible_flag_off() {
    the_cast_window_lists_only_the_ability_that_pays(false);
}

/// The window accepts what it lists and nothing else: an answer naming the
/// omitted ability is refused as any unlisted answer is, and writes nothing.
#[test]
fn an_answer_naming_the_omitted_ability_is_refused() {
    let mut w = W::new(pips(1, 0, 1), true);
    let a = w.active();
    let twin = w.create(TWIN, a);
    let win = w.cast_window();
    let before = Box::new(*w.g);
    let r = w.with(|cx| {
        let f = cx.frame(win.frame).unwrap();
        cast::resume(cx, f, win, mana(twin, 0))
    });
    assert_eq!(r, Err(StepError::OutOfRange));
    assert!(*before == *w.g, "a refused answer writes nothing");
    assert_eq!(w.codes(&win), [mana(twin, 1)], "the window stands");
}

/// A source with one mana ability is listed as it always was, and a source
/// with several lists them all while each keeps the total payable.
#[test]
fn abilities_that_keep_the_total_payable_are_all_listed() {
    // Two one-ability lands and {1}{G}: both, with no test.
    let mut w = W::new(pips(1, 0, 1), true);
    let a = w.active();
    let (g1, g2) = (w.create(GROVE, a), w.create(GROVE, a));
    let win = w.cast_window();
    assert_eq!(w.codes(&win), [mana(g1, 0), mana(g2, 0)]);

    // A land and the two-ability source, and {1}: any of the three pays.
    let mut w = W::new(pips(1, 0, 0), true);
    let a = w.active();
    let (grove, twin) = (w.create(GROVE, a), w.create(TWIN, a));
    let win = w.cast_window();
    assert_eq!(
        w.codes(&win),
        [mana(grove, 0), mana(twin, 0), mana(twin, 1)]
    );

    // The same two and {1}{G}: the land plus either ability pays.
    let mut w = W::new(pips(1, 0, 1), true);
    let a = w.active();
    let (grove, twin) = (w.create(GROVE, a), w.create(TWIN, a));
    let win = w.cast_window();
    assert_eq!(
        w.codes(&win),
        [mana(grove, 0), mana(twin, 0), mana(twin, 1)]
    );
    // Tapped for one mana, the land still pays the rest.
    let next = w.pick(&win, mana(twin, 0));
    assert_eq!(next.kind, DecisionKind::Choose);
    assert_eq!(w.codes(&next), [mana(grove, 0)]);
    let after = w.pick(&next, mana(grove, 0));
    assert_eq!(after.kind, DecisionKind::Priority);
    assert_eq!(w.stack_len(), 1);

    // The same two and {2}{G}: the land, and only the two-mana ability.
    let mut w = W::new(pips(2, 0, 1), true);
    let a = w.active();
    let (grove, twin) = (w.create(GROVE, a), w.create(TWIN, a));
    let win = w.cast_window();
    assert_eq!(w.codes(&win), [mana(grove, 0), mana(twin, 1)]);
}

/// With its condition unmet the second ability is not ready, so the first is
/// the source's only one: listed with no test, and it pays.
#[test]
fn a_source_whose_other_ability_is_not_ready_lists_the_one_it_has() {
    let mut w = W::new(pips(0, 0, 1), true);
    let a = w.active();
    let lone = w.create(LONE, a);
    let win = w.cast_window();
    assert_eq!(w.codes(&win), [mana(lone, 0)]);
    let after = w.pick(&win, mana(lone, 0));
    assert_eq!(after.kind, DecisionKind::Priority);
    assert_eq!(w.stack_len(), 1);
}

/// CR 106.1, 605.3a: a source with one ability per colour offers the colours
/// that pay and no other, alone and beside a land.
#[test]
fn a_source_of_any_colour_lists_the_colours_that_pay() {
    let mut w = W::new(pips(0, 1, 0), true);
    let a = w.active();
    let prism = w.create(PRISM, a);
    let win = w.cast_window();
    assert_eq!(w.codes(&win), [mana(prism, 3)], "{{R}}: red only");
    let after = w.pick(&win, mana(prism, 3));
    assert_eq!(after.kind, DecisionKind::Priority);
    assert_eq!(w.stack_len(), 1);

    // {R}{G} with a green land: the land, and red from the other source
    // (green from it would leave {R} unpaid).
    let mut w = W::new(pips(0, 1, 1), true);
    let a = w.active();
    let (grove, prism) = (w.create(GROVE, a), w.create(PRISM, a));
    let win = w.cast_window();
    assert_eq!(w.codes(&win), [mana(grove, 0), mana(prism, 3)]);

    // {1}{G} with the same two: the land pays {G}, so any colour pays {1}.
    let mut w = W::new(pips(1, 0, 1), true);
    let a = w.active();
    let (grove, prism) = (w.create(GROVE, a), w.create(PRISM, a));
    let win = w.cast_window();
    let all: Vec<u32> = core::iter::once(mana(grove, 0))
        .chain((0..5).map(|i| mana(prism, i)))
        .collect();
    assert_eq!(w.codes(&win), all);
}

/// A total nothing can pay is not this test's business: no ability of the
/// source keeps it payable, so all are listed, as before (the window lists
/// `ABANDON` beside them, CR 601.2h, 734.1). A total the pool already pays
/// lists everything too.
#[test]
fn a_total_no_ability_keeps_payable_lists_them_all() {
    let mut w = W::new(pips(1, 0, 1), true);
    let a = w.active();
    let twin = w.create(TWIN, a);
    let both = [mana(twin, 0), mana(twin, 1)];
    assert_eq!(w.listed(a, pips(3, 0, 0)), both, "{{3}}: unpayable");
    assert_eq!(w.listed(a, pips(0, 1, 0)), both, "{{R}}: unpayable");
    assert_eq!(w.listed(a, pips(2, 0, 0)), [mana(twin, 1)], "{{2}}");
    assert_eq!(w.listed(a, pips(1, 0, 0)), both, "{{1}}: either pays");
    assert_eq!(w.listed(a, pips(0, 0, 0)), both, "the pool pays");
}

/// CR 508.1g-508.1j: the attack-cost window lists the same way. A tax of {2}
/// payable only by the two-mana ability: the window omits the one-mana one,
/// refuses an answer that names it, and the listed one pays the tax.
#[test]
fn the_attack_cost_window_omits_the_dead_end_ability() {
    let mut w = W::new(pips(9, 0, 0), true);
    let a = w.active();
    let taxed = (a + 1) % 4;
    let raider = w.create(RAIDER, a);
    let twin = w.create(TWIN, a);
    w.create(TOLL, taxed);

    let d = w.to(DecisionKind::DeclareAttackers);
    let attack = code(
        class::ATTACK,
        combat::operand(raider.slot, u32::from(taxed)),
    );
    // The one attacker declared, the declaration ends and its cost is locked.
    let mut win = w.pick(&d, attack);
    if win.kind == DecisionKind::DeclareAttackers {
        win = w.pick(&win, code(class::DONE, 0));
    }
    assert_eq!(win.kind, DecisionKind::Choose, "the 508.1i mana window");
    assert_eq!(w.codes(&win), [mana(twin, 1)]);

    let r = w.with(|cx| {
        let f = cx.frame(win.frame).unwrap();
        combat::attack::resume(cx, f, win, mana(twin, 0))
    });
    assert_eq!(r, Err(StepError::OutOfRange));
    assert!(!w.tapped(twin), "a refused answer writes nothing");

    let after = w.pick(&win, mana(twin, 1));
    assert_ne!(
        after.kind,
        DecisionKind::DeclareAttackers,
        "the tax is paid: the declaration does not roll back"
    );
    assert!(w.tapped(twin));
    assert!(w.tapped(raider), "the attacker is declared and tapped");
}

fn cast_listed(cost: Pips, flex: bool, life: Option<i32>, cards: &[u16]) -> bool {
    let mut w = W::new(cost, flex);
    let a = w.active();
    for &c in cards {
        w.create(c, a);
    }
    let d = w.priority();
    if let Some(lp) = life {
        w.g.seats[usize::from(a)].life = lp;
        gx_state::event::EmitDerived::regions(&mut *w.d).bump(gx_state::event::facet::LIFE);
    }
    w.with(|cx| {
        let (mut buf, f) = ([0u32; 32], cx.frame(d.frame).unwrap());
        let mut sink = Sink::all(&mut buf);
        gx_core::legal::enumerate(cx, f, d.kind, &mut sink);
        let n = sink.count() as usize;
        buf[..n].iter().any(|&c| class_of(c) == class::CAST)
    })
}

/// CR 118.3, 119.4, 601.2g, 605.1a: basic + life land lists `{1}{W}` with life,
/// omits it at 0 life, and at 1 life counts only one of two such lands.
#[test]
fn a_life_charging_two_colour_land_pays_a_two_mana_spell() {
    let c = [1, 0, 0, 0, 0, 0, 0, 1];
    for flex in [false, true] {
        assert!(cast_listed(c, flex, None, &[GROVE, CANOPY]), "flex={flex}");
    }
    assert!(!cast_listed(c, true, Some(0), &[GROVE, CANOPY]), "0 life");
    assert!(!cast_listed(c, true, Some(1), &[CANOPY, CANOPY]), "1 life");
}

/// CR 601.2g, 605.1a: two basics + `{1}, {T}: Add {U}{B}` lists `{B}` and `{2}{B}`, not `{3}{B}`.
#[test]
fn a_filter_land_adds_its_net_mana() {
    let board = [GROVE, GROVE, FILTER];
    for (c, want, label) in [
        ([0, 0, 1, 0, 0, 0, 0, 0], true, "{B}"),
        ([0, 0, 1, 0, 0, 0, 0, 2], true, "{2}{B}"),
        ([0, 0, 1, 0, 0, 0, 0, 3], false, "{3}{B}"),
    ] {
        for flex in [false, true] {
            assert_eq!(cast_listed(c, flex, None, &board), want, "{flex} {label}");
        }
    }
}

/// CR 601.2g, 605.1a: net-zero `{1}: Add one mana of any colour` + 1 basic cannot pay `{2}`.
#[test]
fn a_mana_ability_with_no_net_gain_adds_nothing() {
    assert!(!cast_listed(
        pips(2, 0, 0),
        true,
        None,
        &[GROVE, PRISM_COST]
    ));
}

/// Payment agrees with the listing for life lands and filter lands (no dead end or rollback).
#[test]
fn the_window_agrees_with_the_new_listing() {
    let mut w = W::new([1, 0, 0, 0, 0, 0, 0, 1], true);
    let a = w.active();
    let (g, c) = (w.create(GROVE, a), w.create(CANOPY, a));
    let win = w.cast_window();
    assert_eq!(w.codes(&win), [mana(g, 0), mana(c, 0)]);
    let win = w.pick(&win, mana(c, 0));
    let p = w.pick(&win, mana(g, 0));
    assert_eq!(
        (p.kind, w.stack_len(), w.g.seats[a as usize].life),
        (DecisionKind::Priority, 1, 19)
    );

    let mut w = W::new([0, 0, 1, 0, 0, 0, 0, 2], true);
    let a = w.active();
    let (g1, g2, flt) = (w.create(GROVE, a), w.create(GROVE, a), w.create(FILTER, a));
    let mut win = w.cast_window();
    for (want, pick) in [
        // CR 602.2b, 605.3a: the filter may be announced before its mana is there, and the payment
        // can still be finished then (played below).
        (&[mana(g1, 0), mana(g2, 0), mana(flt, 0)][..], mana(g1, 0)),
        (&[mana(g2, 0), mana(flt, 0)][..], mana(flt, 0)),
        (&[mana(g2, 0)][..], mana(g2, 0)),
    ] {
        assert_eq!(w.codes(&win), want);
        win = w.pick(&win, pick);
    }
    assert_eq!((win.kind, w.stack_len()), (DecisionKind::Priority, 1));

    // The filter first: a grove pays for it in its own window, and the other one pays the rest.
    let mut w = W::new([0, 0, 1, 0, 0, 0, 0, 2], true);
    let a = w.active();
    let (g1, g2, flt) = (w.create(GROVE, a), w.create(GROVE, a), w.create(FILTER, a));
    let mut win = w.cast_window();
    let done = code(class::DONE, 0);
    for (want, pick) in [
        (&[mana(g1, 0), mana(g2, 0), mana(flt, 0)][..], mana(flt, 0)),
        (&[mana(g1, 0), mana(g2, 0)][..], mana(g1, 0)),
        (&[mana(g2, 0), done][..], done),
        (&[mana(g2, 0)][..], mana(g2, 0)),
    ] {
        assert_eq!(w.codes(&win), want);
        win = w.pick(&win, pick);
    }
    assert_eq!((win.kind, w.stack_len()), (DecisionKind::Priority, 1));
}

/// CR 119.4, 602.2b, 605.3a: a mana ability whose only cost is 2 life and no
/// `{T}` may be activated again while the life lasts. At 6 life it pays
/// `{R}{R}{R}` (three payments), at 5 it does not; limited to once each turn it
/// pays `{R}` and never `{R}{R}`. Off by the engine point
/// `life-mana-counts-once`, it would count one payment whatever the life.
#[test]
fn a_life_only_mana_ability_counts_each_payment_the_life_covers() {
    for flex in [false, true] {
        let f = format!("flex={flex}");
        assert!(cast_listed(pips(0, 3, 0), flex, Some(6), &[BLOOD]), "6 life {f}");
        assert!(!cast_listed(pips(0, 3, 0), flex, Some(5), &[BLOOD]), "5 life {f}");
        assert!(cast_listed(pips(0, 1, 0), flex, Some(2), &[BLOOD_ONCE]), "once {f}");
        assert!(!cast_listed(pips(0, 2, 0), flex, Some(20), &[BLOOD_ONCE]), "twice {f}");
    }
}

/// The window pays what the listing counts: `{R}{R}{R}` at 7 life is three
/// activations of the life-only ability, and 1 life is left.
#[test]
fn the_window_pays_a_life_only_ability_again_and_again() {
    let mut w = W::new(pips(0, 3, 0), true);
    let a = w.active();
    let blood = w.create(BLOOD, a);
    w.g.seats[usize::from(a)].life = 7;
    let mut win = w.cast_window();
    for _ in 0..3 {
        assert_eq!(win.kind, DecisionKind::Choose, "the mana window");
        assert_eq!(w.codes(&win), [mana(blood, 0)]);
        win = w.pick(&win, mana(blood, 0));
    }
    assert_eq!(
        (win.kind, w.stack_len(), w.g.seats[usize::from(a)].life),
        (DecisionKind::Priority, 1, 1)
    );
}

/// CR 119.4, 601.2g: at 2 life, a `{T}`, 2-life land adding `{C}` and a 2-life
/// `{R}` ability without `{T}` pay a `{R}` cast, by the second: the first
/// land's life is not spent on mana the cast cannot take. Neither pays
/// `{R}{R}` or `{1}{R}` at 2 life, which ask for 4; `{1}{R}` is paid at 4.
/// Off by the engine point `life-spent-on-mana-that-cannot-pay`, the land
/// walked first takes the life and `{R}` is not listed.
#[test]
fn life_is_not_spent_on_mana_the_cast_cannot_take() {
    for flex in [false, true] {
        let f = format!("flex={flex}");
        assert!(cast_listed(pips(0, 1, 0), flex, Some(2), &[DRAIN, BLOOD]), "{{R}} {f}");
        assert!(!cast_listed(pips(0, 2, 0), flex, Some(2), &[DRAIN, BLOOD]), "{{R}}{{R}} {f}");
        assert!(!cast_listed(pips(1, 1, 0), flex, Some(2), &[DRAIN, BLOOD]), "{{1}}{{R}} 2 {f}");
        assert!(cast_listed(pips(1, 1, 0), flex, Some(4), &[DRAIN, BLOOD]), "{{1}}{{R}} 4 {f}");
    }
}

/// CR 106.6, 119.4: at 2 life, a 2-life land whose `{G}` only a subtype's
/// spells take is no reason to leave a 2-life `{C}` land out of a `{1}` cast;
/// `{2}` still asks for 4 life.
#[test]
fn life_is_not_spent_on_restricted_mana_the_cast_cannot_take() {
    for flex in [false, true] {
        let f = format!("flex={flex}");
        assert!(cast_listed(pips(1, 0, 0), flex, Some(2), &[SPRIG, DRAIN]), "{{1}} {f}");
        assert!(!cast_listed(pips(2, 0, 0), flex, Some(2), &[SPRIG, DRAIN]), "{{2}} {f}");
    }
}

/// The window pays what the listing counts: `{R}` at 3 life by the 2-life `{R}`
/// ability (the walk that meets the `{C}` land first has 1 life left for it),
/// with the land left untapped and 1 life left.
#[test]
fn the_window_pays_with_the_life_ability_whose_mana_the_cast_takes() {
    let mut w = W::new(pips(0, 1, 0), true);
    let a = w.active();
    let drain = w.create(DRAIN, a);
    let blood = w.create(BLOOD, a);
    w.g.seats[usize::from(a)].life = 3;
    let win = w.cast_window();
    let win = w.pick(&win, mana(blood, 0));
    assert_eq!(
        (win.kind, w.stack_len(), w.g.seats[usize::from(a)].life, w.tapped(drain)),
        (DecisionKind::Priority, 1, 1, false)
    );
}
