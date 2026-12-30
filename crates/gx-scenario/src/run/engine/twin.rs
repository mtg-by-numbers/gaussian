//! `gx-scenario::run::engine::twin`: two games that differ only in hidden cards, played side by
//! side. A seat that has seen none of those cards gets the same blob from both after every action
//! (docs/hld/12-state-blob.md, "Redact"; CR 402.3, 401.2, 708.5): whatever differs tells it
//! something about a card it may not look at.
//!
//! A seat drops out for the rest of the game once it knows, in either game, an object whose card
//! differs, or gets another list of answers: from there on it may tell the two apart. The two games
//! end when one of them refuses an action, when something all players see happened in only one of
//! them, when only one of them asks a question, or when a card is revealed.

use super::{CoreEngine, Either, Game, Layout};
use crate::dsl::{Scenario, Step};
use crate::run::Engine;
use gx_blob::diff::{Work, diff};
use gx_blob::redact::redact;
use gx_state::event::emit::DECISION_PENDING;
use gx_state::event::{EmitStore, EventKind as K};
use gx_state::journal::MarkOps;
use gx_state::store::d01_store_identity_zones::Slot as StoreSlot;
use gx_state::store::d04_control_stack::Control;
use gx_state::store::{n2, n4, n8};
use gx_state::zone;
use gx_view::ce::part::Program;
use gx_view::seat_view;

/// What one comparison came to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Compared {
    /// Seat blobs that were compared.
    pub blobs: u32,
    /// Seat blobs compared while a card that seat does not know differed.
    pub hidden: u32,
    /// Seat blob pairs compared across a hidden library/hand reorder.
    pub reorders: u32,
    /// Whether the games parted: a hidden card had something happen in one of them that all players
    /// see and that did not happen in the other, a question among it, or a card was revealed.
    pub parted: bool,
    /// Cards revealed so far.
    shown: u32,
    /// The first seat blob that differed: the line of the action (0: the setup), the seat from 0
    /// and what differs.
    pub leak: Option<(u32, u8, String)>,
}

/// What is printed on the card of a slot, and the seats that know it.
type Cards = Vec<((u16, u8, u16, i16, i16), u8)>;

impl<G: Layout> Game<G> {
    fn secrets(&mut self) -> Cards {
        let prog = &self.prog;
        // A stub card's number is its place in the setup, so its print is compared too.
        let of = |s: &StoreSlot| {
            let f = Program::face(prog, s.card, s.face);
            ((s.card, s.face, f.types, f.power, f.toughness), s.known)
        };
        self.g.regions().slots.iter().map(of).collect()
    }

    /// What every player has seen happen: how often each kind of event was written, but for those
    /// of the control stack and those one player alone is shown.
    fn happened(&self) -> Vec<u32> {
        let private = [
            K::FramePush,
            K::FramePop,
            K::FrameSet,
            K::SetDecision,
            K::ChoiceMade,
            K::LookAt,
        ];
        let mut all: Vec<u32> = (0..=u8::MAX).map(|k| self.log.of(k)).collect();
        for k in private {
            all[k as usize] = 0;
        }
        all
    }

    /// The open question, but for the number of its answers.
    fn asked(&mut self) -> Control {
        Control {
            count: 0,
            ..*self.g.regions().control
        }
    }

    /// The seat that decides and the one that answers, with the number of legal actions they get.
    fn list_of(&mut self) -> (u8, u16) {
        let c = &self.g.regions().control;
        if c.flags & DECISION_PENDING == 0 {
            return (0, 0);
        }
        (1 << c.seat | 1 << c.answerer, c.count)
    }

    /// The store's blob as `seat` gets it.
    pub(super) fn seat_blob(&mut self, seat: u8) -> Result<Vec<u8>, String> {
        *self.copy = *self.g;
        if self.g.regions().mb.open_marks() > 0 {
            self.copy.clear_marks();
        }
        let end = (self.copy.encode(&mut self.whole)).map_err(|e| format!("encode: {e:?}"))?;
        let n = redact(&self.whole[..end], seat, &mut self.room, &mut self.redacted)
            .map_err(|e| format!("redact: {e:?}"))?;
        Ok(self.redacted[..n].to_vec())
    }

    /// Replaces `self`'s store with `seat`'s redacted copy decoded via `StoreCodec::decode`
    /// and clears derived views so play continues from the redacted copy.
    fn reload_seat_blob(&mut self, seat: u8) -> Result<(), String> {
        let copy = self.seat_blob(seat)?;
        let mut store = G::fresh();
        store.decode(&copy).map_err(|e| format!("decode: {e:?}"))?;
        self.g = store;
        self.d = G::fresh_derived();
        self.walk = G::fresh_walk();
        Ok(())
    }

    /// The store's blob as `seat` gets it after secretly reordering the cards
    /// hidden from `seat` in each owner's library and hand. Returns `Ok(None)`
    /// when no hidden card can be reordered for `seat`.
    fn reordered_seat_blob(&mut self, seat: u8) -> Result<Option<Vec<u8>>, String> {
        *self.copy = *self.g;
        if self.g.regions().mb.open_marks() > 0 {
            self.copy.clear_marks();
        }
        let moved = {
            let r = self.copy.regions();
            reorder_hidden(r.slots, r.order, r.zones, seat, r.n)
        };
        if !moved {
            return Ok(None);
        }
        let end = (self.copy.encode(&mut self.whole)).map_err(|e| format!("encode: {e:?}"))?;
        let n = redact(&self.whole[..end], seat, &mut self.room, &mut self.redacted)
            .map_err(|e| format!("redact: {e:?}"))?;
        Ok(Some(self.redacted[..n].to_vec()))
    }

    /// Whether a question is open in the seat blob `blob`.
    fn open_in(&mut self, blob: &[u8]) -> Result<bool, String> {
        (self.copy.decode_view(blob)).map_err(|e| format!("decode: {e:?}"))?;
        Ok(self.copy.regions().control.flags & DECISION_PENDING != 0)
    }
}

/// What every seat may see of the object in slot `si`, hidden or not.
fn public(slots: &[StoreSlot], si: u16) -> u16 {
    slots[usize::from(si)].status & seat_view::PUBLIC_STATUS
}

/// Secretly reorders the hidden library and hand cards for `seat`: reverses
/// hidden positions in each library with at least two hidden cards, and swaps
/// a hidden library card with a hidden hand card when an owner has both.
/// Returns whether any hidden card moved. What names a card (targets,
/// attachments, links, combat rows and the like) stays as it was, so a slot
/// number that such a reference tells a seat is not found here.
fn reorder_hidden(
    slots: &mut [StoreSlot],
    order: &mut [u16],
    zones: &[zone::ZoneHeader],
    seat: u8,
    n: usize,
) -> bool {
    let mut moved = false;
    for owner in 0..n {
        let lib_z = zone::library(owner);
        let hand_z = zone::hand(owner);
        let lib_hdr = zones[usize::from(lib_z)];
        let hand_hdr = zones[usize::from(hand_z)];
        let (ls, ll) = (usize::from(lib_hdr.start), usize::from(lib_hdr.len));
        let (hs, hl) = (usize::from(hand_hdr.start), usize::from(hand_hdr.len));
        let lib_hid: Vec<usize> = (ls..ls + ll)
            .filter(|&i| {
                let si = usize::from(order[i]);
                slots
                    .get(si)
                    .is_some_and(|s| s.zone == lib_z && seat_view::hidden(s, seat, n))
            })
            .collect();
        if lib_hid.len() >= 2 {
            let mut k = 0;
            while k < lib_hid.len() / 2 {
                let a = lib_hid[k];
                let b = lib_hid[lib_hid.len() - 1 - k];
                // Where a token lies no one is kept from seeing, for it is none of the cards (CR 108.2b, 111.8).
                if public(slots, order[a]) == public(slots, order[b]) {
                    order.swap(a, b);
                    moved = true;
                }
                k += 1;
            }
        }
        let hand_hid: Option<usize> = (hs..hs + hl).find(|&i| {
            let si = usize::from(order[i]);
            slots
                .get(si)
                .is_some_and(|s| s.zone == hand_z && seat_view::hidden(s, seat, n))
        });
        if let (Some(&li), Some(hi)) = (lib_hid.first(), hand_hid) {
            let a = usize::from(order[li]);
            let b = usize::from(order[hi]);
            if public(slots, order[li]) == public(slots, order[hi]) {
                order.swap(li, hi);
                slots[a].zone = hand_z;
                slots[b].zone = lib_z;
                moved = true;
            }
        }
    }
    moved
}

/// `e` on the open game of `engine`, whatever its layout.
macro_rules! game {
    ($engine:expr, $g:ident => $e:expr, $none:expr) => {
        match &mut $engine.game {
            Some(Either::N2($g)) => $e,
            Some(Either::N4($g)) => $e,
            Some(Either::N8($g)) => $e,
            None => $none,
        }
    };
}

/// Where the blobs `a` and `b` of the layout of `engine`'s game differ: its first lines.
fn differences(engine: &CoreEngine, a: &[u8], b: &[u8]) -> String {
    let mut out = vec![0; 1 << 16];
    macro_rules! with {
        ($n:ident, $layout:ident) => {{
            let mut w = Box::new(Work::<{ <$n::Store as EmitStore>::SLOTS }>::ZERO);
            diff(
                &gx_blob::redact::$layout,
                a,
                b,
                ["one", "other"],
                &mut w,
                &mut out,
            )
        }};
    }
    let r = match &engine.game {
        Some(Either::N2(_)) => with!(n2, N2),
        Some(Either::N8(_)) => with!(n8, N8),
        _ => with!(n4, N4),
    };
    match r {
        Ok(d) => {
            let text = String::from_utf8_lossy(&out[..d.bytes]).into_owned();
            text.lines().take(4).collect::<Vec<_>>().join("; ")
        }
        Err(e) => format!("{e:?}"),
    }
}

/// Plays `a` and `b`, the same scenario with other hidden cards, and compares what every seat gets.
pub fn compare(a: &Scenario, b: &Scenario) -> Compared {
    compare_from(a, b, false, 0)
}

/// [`compare`] for the seats not in the mask `apart`, which can tell the two games apart from the start: a player whose
/// own cards lie in other slots sees them there.
pub fn compare_but(a: &Scenario, b: &Scenario, apart: u8) -> Compared {
    compare_from(a, b, false, apart)
}

/// [`compare_but`] under the named wrong engine.
pub fn compare_but_with_mutant(
    name: &'static str,
    a: &Scenario,
    b: &Scenario,
    apart: u8,
) -> Compared {
    gx_state::mutant::with(Some(name), || compare_but(a, b, apart))
}

/// Runs the hidden-reorder check on `x` if a `LibraryOrder` or `Shuffle` event occurred since `prev`.
fn check_if_reordered(
    x: &mut CoreEngine,
    seats: u8,
    line: u32,
    prev: &mut (u32, u32),
    out: &mut Compared,
) -> bool {
    let now = reorder_events(x);
    if now == *prev {
        return false;
    }
    *prev = now;
    check_reorder_point(x, seats, line, out)
}

/// Like [`compare`], and when `reorders` is true also compares two exported copies of each seat of
/// `a` across hidden library and hand reorders at setup, after every `LibraryOrder` or `Shuffle`,
/// and at the end of `a` (CR 401.2, 402.3; #7825).
pub fn compare_with_reorders(a: &Scenario, b: &Scenario, reorders: bool) -> Compared {
    compare_from(a, b, reorders, 0)
}

fn compare_from(a: &Scenario, b: &Scenario, reorders: bool, mut apart: u8) -> Compared {
    let mut out = Compared::default();
    let (mut x, mut y) = (CoreEngine::new(), CoreEngine::new());
    if x.setup(a).is_err() || y.setup(b).is_err() {
        return out;
    }
    if reorders && check_reorder_point(&mut x, a.seats, 0, &mut out) {
        return out;
    }
    if look(&mut x, &mut y, a.seats, 0, &mut apart, &mut out) {
        return out;
    }
    let mut prev = reorder_events(&x);
    let mut last_line = 0u32;
    for step in &a.steps {
        let Some(line) = step_pair(&mut x, &mut y, &step.item, step.line) else {
            return out;
        };
        if line == 0 {
            continue;
        }
        last_line = line;
        if reorders && check_if_reordered(&mut x, a.seats, line, &mut prev, &mut out) {
            return out;
        }
        if look(&mut x, &mut y, a.seats, line, &mut apart, &mut out) {
            return out;
        }
    }
    if reorders && last_line != 0 {
        let _ = check_reorder_point(&mut x, a.seats, last_line, &mut out);
    }
    out
}

/// Applies one scenario step to both `x` and `y`: returns `None` on refusal, `Some(0)` on
/// non-action steps (`Tape`, `Expect`), and `Some(line)` after an `Act`.
fn step_pair(x: &mut CoreEngine, y: &mut CoreEngine, item: &Step, line: u32) -> Option<u32> {
    match item {
        Step::Tape(t) => (x.tape(t).is_ok() && y.tape(t).is_ok()).then_some(0),
        Step::Act(act) => (x.apply(act).is_ok() && y.apply(act).is_ok()).then_some(line),
        Step::Expect(_) => Some(0),
    }
}

/// Plays `sc` and compares two exported copies of each seat across hidden
/// library and hand reorders (CR 401.2, 402.3): checked at setup, after every
/// action that emits `LibraryOrder` or `Shuffle`, and at the final state.
pub fn compare_reorders(sc: &Scenario) -> Compared {
    let mut out = Compared::default();
    let mut e = CoreEngine::new();
    if e.setup(sc).is_err() {
        return out;
    }
    if check_reorder_point(&mut e, sc.seats, 0, &mut out) {
        return out;
    }
    let mut reorders = reorder_events(&e);
    let mut last_line = 0u32;
    for step in &sc.steps {
        match &step.item {
            Step::Tape(t) => {
                if e.tape(t).is_err() {
                    return out;
                }
            }
            Step::Act(act) => {
                if e.apply(act).is_err() {
                    return out;
                }
                last_line = step.line;
                let now = reorder_events(&e);
                if now != reorders {
                    reorders = now;
                    if check_reorder_point(&mut e, sc.seats, step.line, &mut out) {
                        return out;
                    }
                }
            }
            Step::Expect(_) => {}
        }
    }
    if last_line != 0 {
        let _ = check_reorder_point(&mut e, sc.seats, last_line, &mut out);
    }
    out
}

fn reorder_events(e: &CoreEngine) -> (u32, u32) {
    match &e.game {
        Some(Either::N2(g)) => (g.log.of(K::LibraryOrder as u8), g.log.of(K::Shuffle as u8)),
        Some(Either::N4(g)) => (g.log.of(K::LibraryOrder as u8), g.log.of(K::Shuffle as u8)),
        Some(Either::N8(g)) => (g.log.of(K::LibraryOrder as u8), g.log.of(K::Shuffle as u8)),
        None => (0, 0),
    }
}

fn check_reorder_point(e: &mut CoreEngine, seats: u8, line: u32, out: &mut Compared) -> bool {
    for seat in 0..seats {
        let two = game!(
            e,
            g => g.reordered_seat_blob(seat),
            Err(String::from("no game"))
        );
        let two = match two {
            Ok(Some(b)) => b,
            Ok(None) => continue,
            Err(err) => {
                out.leak = Some((line, seat, err));
                return true;
            }
        };
        let one = game!(e, g => g.seat_blob(seat), Err(String::from("no game")));
        out.blobs += 1;
        out.reorders += 1;
        let what = match one {
            Ok(one) if one == two => continue,
            Ok(one) => differences(e, &one, &two),
            Err(err) => err,
        };
        out.leak = Some((line, seat, what));
        return true;
    }
    false
}

/// Plays `a` and `b` and says for every seat how its blobs of the two last states differ: the first lines, empty when they
/// are the same.
pub fn told(a: &Scenario, b: &Scenario) -> Result<Vec<String>, String> {
    let (x, y) = (seats(a)?, seats(b)?);
    let mut e = CoreEngine::new();
    e.setup(a).map_err(|r| format!("{r:?}"))?;
    Ok((x.iter().zip(&y))
        .map(|(x, y)| {
            if x == y {
                String::new()
            } else {
                differences(&e, &x.0, &y.0)
            }
        })
        .collect())
}

/// [`told`] under the named wrong engine (`gx_state::mutant::with`).
pub fn told_with_mutant(
    name: &'static str,
    a: &Scenario,
    b: &Scenario,
) -> Result<Vec<String>, String> {
    gx_state::mutant::with(Some(name), || told(a, b))
}

/// [`told`] under `seat-copy-shows-true-incarnation` (CR 402.3, 400.7; #7953).
pub fn told_with_true_incarnation(a: &Scenario, b: &Scenario) -> Result<Vec<String>, String> {
    told_with_mutant("seat-copy-shows-true-incarnation", a, b)
}

/// Plays `sc` and gives every seat's blob of the state it ends in, each with whether a question is
/// open in it.
pub fn seats(sc: &Scenario) -> Result<Vec<(Vec<u8>, bool)>, String> {
    let mut e = CoreEngine::new();
    e.setup(sc).map_err(|r| format!("{r:?}"))?;
    for step in &sc.steps {
        if let Step::Act(act) = &step.item {
            e.apply(act)
                .map_err(|r| format!("line {}: {r:?}", step.line))?;
        }
    }
    (0..sc.seats)
        .map(|seat| {
            let blob = game!(e, g => g.seat_blob(seat), Err(String::from("no game")))?;
            let open = game!(e, g => g.open_in(&blob), Err(String::from("no game")))?;
            Ok((blob, open))
        })
        .collect()
}

/// Notes whether the games are no longer at the same point; `any`: a card differs at all.
fn parted(x: &mut CoreEngine, y: &mut CoreEngine, any: bool, out: &mut Compared) -> bool {
    let (one, two) = (
        game!(x, g => g.happened(), Vec::new()),
        game!(y, g => g.happened(), Vec::new()),
    );
    let asks = game!(x, g => Some(g.asked()), None) != game!(y, g => Some(g.asked()), None);
    let shown = one.get(K::Reveal as usize).copied().unwrap_or(0);
    out.parted = asks || one != two || any && shown > out.shown;
    out.shown = shown;
    out.parted
}

/// Compares every seat not in `apart`; returns whether the comparison is over.
fn look(
    x: &mut CoreEngine,
    y: &mut CoreEngine,
    seats: u8,
    line: u32,
    apart: &mut u8,
    out: &mut Compared,
) -> bool {
    let (p, q) = (
        game!(x, g => g.secrets(), Vec::new()),
        game!(y, g => g.secrets(), Vec::new()),
    );
    let differing = (p.iter().zip(&q)).filter(|(s, t)| s.0 != t.0);
    let (mut any, mut known) = (false, 0u8);
    for (s, t) in differing {
        any = true;
        known |= s.1 | t.1;
    }
    *apart |= known;
    // Whoever answers gets the list, and may tell from it which cards could be played.
    let (one, two) = (
        game!(x, g => g.list_of(), (0, 0)),
        game!(y, g => g.list_of(), (0, 0)),
    );
    if one != two {
        *apart |= one.0 | two.0;
    }
    if parted(x, y, any, out) {
        return true;
    }
    for seat in (0..seats).filter(|s| *apart >> s & 1 == 0) {
        let one = game!(x, g => g.seat_blob(seat), Err(String::from("no game")));
        let two = game!(y, g => g.seat_blob(seat), Err(String::from("no game")));
        out.blobs += 1;
        out.hidden += u32::from(any);
        let what = match (one, two) {
            (Ok(one), Ok(two)) if one == two => continue,
            (Ok(one), Ok(two)) => differences(x, &one, &two),
            (one, two) => format!("{:?} and {:?}", one.err(), two.err()),
        };
        out.leak = Some((line, seat, what));
        return true;
    }
    false
}

/// Plays `sc` through `after_actions` action steps, reloads the engine from `seat`'s redacted copy
/// via `StoreCodec::decode`, and plays the remaining steps, checking every `[expect]` fact.
pub fn play_on_from_seat_copy(sc: &Scenario, after_actions: usize, seat: u8) -> Result<(), String> {
    let mut x = CoreEngine::new();
    x.setup(sc).map_err(|e| format!("setup: {e:?}"))?;
    let mut seen_actions = 0usize;
    let mut reloaded = false;
    for step in &sc.steps {
        match &step.item {
            Step::Act(a) => {
                x.apply(a)
                    .map_err(|e| format!("line {}: {e:?}", step.line))?;
                seen_actions += 1;
                if seen_actions == after_actions {
                    game!(&mut x, g => g.reload_seat_blob(seat), Err("no game".into()))?;
                    reloaded = true;
                }
            }
            Step::Expect(e) if seen_actions > after_actions => {
                let obs = x.observe(e);
                if !matches!(obs, crate::run::Observed::Holds) {
                    return Err(format!("line {}: {e:?} -> {obs:?}", step.line));
                }
            }
            Step::Expect(_) => {}
            Step::Tape(t) => x
                .tape(t)
                .map_err(|e| format!("line {}: {e:?}", step.line))?,
        }
    }
    if !reloaded {
        return Err(format!("scenario had fewer than {after_actions} actions"));
    }
    Ok(())
}
