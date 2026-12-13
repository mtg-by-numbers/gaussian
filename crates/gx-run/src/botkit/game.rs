//! One real four-seat Commander game of the kit's fixed decks, answered
//! through `gx_policy`. The shape is `gx-policy`'s `tests/game/harness.rs`.

use gx_bench::real::{Missing, RealBook};
use gx_bench::real_cmdr::{self, link};
use gx_core::control::game::{Options, Setup};
use gx_core::control::{Ctx, Decision, Env, Outcome, StoreRng, apply, commander, step};
use gx_core::legal;
use gx_encode::facts::CardFacts;
use gx_state::journal::NoJournal;
use gx_state::play::scratch::Scratch;
use gx_state::play::store;
use gx_state::rng::Xoshiro256;
use gx_view::ce::part::Program;
use gx_view::derive::{Buffer, View};

pub(super) type St = store::Store;
type Dv = store::Derived;
pub(super) const N: usize = store::N;

/// Mono-coloured Commander lists of fully lowered cards, by Oracle id.
const DECKS: &str = include_str!("decks.tsv");

/// Four fixed deck lists linked into one program.
pub(super) struct Fixed {
    book: RealBook,
    decks: [Vec<u16>; N],
    commanders: [u16; N],
    /// The printed card facts of every card of `book`, built once.
    pub(super) facts: CardFacts,
}

/// The decks, or why they cannot be had: a kit run without card data is a
/// failure, never a skip.
pub(super) fn load() -> Result<Fixed, String> {
    let pool = match link::Pool::load() {
        Ok(p) => p,
        Err(Missing::Absent) => {
            return Err(format!(
                "the real Commander decks are absent, so no game was played: {}",
                gx_front::ogram::ABSENT
            ));
        }
        Err(Missing::Broken(e)) => return Err(e.to_string()),
    };
    let l = link::link(&pool, &lists(DECKS)?).map_err(|r| refused(&r))?;
    let mut commanders = [0u16; N];
    let mut decks: [Vec<u16>; N] = Default::default();
    for k in 0..N {
        let c: &[u16] = l.commanders.get(k).map_or(&[], Vec::as_slice);
        let [one] = c else {
            return Err(format!("deck {k}: want one commander, got {}", c.len()));
        };
        commanders[k] = *one;
        decks[k] = l.decks.get(k).cloned().unwrap_or_default();
        let want = real_cmdr::SPELLS + real_cmdr::BASICS;
        if decks[k].len() != want {
            return Err(format!("deck {k}: want {want} cards"));
        }
    }
    let cards = u16::try_from(l.book.len()).unwrap_or(u16::MAX);
    let facts = CardFacts::build(&l.book, cards);
    Ok(Fixed {
        book: l.book,
        facts,
        decks,
        commanders,
    })
}

fn lists(text: &str) -> Result<[link::List; N], String> {
    let mut out: [link::List; N] = Default::default();
    for (at, raw) in (1u32..).zip(text.lines()) {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut f = line.split('\t').map(str::trim);
        let deck: usize = f.next().and_then(|s| s.parse().ok()).unwrap_or(usize::MAX);
        let section = f.next().unwrap_or("");
        let count: u32 = f.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let id = f.next().unwrap_or("");
        let list = out
            .get_mut(deck)
            .ok_or_else(|| format!("decks line {at}: no deck {deck}"))?;
        if id.is_empty() {
            return Err(format!("decks line {at}: no Oracle id"));
        }
        match (section, count) {
            ("C", 1) => list.commanders.push(id.to_owned()),
            ("M", n) if n > 0 => list.main.push((id.to_owned(), n)),
            _ => return Err(format!("decks line {at}: expected `C 1` or `M <count>`")),
        }
    }
    Ok(out)
}

fn refused(r: &link::Refused) -> String {
    let mut out = String::from("the kit's deck lists do not link:");
    for (reason, n) in &r.by_reason {
        out.push_str(&format!("\n  {n} card(s): {reason}"));
    }
    for (line, reasons) in &r.cards {
        out.push_str(&format!("\n  {line}: {}", reasons.join(", ")));
    }
    out
}

/// One game's store, derived data and scratch.
pub(super) struct Game<'c> {
    pub(super) g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    c: &'c Fixed,
}

impl<'c> Game<'c> {
    /// A game of `c`'s decks at `seed`, stepped to its first decision.
    pub(super) fn start(c: &'c Fixed, seed: u64) -> Result<(Self, Decision), String> {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = Game {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            c,
        };
        let decks: [&[u16]; N] = core::array::from_fn(|i| c.decks[i].as_slice());
        let lists: [&[u16]; N] = core::array::from_fn(|i| core::slice::from_ref(&c.commanders[i]));
        let setup = Setup {
            decks: &decks,
            life: commander::starting_life(0, N).unwrap_or(40),
            format: 0,
        };
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &c.book, &mut *w.x);
            let mut log = ();
            let mut cx =
                Ctx::<NoJournal, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut log, &mut env);
            commander::start_with(&mut cx, &setup, &lists, Options { autopay: true })
                .map_err(|e| format!("start: {e:?}"))?;
        }
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &c.book, &mut *w.x);
        let o = step::<NoJournal, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut env)
            .map_err(|e| format!("first step: {e:?}"))?;
        let Outcome::Decision(d) = o else {
            return Err(format!("no first decision: {o:?}"));
        };
        Ok((w, d))
    }

    /// The posed decision's legal list.
    pub(super) fn codes(&mut self, d: &Decision) -> Vec<u32> {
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

    /// Answers `d` with action `i`.
    pub(super) fn apply(&mut self, d: &Decision, i: u16) -> Result<Outcome, String> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.c.book, &mut *self.x);
        apply::<NoJournal, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i)
            .map_err(|e| format!("apply: {e:?}"))
    }

    /// The printed card facts of the program.
    pub(super) fn facts(&self) -> &'c CardFacts {
        &self.c.facts
    }

    /// The card-name shortlist of the program (`Program::choosable_names`).
    pub(super) fn names(&self) -> &'c [u32] {
        self.c.book.choosable_names()
    }

    /// The store and, when `chars` is asked, the derived `chars` view pulled
    /// current for it (`None` when the pull fails), as a driver hands them
    /// to `gx_policy::answer_with_facts`.
    pub(super) fn seen(&mut self, chars: bool) -> (&mut St, Option<View<'_>>) {
        let ok = chars
            && gx_view::chars::pull(&*self.g, &mut *self.d, &self.c.book, &mut *self.x).is_ok();
        (&mut *self.g, if ok { Some(self.d.view()) } else { None })
    }

    /// The turn number.
    pub(super) fn turn(&self) -> u32 {
        self.g.turn_plan.turn_no
    }
}
