//! `Object.keywords` and `Object.colours` on real four-seat Commander
//! games (HB1a): the layer-6 keywords and layer-5 colours of every object a
//! seat may read, and 0 for every object it does not know (CR 400.2, 708.5).
//!
//! The default-policy port needs flying, reach, first and double strike,
//! deathtouch, trample, lifelink, vigilance, menace, indestructible and
//! haste for combat, and colours for land choice; `gx_view::chars` holds
//! them (`chars::keywords`, `chars::colours`) and this test says the seat
//! view hands them on unchanged.
//!
//! Three positions carry the cases: the sampled games (every known object's
//! keywords and colours against its `chars` entry), a keyword counter, which grants its keyword in layer 6 (CR
//! 122.1b, 613.1f), and one object narrowed to its owner's knowledge, which
//! a seat that does not know it must read as 0.

gx_alloc::install!();

use gx_bench::real_cmdr::{self, RealCmdr};
use gx_core::control::combat::ty;
use gx_core::control::game::{Options, Setup};
use gx_core::control::{
    self, Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, step,
};
use gx_core::legal::{self, class, class_of};
use gx_encode::view::{Board, Object, Place, SeatView};
use gx_state::event::counter;
use gx_state::event::emit::commander as cmd;
use gx_state::event::{EmitStore, Event, EventKind as K, SEAT_NONE, emit};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::n4;
use gx_state::zone;
use gx_view::chars;
use gx_view::chars::kw;
use gx_view::derive::{Buffer, View};

type St = n4::Store;
type Dv = n4::Derived;
const N: usize = n4::N;

// ------------------------------------------------------------ the game

/// A small xorshift generator for the fixed policy's picks.
struct Gen(u64);

impl Gen {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// A Commander game of a program's four decks, stepped decision by decision.
struct Game<'c> {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    c: &'c RealCmdr,
    rng: Gen,
    mana_run: u32,
}

impl<'c> Game<'c> {
    /// A game of `c`'s decks at `seed`, stepped to its first decision.
    fn start(c: &'c RealCmdr, seed: u64) -> (Self, Decision) {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = Game {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            c,
            rng: Gen(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1),
            mana_run: 0,
        };
        let decks: [&[u16]; N] = core::array::from_fn(|i| c.decks[i].as_slice());
        let lists: [&[u16]; N] = core::array::from_fn(|i| core::slice::from_ref(&c.commanders[i]));
        let setup = Setup {
            decks: &decks,
            life: control::commander::starting_life(0, N).unwrap_or(40),
            format: 0,
        };
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &c.book, &mut *w.x);
            let mut log = ();
            let mut cx =
                Ctx::<NoJournal, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut log, &mut env);
            control::commander::start_with(&mut cx, &setup, &lists, Options { autopay: true })
                .expect("start");
        }
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &c.book, &mut *w.x);
        let o = step::<NoJournal, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut env)
            .expect("first step");
        let Outcome::Decision(d) = o else {
            panic!("no first decision: {o:?}")
        };
        (w, d)
    }

    /// The posed decision's legal list.
    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        if let Some(c) = legal::posed(&*self.x, &*self.g, d) {
            return c.to_vec();
        }
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.c.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        let Some(f) = cx.frame(d.frame) else {
            return Vec::new();
        };
        let mut out = vec![0u32; usize::from(d.count)];
        let mut sink = legal::Sink::all(&mut out);
        legal::enumerate(&mut cx, f, d.kind, &mut sink);
        out
    }

    /// The fixed policy: keep; play a land, else cast a listed spell half
    /// the time, else pass; attack and block at random; pay in listed
    /// order and abandon a window that will not close; any other choice at
    /// random.
    fn choose(&mut self, d: &Decision, codes: &[u32]) -> u16 {
        let find = |c: u8| codes.iter().position(|&x| class_of(x) == c);
        let pick = |rng: &mut Gen, c: u8| {
            let all: Vec<usize> = (0..codes.len())
                .filter(|&i| class_of(codes[i]) == c)
                .collect();
            (!all.is_empty()).then(|| all[rng.below(all.len())])
        };
        if d.topic != Topic::Mana {
            self.mana_run = 0;
        }
        let i = match d.kind {
            DecisionKind::Mulligan => find(class::KEEP),
            DecisionKind::Priority => find(class::SPECIAL).or_else(|| match self.rng.below(4) {
                0 | 1 => pick(&mut self.rng, class::CAST),
                2 => pick(&mut self.rng, class::ACTIVATE),
                _ => None,
            }),
            DecisionKind::Choose if d.topic == Topic::Mana => {
                self.mana_run += 1;
                if self.mana_run > 24 {
                    codes
                        .iter()
                        .position(|&x| x == legal::code(class::DONE, control::cast::ABANDON))
                } else {
                    find(class::DONE).or_else(|| find(class::MANA))
                }
            }
            DecisionKind::DeclareAttackers if self.rng.below(2) == 0 => {
                pick(&mut self.rng, class::ATTACK)
            }
            DecisionKind::DeclareBlockers if self.rng.below(3) == 0 => {
                pick(&mut self.rng, class::BLOCK)
            }
            DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers => find(class::DONE),
            DecisionKind::TriggerOrder => Some(0),
            DecisionKind::Choose => Some(self.rng.below(codes.len())),
        };
        i.unwrap_or(0) as u16
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.c.book, &mut *self.x);
        apply::<NoJournal, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i)
            .expect("apply")
    }

    fn turn(&self) -> u32 {
        self.g.turn_plan.turn_no
    }
}

/// The `chars` a view is checked against: a `derived` of its own, rebuilt
/// from nothing for the store as the game leaves it.
struct Chars {
    d: Box<Dv>,
    x: Box<Scratch>,
}

impl Chars {
    fn new() -> Self {
        Chars {
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
        }
    }

    /// Pulls `chars` current for `w`'s store.
    fn pull(&mut self, w: &mut Game<'_>) {
        *self.d = Dv::ZERO;
        gx_view::chars::pull(&*w.g, &mut *self.d, &w.c.book, &mut *self.x).expect("chars");
    }

    fn view(&self) -> View<'_> {
        self.d.view()
    }

    /// The `chars` entry of `slot`.
    fn entry(&self, slot: u16) -> ChEntry {
        chars::get(&self.view(), usize::from(slot)).expect("a chars entry")
    }
}

// ------------------------------------------------------------ the reads

/// The slots a seat view lists, in [`SeatView::objects`] order: battlefield,
/// stack, exile, command, every graveyard from the viewer on, the viewer's
/// hand.
fn listed(g: &mut St, seat: u8) -> Vec<u16> {
    let r = g.regions();
    let n = r.n;
    let k = match usize::from(r.header.seat_fields[0]) {
        0 => n,
        v => v.min(n),
    };
    let mut out = Vec::new();
    for z in [
        zone::battlefield(n),
        zone::stack(n),
        zone::exile(n),
        zone::command(n),
    ] {
        out.extend_from_slice(zone::segment(r.order, r.zones, r.index, z));
    }
    for rel in 0..k {
        out.extend_from_slice(zone::segment(
            r.order,
            r.zones,
            r.index,
            zone::graveyard((usize::from(seat) + rel) % k.max(1)),
        ));
    }
    out.extend_from_slice(zone::segment(
        r.order,
        r.zones,
        r.index,
        zone::hand(usize::from(seat)),
    ));
    out
}

/// The object at `slot` as seat `seat` reads it.
fn object_in(w: &mut Game<'_>, ch: &mut Chars, seat: u8, slot: u16) -> Object {
    let slots = listed(&mut w.g, seat);
    let v = SeatView::new(Board::new(&mut *w.g, Some(ch.d.view())), seat);
    v.objects()
        .zip(slots)
        .find(|&(_, s)| s == slot)
        .map(|(o, _)| o)
        .expect("the object is listed by the seat")
}

/// The first battlefield creature that does not fly, in seat 0's view.
fn creature_without_flying(w: &mut Game<'_>, ch: &mut Chars) -> Option<u16> {
    let slots = listed(&mut w.g, 0);
    let v = SeatView::new(Board::new(&mut *w.g, Some(ch.d.view())), 0);
    v.objects().zip(slots).find_map(|(o, slot)| {
        if o.place != Place::Battlefield || !o.known {
            return None;
        }
        let creature = o.types & ty::CREATURE != 0;
        let flies = o.keywords & kw::FLYING != 0;
        (creature && !flies).then_some(slot)
    })
}

// ------------------------------------------------------------ the checks

/// What the sampled positions held, so the test is known to have seen a real
/// board rather than an empty one.
#[derive(Default, Debug)]
struct Seen {
    positions: u32,
    objects: u32,
    known: u32,
    hidden: u32,
    /// Known objects with a non-zero keyword mask (printed or granted).
    keyed: u32,
    /// Known objects with one of the W U B R G bits.
    coloured: u32,
    /// Known objects with the colourless bit (CR 105.2).
    colourless: u32,
    /// Known creatures on the battlefield with flying.
    flying: u32,
    /// A creature granted a keyword in layer 6.
    granted: u32,
    /// Seats whose commander has been cast from the command zone (CR 903.8).
    casts: u32,
}

impl Seen {
    /// Whether the sampled games have covered every condition the post-loop
    /// assertions require before `grant_and_hide`.
    fn sampled_enough(&self) -> bool {
        self.positions > 0
            && self.keyed > 0
            && self.coloured > 0
            && self.colourless > 0
            && self.casts > 0
    }
}

/// Checks every object of `seat`'s view against the `chars` entry of its
/// slot: a known object reads the entry's layer-5 colours and layer-6
/// keywords, a hidden object reads 0 (CR 400.2, 708.5).
fn check_seat(w: &mut Game<'_>, ch: &mut Chars, seat: u8, seen: &mut Seen) {
    let slots = listed(&mut w.g, seat);
    let casts = {
        let r = w.g.regions();
        r.seats
            .get(usize::from(seat))
            .map(|x| (0..2).map(|k| cmd::casts(x, k)).max().unwrap_or(0))
            .unwrap_or(0)
    };
    let chv = ch.view();
    let v = SeatView::new(Board::new(&mut *w.g, Some(ch.d.view())), seat);
    assert_eq!(
        v.object_count(),
        slots.len(),
        "seat {seat}: one listed object per listed slot"
    );
    assert_eq!(
        v.seat_facts(0).commander_casts,
        casts,
        "seat {seat}: the seat's commander casts (CR 903.8)"
    );
    seen.casts += u32::from(casts > 0);
    for (o, &slot) in v.objects().zip(&slots) {
        let e = chars::get(&chv, usize::from(slot))
            .unwrap_or_else(|| panic!("slot {slot} has no chars entry"));
        seen.objects += 1;
        if !o.known {
            seen.hidden += 1;
            assert_eq!(
                (o.keywords, o.colours),
                (0, 0),
                "seat {seat} object {} (slot {slot}) is not known: keywords and colours are 0",
                o.at
            );
            continue;
        }
        seen.known += 1;
        assert_eq!(
            o.keywords,
            chars::keywords(&e),
            "seat {seat} object {} (slot {slot}) keywords",
            o.at
        );
        assert_eq!(
            o.colours,
            chars::colours(&e),
            "seat {seat} object {} (slot {slot}) colours",
            o.at
        );
        seen.keyed += u32::from(o.keywords != 0);
        seen.coloured += u32::from(o.colours & 0x1f != 0);
        seen.colourless += u32::from(o.colours & 0x20 != 0);
        let flies = o.keywords & kw::FLYING != 0 && chars::types(&e) & ty::CREATURE != 0;
        seen.flying += u32::from(flies && o.place == Place::Battlefield);
    }
}

/// The first seed, and the most games played: games run from `SEED` until the
/// sampled positions cover keyed, coloured, colourless objects and a commander
/// cast, never past `SEED + MAX_SEEDS`.
const SEED: u64 = 11;
const MAX_SEEDS: u64 = 12;
/// Decisions between samples, samples per game, the last turn played.
const EVERY: u64 = 17;
const SAMPLES: usize = 20;
const TURNS: u32 = 60;

/// Plays four-seat Commander games, checking every seat's every object at
/// sampled decisions.
#[test]
fn object_keywords_and_colours_read_chars_on_a_real_board() {
    let c = match real_cmdr::load() {
        Ok(c) => c,
        Err(gx_bench::real::Missing::Absent) => {
            println!("object_keywords: SKIP: {}", gx_front::ogram::ABSENT);
            return;
        }
        Err(gx_bench::real::Missing::Broken(e)) => panic!("{e}"),
    };
    let mut seen = Seen::default();
    let mut games = 0;
    for seed in SEED..SEED + MAX_SEEDS {
        if games > 0 && seen.sampled_enough() {
            break;
        }
        games += 1;
        let (mut w, mut d) = Game::start(&c, seed);
        let mut ch = Chars::new();
        let mut decisions = 0u64;
        let mut samples = 0;
        while samples < SAMPLES && w.turn() <= TURNS {
            let codes = w.codes(&d);
            if w.turn() >= 2 && decisions.is_multiple_of(EVERY) {
                ch.pull(&mut w);
                for seat in 0..N as u8 {
                    check_seat(&mut w, &mut ch, seat, &mut seen);
                }
                seen.positions += 1;
                samples += 1;
            }
            let i = w.choose(&d, &codes);
            match w.apply(&d, i) {
                Outcome::Decision(next) => d = next,
                _ => break,
            }
            decisions += 1;
        }
    }
    println!("object_keywords: seeds {SEED}..{}: {seen:?}", SEED + games);
    assert!(seen.positions > 0, "no sampled position");
    assert!(seen.keyed > 0, "no object with a keyword: {seen:?}");
    assert!(seen.coloured > 0, "no object with a colour: {seen:?}");
    assert!(
        seen.colourless > 0,
        "no colourless object (bit 5, CR 105.2): {seen:?}"
    );
    assert!(
        seen.casts > 0,
        "no seat cast its commander from the command zone (CR 903.8): {seen:?}"
    );
    grant_and_hide(&c, &mut seen);
    assert_eq!(seen.granted, 1, "the layer-6 grant was read");
    // Which seed first shows a creature that flies depends on the decks'
    // compiled cards, so the flyer is the one a layer-6 counter makes: every
    // seat reads it on a battlefield (CR 122.1b, 613.1f); a flyer a sampled
    // board shows counts too.
    assert!(
        seen.flying > 0,
        "seeds {SEED}..{}: no flying creature on a battlefield: {seen:?}",
        SEED + games
    );
}

/// A keyword counter grants its keyword in layer 6 (CR 122.1b, 613.1f) on a
/// real game's board, and an object narrowed to its owner's knowledge reads
/// 0 for every seat that does not know it (CR 400.2, 708.5).
fn grant_and_hide(c: &RealCmdr, seen: &mut Seen) {
    let (mut w, mut d) = Game::start(c, SEED);
    let mut ch = Chars::new();
    // Play until a creature is on a battlefield.
    // and a card is in another seat's graveyard (the second half of this test
    // narrows one; which turn that first happens on depends on the decks'
    // compiled cards, so play on until both hold).
    let mut found = None;
    let mut yard = false;
    while !(found.is_some() && yard) && w.turn() <= TURNS {
        let codes = w.codes(&d);
        let i = w.choose(&d, &codes);
        match w.apply(&d, i) {
            Outcome::Decision(next) => d = next,
            _ => break,
        }
        if w.turn() >= 3 {
            ch.pull(&mut w);
            if found.is_none() {
                found = creature_without_flying(&mut w, &mut ch);
            }
            let r = w.g.regions();
            yard = (1..N)
                .any(|s| !zone::segment(r.order, r.zones, r.index, zone::graveyard(s)).is_empty());
        }
    }
    let slot = found.expect("a creature on a battlefield");

    // Layer 6: a flying counter on a creature that was not flying.
    let inc = w.g.slots[usize::from(slot)].incarnation;
    let id = u32::from(counter::KEYWORD_FROM) + kw::FLYING.trailing_zeros();
    let ev = Event::new(K::AddCounters, 0)
        .with_seat(SEAT_NONE)
        .with_a(u32::from(slot) | u32::from(inc) << 16)
        .with_c(id | (1 << 8));
    emit::<NoJournal, (), St>(&mut *w.g, &mut *w.d, &mut (), &ev, &[]).expect("flying counter");
    ch.pull(&mut w);
    let e = ch.entry(slot);
    assert_ne!(
        chars::keywords(&e) & kw::FLYING,
        0,
        "the flying counter's keyword is in layer 6"
    );
    assert_eq!(
        chars::types(&e) & ty::CREATURE,
        ty::CREATURE,
        "the granted creature is a creature"
    );
    for seat in 0..N as u8 {
        let o = object_in(&mut w, &mut ch, seat, slot);
        assert!(o.known, "seat {seat} knows a battlefield creature");
        assert_eq!(
            o.keywords,
            chars::keywords(&e),
            "seat {seat} reads the layer-6 grant"
        );
        assert_eq!(o.colours, chars::colours(&e), "seat {seat} colours");
        assert_ne!(o.keywords & kw::FLYING, 0, "seat {seat} reads flying");
    }
    seen.granted += 1;
    seen.flying += 1;

    // A card in another seat's graveyard, narrowed to its owner's knowledge.
    let hidden = (1..N)
        .find_map(|s| {
            let r = w.g.regions();
            zone::segment(r.order, r.zones, r.index, zone::graveyard(s))
                .first()
                .copied()
        })
        .expect("a card in another seat's graveyard");
    let owner = {
        let r = w.g.regions();
        let s = &mut r.slots[usize::from(hidden)];
        s.known = 1 << s.owner();
        s.owner()
    };
    ch.pull(&mut w);
    let e = ch.entry(hidden);
    assert_ne!(
        chars::types(&e),
        0,
        "the narrowed card has a real chars entry"
    );
    for seat in 0..N as u8 {
        let o = object_in(&mut w, &mut ch, seat, hidden);
        if seat == owner {
            assert!(o.known, "seat {seat} owns the narrowed card");
            assert_eq!(o.keywords, chars::keywords(&e), "the owner's keywords");
            assert_eq!(o.colours, chars::colours(&e), "the owner's colours");
        } else {
            assert!(!o.known, "seat {seat} does not know the narrowed card");
            assert_eq!(
                (o.keywords, o.colours),
                (0, 0),
                "seat {seat} reads 0 for the card it does not know"
            );
            assert_eq!(o.types, 0, "seat {seat} reads no type for it either");
            seen.hidden += 1;
        }
    }
    println!("object_keywords: grant and hidden: {seen:?}");
}

#[test]
fn seed_loop_waits_for_a_commander_cast() {
    let mut seen = Seen {
        positions: 20,
        keyed: 1,
        coloured: 1,
        colourless: 1,
        casts: 0,
        ..Seen::default()
    };
    assert!(
        !seen.sampled_enough(),
        "seed loop must keep trying seeds until seen.casts > 0: {seen:?}"
    );
    seen.casts = 1;
    assert!(
        seen.sampled_enough(),
        "seed loop may stop once every post-loop condition holds: {seen:?}"
    );
}
