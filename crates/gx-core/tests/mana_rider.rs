//! Rider mana units (class >= 128; CR 106.6, 601.2h, 400.7, 611.2c, 702.10, 205.3, 707.10).

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT};
use gx_core::control::activate::operand;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::step::id as step_id;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, cast, step};
use gx_core::legal::{self, class, code};
use gx_core::mana::rider::{GRANT_EOT, GRANT_INDEF, class as rclass};
use gx_prog::mana_only as only;
use gx_prog::mana_rider::{Mark, Row, gives};
use gx_core::mana::{admits, plan};
use gx_core::marks::link;
use gx_prog::filter::{Filter, Subtypes, atom, cmp};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, Pips, Spell, Timing};
use gx_state::event::{Event, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Program};
use gx_view::chars::{self, kw};
use gx_view::derive::{Buffer, ViewId};

type S = n4::Store;
type D = n4::Derived;
type C<'a, 'e> = Ctx<'a, 'e, Undo, (), S, StoreRng>;

const R: u8 = 3;
const RED: Pips = [0, 0, 0, 1, 0, 0, 0, 0];
const DECK: [u16; 20] = [1; 20];
const TWO: Pips = [0, 0, 0, 1, 0, 0, 0, 1];
/// A row that says nothing of where its mana came from.
const NOWHERE: Mark = Mark { of: 0, from: 0 };

/// The test program's table: haste for any creature spell until end of turn
/// (row 0), for as long as it stays (1), for a creature spell of subtype 1 (2).
const fn row(spells: Filter, gives: u8) -> Row {
    Row { spells: Some(spells), gives, routine: 0, mark: NOWHERE }
}
/// A creature of subtype 1.
const fn goblin_creature() -> Filter {
    let mut f = only::of_types(CREATURE);
    f.atoms[1] = only::of_subtype(1).atoms[0];
    f.atoms_n = 2;
    f.with_needs()
}
/// A trigger for a spell of mana value `n` or more.
const fn from_value(n: i16, routine: u16) -> Row {
    let spells = Some(only::one(atom::MANA_VALUE, cmp::GE, n));
    Row { spells, gives: gives::NONE, routine, mark: NOWHERE }
}
const ROWS: [Row; 7] = [
    row(only::of_types(CREATURE), gives::HASTE_EOT),
    row(only::of_types(CREATURE), gives::HASTE_INDEF),
    row(goblin_creature(), gives::HASTE_EOT),
    // A trigger for a spell of mana value 2 or more (3) and 3 or more (4).
    from_value(2, 90),
    from_value(3, 91),
    // A counter for a creature spell (5), and that it can't be countered (6).
    row(only::of_types(CREATURE), gives::COUNTER),
    row(only::of_types(CREATURE), gives::CANT_BE_COUNTERED),
];
const RW: [[u32; 1]; 7] = [
    [mana::word(mana::key(rclass(0), R, 2), 1)],
    [mana::word(mana::key(rclass(1), R, 2), 1)],
    [mana::word(mana::key(rclass(2), R, 2), 1)],
    [mana::word(mana::key(rclass(3), R, 2), 1)],
    [mana::word(mana::key(rclass(4), R, 2), 1)],
    [mana::word(mana::key(rclass(5), R, 2), 1)],
    [mana::word(mana::key(rclass(6), R, 2), 1)],
];

fn pool_of(u: &[(u8, u8)]) -> [u32; mana::CELLS] {
    let mut c = [0u32; mana::CELLS];
    for (i, &(cl, n)) in u.iter().enumerate() {
        c[i] = mana::word(mana::key(cl, R, mana::GENERIC), n);
    }
    c
}

#[test]
fn admits_plan_and_restricted_preference() {
    for row in [0u8, 1, 2, 63, 127] {
        let k = mana::key(rclass(row), R, mana::GENERIC);
        assert!(admits(0, k) && admits(2, k) && admits(u128::MAX, k));
    }
    let pool = pool_of(&[(rclass(0), 1)]);
    let armed = gx_alloc::check::arm();
    assert_eq!(
        plan(&pool, &[0, 0, 0, 0, 0, 0, 0, 1], 0).map(|t| t[0]),
        Some(1)
    );
    assert_eq!(armed.disarm(), 0);
    // Rider is not restricted: plain cell 0 beats rider cell 1; class 1 beats both.
    let t = plan(&pool_of(&[(0, 1), (rclass(0), 1)]), &RED, 2).unwrap();
    assert_eq!((t[0], t[1]), (1, 0));
    let t = plan(&pool_of(&[(0, 1), (rclass(1), 1), (1, 1)]), &RED, 2).unwrap();
    assert_eq!((t[0], t[1], t[2]), (0, 0, 1));
}

// Cards: 2=Goblin creature, 3=Elf creature, 4=Goblin enchantment, 5=Rider stone artifact,
// 6=Goblin creature that costs two.
struct Book([Op; 3], [Op; 1]);
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let types = [0, 0, CREATURE, CREATURE, ENCHANTMENT, ARTIFACT, CREATURE][usize::from(c).min(6)];
        Face {
            types,
            power: 2,
            toughness: 2,
            mana_value: if c == 6 { 2 } else { 0 },
            ..Face::default()
        }
    }
    fn subtypes(&self, c: u16, _: u8) -> Subtypes {
        [[0; gx_prog::filter::SUBTYPE_CELLS], [0; gx_prog::filter::SUBTYPE_CELLS], [1, 0, 0, 0, 0, 0], [2, 0, 0, 0, 0, 0], [1, 0, 0, 0, 0, 0], [0; gx_prog::filter::SUBTYPE_CELLS], [1, 0, 0, 0, 0, 0]]
            [usize::from(c).min(6)]
    }
    fn mana_riders(&self) -> &[Row] {
        &ROWS
    }
    fn spell(&self, c: u16, f: u8) -> Option<Spell<'_>> {
        (f == 0 && ((2..=4).contains(&c) || c == 6)).then_some(Spell {
            cost: if c == 6 { TWO } else { RED },
            timing: Timing::Sorcery,
            ops: &self.1,
            regs: 1,
            routine: 60 + c,
            ..Spell::EMPTY
        })
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell(r.checked_sub(60)?, 0)
    }
    fn ability(&self, c: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let effect = Spell {
            ops: &self.0,
            consts: RW.get(usize::from(i))?,
            routine: 100 + u16::from(i),
            regs: 1,
            ..Spell::EMPTY
        };
        (c == 5).then_some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: true,
            effect,
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        self.ability(5, 0, u8::try_from(r.checked_sub(100)?).ok()?)
    }
}

struct W {
    g: Box<S>,
    d: Box<D>,
    x: Box<Scratch>,
    b: Book,
}
impl W {
    fn cx<T>(&mut self, f: impl FnOnce(&mut C<'_, '_>) -> T) -> T {
        let (mut r, mut l) = (StoreRng, ());
        let mut e = Env::new(&mut r, &self.b, &mut *self.x);
        f(&mut Ctx::new(&mut *self.g, &mut *self.d, &mut l, &mut e))
    }
    fn mv(&mut self, a: u32, z: u8, c: u16, cause: Cause) -> usize {
        self.cx(|cx| {
            let ev = Event::zone_move(cx.batch().unwrap(), a, pack_dest(z, Pos::Bottom), cause)
                .with_b(u32::from(c));
            cx.emit_with(&ev, &[]).unwrap().slot as usize
        })
    }
    fn run(&mut self, act: Option<(&Decision, u16)>) -> Decision {
        let mut r = StoreRng;
        let mut e = Env::new(&mut r, &self.b, &mut *self.x);
        let o = match act {
            Some((d, i)) => {
                apply::<Undo, (), _, _>(&mut *self.g, &mut *self.d, &mut (), &mut e, d.tag, i)
            }
            None => step::<Undo, (), _, _>(&mut *self.g, &mut *self.d, &mut (), &mut e),
        };
        let Outcome::Decision(d) = o.unwrap() else {
            panic!()
        };
        d
    }
    fn pick(&mut self, d: &Decision, want: u32) -> Decision {
        let i = (0..d.count)
            .find(|&i| {
                self.cx(|c| {
                    let f = c.frame(d.frame).unwrap();
                    legal::nth(c, f, d.kind, u32::from(i)).unwrap()
                }) == want
            })
            .unwrap();
        self.run(Some((d, i)))
    }
    fn main1(&mut self, seat: u8) -> Decision {
        let (mut d, sk) = (self.run(None), zone::stack(4) as usize);
        while (
            d.kind,
            self.g.turn_plan.cursor,
            self.g.turn_plan.active,
            d.seat,
            self.g.zones[sk].len,
        ) != (DecisionKind::Priority, step_id::MAIN1, seat, seat, 0)
        {
            d = self.run(Some((&d, 0)));
        }
        d
    }
    fn cast(&mut self, d: &Decision, st: u16, ab: u8, sl: usize) -> Decision {
        let d = self.pick(d, code(class::MANA, operand(st, ab)));
        let mut d = self.pick(&d, code(class::CAST, cast::operand(sl as u16, 0, 0)));
        for _ in 0..4 {
            d = self.run(Some((&d, 0)));
        }
        d
    }
    fn obj(&self, sl: usize) -> u32 {
        ObjRef::from_u32(sl as u32 | u32::from(self.g.slots[sl].incarnation) << 16).to_u32()
    }
    fn haste(&mut self, sl: usize) -> bool {
        self.cx(|c| {
            c.pull(ViewId::Chars).unwrap();
            chars::get(&c.d.view(), sl).is_some_and(|e| chars::keywords(&e) & kw::HASTE != 0)
        })
    }
}

/// A started four-seat game: the rider stone on the battlefield under seat 0 (slot
/// returned), the cards `hand` in seat 0's hand (slots returned).
fn world<const N: usize>(hand: [u16; N]) -> (W, u16, [usize; N]) {
    let (mut a, mut r) = ([Op::ZERO; 3], [Op::ZERO; 1]);
    assemble("ADD_MANA ctx.controller, k0\nRET", &mut a).unwrap();
    assemble("RET", &mut r).unwrap();
    let mut w = W {
        g: Box::new(S::EMPTY),
        d: Box::new(D::ZERO),
        x: Box::new(Scratch::ZERO),
        b: Book(a, r),
    };
    w.g.set_rng(&Xoshiro256::from_seed(7));
    let dk: [&[u16]; 4] = [&DECK; 4];
    let setup = Setup {
        decks: &dk,
        life: 20,
        format: 0,
    };
    w.cx(|c| game::start_with(c, &setup, Options { autopay: true }).unwrap());
    let st = w.mv(300, zone::battlefield(4), 5, Cause::Create) as u16;
    w.g.slots[st as usize].set_controller(0);
    let mut hs = [0; N];
    for (k, &c) in hand.iter().enumerate() {
        hs[k] = w.mv(310 + k as u32, zone::hand(0), c, Cause::Create);
    }
    (w, st, hs)
}

#[test]
fn indefinite_subtype_and_copy_riders() {
    let (mut w, st, hs) = world([2, 2, 3, 4, 2]);
    let d = w.main1(0);
    let armed = gx_alloc::check::arm();
    let d = w.cast(&d, st, 1, hs[0]);
    assert_eq!(armed.disarm(), 0);
    let d = [1, 2, 3]
        .into_iter()
        .fold(d, |d, k| w.cast(&d, st, 2, hs[k]));
    let d = w.pick(&d, code(class::MANA, operand(st, 0)));
    let mut d = w.pick(&d, code(class::CAST, cast::operand(hs[4] as u16, 0, 0)));
    let o4 = w.obj(hs[4]);
    assert!(w.g.links.iter().enumerate().any(|(k, l)| {
        w.g.links_free[k / 32] & (1 << (k % 32)) == 0
            && (l.owner, l.link, l.value) == (o4, link::MANA_RIDER, GRANT_EOT)
    }));
    w.g.slots[hs[4]].status |= status::COPY;
    for _ in 0..4 {
        d = w.run(Some((&d, 0)));
    }
    assert_eq!(hs.map(|s| w.haste(s)), [true, true, false, false, false]);
    let d = w.main1(1);
    assert_eq!((w.haste(hs[0]), w.haste(hs[1])), (true, false));
    w.mv(w.obj(hs[0]), zone::graveyard(0), 0, Cause::Effect);
    let _ = w.run(Some((&d, 0)));
    assert!((0..w.g.ce.len()).all(|k| w.g.ce_free[k / 32] & (1 << (k % 32)) != 0));
}

/// The live rows of `w`'s links that mark rider mana (`link`).
fn marks(w: &W, link: u16) -> Vec<(u32, u16)> {
    (0..w.g.links.len())
        .filter(|&k| w.g.links_free[k / 32] & (1 << (k % 32)) == 0)
        .map(|k| &w.g.links[k])
        .filter(|l| l.link == link)
        .map(|l| (l.owner, l.value))
        .collect()
}

/// Two units of two rows pay one spell (CR 106.6, 400.7): both rows mark it, and the
/// permanent it becomes has the haste once, for as long as it stays (CR 611.2c).
#[test]
fn two_riders_on_one_spell_give_haste_once() {
    let (mut w, st, hs) = world([6]);
    let d = w.main1(0);
    let d = w.pick(&d, code(class::MANA, operand(st, 0)));
    let d = w.pick(&d, code(class::MANA, operand(st, 1)));
    let mut d = w.pick(&d, code(class::CAST, cast::operand(hs[0] as u16, 0, 0)));
    let o = w.obj(hs[0]);
    assert_eq!(marks(&w, link::MANA_RIDER), [(o, GRANT_EOT | GRANT_INDEF)]);
    for _ in 0..4 {
        d = w.run(Some((&d, 0)));
    }
    assert!(w.haste(hs[0]));
    let live = |w: &W| (0..w.g.ce.len()).filter(|k| w.g.ce_free[k / 32] & (1 << (k % 32)) == 0).count();
    assert_eq!(live(&w), 1, "one grant, not two");
    let d = w.main1(1);
    let _ = w.run(Some((&d, 0)));
    assert!(w.haste(hs[0]), "the longer grant outlasts the turn");
}

/// A cast taken back (CR 734.1) leaves no mark on the spell and gives the unit back
/// to the pool as it was, rider included.
#[test]
fn a_cast_taken_back_leaves_no_mark_and_keeps_the_unit() {
    let (mut w, st, hs) = world([2]);
    let d = w.main1(0);
    let d = w.pick(&d, code(class::MANA, operand(st, 0)));
    let pool = |w: &W| {
        (0..mana::CELLS)
            .map(|i| mana::cell(&w.g.seats[0].mana_pool, i))
            .filter(|&c| mana::count(c) > 0)
            .map(|c| (mana::class(mana::key_of(c)), mana::count(c)))
            .collect::<Vec<_>>()
    };
    let before = pool(&w);
    assert_eq!(before, [(rclass(0), 1)]);
    let _ = d;
    // Begin the cast and step it to just after the payment, then take it back.
    let live = w.cx(|c| {
        cast::begin(c, 0, cast::operand(hs[0] as u16, 0, 0)).unwrap();
        loop {
            let f = c.top().filter(|f| f.kind == gx_core::control::FrameKind::Cast);
            let f = f.expect("the payment marks the spell before the cast ends");
            cast::run(c, f).unwrap();
            if (0..c.g.links.len()).any(|k| c.g.links_free[k / 32] & (1 << (k % 32)) == 0) {
                break;
            }
        }
        let f = c.top().expect("the cast frame");
        cast::abandon(c, f).unwrap();
        true
    });
    assert!(live);
    assert!(marks(&w, link::MANA_RIDER).is_empty());
    assert_eq!(pool(&w), before);
}

/// A rider for a mana value (CR 106.6, 202.3): a unit spent on a spell of that value or
/// more marks it for the trigger, once for each unit; a lower value, or the same spell
/// under a row that asks for more, marks nothing.
#[test]
fn a_mana_value_rider_marks_only_a_spell_of_that_value_or_more() {
    let spend = |card: u16, rows: [u8; 2]| {
        let (mut w, st, hs) = world([card]);
        let mut d = w.main1(0);
        for &r in rows.iter().take(if card == 6 { 2 } else { 1 }) {
            d = w.pick(&d, code(class::MANA, operand(st, r)));
        }
        let _ = w.pick(&d, code(class::CAST, cast::operand(hs[0] as u16, 0, 0)));
        (marks(&w, link::MANA_WHEN_SPENT), w.obj(hs[0]))
    };
    let (m, o) = spend(6, [3, 3]);
    assert_eq!(m, [(o, 3 | 2 << 8)], "two units spent on a spell of value 2");
    let (m, _) = spend(6, [4, 4]);
    assert_eq!(m, [], "value 2 is below 3");
    let (m, _) = spend(2, [3, 3]);
    assert_eq!(m, [], "value 0 is below 2");
}

/// What a unit gives the spell itself (CR 614.1c, 101.2): a +1/+1 counter for each unit to enter with, or that
/// it can't be countered; a spell the row does not count for gets neither.
#[test]
fn a_unit_gives_a_counter_or_that_it_cant_be_countered() {
    let spend = |card: u16, rows: &[u8]| {
        let (mut w, st, hs) = world([card]);
        let mut d = w.main1(0);
        for &r in rows {
            d = w.pick(&d, code(class::MANA, operand(st, r)));
        }
        let _ = w.pick(&d, code(class::CAST, cast::operand(hs[0] as u16, 0, 0)));
        let o = w.obj(hs[0]);
        let of = |l| marks(&w, l).into_iter().filter(|m| m.0 == o).map(|m| m.1).collect::<Vec<_>>();
        (of(link::ENTERS_WITH_PLUS), of(link::SPELL_UNCOUNTERABLE))
    };
    assert_eq!(spend(6, &[5, 5]), (vec![2], vec![]), "one counter for each unit");
    assert_eq!(spend(6, &[5, 6]), (vec![1], vec![1]));
    assert_eq!(spend(4, &[5]), (vec![], vec![]), "an enchantment is no creature spell");
}
