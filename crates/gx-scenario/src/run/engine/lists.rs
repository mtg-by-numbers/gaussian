//! `gx-scenario::run::engine::lists`: one state gives one list ([`crate::run::trials`]). The pending
//! decision's list, made with real steps tried and taken back inside it, is held against
//! the one made with none, from `derived` as it is, with its memos emptied and rebuilt from zero.

use super::views;
use super::{Counts, Game, Layout, ScenarioTape};
use crate::run::trials;
use gx_core::control::{self as ctl, Ctx, Env, real};
use gx_core::legal::{self, Sink};
use gx_state::journal::Full;
use gx_state::mutant::trial;
use gx_view::derive::Buffer;

/// Most codes of a list that are compared.
const MOST: usize = 4096;

/// Checks the decision the last transition ended at, if it ended at one.
pub(super) fn check<G: Layout>(g: &mut Game<G>) {
    if trials::holds() && g.mutation == super::Mutation::None {
        held(g);
    }
    if trials::asks() && g.mutation == super::Mutation::None {
        super::asked::check(g);
    }
    if trials::leave() && g.mutation == super::Mutation::None {
        leaves(g);
    }
    if !trials::on() || g.mutation != super::Mutation::None {
        return;
    }
    let was = trial::arm(false);
    if let Some(dec) = pending(g) {
        // Each expectation of a scenario comes here too: a decision is checked once.
        let store = blob(g);
        if trials::first(dec.tag, &store) {
            trials::note(same(g, &dec, &store));
        }
    }
    trial::arm(was);
}

/// Lets each player leave at each question, and takes each special action offered with priority, on copies of the
/// game ([`super::leaves`], [`super::idle`]).
fn leaves<G: Layout>(g: &mut Game<G>) {
    let Some(dec) = pending(g) else { return };
    if trials::first(dec.tag, &blob(g)) {
        let (n, wrong) = if dec.kind == ctl::DecisionKind::Priority {
            super::idle::check(g, &dec)
        } else {
            super::leaves::check(g, &dec)
        };
        trials::left(n, wrong);
    }
}

/// Holds the packed rows of the seat that decides against the rules code, on a copy of the game.
fn held<G: Layout>(g: &mut Game<G>) {
    let Some(dec) = pending(g) else { return };
    // While a cost is paid, mana abilities come before its other parts (CR 601.2g, 601.2h, 602.2b).
    let inside = dec.kind == ctl::DecisionKind::Choose;
    let mana = |c: &u32| legal::class_of(*c) == legal::class::MANA;
    if inside && !list(g, &dec, false).0.iter().any(mana) {
        return;
    }
    let (mut s, mut d, mut walk, mut log) = (g.g.clone(), copy(g), G::fresh_walk(), g.log.clone());
    let mut tape = g.tape.clone();
    let mut env = Env::new(&mut tape, &g.prog, &mut *walk);
    let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(&mut s, &mut d, &mut log, &mut env);
    let r = ctl::activate::rows::held::rows(&mut cx, (dec.seat, inside), dec.tag);
    let at = format!(
        "{:?} of seat {}{}",
        dec.kind,
        dec.seat,
        r.err().map_or(String::new(), |e| format!(" ({e:?})"))
    );
    trials::came_apart(&at);
}

pub(super) fn pending<G: Layout>(g: &mut Game<G>) -> Option<ctl::Decision> {
    let mut env = Env::new(&mut g.tape, &g.prog, &mut *g.walk);
    let mut cx =
        Ctx::<Full, Counts, G, ScenarioTape>::new(&mut g.g, &mut g.d, &mut g.log, &mut env);
    cx.decision().ok().flatten()
}

/// The list of `dec`, its length and the tag afterwards, from the store and `derived` as they stand.
/// The scratch is another one, so the posed list stays.
pub(super) fn list<G: Layout>(
    g: &mut Game<G>,
    dec: &ctl::Decision,
    trials: bool,
) -> (Vec<u32>, usize, u32) {
    let mut walk = G::fresh_walk();
    let mut out = vec![0u32; MOST];
    let mut env = Env::new(&mut g.tape, &g.prog, &mut *walk);
    let mut cx =
        Ctx::<Full, Counts, G, ScenarioTape>::new(&mut g.g, &mut g.d, &mut g.log, &mut env);
    let mut sink = Sink::all(&mut out);
    if let Some(posing) = cx.frame(dec.frame) {
        trial::listing();
        trial::arm(trials);
        legal::enumerate(&mut cx, posing, dec.kind, &mut sink);
        trial::arm(false);
    }
    let n = sink.count() as usize;
    let tag = ctl::control_generation(cx.d);
    out.truncate(n);
    (out, n, tag)
}

/// Empties what `derived` keeps of a listing: the seats' mana potential and their lists.
pub(super) fn empty_memos<G: Layout>(g: &mut Game<G>) {
    let parts = g.d.parts();
    let at = gx_view::mana_potential::offset(parts.n, parts.dr.s, 0);
    parts.cast_cand.fill(0);
    if let Some(memo) = parts.mana_potential.get_mut(at..) {
        memo.fill(0);
    }
}

/// `derived` as it is.
pub(super) fn copy<G: Layout>(g: &mut Game<G>) -> Box<G::Derived> {
    let mut to = G::fresh_derived();
    G::copy_derived(&g.d, &mut to);
    to
}

pub(super) fn blob<G: Layout>(g: &Game<G>) -> Vec<u8> {
    // Room for the rows past the fixed store too: a board of forty objects may use them.
    let mut out = vec![0; <G as gx_blob::StoreCodec>::MAX_BYTES];
    let n = g.g.encode(&mut out).expect("a game can be saved");
    out.truncate(n);
    out
}

/// The checks of the decision `dec` of the game whose store is `before`.
fn same<G: Layout>(g: &mut Game<G>, dec: &ctl::Decision, before: &[u8]) -> Result<(), String> {
    let kind = dec.kind;
    let posed = g.posed(dec).map(<[u32]>::to_vec);
    let mut kept = copy(g);
    // From nothing, with no trial: what the list is.
    *g.d = *G::fresh_derived();
    let (plain, n, _) = list(g, dec, false);
    g.d = kept;
    let mut wrong = Vec::new();
    let mut hold = |name: &str, list: &[u32]| {
        if list != plain.as_slice() {
            wrong.push(format!("{kind:?}: {name}: {}", apart(list, &plain)));
        }
    };
    if let Some(posed) = posed {
        hold("as posed", &posed);
    }
    let (warm, _, tag) = list(g, dec, false);
    hold("warm", &warm);
    // The number may differ from the decision's only if the listing moved it.
    if tag != dec.tag {
        return Err(format!("{kind:?}: a listing moved the tag"));
    }
    empty_memos(g);
    hold("memos emptied", &list(g, dec, false).0);
    empty_memos(g);
    let (tried, _, tag) = list(g, dec, true);
    hold("with trials", &tried);
    hold("after trials", &list(g, dec, false).0);
    empty_memos(g);
    hold("after trials, memos emptied", &list(g, dec, false).0);
    if usize::from(dec.count) != n {
        wrong.push(format!("{kind:?}: {} entries posed, {n} now", dec.count));
    }
    if tag != dec.tag {
        wrong.push(format!("{kind:?}: a trial moved the tag"));
    }
    if blob(g) != before {
        wrong.push(format!("{kind:?}: a trial changed the store"));
    }
    // On a copy: the game goes on with what the trials left.
    kept = copy(g);
    // A stamp of the last state check, which a rebuild leaves empty (`gx_view::trig_index::state_seen`).
    gx_view::trig_index::state_seen::set(&mut *g.d, 0);
    if let Err(e) = views::off_rebuild(g) {
        wrong.push(format!("{kind:?}: {e}"));
    }
    g.d = kept;
    wrong.extend(alike(g, dec, &plain));
    if wrong.is_empty() {
        Ok(())
    } else {
        Err(wrong.join("; "))
    }
}

/// Each listed mana ability made as a trial makes it and by the player's own answers, each on a copy
/// that then goes on to its next decision: both have to be the same game with the same list there.
/// The abilities of a priority list alone: in a payment the window answers next.
///
/// With automatic payment a trial asks one thing more than the game: which mana pays for the ability. A
/// plan answers that for a step of its own ([`ctl::activate`]'s `PLANNED`), and the game takes its own way
/// without a question; both are ways of the payer (CR 118.3a, 602.2b). So the trial is answered with the
/// game's own way there, the player's answers leave that one out, and the two ends are compared.
fn alike<G: Layout>(g: &mut Game<G>, dec: &ctl::Decision, codes: &[u32]) -> Vec<String> {
    let mut wrong = Vec::new();
    if dec.kind != ctl::DecisionKind::Priority {
        return wrong;
    }
    for (i, &code) in codes.iter().enumerate() {
        if legal::class_of(code) != legal::class::MANA {
            continue;
        }
        let says = by_trial(g, dec.seat, code);
        trials::compared(says.as_ref().err());
        let Ok(says) = says else { continue };
        let tried = goes_on(g, |c| {
            let at = (dec.seat, dec.frame);
            let all: Vec<u32> = says.iter().map(|s| s.code).collect();
            match real::probe::made(c, at, code, &all) {
                Ok(real::Went::Done) => {}
                other => return Err(format!("{other:?}")),
            }
            let next = ctl::step::<Full, Counts, G, ScenarioTape>(c.g, c.d, c.log, c.env);
            next.map_err(|e| format!("{e:?}"))
        });
        let asked: Vec<u32> = says.iter().filter(|s| s.asked).map(|s| s.code).collect();
        let made = goes_on(g, |c| by_answers(c, dec, i, &asked));
        if made != tried {
            let what = match (tried, made) {
                (Ok(a), Ok(b)) => a.apart(&b),
                (a, b) => format!("{:?} against {:?}", a.err(), b.err()),
            };
            wrong.push(format!("{code:#x} answered {asked:x?}: {what}"));
        }
    }
    wrong
}

/// Runs `play`, which ends at the next decision, on a copy of the game: the board there and its list.
pub(super) fn goes_on<G: Layout>(
    g: &mut Game<G>,
    play: impl FnOnce(&mut Ctx<'_, '_, Full, Counts, G, ScenarioTape>) -> Result<ctl::Outcome, String>,
) -> Result<Board, String> {
    let (mut s, mut d, mut walk, mut log) = (g.g.clone(), copy(g), G::fresh_walk(), g.log.clone());
    let mut tape = g.tape.clone();
    let mut env = Env::new(&mut tape, &g.prog, &mut *walk);
    let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(&mut s, &mut d, &mut log, &mut env);
    let next = play(&mut cx)?;
    let mut b = Board::of(&mut *s);
    if let ctl::Outcome::Decision(dec) = next {
        b.asks = (dec.seat, dec.kind as u8, dec.count);
        b.list = legal::posed(&*walk, &*s, &dec).map(<[u32]>::to_vec);
    }
    Ok(b)
}

/// A board at a decision: every object, seat, counter cell and zone, and what is asked.
#[derive(PartialEq, Eq)]
pub(super) struct Board {
    slots: Vec<Vec<u8>>,
    seats: Vec<Vec<u8>>,
    counters: Vec<Vec<u8>>,
    order: Vec<u16>,
    /// Who is asked next, what and with how many answers, and the answers.
    asks: (u8, u8, u16),
    list: Option<Vec<u32>>,
}

impl Board {
    fn of<G: Layout>(g: &mut G) -> Self {
        use gx_state::event::bytes;
        let r = g.regions();
        Self {
            slots: r
                .slots
                .iter()
                .map(|s| bytes::slot_to_bytes(s).to_vec())
                .collect(),
            seats: r
                .seats
                .iter()
                .map(|s| bytes::seat_to_bytes(s).to_vec())
                .collect(),
            counters: r
                .counter_spill
                .iter()
                .map(|c| bytes::cell_to_bytes(c).to_vec())
                .collect(),
            order: r.order.to_vec(),
            asks: (0, 0, 0),
            list: None,
        }
    }

    /// The first difference of each part.
    pub(super) fn apart(&self, made: &Self) -> String {
        let first = |a: &[Vec<u8>], b: &[Vec<u8>]| {
            let at = a.iter().zip(b).position(|(x, y)| x != y)?;
            let by = a[at].iter().zip(&b[at]).position(|(x, y)| x != y)?;
            Some((at, by, a[at][by], b[at][by]))
        };
        format!(
            "slot {:?}, seat {:?}, counters {:?}, zones {}, asked {:?} against {:?}, lists {}",
            first(&self.slots, &made.slots),
            first(&self.seats, &made.seats),
            first(&self.counters, &made.counters),
            if self.order == made.order {
                "same"
            } else {
                "differ"
            },
            self.asks,
            made.asks,
            if self.list == made.list {
                "same"
            } else {
                "differ"
            },
        )
    }
}

/// An answer of a trial.
#[derive(Clone, Copy)]
struct Said {
    code: u32,
    /// Whether the game asks the player too.
    asked: bool,
}

/// The answers with which a trial makes the ability of `code`; what became of it where it does not.
fn by_trial<G: Layout>(g: &mut Game<G>, seat: u8, code: u32) -> Result<Vec<Said>, String> {
    let (slot, ability) = gx_core::control::activate::split(legal::arg_of(code));
    let mut says = Vec::<Said>::new();
    loop {
        let codes: Vec<u32> = says.iter().map(|s| s.code).collect();
        let mut env = Env::new(&mut g.tape, &g.prog, &mut *g.walk);
        let mut cx =
            Ctx::<Full, Counts, G, ScenarioTape>::new(&mut g.g, &mut g.d, &mut g.log, &mut env);
        let step = real::Step {
            slot,
            ability,
            says: &codes,
        };
        let r = real::trial(&mut cx, seat, &[step], |cx, went| {
            real::probe::look(cx, seat);
            let spends = cx.top().is_some_and(|f| ctl::spend::poses(f.kind, f.pc));
            let asked = !(spends && ctl::cast::autopay::autopay_on(cx.g));
            // The first way to pay in the list is the game's own ([`ctl::spend`]).
            let pick = if asked { codes.len() } else { 0 };
            let code = real::probe::next(cx, went, pick);
            (went, code.map(|code| Said { code, asked }))
        });
        match r {
            Ok((real::Went::Done, _)) => return Ok(says),
            Ok((_, Some(said))) if says.len() < 8 => says.push(said),
            Ok((went, _)) => return Err(format!("{went:?}")),
            Err(e) => return Err(format!("{e:?}")),
        }
    }
}

/// Answers the decision with entry `i` of its list and what follows with `says`.
pub(super) fn by_answers<G: Layout>(
    cx: &mut Ctx<'_, '_, Full, Counts, G, ScenarioTape>,
    dec: &ctl::Decision,
    i: usize,
    says: &[u32],
) -> Result<ctl::Outcome, String> {
    let (mut dec, mut at, mut says) = (*dec, i, says.iter());
    loop {
        let r = ctl::apply::<Full, Counts, G, ScenarioTape>(
            cx.g, cx.d, cx.log, cx.env, dec.tag, at as u16,
        );
        let next = r.map_err(|e| format!("{e:?}"))?;
        let Some(&code) = says.next() else {
            return Ok(next);
        };
        let ctl::Outcome::Decision(asks) = next else {
            return Err("the game ends in the payment".into());
        };
        let posing = cx.frame(asks.frame).ok_or("no frame asks")?;
        at = (0..u32::from(asks.count))
            .find(|&k| legal::nth(cx, posing, asks.kind, k) == Some(code))
            .ok_or_else(|| format!("{code:#x} is not offered at {:?}", asks.kind))?
            as usize;
        dec = asks;
    }
}

/// What only one of two lists has.
fn apart(a: &[u32], b: &[u32]) -> String {
    let less = |a: &[u32], b: &[u32]| -> Vec<String> {
        let gone = a.iter().filter(|c| !b.contains(c)).take(4);
        gone.map(|c| format!("{c:#x}")).collect()
    };
    format!(
        "{} against {}, more {:?}, less {:?}",
        a.len(),
        b.len(),
        less(a, b),
        less(b, a)
    )
}
