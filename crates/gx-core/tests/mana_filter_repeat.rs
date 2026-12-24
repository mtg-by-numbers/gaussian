//! Automatic payment uses a mana ability that costs mana and has neither `{T}` nor a
//! limit only while it brings the payment nearer its end (CR 601.2g, 605.3a; #6666): it
//! once turned a unit into the same unit until the undo mark was full. Invented cards.

gx_alloc::install!();

use gx_core::control::game::{self, Options};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, class, class_of};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::filter::Filter;
use gx_prog::spell::{Ability, GENERIC, Leg, Pips, Spell, Timing, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::mutant::limit::{self, Limit};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_state::{journal::Undo, rng::Xoshiro256, scratch::n4::Scratch, store::n4};
use gx_view::ce::part::{Face, Program, features::Features};

const SPELL: u16 = 1;
const MOUNTAIN: u16 = 2; // "{T}: Add {R}"
const SWAMP: u16 = 3; // "{T}: Add {B}"
const FOREST: u16 = 4; // "{T}: Add {G}"
const PRISM: u16 = 5; // "{1}: Add {B}", "{1}: Add {R}"
const KILN: u16 = 6; // "{3}: Add {G}"
const STILL: u16 = 7; // "{Q}: Add {G}", a cost the payment judge does not answer for
const UNTAP: [Leg; 1] = [Leg {
    kind: gx_prog::spell_legs::UNTAP_SELF,
    n: 1,
    filter: Filter::ANY,
}];
const LANDS: [u16; 3] = [SWAMP, MOUNTAIN, FOREST];

const fn unit(ty: u8) -> u32 {
    mana::word(mana::key(0, ty, mana::GENERIC), 1)
}
const CONSTS: [[u32; 2]; 3] = [[unit(2), 0], [unit(3), 0], [unit(4), 0]];

struct Book {
    one: [Op; 2],
    done: [Op; 1],
    cost: Pips,
}
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let mut f = Face::default();
        f.types = match c {
            MOUNTAIN | SWAMP | FOREST => gx_compile::layout::types::LAND,
            PRISM | KILN | STILL => gx_compile::layout::types::ARTIFACT,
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
        (a.effect.routine, a.effect.regs) = (100 + card + 10 * u16::from(i), 2);
        match (card, i) {
            (PRISM, 0 | 1) => {
                (a.tap, a.cost[GENERIC]) = (false, 1);
                (a.effect.ops, a.effect.consts) = (&self.one, &CONSTS.get(usize::from(i))?[..1]);
            }
            (KILN, 0) => {
                (a.tap, a.cost[GENERIC]) = (false, 3);
                (a.effect.ops, a.effect.consts) = (&self.one, &CONSTS[2][..1]);
            }
            (STILL, 0) => {
                (a.tap, a.costs) = (false, &UNTAP);
                (a.effect.ops, a.effect.consts) = (&self.one, &CONSTS[2][..1]);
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
        let r = r.checked_sub(100)?;
        self.ability(r % 10, 0, (r / 10) as u8)
    }
    fn features(&self) -> Features {
        Features::NONE
    }
}

type St = n4::Store;
const fn pips(b: u8, r: u8, g: u8, n: u8) -> Pips {
    [0, 0, b, r, g, 0, 0, n]
}

/// Whether `lands` and the filter can pay `cost`, by what the cards say alone: each land
/// gives one unit, any unit becomes `{B}` or `{R}` as often as needed, none becomes `{G}`.
fn payable(lands: &[u16], cost: Pips) -> bool {
    let green = lands.iter().filter(|&&l| l == FOREST).count();
    let all: u8 = cost.iter().sum();
    usize::from(cost[4]) <= green && usize::from(all) <= lands.len()
}

type Stop<'a> = &'a mut dyn FnMut(&mut St, &mut n4::Derived, &mut Env<'_, StoreRng>, Decision);

/// Seat 0's first main phase on the board of the filter and `lands`, given to `then`.
fn board(lands: &[u16], cost: Pips, autopay: bool, then: Stop<'_>) {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(n4::Derived::ZERO));
    let (mut x, mut one, mut done) = (Box::new(Scratch::ZERO), [Op::ZERO; 2], [Op::ZERO; 1]);
    assemble("ADD_MANA ctx.controller, k0\nRET", &mut one).unwrap();
    assemble("RET", &mut done).unwrap();
    let (book, decks) = (Book { one, done, cost }, [&[SPELL; 20][..]; 4]);
    g.set_rng(&Xoshiro256::from_seed(7));
    let (mut src, mut log) = (StoreRng, ());
    let mut env = Env::new(&mut src, &book, &mut *x);
    {
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let setup = game::Setup {
            decks: &decks,
            life: 20,
            format: 0,
        };
        game::start_with(&mut cx, &setup, Options { autopay }).unwrap();
    }
    {
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let bf = pack_dest(zone::battlefield(4), Pos::Bottom);
        let cards = lands.iter().copied().chain([PRISM]);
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
        let Outcome::Decision(dec) = o else {
            panic!("{o:?}")
        };
        let main1 =
            g.turn_plan.active == 0 && g.turn_plan.cursor == gx_core::control::step::id::MAIN1;
        if dec.kind == DecisionKind::Priority && dec.seat == 0 && main1 {
            break dec;
        }
        o = apply::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, dec.tag, 0).unwrap();
    };
    then(&mut g, &mut d, &mut env, dec);
}

/// `(offered, cast)`: whether a cast of the spell is listed on the board of
/// the filter and `lands`, and whether it ends on the stack with the game's
/// automatic payment.
fn run(lands: &[u16], cost: Pips) -> (bool, Result<bool, String>) {
    let mut out = (false, Ok(false));
    board(lands, cost, true, &mut |g, d, env, dec| {
        out = cast(g, d, env, dec)
    });
    out
}

fn cast(
    g: &mut St,
    d: &mut n4::Derived,
    env: &mut Env<'_, StoreRng>,
    dec: Decision,
) -> (bool, Result<bool, String>) {
    let mut log = ();
    let armed = gx_alloc::check::arm();
    let mut cx = Ctx::<Undo, (), St, StoreRng>::new(g, d, &mut log, env);
    let (f, k) = (cx.frame(dec.frame).unwrap(), dec.kind);
    let count = legal::fill(&mut cx, f, k);
    let cast = (0..count)
        .map(|i| legal::nth(&mut cx, f, k, i).unwrap())
        .find(|&c| class_of(c) == class::CAST);
    assert_eq!(armed.disarm(), 0);
    let Some(want) = cast else {
        return (false, Ok(false));
    };
    let i = (0..count)
        .find(|&i| legal::nth(&mut cx, f, k, i) == Some(want))
        .unwrap();
    let o = match apply::<Undo, (), St, StoreRng>(g, d, &mut (), env, dec.tag, i as u16) {
        Ok(o) => o,
        Err(e) => return (true, Err(format!("{e:?}"))),
    };
    let on_stack = g.slots.iter().any(|s| s.zone == zone::stack(4));
    let at_priority = matches!(o, Outcome::Decision(n) if n.kind == DecisionKind::Priority);
    (true, Ok(on_stack && at_priority))
}

/// Every board of one to three lands beside the filter, and every cost they might pay: what is
/// offered is what the cards can pay, and the payment ends.
#[test]
fn a_filter_without_a_limit_pays_and_ends() {
    let mut boards: Vec<Vec<u16>> = vec![vec![]];
    for size in 0..3 {
        for b in boards.clone().into_iter().filter(|b| b.len() == size) {
            let from = b
                .last()
                .and_then(|l| LANDS.iter().position(|x| x == l))
                .unwrap_or(0);
            for &l in &LANDS[from..] {
                boards.push([&b[..], &[l]].concat());
            }
        }
    }
    let (mut offered, mut tried) = (0, 0);
    let mut wrong = Vec::new();
    for lands in &boards {
        for (b, r, g, n) in (0..4).flat_map(|b| {
            (0..4).flat_map(move |r| (0..2).flat_map(move |g| (0..3).map(move |n| (b, r, g, n))))
        }) {
            let cost = pips(b, r, g, n);
            if cost == [0; 8] {
                continue;
            }
            let (listed, cast) = run(lands, cost);
            if listed != payable(lands, cost) || cast != Ok(listed) {
                wrong.push(format!(
                    "lands {lands:?} cost {cost:?}: listed {listed}, paid {cast:?}"
                ));
            }
            (tried, offered) = (tried + 1, offered + u32::from(listed));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {tried} wrong:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(12)].join("\n")
    );
    assert!(offered > 100 && tried > offered, "{offered} of {tried}");
}

/// Seat 0 casts the spell by hand from the first of `cards`, a land, and answers with the filter for as long as a
/// window lists it, then taps what is left, then pays or takes the cast back. Gives the uses
/// of the filter, the times the room was counted, whether the spell is on the stack, the
/// tapped lands and seat 0's units.
fn by_hand(cards: &[u16], cost: Pips) -> (u32, u32, bool, usize, u32) {
    let (mut out, land) = ((0, 0, false, 0, 0), cards[0]);
    let there = |g: &St, tapped: bool| {
        let bf = zone::battlefield(4);
        g.slots
            .iter()
            .filter(|s| s.zone == bf && s.card == land)
            .filter(|s| (s.status & status::TAPPED != 0) == tapped)
            .count()
    };
    board(cards, cost, false, &mut |g, d, env, first| {
        limit::take();
        let (mut dec, mut uses, mut begun) = (first, 0, false);
        while !(begun && dec.kind == DecisionKind::Priority) {
            let codes: Vec<u32> = {
                let mut log = ();
                let mut cx = Ctx::<Undo, (), St, StoreRng>::new(g, d, &mut log, env);
                let f = cx.frame(dec.frame).unwrap();
                let n = legal::fill(&mut cx, f, dec.kind);
                (0..n)
                    .map(|i| legal::nth(&mut cx, f, dec.kind, i).unwrap())
                    .collect()
            };
            // The slots follow the order the cards came in: the land, then the filter.
            let mana = |last: bool| {
                let mut it = (0..codes.len()).filter(|&i| class_of(codes[i]) == class::MANA);
                if last { it.next_back() } else { it.next() }
            };
            let at = |c: u8| codes.iter().position(|&x| class_of(x) == c);
            let land_up = there(g, false) == 1;
            let i = if !begun {
                at(class::CAST).expect("the cast is listed")
            } else if land_up {
                mana(false).expect("the land is listed")
            } else if let Some(i) = mana(true) {
                uses += 1;
                i
            } else {
                at(class::DONE).expect("a way out")
            };
            begun = true;
            let r = apply::<Undo, (), St, StoreRng>(g, d, &mut (), env, dec.tag, i as u16);
            let Ok(Outcome::Decision(next)) = r else {
                panic!("after {uses} uses: {r:?}")
            };
            dec = next;
        }
        let units = (0..mana::CELLS)
            .map(|i| u32::from(mana::count(mana::cell(&g.seats[0].mana_pool, i))))
            .sum();
        out = (
            uses,
            limit::take()[Limit::UndoRoom as usize],
            g.slots.iter().any(|s| s.zone == zone::stack(4)),
            there(g, true),
            units,
        );
    });
    out
}

/// Repeating the filter by hand ends before the undo buffer is full: the window then leaves
/// it out, counts that, and the payer still pays (CR 601.2g, 734.1). With the only {G} for a cost of
/// {G} the filter is never listed: it would spend that mana.
#[test]
fn a_filter_repeated_by_hand_leaves_room_to_pay() {
    let (uses, counted, stack, tapped, units) = by_hand(&[MOUNTAIN], pips(0, 0, 0, 1));
    assert!(uses > 50 && counted > 0, "{uses} uses, counted {counted}");
    assert_eq!((stack, tapped, units), (true, 1, 0), "paid");
    let (uses, counted, stack, tapped, units) = by_hand(&[FOREST], pips(0, 0, 1, 0));
    assert_eq!((uses, counted), (0, 0));
    assert_eq!((stack, tapped, units), (true, 1, 0), "paid");
}

/// The same where nothing pays any more and the judge can't tell, for a source with a cost it does not
/// hold: the filter turns the only {G} into {B} for as long as there is room, and no longer. The way
/// out is still listed (CR 601.2h, 734.1; #6763).
#[test]
fn a_filter_in_a_window_that_nothing_completes_ends_at_the_room_and_can_be_left() {
    let (uses, counted, stack, tapped, units) = by_hand(&[FOREST, STILL], pips(0, 0, 1, 0));
    assert!(uses > 50 && counted > 0, "{uses} uses, counted {counted}");
    assert_eq!((stack, tapped, units), (false, 0, 0), "taken back");
}

/// Two limits of the filter step are counted when a payment meets them, and not before
/// (#6653): the sixteen plain sources it looks at, and the two units it floats for one
/// filter's cost. Past either the step finds nothing and the payer pays by hand.
#[test]
fn the_filter_step_counts_the_limits_it_meets() {
    let counted = |lands: &[u16], cost: Pips| {
        let mut out = (0, 0);
        board(lands, cost, true, &mut |g, d, env, dec| {
            limit::take();
            let (listed, _) = cast(g, d, env, dec);
            assert!(listed, "{lands:?}");
            let hits = limit::take();
            let at = |l: Limit| hits[l as usize];
            out = (at(Limit::FilterCands), at(Limit::Floats));
        });
        out
    };
    let black = pips(1, 0, 0, 0);
    assert_eq!(counted(&[MOUNTAIN; 16], black), (0, 0));
    assert!(counted(&[MOUNTAIN; 17], black).0 > 0);
    // Three units are needed before the only source of {G}: one more than the step floats.
    let (cands, floats) = counted(&[MOUNTAIN, MOUNTAIN, MOUNTAIN, KILN], pips(0, 0, 1, 0));
    assert!(cands == 0 && floats > 0, "{cands} {floats}");
}
