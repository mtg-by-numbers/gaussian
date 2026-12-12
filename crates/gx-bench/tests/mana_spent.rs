//! The mana spent to cast a spell, in a game of real cards and no wrapper (CR 601.2h, 207.2c,
//! 106.1). `Program::has_mana_spent` gates the record at payment, so a `RealBook` that left it at
//! the default read "none" for every card that asks: adamant, converge, a threshold on another
//! spell's mana. Each test plays a `RealBook` as it is. The cards are chosen by Oracle id from
//! the pinned release; two of them are given another mana cost (their text is untouched) so
//! that one pool pays an adamant spell and a spell of four. Skips, saying so, when the release
//! is absent.

gx_alloc::install!();

mod pinned_cards;

use gx_bench::real::RealBook;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::step::id as step_id;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, cast, step};
use gx_core::legal::{self, class, code};
use gx_front::lower::Lowered;
use gx_front::ir::cost::ManaCost;
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::facts;
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::Program;
use gx_view::sba_cand::counter;

type S = n4::Store;
type D = n4::Derived;
type C<'a, 'e> = Ctx<'a, 'e, Undo, (), S, StoreRng>;

/// An instant that reads the colours spent on it (a pump for each colour of mana).
const SPELL: &str = "023f9e20-51fc-493d-a7aa-c9fcbdc7cd04";
/// A creature with a cast trigger that reads four or more mana spent on another spell.
const WATCHER: &str = "088acd15-029b-4091-960a-d5060a364ca9";
/// A permanent whose cast trigger reads mana spent on any spell.
const GUARD: &str = "08aaafc7-5fc0-4c28-a361-2a22536ec080";
/// The first basic land of the pinned pool (no card reads mana spent).
const LAND: &str = pinned_cards::BASICS[0];

const DECK: [u16; 20] = [1; 20];
/// The mana types of the pool: white, blue, black, red, green, colourless.
const WHITE: u8 = 0;
const BLUE: u8 = 1;
const BLACK: u8 = 2;
const GREEN: u8 = 4;
const COLOURLESS: u8 = 5;

/// `l` with a printed cost of `generic` generic mana.
fn costing(l: &Lowered, generic: u8) -> Lowered {
    let mut out = Lowered {
        oracle_id: l.oracle_id.clone(),
        name: l.name.clone(),
        kinds: l.kinds.clone(),
        card: l.card.clone(),
        ..Default::default()
    };
    out.card.cost = Some(ManaCost {
        generic,
        ..Default::default()
    });
    out
}

struct W {
    g: Box<S>,
    d: Box<D>,
    x: Box<Scratch>,
    b: RealBook,
}

impl W {
    fn start(book: RealBook) -> Self {
        let mut w = Self {
            g: Box::new(S::EMPTY),
            d: Box::new(D::ZERO),
            x: Box::new(Scratch::ZERO),
            b: book,
        };
        w.g.set_rng(&Xoshiro256::from_seed(9));
        let dk: [&[u16]; 4] = [&DECK; 4];
        let setup = Setup {
            decks: &dk,
            life: 40,
            format: 0,
        };
        w.cx(|c| game::start_with(c, &setup, Options { autopay: true }).unwrap());
        w.main1(0);
        w
    }

    fn cx<T>(&mut self, f: impl FnOnce(&mut C<'_, '_>) -> T) -> T {
        let (mut r, mut l) = (StoreRng, ());
        let mut e = Env::new(&mut r, &self.b, &mut *self.x);
        f(&mut Ctx::new(&mut *self.g, &mut *self.d, &mut l, &mut e))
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
            panic!("game ended unexpectedly")
        };
        d
    }

    fn pick(&mut self, d: &Decision, want: u32) -> Decision {
        let listed: Vec<u32> = (0..d.count)
            .map(|i| {
                self.cx(|c| {
                    let f = c.frame(d.frame).unwrap();
                    legal::nth(c, f, d.kind, u32::from(i)).unwrap()
                })
            })
            .collect();
        let i = listed
            .iter()
            .position(|&x| x == want)
            .unwrap_or_else(|| panic!("want {want:#x} not in {listed:#x?}"));
        self.run(Some((d, i as u16)))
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

    fn add_mana(&mut self, ty: u8, n: u8) {
        self.cx(|cx| {
            let b = cx.batch().unwrap();
            let w = mana::word(mana::key(0, ty, mana::GENERIC), n);
            let ev = Event::new(K::AddMana, b).with_seat(0).with_c(w);
            cx.emit_with(&ev, &[]).unwrap();
        });
    }

    fn put_card(&mut self, card: u16, dest: u8) -> usize {
        self.cx(|cx| {
            let b = cx.batch().unwrap();
            let sl = (0..cx.g.slots.len())
                .find(|&i| cx.g.slots[i].zone == zone::NONE)
                .expect("free slot");
            let ev = Event::zone_move(b, sl as u32, pack_dest(dest, Pos::Top), Cause::Create)
                .with_b(u32::from(card));
            cx.emit_with(&ev, &[]).unwrap().slot as usize
        })
    }

    /// Casts card slot `sl` from hand with the pool as it is, and passes until the stack is empty.
    fn cast_and_resolve(&mut self, sl: usize) {
        self.g.control.flags = 0;
        let d = self.run(None);
        let mut d = self.pick(&d, code(class::CAST, cast::operand(sl as u16, 0, 0)));
        let sk = zone::stack(4) as usize;
        while !(d.kind == DecisionKind::Priority && d.seat == 0 && self.g.zones[sk].len == 0) {
            d = self.run(Some((&d, 0)));
        }
    }

    fn spent(&self, sl: usize) -> u64 {
        facts::get(self.g.facts[sl], facts::SPENT)
    }
}

/// The lowered cards of `ids`, or `None` (saying so) without the release.
fn cards(ids: &[&str]) -> Option<Vec<Lowered>> {
    let rel = pinned_cards::release("mana_spent")?;
    Some(pinned_cards::lower_ids(&rel, ids))
}

/// A program of real cards that read mana spent says so, tokens and faces being rows too; a
/// program of a land does not.
#[test]
fn a_real_program_says_it_reads_mana_spent_only_when_a_card_does() {
    let Some(p) = cards(&[SPELL, WATCHER, GUARD, LAND]) else {
        return;
    };
    for l in &p[..3] {
        let row = gx_compile::layout::compile(&l.card, &Default::default()).unwrap();
        assert!(row.reads_mana_spent(), "{} reads it", l.oracle_id);
        let book = RealBook::of(&[l]).expect("the program");
        assert!(book.has_mana_spent(), "{}: a program of it says so", l.oracle_id);
    }
    let land = RealBook::of(&[&p[3]]).expect("the program");
    assert!(!land.has_mana_spent(), "a land reads no mana spent: nothing new is paid");
}

/// CR 601.2h, 207.2c: a creature spell of three paid with three green carries the colour and the
/// adamant bit onto the battlefield; paid with white, blue and black it carries three colours and
/// no adamant bit.
#[test]
fn a_real_permanent_spell_carries_its_colours_and_the_adamant_bit() {
    let Some(p) = cards(&[WATCHER]) else { return };
    let creature = costing(&p[0], 3);
    for (pay, want) in [
        (&[(GREEN, 3)][..], 0b110000),
        (&[(WHITE, 1), (BLUE, 1), (BLACK, 1)][..], 0b000111),
        (&[(WHITE, 1), (BLUE, 1), (COLOURLESS, 1)][..], 0b000011),
    ] {
        let book = RealBook::of(&[&creature]).expect("the program");
        assert!(book.has_mana_spent());
        let mut w = W::start(book);
        let sl = w.put_card(1, zone::hand(0));
        for &(ty, n) in pay {
            w.add_mana(ty, n);
        }
        w.cast_and_resolve(sl);
        assert_eq!(w.g.slots[sl].zone, zone::battlefield(4), "it resolved");
        assert_eq!(w.spent(sl), want, "paid with {pay:?}");
    }
}

/// CR 601.2h, 603.4: a creature with a cast trigger that wants four or more mana spent on
/// another spell gets its counter from a spell of four and not from one of two.
#[test]
fn a_real_trigger_reads_the_mana_spent_on_another_spell() {
    let Some(p) = cards(&[SPELL, WATCHER]) else { return };
    let (big, small) = (costing(&p[0], 4), costing(&p[0], 2));
    let book = RealBook::of(&[&big, &p[1], &small]).expect("the program");
    assert!(book.has_mana_spent());
    let mut w = W::start(book);
    let watcher = w.put_card(2, zone::battlefield(4));
    let plus = |w: &W| counter::counters_in(&w.g.counter_spill, &w.g.slots[watcher], counter::PLUS_ONE);
    let sl = w.put_card(3, zone::hand(0));
    w.add_mana(WHITE, 2);
    w.cast_and_resolve(sl);
    assert_eq!(plus(&w), 0, "two mana spent: under the threshold");
    let sl = w.put_card(1, zone::hand(0));
    w.add_mana(WHITE, 1);
    w.add_mana(BLUE, 1);
    w.add_mana(BLACK, 1);
    w.add_mana(COLOURLESS, 1);
    w.cast_and_resolve(sl);
    assert_eq!(plus(&w), 1, "four mana spent: the counter");
}

/// The loyalty a stand-in program of the scenario runner prints for a planeswalker is its entry
/// counters' fixed number; `RealBook` answers the same from its entry rows (CR 209.1, 306.5b), so
/// the runner's own copy is no second source. Every planeswalker of the pool that compiles.
#[test]
fn a_real_book_prints_the_loyalty_the_card_enters_with() {
    use gx_front::ir::{ability::Ability, effect::Counter, filter::CardType, value::Value};
    let Some(rel) = pinned_cards::release("mana_spent") else {
        return;
    };
    let pool = gx_front::lower::cached(&rel).expect("the faces decode");
    let (mut seen, mut nonzero) = (0, 0);
    for l in pool.iter().filter(|l| l.card.is(CardType::Planeswalker)) {
        let Some(Value::Fixed(n)) = l.card.abilities.iter().rev().find_map(|a| match a {
            Ability::Enter(e) => e.counters.iter().find_map(|(k, v)| {
                (*k == Counter::Loyalty).then_some(v)
            }),
            _ => None,
        }) else {
            continue;
        };
        let Ok(book) = RealBook::of(&[l]) else { continue };
        seen += 1;
        nonzero += usize::from(*n > 0);
        assert_eq!(i32::from(book.printed_loyalty(1, 0)), *n, "{}", l.oracle_id);
    }
    assert!(seen > 0 && nonzero > 0, "the pool has planeswalkers that compile");
}
