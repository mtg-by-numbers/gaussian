//! A mana ability that costs mana, paid inside a payment, spends the unit the
//! total being paid needs least (CR 601.2g, 605.3a; #4521). Invented cards.

gx_alloc::install!();

use gx_core::control::game::{self, Options};
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, class, class_of};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, GENERIC, Pips, Spell, Timing, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_state::{journal::Undo, rng::Xoshiro256, scratch::n4::Scratch, store::n4};
use gx_view::ce::part::{Face, Program, features::Features};

const SPELL: u16 = 1;
const MOUNTAIN: u16 = 2; // "{T}: Add {R}"
const SWAMP: u16 = 3; // "{T}: Add {B}"
const FOREST: u16 = 4; // "{T}: Add {G}"
const SIGNET: u16 = 5; // "{1}, {T}: Add {B}{R}"
const LANDS: [u16; 3] = [SWAMP, MOUNTAIN, FOREST];

const fn unit(ty: u8) -> u32 {
    mana::word(mana::key(0, ty, mana::GENERIC), 1)
}
const CONSTS: [[u32; 2]; 3] = [[unit(2), 0], [unit(3), 0], [unit(4), 0]];
const SIGNET_CONSTS: [u32; 2] = [unit(2), unit(3)];

struct Book {
    one: [Op; 2],
    two: [Op; 3],
    done: [Op; 1],
    cost: Pips,
}
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let mut f = Face::default();
        f.types = match c {
            MOUNTAIN | SWAMP | FOREST => gx_compile::layout::types::LAND,
            SIGNET => gx_compile::layout::types::ARTIFACT,
            SPELL => gx_compile::layout::types::INSTANT,
            _ => return f,
        };
        f.name = u32::from(c);
        f
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        let mut s = (c == SPELL).then_some(Spell::EMPTY)?;
        (s.cost, s.ops, s.regs, s.routine) = (self.cost, &self.done, 1, SPELL);
        s.timing = Timing::Instant;
        Some(s)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let mut a = Ability {
            tap: true,
            mana: mana_bit(false, true, false, false),
            ..Ability::default()
        };
        (a.effect.routine, a.effect.regs) = (100 + card, 2);
        match (card, i) {
            (SIGNET, 0) => {
                a.cost[GENERIC] = 1;
                (a.effect.ops, a.effect.consts) = (&self.two, &SIGNET_CONSTS);
            }
            (MOUNTAIN | SWAMP | FOREST, 0) => {
                let k = LANDS.iter().position(|&l| l == card)?;
                (a.effect.ops, a.effect.consts) = (&self.one, &CONSTS.get(k)?[..1]);
            }
            _ => return None,
        }
        Some(a)
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == SPELL).then(|| self.spell(SPELL, 0)).flatten()
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let card = r.checked_sub(100)?;
        self.ability(card, 0, 0)
    }
    fn features(&self) -> Features {
        Features::NONE
    }
}

type St = n4::Store;
const fn pips(b: u8, r: u8, g: u8, n: u8) -> Pips {
    [0, 0, b, r, g, 0, 0, n]
}

/// Whether the lands and two signets can pay `cost`: every land is tapped,
/// each signet takes one unit of any colour from the pool and adds `{B}{R}`.
fn payable(lands: &[u16], cost: Pips) -> bool {
    let mut pool = [0u8; 8];
    for &l in lands {
        let t = if l == SWAMP { 2 } else if l == MOUNTAIN { 3 } else { 4 };
        pool[t] += 1;
    }
    fn go(pool: [u8; 8], signets: u8, cost: Pips) -> bool {
        let need: u8 = (2..5).map(|t| cost[t].saturating_sub(pool[t])).sum();
        let spare: u8 = (2..5).map(|t| pool[t].saturating_sub(cost[t])).sum();
        if need == 0 && spare >= cost[GENERIC] {
            return true;
        }
        signets > 0
            && (2..5).any(|t| {
                let mut next = pool;
                (pool[t] > 0).then(|| {
                    next[t] -= 1;
                    next[2] += 1;
                    next[3] += 1;
                    go(next, signets - 1, cost)
                }) == Some(true)
            })
    }
    go(pool, 2, cost)
}

/// `(offered, cast)`: whether a cast of the spell is listed on the board of
/// two signets and `lands`, and whether it ends on the stack with the game's
/// automatic payment.
fn run(lands: &[u16], cost: Pips) -> (bool, bool) {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(n4::Derived::ZERO));
    let (mut x, mut one, mut two, mut done) = (Box::new(Scratch::ZERO), [Op::ZERO; 2], [Op::ZERO; 3], [Op::ZERO; 1]);
    assemble("ADD_MANA ctx.controller, k0\nRET", &mut one).unwrap();
    assemble("ADD_MANA ctx.controller, k0\nADD_MANA ctx.controller, k1\nRET", &mut two).unwrap();
    assemble("RET", &mut done).unwrap();
    let (book, decks) = (Book { one, two, done, cost }, [&[SPELL; 20][..]; 4]);
    g.set_rng(&Xoshiro256::from_seed(7));
    let (mut src, mut log) = (StoreRng, ());
    let mut env = Env::new(&mut src, &book, &mut *x);
    {
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let setup = game::Setup { decks: &decks, life: 20, format: 0 };
        game::start_with(&mut cx, &setup, Options { autopay: true }).unwrap();
    }
    {
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let bf = pack_dest(zone::battlefield(4), Pos::Bottom);
        let cards = lands.iter().copied().chain([SIGNET, SIGNET]);
        for (k, card) in cards.enumerate() {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, 300 + k as u32, bf, Cause::Create).with_b(u32::from(card));
            let sl = &mut cx.g.slots[cx.emit_with(&ev, &[]).unwrap().slot as usize];
            sl.set_controller(0);
            sl.status &= !(status::SICK | status::TAPPED);
        }
    }
    let mut o = step::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env).unwrap();
    let mut n = 0;
    let dec = loop {
        n += 1;
        assert!(n < 4000, "main1 of seat 0 not reached");
        let Outcome::Decision(dec) = o else { panic!("{o:?}") };
        let main1 = g.turn_plan.active == 0 && g.turn_plan.cursor == gx_core::control::step::id::MAIN1;
        if dec.kind == DecisionKind::Priority && dec.seat == 0 && main1 {
            break dec;
        }
        o = apply::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, dec.tag, 0).unwrap();
    };
    let armed = gx_alloc::check::arm();
    let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    let (f, k) = (cx.frame(dec.frame).unwrap(), dec.kind);
    let count = legal::fill(&mut cx, f, k);
    let cast = (0..count)
        .map(|i| legal::nth(&mut cx, f, k, i).unwrap())
        .find(|&c| class_of(c) == class::CAST);
    assert_eq!(armed.disarm(), 0);
    let Some(want) = cast else { return (false, false) };
    let i = (0..count).find(|&i| legal::nth(&mut cx, f, k, i) == Some(want)).unwrap();
    let o = match apply::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, dec.tag, i as u16) {
        Ok(o) => o,
        Err(e) => panic!("{e:?} {lands:?} {cost:?} i={i} count={count} dc={} kind={:?}", dec.count, dec.kind),
    };
    let on_stack = g.slots.iter().any(|s| s.zone == zone::stack(4));
    let at_priority = matches!(o, Outcome::Decision(n) if n.kind == DecisionKind::Priority);
    (true, on_stack && at_priority)
}

/// What is offered can be paid, and the reverse, over every board of up to
/// three lands and two such sources, against the plain search for a way.
#[test]
fn what_is_offered_with_two_filters_is_paid() {
    let mut boards: Vec<Vec<u16>> = vec![vec![]];
    for size in 0..3 {
        for b in boards.clone().into_iter().filter(|b| b.len() == size) {
            let from = b.last().and_then(|l| LANDS.iter().position(|x| x == l)).unwrap_or(0);
            for &l in &LANDS[from..] {
                boards.push([&b[..], &[l]].concat());
            }
        }
    }
    let (mut offered, mut tried) = (0, 0);
    for lands in &boards {
        for (b, r, g, n) in (0..4).flat_map(|b| (0..4).flat_map(move |r| (0..2).flat_map(move |g| (0..3).map(move |n| (b, r, g, n))))) {
            let cost = pips(b, r, g, n);
            if cost == [0; 8] {
                continue;
            }
            let (listed, cast) = run(lands, cost);
            assert_eq!(listed, payable(lands, cost), "{lands:?} {cost:?}");
            assert_eq!(cast, listed, "offered and not paid: {lands:?} {cost:?}");
            (tried, offered) = (tried + 1, offered + u32::from(listed));
        }
    }
    assert!(offered > 100 && tried > offered, "{offered} of {tried}");
}
