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
//! A net's heads are signals too (N1, [`net`]): a spec names its net
//! ([`Spec::set_net`], `net = PATH`) and lists a head as `"net:<head>"`; each
//! listed head takes the next of the four net slots ([`Signal::Net0`] on),
//! at weight 0 unless written. No default lists one, so a spec that names
//! none reads, mixes and hashes as before the slots were registered.
//!
//! A net slot's weight is in material points per whole pot ([`NET_UNIT`]):
//! a head writes shares of 65,536 per seat while a material signal moves a
//! few points, and the `shares` normaliser halves a seat every 16 points, so
//! the slots' summed `w * share` is divided by 65,536, rounded down, before
//! it joins the material score. Weight 64 is a pot worth 64 points: a seat
//! 10% of the pot ahead gains about 6.4. Weight 0 adds nothing, so a spec
//! with its net slots at 0 mixes as one without them.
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
pub use net::{Head, Net};
pub use signals::{COUNT, NETS, PLAYED, SLOTS, Signal};

use signals::PerSeat;

/// The divisor of the net slots' summed score: a net slot's weight is
/// material points per whole pot of its head (shares of 65,536), so the
/// slots join the material score as `floor(sum of w * share / NET_UNIT)`.
pub const NET_UNIT: i64 = 65_536;

/// The registered signals in id order (the played leaf's seven, all listed
/// by the default), then the net slots (listed by no default).
const DEFAULT_LIST: [Signal; SLOTS] = [
    Signal::Life,
    Signal::Hand,
    Signal::Permanents,
    Signal::Stats,
    Signal::Commander,
    Signal::Stack,
    Signal::Mana,
    Signal::Net0,
    Signal::Net1,
    Signal::Net2,
    Signal::Net3,
];

/// A seat's `[seat.eval]` as written: the listed signals in order (a net
/// slot with the head bound to it), the weights as written (none when left
/// out), the net, the mixer and the normaliser. Two specs are equal when
/// they resolve to equal [`Evaluator`]s.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    list: [Signal; SLOTS],
    listed: u8,
    weights: [i16; SLOTS],
    written: u8,
    heads: [Option<Head>; NETS],
    net: Option<Net>,
    pub mixer: Mixer,
    pub normalise: Normalise,
}

impl Spec {
    /// Every registered signal at its registry weight, the fixed mixer and
    /// shares: the played leaf. No net.
    pub const DEFAULT: Spec = Spec {
        list: DEFAULT_LIST,
        listed: COUNT as u8,
        weights: [0; SLOTS],
        written: 0,
        heads: [None; NETS],
        net: None,
        mixer: Mixer::Fixed,
        normalise: Normalise::Shares,
    };

    /// The listed signals, in order.
    pub fn signals(&self) -> &[Signal] {
        &self.list[..usize::from(self.listed)]
    }

    /// Lists `signals` (each once, at least one), in order. A net slot so
    /// listed keeps the head bound to it.
    pub fn set_signals(&mut self, signals: &[Signal]) -> Result<(), String> {
        if signals.is_empty() || signals.len() > SLOTS {
            return Err(format!("`signals` lists 1 to {SLOTS} signals"));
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

    /// Lists signals by name, in order: a registered signal's name, or
    /// `"net:<head>"`, which binds the next net slot to that head of the
    /// spec's net.
    pub fn set_signal_names(&mut self, names: &[&str]) -> Result<(), String> {
        let mut list = Vec::with_capacity(names.len());
        let mut heads = [None; NETS];
        let mut k = 0;
        for n in names {
            if let Some(h) = n.strip_prefix("net:") {
                let h = Head::new(h)?;
                if heads[..k].contains(&Some(h)) {
                    return Err(format!("`signals` lists `{n}` twice"));
                }
                let slot = Signal::NET
                    .get(k)
                    .ok_or_else(|| format!("`signals` lists at most {NETS} net heads"))?;
                heads[k] = Some(h);
                list.push(*slot);
                k += 1;
                continue;
            }
            list.push(Signal::of(n).ok_or_else(|| {
                let all: Vec<&str> = Signal::ALL.iter().map(|s| s.name()).collect();
                format!(
                    "`signals`: `{n}` is not a signal; the signals are {} and \"net:<head>\"",
                    all.join(", ")
                )
            })?);
        }
        self.set_signals(&list)?;
        self.heads = heads;
        Ok(())
    }

    /// Names the net the `"net:<head>"` signals read (`None`: no net).
    pub fn set_net(&mut self, net: Option<Net>) {
        self.net = net;
    }

    /// The net, if one is named.
    pub fn net(&self) -> Option<&Net> {
        self.net.as_ref()
    }

    /// The head bound to each net slot that is listed.
    fn bound(&self) -> [Option<Head>; NETS] {
        let mut b = [None; NETS];
        for s in self.signals() {
            if let Some(k) = s.slot() {
                b[k] = self.heads[k];
            }
        }
        b
    }

    /// The weights as written, one per listed signal ([`Spec::check`]).
    pub fn set_weights(&mut self, w: &[i16]) -> Result<(), String> {
        if w.is_empty() || w.len() > SLOTS {
            return Err(format!("`weights` is 1 to {SLOTS} integers"));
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

    /// The net keys together: a listed `"net:<head>"` needs a net, and
    /// each listed head is a per-seat head of it.
    pub fn check_net(&self) -> Result<(), String> {
        let heads: Vec<Head> = self.bound().into_iter().flatten().collect();
        match (&self.net, heads.first()) {
            (_, None) => Ok(()),
            (None, Some(h)) => Err(format!(
                "`signals` lists `net:{}`; name the net with `net = PATH`",
                h.name()
            )),
            (Some(n), _) => n.check(&heads),
        }
    }

    /// What the evaluator this spec names is, without its net's buffers.
    fn core(&self) -> Core {
        let mut w = [0i16; SLOTS];
        let mut on = 0u32;
        for (i, s) in self.signals().iter().enumerate() {
            on |= s.bit();
            w[*s as usize] = if i < usize::from(self.written) {
                self.weights[i]
            } else {
                s.def().weight
            };
        }
        let heads = self.bound();
        let digest = match (&self.net, heads.iter().any(Option::is_some)) {
            (Some(n), true) => n.digest(),
            _ => 0,
        };
        Core {
            w,
            on,
            heads,
            digest,
            mixer: self.mixer,
            normalise: self.normalise,
        }
    }

    /// The evaluator this spec names. With a net slot listed it holds the
    /// net's read, its buffers allocated here, once ([`net::Read`]).
    pub fn resolve(&self) -> Evaluator {
        let core = self.core();
        let net = match &self.net {
            Some(n) if core.heads.iter().any(Option::is_some) => {
                Some(Box::new(net::Read::new(n, &core.heads)))
            }
            _ => None,
        };
        Evaluator { core, net }
    }
}

impl Default for Spec {
    fn default() -> Self {
        Spec::DEFAULT
    }
}

impl PartialEq for Spec {
    fn eq(&self, o: &Spec) -> bool {
        self.core() == o.core() && self.net == o.net
    }
}

impl Eq for Spec {}

/// An evaluator without its net's buffers: which signals it reads, one weight
/// per signal id, the head bound to each read net slot, the net's digest
/// when it reads one (else 0), its mixer and its normaliser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Core {
    w: [i16; SLOTS],
    on: u32,
    heads: [Option<Head>; NETS],
    digest: u64,
    mixer: Mixer,
    normalise: Normalise,
}

/// A resolved evaluator: its [`Core`], and the net's read when it reads a
/// net slot. A searcher holds one; equal when their cores are.
pub struct Evaluator {
    core: Core,
    net: Option<Box<net::Read>>,
}

impl Clone for Evaluator {
    /// A copy with buffers of its own.
    fn clone(&self) -> Self {
        let net = self
            .net
            .as_ref()
            .map(|r| Box::new(net::Read::new(r.net(), &self.core.heads)));
        Evaluator {
            core: self.core,
            net,
        }
    }
}

impl PartialEq for Evaluator {
    fn eq(&self, o: &Evaluator) -> bool {
        self.core == o.core
    }
}

impl Eq for Evaluator {}

impl core::fmt::Debug for Evaluator {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        self.core.fmt(f)
    }
}

impl Default for Evaluator {
    fn default() -> Self {
        Spec::DEFAULT.resolve()
    }
}

impl Evaluator {
    /// The weight of each registered signal (0 for a signal it does not
    /// read).
    pub fn weights(&self) -> [i16; COUNT] {
        core::array::from_fn(|i| self.core.w[i])
    }

    /// The weight of each net slot (0 for a slot it does not read).
    pub fn net_weights(&self) -> [i16; NETS] {
        core::array::from_fn(|k| self.core.w[COUNT + k])
    }

    /// The component hash: FNV-1a over the evaluator's canonical bytes (each
    /// signal in id order with its read flag and weight, a read net slot's
    /// head name, then the net's digest when a slot is read, the mixer's and
    /// the normaliser's names), so a resumed run never mixes rows of two
    /// evaluators. A signal past the first six ([`PLAYED`]) is folded only
    /// when read, so every spec that reads none of them keeps the hash it had
    /// before they were registered.
    pub fn hash(&self) -> u64 {
        let c = &self.core;
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut eat = |b: u8| h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        let folded = |s: &Signal| (*s as usize) < PLAYED || c.on & s.bit() != 0;
        for s in DEFAULT_LIST.into_iter().filter(folded) {
            eat(u8::from(c.on & s.bit() != 0));
            c.w[s as usize].to_le_bytes().into_iter().for_each(&mut eat);
            if let Some(head) = s.slot().and_then(|k| c.heads[k]) {
                head.name().bytes().for_each(&mut eat);
                eat(0);
            }
        }
        if c.digest != 0 {
            c.digest.to_le_bytes().into_iter().for_each(&mut eat);
        }
        for name in [c.mixer.name(), c.normalise.name()] {
            name.bytes().for_each(&mut eat);
            eat(0);
        }
        h
    }

    /// The value of the world `(g, d)` per absolute seat, as `seat` sees it:
    /// the signals read through `seat`'s [`SeatView`], mixed and normalised. A
    /// finished game is scored by the rule (`sim::leaf`). A read net slot is
    /// the net's head over the same view ([`net::Read`]), only when `chars`
    /// is current; no allocation.
    pub fn value(
        &mut self,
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
        let (w, nw) = (self.weights(), self.net_weights());
        let c = &self.core;
        let read = signals::read(&v, program, current, c.on);
        let mut rel = c.mixer.score(&read, &w);
        if let Some(net) = self.net.as_deref_mut().filter(|_| current) {
            let mut heads: [PerSeat; NETS] = [[0; SEATS]; NETS];
            net.read(&v, &mut heads);
            for (r, x) in rel.iter_mut().zip(c.mixer.score(&heads, &nw)) {
                *r += net_points(x);
            }
        }
        let mut score = [0i64; SEATS];
        for (r, &x) in rel.iter().enumerate().take(v.seats().min(SEATS)) {
            if let Some(s) = score.get_mut(usize::from(v.abs(r as u8))) {
                *s = x;
            }
        }
        self.core.normalise.value(score, live)
    }
}

/// The net slots' summed score in material points ([`NET_UNIT`]), rounded
/// down.
fn net_points(score: i64) -> i64 {
    score.div_euclid(NET_UNIT)
}

#[cfg(test)]
mod tests {
    use super::net_points;

    /// Weight 64 is a pot worth 64 points: a share of 65,536 scaled by 64 is
    /// share / 1,024, rounded down; a negative weight rounds down too.
    #[test]
    fn net_points_are_per_pot_rounded_down() {
        assert_eq!(net_points(64 * 65_536), 64);
        assert_eq!(net_points(64 * 10_000), 9);
        assert_eq!(net_points(64 * 1_023), 0);
        assert_eq!(net_points(0), 0);
        assert_eq!(net_points(-1), -1);
        assert_eq!(net_points(-64 * 65_536), -64);
        for share in [0i64, 1, 1_023, 1_024, 18_951, 65_536] {
            assert_eq!(net_points(64 * share), share / 1_024, "{share}");
        }
    }
}
