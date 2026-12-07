//! `gx-search::eval`: the leaf evaluator a search seat names in its `eval`
//! role (`leaf = "mix"`): named signals read through the searching seat's
//! view of the world, a mixer to a score per seat, a normaliser to a value per
//! seat.
//!
//! Design: [blog 25](../../../docs/blog/25-belief-signals-mixing.md)
//! sections 6, 8 and 9; module map row in
//! [00-overview](../../../docs/hld/00-overview.md#module-map); the keys in
//! [runs/README.md](../../../runs/README.md#search-settings).
//!
//! A [`Spec`] is what a seat writes in `[seat.eval]`: `signals`, `weights`
//! (one per listed signal, in list order; each signal's registry weight when
//! left out), `mixer` and `normalise`. An [`Evaluator`] is a spec resolved to
//! one weight per signal id, built once and held by the searcher (`with_eval`
//! on the tree and flat searchers); `Config::leaf = Leaf::Mix` asks for it.
//! [`Spec::DEFAULT`] is the played leaf: its seven signals and their weights
//! `[1, 2, 3, 1, -2, 0, 3]`, the fixed mixer and shares, so `Leaf::Mix` with
//! the default evaluator is `Leaf::Played` bit for bit. `mana` (C38a), the one
//! signal registered after the first six, is read only when a spec lists it,
//! as the default does since the leaf-mana flip.
//!
//! A finished game is a rule, not a signal: the evaluator scores it as the
//! played leaf does (`sim::leaf`, CR 104.2a, 104.4a, 800.4a). Integer
//! arithmetic; no allocation.

pub mod mix;
pub mod net;
pub mod signals;

use gx_encode::SeatView;
use gx_encode::view::Board;
use gx_state::scratch::n4::Scratch;
use gx_view::ce::part::Program;
use gx_view::chars;

use crate::determinise::{Dv, St};
use crate::sim::SEATS;
use crate::sim::leaf;

pub use mix::{Mixer, Normalise};
pub use net::{Head, Net, PriorError};
pub use signals::{COUNT, NETS, PLAYED, SLOTS, Signal};

/// A seat's `[seat.eval]` as written: the listed signals in order, the
/// weights as written (none when left out), the mixer and the normaliser.
/// Two specs are equal when they resolve to the same [`Evaluator`].
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    list: [Signal; COUNT],
    listed: u8,
    weights: [i16; COUNT],
    written: u8,
    pub mixer: Mixer,
    pub normalise: Normalise,
}

impl Spec {
    /// Every registered signal at its registry weight, the fixed mixer and
    /// shares: the played leaf.
    pub const DEFAULT: Spec = Spec {
        list: Signal::ALL,
        listed: COUNT as u8,
        weights: [0; COUNT],
        written: 0,
        mixer: Mixer::Fixed,
        normalise: Normalise::Shares,
    };

    /// The listed signals, in order.
    pub fn signals(&self) -> &[Signal] {
        &self.list[..usize::from(self.listed)]
    }

    /// Lists `signals` (each once, at least one), in order.
    pub fn set_signals(&mut self, signals: &[Signal]) -> Result<(), String> {
        if signals.is_empty() || signals.len() > COUNT {
            return Err(format!("`signals` lists 1 to {COUNT} signals"));
        }
        for (i, s) in signals.iter().enumerate() {
            if signals[..i].contains(s) {
                return Err(format!("`signals` lists `{}` twice", s.name()));
            }
            self.list[i] = *s;
        }
        self.listed = signals.len() as u8;
        Ok(())
    }

    /// The weights as written, one per listed signal ([`Spec::check`]).
    pub fn set_weights(&mut self, w: &[i16]) -> Result<(), String> {
        if w.is_empty() || w.len() > COUNT {
            return Err(format!("`weights` is 1 to {COUNT} integers"));
        }
        self.weights[..w.len()].copy_from_slice(w);
        self.written = w.len() as u8;
        Ok(())
    }

    /// The keys together: `weights`, when written, has one entry per listed
    /// signal.
    pub fn check(&self) -> Result<(), String> {
        if self.written != 0 && self.written != self.listed {
            return Err(format!(
                "`weights` has {} entries for {} listed signals; give one per signal of `signals`, in its order",
                self.written, self.listed
            ));
        }
        Ok(())
    }

    /// The evaluator this spec names.
    pub fn resolve(&self) -> Evaluator {
        let mut w = [0i16; COUNT];
        let mut on = 0u32;
        for (i, s) in self.signals().iter().enumerate() {
            on |= s.bit();
            w[*s as usize] = if i < usize::from(self.written) {
                self.weights[i]
            } else {
                s.def().weight
            };
        }
        Evaluator {
            w,
            on,
            mixer: self.mixer,
            normalise: self.normalise,
        }
    }
}

impl Default for Spec {
    fn default() -> Self {
        Spec::DEFAULT
    }
}

impl PartialEq for Spec {
    fn eq(&self, o: &Spec) -> bool {
        self.resolve() == o.resolve()
    }
}

impl Eq for Spec {}

/// A resolved evaluator: which signals it reads, one weight per signal id, its
/// mixer and its normaliser. `Copy` and small: a searcher holds one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Evaluator {
    w: [i16; COUNT],
    on: u32,
    mixer: Mixer,
    normalise: Normalise,
}

impl Default for Evaluator {
    fn default() -> Self {
        Spec::DEFAULT.resolve()
    }
}

impl Evaluator {
    /// The weight of each signal id (0 for a signal it does not read).
    pub fn weights(&self) -> [i16; COUNT] {
        self.w
    }

    /// The component hash: FNV-1a over the evaluator's canonical bytes (each
    /// signal in id order with its read flag and weight, the mixer's and the
    /// normaliser's names), so a resumed run never mixes rows of two
    /// evaluators. A signal past the first six ([`PLAYED`]) is folded only
    /// when read, so every spec that reads none of them keeps the hash it had
    /// before they were registered.
    pub fn hash(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut eat = |b: u8| h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        let folded = |s: &Signal| (*s as usize) < PLAYED || self.on & s.bit() != 0;
        for s in Signal::ALL.into_iter().filter(folded) {
            eat(u8::from(self.on & s.bit() != 0));
            self.w[s as usize]
                .to_le_bytes()
                .into_iter()
                .for_each(&mut eat);
        }
        for name in [self.mixer.name(), self.normalise.name()] {
            name.bytes().for_each(&mut eat);
            eat(0);
        }
        h
    }

    /// The value of the world `(g, d)` per absolute seat, as `seat` sees it:
    /// the signals read through `seat`'s [`SeatView`], mixed and normalised. A
    /// finished game is scored by the rule (`sim::leaf`).
    pub fn value(
        &self,
        g: &mut St,
        d: &mut Dv,
        program: &dyn Program,
        x: &mut Scratch,
        seat: u8,
    ) -> [i64; SEATS] {
        let live = leaf::live(g);
        if let Some(v) = leaf::finished(g, live) {
            return v;
        }
        let current = chars::pull(&*g, d, &program, x).is_ok();
        let view = current.then(|| gx_view::derive::Buffer::view(&*d));
        let v = SeatView::new(Board::new(g, view), seat);
        let read = signals::read(&v, program, current, self.on);
        let rel = self.mixer.score(&read, &self.w);
        let mut score = [0i64; SEATS];
        for (r, &x) in rel.iter().enumerate().take(v.seats().min(SEATS)) {
            if let Some(s) = score.get_mut(usize::from(v.abs(r as u8))) {
                *s = x;
            }
        }
        self.normalise.value(score, live)
    }
}
