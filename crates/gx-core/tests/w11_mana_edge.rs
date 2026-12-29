//! Restricted mana edge cases (CR 106.6, 107.3a, 601.2f, 601.2g, 605.3a;
//! issue #1426 items 8 and 11):
//!
//! 1. Pooled subtype-restricted mana combined with a self-sacrificing mana
//!    source must not deadlock the payment window with zero legal options.
//! 2. `announce::x_max` must count admitted restricted mana sources when
//!    bounding `X` for a matching spell.
//! 3. Automatic payment (`autopay: true`) must use admitted restricted mana
//!    for matching spells and never tap unadmitted restricted sources for
//!    non-matching spells (both in canonical search and in the > 24 source
//!    greedy fallback).
//!
//! Invented cards only; four seats; every engine call is armed: zero
//! allocations.
//!
//! 4. Ability-only restricted mana ("spend only to activate abilities",
//!    CR 106.6) pays no special action (CR 116.2b, 708.7), no ward trigger
//!    (CR 702.21a) and no `PAY_COST` (CR 118.12): a `COST_ONLY` `Activate`
//!    frame is not an activated ability (#1459 item 33).

gx_alloc::install!();

use core::mem::offset_of;
use gx_view::ce::part::features::Features;

use gx_compile::layout::types::{ARTIFACT, CREATURE};
use gx_core::control::activate::operand;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::land;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, step};
use gx_core::legal::{self, class, class_of, code};
use gx_prog::filter::{Filter, SUBTYPE_CELLS, Subtypes};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, GENERIC, Leg, Pips, Spell, Target, Timing, leg, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::chars::kw;

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

/// Invented card ids (no card-type words).
const SUB1_WELL: u16 = 2;
const SUB2_WELL: u16 = 3;
const SAC_WELL: u16 = 4;
const PLAIN_WELL: u16 = 5;
const SUB1_TWO: u16 = 6;
const SUB1_X_WHITE: u16 = 7;
const SUB1_WHITE: u16 = 8;
const PLAIN_ONE: u16 = 9;
const SUB1_FLEX: u16 = 10;
const ABIL_WELL: u16 = 11;
const FACE_UP_ONE: u16 = 12;
const WARD_ONE: u16 = 13;
const TARGET_BEAST: u16 = 14;
const TOLL_GATE: u16 = 15;

const ROUTINES: u16 = 100;
const SPELLS: u16 = 60;
const DECK: [u16; 20] = [1; 20];

const SUB1: u16 = 1;
const SUB2: u16 = 2;
const CLASS_SUB1: u8 = 64;
const CLASS_SUB2: u8 = 65;
/// "Spend only to activate abilities": spell use none (0), ability use any
/// (1), `gx-compile::routine::mana::class` (CR 106.6).
const CLASS_ABIL: u8 = 1;

const fn word(class: u8, ty: u8, n: u8) -> u32 {
    mana::word(mana::key(class, ty, mana::GENERIC), n)
}

const SUB1_W: [u32; 1] = [word(CLASS_SUB1, 0, 1)];
const SUB1_U: [u32; 1] = [word(CLASS_SUB1, 1, 1)];
const SUB2_W: [u32; 1] = [word(CLASS_SUB2, 0, 1)];
const PLAIN_W: [u32; 1] = [word(0, 0, 1)];
const ABIL_W: [u32; 1] = [word(CLASS_ABIL, 0, 1)];

/// One creature target on the battlefield (CR 115.1).
const CREATURE_ON_BF: [Target; 1] = [Target::plain(1 << 2, CREATURE, false)];

const SAC_SELF: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE_SELF,
    n: 1,
    filter: Filter::ANY,
}];

fn pips(f: impl FnOnce(&mut Pips)) -> Pips {
    let mut p = [0u8; 8];
    f(&mut p);
    p
}

struct Book {
    add: [Op; 3],
    ret: [Op; 1],
    toll: [Op; 8],
}

impl Book {
    fn new() -> Self {
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let mut ret = [Op::ZERO; 1];
        assemble("RET", &mut ret).unwrap();
        let mut toll = [Op::ZERO; 8];
        assemble(
            "PAY_COST r0, #0, #0\nPAY_COST r0, #16, #0\nJUMP_IF_NOT r0, #4\n\
             DRAW ctx.controller, #1\nRET",
            &mut toll,
        )
        .unwrap();
        Self { add, ret, toll }
    }

    fn mana(&self, card: u16, i: u8, consts: &'static [u32], costs: &'static [Leg]) -> Ability<'_> {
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
            costs,
            identity: 0,
            zone: 0,
        }
    }

    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        match (card, i) {
            (SUB1_WELL, 0) => Some(self.mana(card, 0, &SUB1_W, &[])),
            (SUB2_WELL, 0) => Some(self.mana(card, 0, &SUB2_W, &[])),
            (SAC_WELL, 0) => Some(self.mana(card, 0, &PLAIN_W, &SAC_SELF)),
            (PLAIN_WELL, 0) => Some(self.mana(card, 0, &PLAIN_W, &[])),
            (ABIL_WELL, 0) => Some(self.mana(card, 0, &ABIL_W, &[])),
            (SUB1_FLEX, 0) => Some(self.mana(card, 0, &SUB1_W, &[])),
            (SUB1_FLEX, 1) => Some(self.mana(card, 1, &SUB1_U, &[])),
            (TOLL_GATE, 0) => Some(cost_only::gate(&self.toll)),
            _ => None,
        }
    }

    fn spell_of(&self, card: u16) -> Option<Spell<'_>> {
        let (cost, x) = match card {
            SUB1_TWO => (pips(|p| p[GENERIC] = 2), false),
            SUB1_X_WHITE => (pips(|p| p[0] = 1), true),
            SUB1_WHITE => (pips(|p| p[0] = 1), false),
            PLAIN_ONE => (pips(|p| p[GENERIC] = 1), false),
            FACE_UP_ONE => (pips(|p| p[GENERIC] = 1), false),
            TARGET_BEAST => ([0; 8], false),
            _ => return None,
        };
        let targets: &[Target] = if card == TARGET_BEAST {
            &CREATURE_ON_BF
        } else {
            &[]
        };
        Some(Spell {
            cost,
            targets,
            timing: Timing::Sorcery,
            ops: &self.ret,
            regs: 1,
            routine: SPELLS + card,
            x: u8::from(x),
            ..Spell::EMPTY
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let (types, p, t) = match card {
            SUB1_TWO | SUB1_X_WHITE | SUB1_WHITE | PLAIN_ONE | TARGET_BEAST => (CREATURE, 2, 2),
            FACE_UP_ONE => (CREATURE, 1, 1),
            WARD_ONE => (CREATURE, 2, 2),
            SUB1_WELL | SUB2_WELL | SAC_WELL | PLAIN_WELL | SUB1_FLEX | ABIL_WELL | TOLL_GATE => {
                (ARTIFACT, 0, 0)
            }
            _ => (0, 0, 0),
        };
        let keywords = if card == WARD_ONE { kw::WARD } else { 0 };
        Face {
            types,
            power: p,
            toughness: t,
            keywords,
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
        self.spell_of(r.checked_sub(SPELLS)?)
    }

    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card, i)
    }

    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let k = r.checked_sub(ROUTINES)?;
        self.ability_of(k / 8, (k % 8) as u8)
    }

    fn cost_ability(&self, key: u16) -> Option<Ability<'_>> {
        (key == ROUTINES + TOLL_GATE * 8).then(|| cost_only::toll_cost(&self.ret))
    }

    fn ward_cost(&self, card: u16, _: u8) -> Pips {
        if card == WARD_ONE {
            pips(|p| p[GENERIC] = 1)
        } else {
            [0; 8]
        }
    }

    fn features(&self) -> Features {
        Features {
            flex_mana: true,
            ..Features::NONE
        }
    }

    fn has_restricted_mana(&self) -> bool {
        true
    }

    fn subtypes(&self, card: u16, _: u8) -> Subtypes {
        match card {
            SUB1_TWO | SUB1_X_WHITE | SUB1_WHITE => [SUB1, 0, 0, 0, 0, 0],
            _ => [0; SUBTYPE_CELLS],
        }
    }

    fn mana_only(&self) -> &[gx_prog::mana_only::Row] {
        use gx_prog::mana_only::{Row, of_subtype};
        const { &[Row::spells(of_subtype(SUB1)), Row::spells(of_subtype(SUB2))] }
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    next_slot: u32,
}

impl World {
    fn new(autopay: bool) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
            next_slot: 300,
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay }).unwrap();
        });
        w
    }

    fn active(&self) -> u8 {
        self.g.header.seat_fields[offset_of!(SeatHeader, active)]
    }

    fn put_battlefield(&mut self, seat: u8, card: u16) -> u16 {
        let slot = self.next_slot;
        self.next_slot += 1;
        let to = pack_dest(zone::battlefield(4), Pos::Bottom);
        let o = self.create(slot, to, card, seat);
        self.g.slots[usize::from(o)].set_controller(seat);
        self.g.slots[usize::from(o)].status &= !status::SICK;
        o
    }

    fn put_hand(&mut self, seat: u8, card: u16) -> u16 {
        let slot = self.next_slot;
        self.next_slot += 1;
        let to = pack_dest(zone::hand(usize::from(seat)), Pos::Bottom);
        self.create(slot, to, card, seat)
    }

    fn create(&mut self, slot: u32, to: u32, card: u16, owner: u8) -> u16 {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot, to, Cause::Create)
                .with_b(u32::from(card) | u32::from(owner) << 24);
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

    /// Advances to the active seat's first precombat main phase priority.
    fn main_priority(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                panic!("expected decision, got {o:?}");
            };
            // cursor == 3 is PrecombatMain (0=Untap, 1=Upkeep, 2=Draw, 3=Main1).
            if d.kind == DecisionKind::Priority
                && d.seat == self.active()
                && self.g.turn_plan.cursor == 3
            {
                return d;
            }
            let pick = if d.kind == DecisionKind::Mulligan {
                self.index(&d, code(class::KEEP, 0)).unwrap_or(0)
            } else {
                self.index(&d, code(class::PASS, 0)).unwrap_or(0)
            };
            o = self.apply(&d, pick);
        }
        panic!("no main phase priority");
    }

    fn index(&mut self, d: &Decision, want: u32) -> Option<u16> {
        (0..d.count).find(|&i| self.code(d, i) == want)
    }

    fn cast_at(&mut self, d: &Decision) -> u16 {
        (0..d.count)
            .find(|&i| class_of(self.code(d, i)) == class::CAST)
            .expect("a cast is offered")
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

    fn tapped(&self, slot: u16) -> bool {
        self.g.slots[usize::from(slot)].status & status::TAPPED != 0
    }

    fn in_zone(&self, slot: u16, z: u8) -> bool {
        self.g.slots[usize::from(slot)].zone == z
    }
}

fn tap(slot: u16, i: u8) -> u32 {
    code(class::MANA, operand(slot, i))
}
/// CR 106.6, 601.2g, 605.3a (#1426 item 8): pooled subtype-restricted mana
/// combined with a self-sacrificing mana source must list the sacrificing
/// mana ability in `stage::MANA` instead of posing 0 options and deadlocking.
#[test]
fn restricted_pool_plus_sacrificing_source_does_not_deadlock_mana_window() {
    // Case 1: Only the sacrificing source remains untapped after pooling 1
    // class-64 {W} — on origin/main this deadlocks with dec.count == 0.
    let mut w = World::new(false);
    let mut sub_wells = [0u16; 4];
    let mut sac_wells = [0u16; 4];
    let mut spells = [0u16; 4];
    for s in 0..4u8 {
        sub_wells[usize::from(s)] = w.put_battlefield(s, SUB1_WELL);
        sac_wells[usize::from(s)] = w.put_battlefield(s, SAC_WELL);
        spells[usize::from(s)] = w.put_hand(s, SUB1_TWO);
    }

    let armed = gx_alloc::check::arm();
    let d = w.main_priority();
    let seat = d.seat;
    let sub_well = sub_wells[usize::from(seat)];
    let sac = sac_wells[usize::from(seat)];
    let spell = spells[usize::from(seat)];

    // Pool 1 class-64 {W} by tapping sub_well (leaving only sac untapped).
    let tap_sub = w.index(&d, tap(sub_well, 0)).expect("sub_well taps");
    let Outcome::Decision(d) = w.apply(&d, tap_sub) else {
        panic!("expected priority after tapping sub_well");
    };
    assert_eq!(w.pool_units(seat), 1);

    let cast_idx = w.cast_at(&d);
    let Outcome::Decision(win) = w.apply(&d, cast_idx) else {
        panic!("expected mana window decision");
    };
    assert_eq!((win.kind, win.topic), (DecisionKind::Choose, Topic::Mana));
    assert!(
        win.count > 0,
        "stage::MANA deadlocked with 0 options: {win:?}"
    );
    let sac_pick = w
        .index(&win, tap(sac, 0))
        .expect("sacrificing mana ability must be offered in stage::MANA");

    let mut next = w.apply(&win, sac_pick);
    if let Outcome::Decision(d2) = next
        && d2.kind == DecisionKind::Choose
        && d2.topic == Topic::Mana
    {
        let done = w
            .index(&d2, code(class::DONE, 0))
            .expect("DONE(0) must be offered once pool pays");
        next = w.apply(&d2, done);
    }
    let Outcome::Decision(mut p) = next else {
        panic!("expected priority after payment, got {next:?}");
    };
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, seat));
    assert_eq!((w.stack_len(), w.pool_units(seat)), (1, 0));
    assert!(w.in_zone(sac, zone::graveyard(usize::from(seat))));

    // Pass all 4 seats' priority so the spell resolves cleanly onto the board.
    for _ in 0..4 {
        let pass = w.index(&p, code(class::PASS, 0)).expect("pass");
        let Outcome::Decision(d_next) = w.apply(&p, pass) else {
            panic!("expected priority");
        };
        p = d_next;
    }
    assert_eq!(w.stack_len(), 0);
    assert!(w.in_zone(spell, zone::battlefield(4)));
    assert_eq!(armed.disarm(), 0);

    // Case 2: Same setup plus an extra untapped non-matching restricted source
    // so the mana window stays open after sacrificing and explicitly offers DONE(0).
    let mut w = World::new(false);
    let mut sub_wells = [0u16; 4];
    let mut sac_wells = [0u16; 4];
    let mut spells = [0u16; 4];
    for s in 0..4u8 {
        sub_wells[usize::from(s)] = w.put_battlefield(s, SUB1_WELL);
        sac_wells[usize::from(s)] = w.put_battlefield(s, SAC_WELL);
        w.put_battlefield(s, SUB2_WELL);
        spells[usize::from(s)] = w.put_hand(s, SUB1_TWO);
    }

    let armed = gx_alloc::check::arm();
    let d = w.main_priority();
    let seat = d.seat;
    let tap_sub = w
        .index(&d, tap(sub_wells[usize::from(seat)], 0))
        .expect("sub_well taps");
    let Outcome::Decision(d) = w.apply(&d, tap_sub) else {
        panic!("expected priority");
    };
    let cast_idx = w.cast_at(&d);
    let Outcome::Decision(win) = w.apply(&d, cast_idx) else {
        panic!("expected mana window");
    };
    let sac_pick = w
        .index(&win, tap(sac_wells[usize::from(seat)], 0))
        .expect("sacrificing mana ability must be offered");
    let Outcome::Decision(win2) = w.apply(&win, sac_pick) else {
        panic!("expected mana window after sacrifice");
    };
    assert_eq!((win2.kind, win2.topic), (DecisionKind::Choose, Topic::Mana));
    let done = w
        .index(&win2, code(class::DONE, 0))
        .expect("DONE(0) must be offered after sacrificing");
    let Outcome::Decision(mut p) = w.apply(&win2, done) else {
        panic!("expected priority after DONE(0)");
    };
    assert_eq!((w.stack_len(), w.pool_units(seat)), (1, 0));
    for _ in 0..4 {
        let pass = w.index(&p, code(class::PASS, 0)).expect("pass");
        let Outcome::Decision(d_next) = w.apply(&p, pass) else {
            panic!("expected priority");
        };
        p = d_next;
    }
    assert!(w.in_zone(spells[usize::from(seat)], zone::battlefield(4)));
    assert_eq!(armed.disarm(), 0);
}

/// CR 106.6, 107.3a, 601.2f (#1426 item 11): `{X}{W}` creature of subtype 1
/// with 1 unrestricted `{W}` source and 3 subtype-1-restricted `{W}` sources
/// must offer `X = 3` (not clamped to `X = 0`).
#[test]
fn x_spell_of_matching_subtype_counts_restricted_mana_in_x_max() {
    let mut w = World::new(false);
    for s in 0..4u8 {
        w.put_battlefield(s, PLAIN_WELL);
        w.put_battlefield(s, SUB1_WELL);
        w.put_battlefield(s, SUB1_WELL);
        w.put_battlefield(s, SUB1_WELL);
        w.put_hand(s, SUB1_X_WHITE);
    }

    let armed = gx_alloc::check::arm();
    let d = w.main_priority();
    let cast_idx = w.cast_at(&d);
    let Outcome::Decision(ask_x) = w.apply(&d, cast_idx) else {
        panic!("expected X announcement decision");
    };
    assert_eq!(
        (ask_x.kind, ask_x.topic),
        (DecisionKind::Choose, Topic::Announce)
    );
    assert!(
        w.index(&ask_x, code(class::CHOOSE, 3)).is_some(),
        "X = 3 must be offered (count was {})",
        ask_x.count
    );
    assert_eq!(ask_x.count, 4, "X options must be 0, 1, 2, 3");
    assert_eq!(armed.disarm(), 0);
}

/// CR 106.6, 601.2g, 605.3a (#1426 item 11):
/// (a) Under `autopay: true`, a matching subtype-1 `{W}` spell auto-taps a
///     subtype-1-restricted `{W}` source (fixed and flex) and pays without
///     opening the manual window.
/// (b) Under `autopay: true` with > 24 sources forcing the greedy fallback
///     (lowest slot = subtype-1-restricted `{W}`, next slot = unrestricted
///     `{W}`), casting a `{1}` non-subtype-1 spell taps the unrestricted
///     source and NEVER taps the restricted source.
#[test]
fn autopay_pays_matching_spell_with_restricted_mana_and_never_taps_restricted_for_non_matching() {
    // (a1) Matching subtype-1 spell with fixed restricted source under autopay.
    let mut w = World::new(true);
    let mut r_srcs = [0u16; 4];
    for s in 0..4u8 {
        r_srcs[usize::from(s)] = w.put_battlefield(s, SUB1_WELL);
        w.put_hand(s, SUB1_WHITE);
    }

    let armed = gx_alloc::check::arm();
    let d = w.main_priority();
    let seat = d.seat;
    let cast_idx = w.cast_at(&d);
    let Outcome::Decision(p) = w.apply(&d, cast_idx) else {
        panic!("expected priority after autopay");
    };
    assert_eq!(
        p.kind,
        DecisionKind::Priority,
        "autopay must pay matching spell using restricted source without opening mana window"
    );
    assert!(
        w.tapped(r_srcs[usize::from(seat)]),
        "restricted source must be tapped"
    );
    assert_eq!((w.stack_len(), w.pool_units(seat)), (1, 0));
    assert_eq!(armed.disarm(), 0);

    // (a2) Matching subtype-1 spell with flexible restricted source under autopay.
    let mut w = World::new(true);
    let mut flex_srcs = [0u16; 4];
    for s in 0..4u8 {
        flex_srcs[usize::from(s)] = w.put_battlefield(s, SUB1_FLEX);
        w.put_hand(s, SUB1_WHITE);
    }

    let armed = gx_alloc::check::arm();
    let d = w.main_priority();
    let seat = d.seat;
    let cast_idx = w.cast_at(&d);
    let Outcome::Decision(p) = w.apply(&d, cast_idx) else {
        panic!("expected priority after flex autopay");
    };
    assert_eq!(
        p.kind,
        DecisionKind::Priority,
        "autopay must pay matching spell using flex restricted source"
    );
    assert!(
        w.tapped(flex_srcs[usize::from(seat)]),
        "flex restricted source must be tapped"
    );
    assert_eq!((w.stack_len(), w.pool_units(seat)), (1, 0));
    assert_eq!(armed.disarm(), 0);

    // (b1) Non-matching spell with <= 24 sources (canonical search): lowest
    // slot is subtype-1-restricted, next slot is unrestricted.
    let mut w = World::new(true);
    let mut r_srcs = [0u16; 4];
    let mut u_srcs = [0u16; 4];
    for s in 0..4u8 {
        r_srcs[usize::from(s)] = w.put_battlefield(s, SUB1_WELL);
        u_srcs[usize::from(s)] = w.put_battlefield(s, PLAIN_WELL);
        w.put_hand(s, PLAIN_ONE);
    }

    let armed = gx_alloc::check::arm();
    let d = w.main_priority();
    let seat = d.seat;
    let cast_idx = w.cast_at(&d);
    let Outcome::Decision(p) = w.apply(&d, cast_idx) else {
        panic!("expected priority after canonical autopay");
    };
    assert_eq!(p.kind, DecisionKind::Priority);
    assert!(
        !w.tapped(r_srcs[usize::from(seat)]),
        "canonical autopay must never tap restricted source for non-matching spell"
    );
    assert!(
        w.tapped(u_srcs[usize::from(seat)]),
        "unrestricted source must be tapped"
    );
    assert_eq!((w.stack_len(), w.pool_units(seat)), (1, 0));
    assert_eq!(armed.disarm(), 0);

    // (b2) Non-matching spell with > 24 sources forcing the greedy fallback:
    // lowest slot = subtype-1-restricted `{W}`, next 25 slots = unrestricted
    // `{W}` (26 total sources > plan::MAX_CANDS == 24).
    let mut w = World::new(true);
    let mut r_srcs = [0u16; 4];
    let mut u_firsts = [0u16; 4];
    for s in 0..4u8 {
        r_srcs[usize::from(s)] = w.put_battlefield(s, SUB1_WELL);
        u_firsts[usize::from(s)] = w.put_battlefield(s, PLAIN_WELL);
        for _ in 0..24 {
            w.put_battlefield(s, PLAIN_WELL);
        }
        w.put_hand(s, PLAIN_ONE);
    }

    let armed = gx_alloc::check::arm();
    let d = w.main_priority();
    let seat = d.seat;
    let cast_idx = w.cast_at(&d);
    let Outcome::Decision(p) = w.apply(&d, cast_idx) else {
        panic!("expected priority after greedy fallback autopay");
    };
    assert_eq!(p.kind, DecisionKind::Priority);
    assert!(
        !w.tapped(r_srcs[usize::from(seat)]),
        "greedy autopay must NEVER tap restricted source (slot {}) for non-matching spell",
        r_srcs[usize::from(seat)]
    );
    assert!(
        w.tapped(u_firsts[usize::from(seat)]),
        "greedy autopay must tap first unrestricted source (slot {})",
        u_firsts[usize::from(seat)]
    );
    assert_eq!((w.stack_len(), w.pool_units(seat)), (1, 0));
    assert_eq!(armed.disarm(), 0);
}

#[path = "w11_mana_edge/cost_only.rs"]
mod cost_only;
