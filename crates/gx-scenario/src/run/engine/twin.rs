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
use gx_view::ce::part::Program;

/// What one comparison came to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Compared {
    /// Seat blobs that were compared.
    pub blobs: u32,
    /// Seat blobs compared while a card that seat does not know differed.
    pub hidden: u32,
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
    fn seat_blob(&mut self, seat: u8) -> Result<Vec<u8>, String> {
        *self.copy = *self.g;
        if self.g.regions().mb.open_marks() > 0 {
            self.copy.clear_marks();
        }
        let end = (self.copy.encode(&mut self.whole)).map_err(|e| format!("encode: {e:?}"))?;
        let n = redact(&G::BLOB, &self.whole[..end], seat, &mut self.redacted)
            .map_err(|e| format!("redact: {e:?}"))?;
        Ok(self.redacted[..n].to_vec())
    }

    /// Whether a question is open in the seat blob `blob`.
    fn open_in(&mut self, blob: &[u8]) -> Result<bool, String> {
        (self.copy.decode(blob)).map_err(|e| format!("decode: {e:?}"))?;
        Ok(self.copy.regions().control.flags & DECISION_PENDING != 0)
    }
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
    let mut out = Compared::default();
    let (mut x, mut y) = (CoreEngine::new(), CoreEngine::new());
    if x.setup(a).is_err() || y.setup(b).is_err() {
        return out;
    }
    let mut apart = 0u8;
    if look(&mut x, &mut y, a.seats, 0, &mut apart, &mut out) {
        return out;
    }
    for step in &a.steps {
        match &step.item {
            Step::Tape(t) => {
                if x.tape(t).is_err() || y.tape(t).is_err() {
                    return out;
                }
            }
            Step::Act(act) => {
                if x.apply(act).is_err() || y.apply(act).is_err() {
                    return out;
                }
                if look(&mut x, &mut y, a.seats, step.line, &mut apart, &mut out) {
                    return out;
                }
            }
            Step::Expect(_) => {}
        }
    }
    out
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
