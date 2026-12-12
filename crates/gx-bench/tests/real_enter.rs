//! A real land that enters tapped (CR 614.1d, 305.1), chosen from the pool
//! by its shape, never by name: a land whose abilities are one entry that
//! is only "tapped" and `{T}` mana abilities. It lowers to `Ability::Enter`,
//! compiles to an entry row, makes the program say it has entries, and in
//! a four-seat game each seat plays one: it is tapped on the battlefield
//! and its `{T}` mana ability is not listed that turn (CR 602.5a, 107.5). Armed: zero allocations. Prints counts
//! only. Skips, saying so, when the release is absent.

gx_alloc::install!();

mod pinned_cards;

use gx_bench::real::RealBook;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::operand::Action;
use gx_core::legal::{self, class, class_of};
use gx_front::ir::ability::Ability;
use gx_front::ir::cost::CostPart;
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::CardType;
use gx_front::lower::Lowered;
use gx_front::ogram;
use gx_prog::enter::flags;
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, status};
use gx_view::ce::part::Program;

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

fn pool(ids: &[&str]) -> Option<Vec<Lowered>> {
    let dir = ogram::default_dir()?;
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    Some(pinned_cards::lower_ids(&rel, ids))
}

/// A land whose abilities are one tapped-only entry and `{T}` mana
/// abilities (at least one).
fn tapped_land(l: &Lowered) -> bool {
    if !l.card.is(CardType::Land) {
        return false;
    }
    let (mut entries, mut mana) = (0, 0);
    for a in &l.card.abilities {
        match a {
            Ability::Enter(e) if e.tapped && e.counters.is_empty() => entries += 1,
            Ability::Activated { cost, body, .. }
                if cost.parts == [CostPart::Tap]
                    && body.targets.is_empty()
                    && matches!(
                        body.effects.as_slice(),
                        [Effect::AddMana(_) | Effect::AddManaChoice { .. }]
                    ) =>
            {
                mana += 1
            }
            _ => return false,
        }
    }
    entries == 1 && mana > 0
}

/// A legal list, held without allocating (the allocator is armed).
struct List {
    c: [u32; 256],
    n: usize,
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: RealBook,
}

impl World {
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
    fn list(&mut self, d: &Decision) -> List {
        let mut c = [0u32; 256];
        let n = self.with(|cx| {
            let f = cx.frame(d.frame).unwrap();
            let mut sink = legal::Sink::all(&mut c);
            legal::enumerate(cx, f, d.kind, &mut sink);
            sink.count() as usize
        });
        List {
            c,
            n: n.min(256).min(usize::from(d.count)),
        }
    }
}

impl List {
    fn find(&self, want: impl Fn(u32) -> bool) -> Option<u16> {
        self.c[..self.n]
            .iter()
            .position(|&c| want(c))
            .map(|i| i as u16)
    }
}

#[test]
fn a_real_land_that_enters_tapped_plays_tapped_in_a_four_seat_game() {
    let Some(pool) = pool(&[LAND]) else {
        println!("real_enter: SKIP: {}", ogram::ABSENT);
        return;
    };
    const LAND: &str = "00b34fab-5a80-4a4d-b6cf-72479197677a";
    let land = pool
        .iter()
        .find(|l| l.oracle_id == LAND)
        .expect("pinned tapped land lowers");
    assert!(
        tapped_land(land) && gx_compile::layout::compile(&land.card, &Default::default()).is_ok(),
        "pinned tapped land compiles"
    );
    let book = RealBook::of(&[land]).expect("the land's program");
    assert!(book.has_entries());
    assert_eq!(book.entry(1, 0).flags, flags::TAPPED);
    let mut w = World {
        g: Box::new(St::EMPTY),
        d: Box::new(Dv::ZERO),
        x: Box::new(Scratch::ZERO),
        book,
    };
    w.g.set_rng(&Xoshiro256::from_seed(5));
    let deck = [1u16; 60];
    let decks: [&[u16]; 4] = [&deck; 4];
    let armed = gx_alloc::check::arm();
    w.with(|cx| {
        let setup = Setup {
            decks: &decks,
            life: 40,
            format: 0,
        };
        game::start_with(cx, &setup, game::Options::DEFAULT).unwrap();
    });
    let mut played = 0u8;
    let mut o = w.step();
    for _ in 0..4000 {
        let Outcome::Decision(d) = o else {
            panic!("{o:?}")
        };
        let l = w.list(&d);
        let at = match d.kind {
            DecisionKind::Mulligan => l.find(|c| class_of(c) == class::KEEP).unwrap_or(0),
            DecisionKind::Priority => l.find(|c| class_of(c) == class::SPECIAL).unwrap_or(0),
            _ => 0,
        };
        let play = match legal::operand::decode(l.c[usize::from(at)]) {
            Action::PlayLand { slot, .. } if d.kind == DecisionKind::Priority => Some(slot),
            _ => None,
        };
        o = w.apply(&d, at);
        let Some(slot) = play else { continue };
        let s = w.g.slots[usize::from(slot)];
        assert_eq!(s.zone, zone::battlefield(4), "the land was played");
        assert_ne!(s.status & status::TAPPED, 0, "614.1d: it enters tapped");
        let Outcome::Decision(next) = o else {
            panic!("{o:?}")
        };
        let l = w.list(&next);
        let mana_of =
            |c: u32| matches!(legal::operand::decode(c), Action::Mana { slot: m, .. } if m == slot);
        assert!(l.find(mana_of).is_none(), "its {{T}} is not listed");
        played |= 1 << d.seat;
        if played == 0b1111 {
            break;
        }
    }
    assert_eq!(armed.disarm(), 0);
    assert_eq!(played, 0b1111, "each of the four seats played one");
}

/// What `has_entry_sizes` says of programs of `cards`, checked against every
/// entry of every row: how many cards compiled and how many rows list sizes. A
/// program with a card that does not compile is asked again in halves.
fn sizes_of(cards: &[&Lowered]) -> (usize, usize) {
    match RealBook::of(cards) {
        Ok(book) => {
            // Tokens and backs are rows past the cards; past the last, no entry.
            let ids = 1..=(cards.len() * 4 + 64) as u16;
            let lists = ids
                .flat_map(|id| (0..3).map(move |f| (id, f)))
                .filter(|&(id, f)| book.entry(id, f).chooses_size())
                .count();
            assert_eq!(book.has_entry_sizes(), lists > 0, "{lists} rows list sizes");
            (cards.len(), lists)
        }
        Err(_) if cards.len() > 1 => {
            let (a, b) = cards.split_at(cards.len() / 2);
            let ((n, x), (m, y)) = (sizes_of(a), sizes_of(b));
            (n + m, x + y)
        }
        Err(_) => (0, 0),
    }
}

/// CR 208.2b, 614.12a: `has_entry_sizes` says yes when a compiled card has an
/// entry that lists sizes, on its own faces, its back and its tokens. A wrong no
/// would drop the choice in silence. Skips, saying so, when the release is
/// absent.
#[test]
fn the_flag_for_sizes_is_right_for_every_compiled_card() {
    let Some(dir) = ogram::default_dir() else {
        eprintln!("SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let pool = gx_front::lower::cached(&rel).expect("the cards lower");
    let cards: Vec<&Lowered> = pool.iter().collect();
    let (mut compiled, mut lists) = (0, 0);
    for part in cards.chunks(256) {
        let (n, x) = sizes_of(part);
        (compiled, lists) = (compiled + n, lists + x);
    }
    eprintln!(
        "{compiled} of {} cards compiled, {lists} rows list sizes",
        cards.len()
    );
    assert!(compiled * 2 > cards.len(), "{compiled}");
}
