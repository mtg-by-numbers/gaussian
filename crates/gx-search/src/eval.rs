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
//! the slots' summed `w * share` is divided by 65,536, rounded
//! symmetrically to the nearest integer, before it joins the material score.
//! Weight 64 is a pot worth 64 points: a seat 10% of the pot ahead gains
//! about 6.4. Weight 0 adds nothing, so a spec with its net slots at 0 mixes
//! as one without them.
//!
//! A net's policy head is the tree's prior (N2, `prior = "net"`,
//! [`Spec::set_prior`]): [`Evaluator::prior`] reads it at a node the tree
//! creates, through the deciding seat's view and options, and
//! [`Evaluator::value_prior`] answers the leaf value and the prior from one
//! `eval` when the searching seat decides there ([`net::Read::both`]). The
//! default is the uniform prior and folds nothing into the hash.
//!
//! A finished game is a rule, not a signal: the evaluator scores it as the
//! played leaf does (`sim::leaf`, CR 104.2a, 104.4a, 800.4a). Integer
//! arithmetic; no allocation.

pub mod mix;
pub mod net;
pub mod signals;

use std::sync::Arc;

use gx_core::control::Decision;
use gx_encode::SeatView;
use gx_encode::facts::CardFacts;
use gx_encode::view::{Board, Pending};
use gx_state::scratch::n4::Scratch;
use gx_view::ce::part::Program;
use gx_view::chars;

use crate::determinise::{Dv, St};
use crate::sim::SEATS;
use crate::sim::leaf;
use crate::tree::node::ONE;

pub use mix::{Mixer, Normalise};
pub use net::{Head, Net, PriorError};
pub use signals::{COUNT, NETS, PLAYED, SLOTS, Signal};

use signals::PerSeat;

/// The divisor of the net slots' summed score: a net slot's weight is
/// material points per whole pot of its head (shares of 65,536), so the
/// slots join the material score as `round(sum of w * share / NET_UNIT)`
/// (symmetric half-away-from-zero).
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

/// The tree's prior over a node's candidates (`[seat.eval] prior`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Prior {
    /// PUCT's uniform prior, `65,536 / A` (the default).
    #[default]
    Uniform,
    /// The net's policy head over the deciding seat's options (N2).
    Net,
}

impl Prior {
    /// Its name as a run file writes it.
    pub fn name(self) -> &'static str {
        match self {
            Prior::Uniform => "uniform",
            Prior::Net => "net",
        }
    }

    /// The prior called `name`.
    pub fn of(name: &str) -> Option<Prior> {
        [Prior::Uniform, Prior::Net]
            .into_iter()
            .find(|p| p.name() == name)
    }
}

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
    prior: Prior,
    prior_temp: u32,
    prior_mix: u32,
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
        prior: Prior::Uniform,
        prior_temp: ONE as u32,
        prior_mix: 0,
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

    /// Sets the tree's prior (`prior`).
    pub fn set_prior(&mut self, p: Prior) {
        self.prior = p;
    }

    /// The tree's prior.
    pub fn prior(&self) -> Prior {
        self.prior
    }

    /// Sets the policy softmax temperature in Q16 (`ONE` = 1.0).
    pub fn set_prior_temp(&mut self, temp_q16: u32) {
        self.prior_temp = temp_q16.max(1);
    }

    /// The policy softmax temperature in Q16.
    pub fn prior_temp(&self) -> u32 {
        self.prior_temp
    }

    /// Sets the uniform-prior mixing fraction in Q16 (`0`..=`ONE`).
    pub fn set_prior_mix(&mut self, mix_q16: u32) {
        self.prior_mix = mix_q16.min(ONE as u32);
    }

    /// The uniform-prior mixing fraction in Q16.
    pub fn prior_mix(&self) -> u32 {
        self.prior_mix
    }

    /// This spec with the leaf's keys at their defaults: its prior and, with
    /// a net prior, its net only. What a leaf other than `mix` may write.
    pub fn leafless(&self) -> Spec {
        let mut s = Spec::DEFAULT;
        if self.prior == Prior::Net {
            s.prior = Prior::Net;
            s.net = self.net;
            s.prior_temp = self.prior_temp;
            s.prior_mix = self.prior_mix;
        }
        s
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

    /// The prior keys together: `prior = "net"` needs a net with a
    /// per-option policy head.
    pub fn check_prior(&self) -> Result<(), String> {
        match (self.prior, &self.net) {
            (Prior::Uniform, _) => Ok(()),
            (Prior::Net, None) => Err(
                "`prior = \"net\"` reads a net's policy head; name the net with `net = PATH`"
                    .into(),
            ),
            (Prior::Net, Some(n)) => n.check_policy(),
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
        let prior = self.prior == Prior::Net && self.net.is_some();
        let digest = match (&self.net, heads.iter().any(Option::is_some) || prior) {
            (Some(n), true) => n.digest(),
            _ => 0,
        };
        Core {
            w,
            on,
            heads,
            digest,
            prior,
            prior_temp: if prior { self.prior_temp } else { ONE as u32 },
            prior_mix: if prior { self.prior_mix } else { 0 },
            mixer: self.mixer,
            normalise: self.normalise,
        }
    }

    /// The evaluator this spec names. With a net slot listed or a net prior
    /// it holds the net's read, its buffers allocated here, once
    /// ([`net::Read`]).
    pub fn resolve(&self) -> Evaluator {
        let core = self.core();
        let net = match &self.net {
            Some(n) if core.heads.iter().any(Option::is_some) || core.prior => {
                Some(Box::new(net::Read::with_prior_params(
                    n,
                    &core.heads,
                    core.prior,
                    core.prior_temp,
                    core.prior_mix,
                )))
            }
            _ => None,
        };
        Evaluator {
            core,
            net,
            facts: None,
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
        self.core() == o.core() && self.net == o.net
    }
}

impl Eq for Spec {}

/// An evaluator without its net's buffers: which signals it reads, one weight
/// per signal id, the head bound to each read net slot, the net's digest
/// when it reads one (else 0), whether it reads the net's prior, its mixer
/// and its normaliser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Core {
    w: [i16; SLOTS],
    on: u32,
    heads: [Option<Head>; NETS],
    digest: u64,
    prior: bool,
    prior_temp: u32,
    prior_mix: u32,
    mixer: Mixer,
    normalise: Normalise,
}

/// A resolved evaluator: its [`Core`], and the net's read when it reads a
/// net slot. A searcher holds one; equal when their cores are.
pub struct Evaluator {
    core: Core,
    net: Option<Box<net::Read>>,
    facts: Option<Arc<CardFacts>>,
}

impl Clone for Evaluator {
    /// A copy with buffers of its own.
    fn clone(&self) -> Self {
        let net = self.net.as_ref().map(|r| {
            Box::new(net::Read::with_prior_params(
                r.net(),
                &self.core.heads,
                self.core.prior,
                self.core.prior_temp,
                self.core.prior_mix,
            ))
        });
        Evaluator {
            core: self.core,
            net,
            facts: self.facts.clone(),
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
    /// Attaches printed [`CardFacts`] so every leaf and prior [`SeatView`]
    /// carries them via [`SeatView::with_facts`] (zero allocation at leaves).
    #[must_use]
    pub fn with_facts(mut self, facts: Arc<CardFacts>) -> Self {
        self.facts = Some(facts);
        self
    }

    /// Builds and attaches [`CardFacts`] once for `program` (`cards` entries).
    #[must_use]
    pub fn build_facts(self, program: &dyn Program, cards: u16) -> Self {
        self.with_facts(Arc::new(CardFacts::build(program, cards)))
    }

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
    /// head name, then the net's digest when a slot or the prior reads it,
    /// `prior=net` when it does, the mixer's and the normaliser's names), so a resumed run never mixes rows of two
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
        if c.prior {
            b"prior=net".iter().for_each(|&b| eat(b));
            eat(0);
            if c.prior_temp != ONE as u32 {
                b"prior_temp".iter().for_each(|&b| eat(b));
                c.prior_temp.to_le_bytes().into_iter().for_each(&mut eat);
            }
            if c.prior_mix != 0 {
                b"prior_mix".iter().for_each(|&b| eat(b));
                c.prior_mix.to_le_bytes().into_iter().for_each(&mut eat);
            }
        }
        for name in [c.mixer.name(), c.normalise.name()] {
            name.bytes().for_each(&mut eat);
            eat(0);
        }
        h
    }

    /// Whether it reads the net's policy head as the tree's prior.
    pub fn prior_on(&self) -> bool {
        self.core.prior && self.net.as_deref().is_some_and(net::Read::has_policy)
    }

    /// Whether a leaf's value reads the net (a net slot is listed), so that
    /// [`Evaluator::value_prior`] saves an `eval`.
    pub fn reads_net(&self) -> bool {
        self.core.heads.iter().any(Option::is_some)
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
        self.value_with(g, d, program, x, seat, None).0
    }

    /// The net prior at the decision `dec` over its legal list `codes`: one
    /// share of 65,536 per candidate (its first code index in `cands`) into
    /// `out`, read through the deciding seat's view and options. Refused by
    /// name ([`PriorError`]); no allocation.
    pub fn prior(
        &mut self,
        g: &mut St,
        d: &mut Dv,
        program: &dyn Program,
        x: &mut Scratch,
        ask: Ask<'_>,
    ) -> Result<(), PriorError> {
        let Ask {
            dec,
            codes,
            cands,
            out,
        } = ask;
        let net = self
            .net
            .as_deref_mut()
            .filter(|_| self.core.prior)
            .ok_or(PriorError::NoPolicy)?;
        if chars::pull(&*g, d, &program, x).is_err() {
            return Err(PriorError::Chars);
        }
        let view = gx_view::derive::Buffer::view(&*d);
        let mut v = SeatView::new(Board::new(g, Some(view)), dec.answerer);
        let mut p = pending(program, dec, codes);
        if let Some(f) = self.facts.as_deref() {
            v = v.with_facts(f);
            p = p.with_facts(f);
        }
        net.policy(&v, &p, cands, out)
    }

    /// [`Evaluator::value`] for `seat` and, when `seat` answers `dec`,
    /// [`Evaluator::prior`] there, the net's value heads and policy from one
    /// `eval`: the value is the bits `value` gives. Another seat's decision
    /// is two reads.
    pub fn value_prior(
        &mut self,
        g: &mut St,
        d: &mut Dv,
        program: &dyn Program,
        x: &mut Scratch,
        seat: u8,
        ask: Ask<'_>,
    ) -> ([i64; SEATS], Result<(), PriorError>) {
        if ask.dec.answerer != seat || !self.prior_on() {
            let pr = self.prior(g, d, program, x, ask);
            return (self.value(g, d, program, x, seat), pr);
        }
        self.value_with(g, d, program, x, seat, Some(ask))
    }

    /// [`Evaluator::value`], and the prior at `ask` when given (its seat is
    /// `seat`): one `eval` when the value reads the net.
    fn value_with(
        &mut self,
        g: &mut St,
        d: &mut Dv,
        program: &dyn Program,
        x: &mut Scratch,
        seat: u8,
        ask: Option<Ask<'_>>,
    ) -> ([i64; SEATS], Result<(), PriorError>) {
        let live = leaf::live(g);
        if let Some(v) = leaf::finished(g, live) {
            return (v, Err(PriorError::Eval));
        }
        let current = chars::pull(&*g, d, &program, x).is_ok();
        let view = current.then(|| gx_view::derive::Buffer::view(&*d));
        let mut v = SeatView::new(Board::new(g, view), seat);
        if let Some(f) = self.facts.as_deref() {
            v = v.with_facts(f);
        }
        let (w, nw) = (self.weights(), self.net_weights());
        let c = &self.core;
        let read = signals::read(&v, program, current, c.on);
        let mut rel = c.mixer.score(&read, &w);
        let mut pr = Err(PriorError::NoPolicy);
        let net = self.net.as_deref_mut();
        let reads = c.heads.iter().any(Option::is_some);
        match (net, ask) {
            (
                Some(net),
                Some(Ask {
                    dec,
                    codes,
                    cands,
                    out,
                }),
            ) if current => {
                let mut p = pending(program, dec, codes);
                if let Some(f) = self.facts.as_deref() {
                    p = p.with_facts(f);
                }
                let mut heads: [PerSeat; NETS] = [[0; SEATS]; NETS];
                pr = if reads {
                    net.both(&v, &p, &mut heads, cands, out)
                } else {
                    net.policy(&v, &p, cands, out)
                };
                for (r, x) in rel.iter_mut().zip(c.mixer.score(&heads, &nw)) {
                    *r += net_points(x);
                }
            }
            (Some(net), None) if current && reads => {
                let mut heads: [PerSeat; NETS] = [[0; SEATS]; NETS];
                net.read(&v, &mut heads);
                for (r, x) in rel.iter_mut().zip(c.mixer.score(&heads, &nw)) {
                    *r += net_points(x);
                }
            }
            (_, Some(_)) if !current => pr = Err(PriorError::Chars),
            _ => {}
        }
        let mut score = [0i64; SEATS];
        for (r, &x) in rel.iter().enumerate().take(v.seats().min(SEATS)) {
            if let Some(s) = score.get_mut(usize::from(v.abs(r as u8))) {
                *s = x;
            }
        }
        (self.core.normalise.value(score, live), pr)
    }
}

/// The net slots' summed score in material points ([`NET_UNIT`]), rounded
/// symmetrically to the nearest integer (half away from zero).
fn net_points(score: i64) -> i64 {
    const HALF: i128 = NET_UNIT as i128 / 2;
    const UNIT: i128 = NET_UNIT as i128;
    let s = i128::from(score);
    let r = if s >= 0 {
        (s + HALF) / UNIT
    } else {
        -((-s + HALF) / UNIT)
    };
    r as i64
}

/// What a prior is asked at: the decision, its legal list, each
/// candidate's first code index into it, and where each candidate's share of
/// 65,536 is written (as long as `cands`).
pub struct Ask<'a> {
    /// The decision; its answerer's view is read.
    pub dec: &'a Decision,
    /// Its legal list.
    pub codes: &'a [u32],
    /// Each candidate's code index.
    pub cands: &'a [u16],
    /// Each candidate's prior.
    pub out: &'a mut [u32],
}

/// `dec`'s pending form over `codes` with the program's name shortlist and
/// count, as the training record encodes a decision's options.
fn pending<'a>(program: &'a dyn Program, dec: &Decision, codes: &'a [u32]) -> Pending<'a> {
    Pending::of(dec, codes)
        .with_names(program.choosable_names())
        .with_name_count(program.name_count())
}

#[cfg(test)]
mod tests {
    use super::net_points;

    /// Weight 64 is a pot worth 64 points: a share of 65,536 scaled by 64 is
    /// share / 1,024, rounded symmetrically to the nearest integer.
    #[test]
    fn net_points_are_per_pot_rounded_nearest() {
        assert_eq!(net_points(64 * 65_536), 64);
        assert_eq!(net_points(64 * 10_000), 10);
        assert_eq!(net_points(64 * 1_023), 1);
        assert_eq!(net_points(64 * 511), 0);
        assert_eq!(net_points(64 * 512), 1);
        assert_eq!(net_points(0), 0);
        assert_eq!(net_points(-1), 0);
        assert_eq!(net_points(-32_767), 0);
        assert_eq!(net_points(-32_768), -1);
        assert_eq!(net_points(32_767), 0);
        assert_eq!(net_points(32_768), 1);
        assert_eq!(net_points(-64 * 65_536), -64);
        assert_eq!(net_points(-64 * 512), -1);
        assert_eq!(net_points(-64 * 511), 0);
        // Small weight (w = 16): a 6% share diff (~3,932) rounds to 1, not 0.
        assert_eq!(net_points(16 * 3_932), 1);
        assert_eq!(net_points(-16 * 3_932), -1);
        for share in [0i64, 1, 511, 512, 1_023, 1_024, 18_951, 65_536] {
            let want = (share + 512) / 1_024;
            assert_eq!(net_points(64 * share), want, "{share}");
            assert_eq!(net_points(-64 * share), -want, "-{share}");
        }
        // Extreme values do not overflow.
        assert_eq!(net_points(i64::MAX), 140_737_488_355_328);
        assert_eq!(net_points(i64::MIN), -140_737_488_355_328);
    }

    /// With symmetric nearest-integer rounding, a net share lead shifts leaf
    /// shares smoothly and monotonically across w = 0, 16, 32, 64, 128.
    #[test]
    fn net_points_shift_shares_smoothly_across_weights() {
        use crate::sim::leaf;
        let base = [60i64, 60, 60, 60];
        // Seat 0 leads seat 1 by 6.25% of the pot (4,096 / 65,536), giving
        // +1, +2, +4, +8 material points at w = 16, 32, 64, 128.
        let net_shares = [20_480i64, 16_384, 16_384, 12_288];
        let live = 0b1111u8;
        let mut prev_gap = -1i64;
        for w in [0i64, 16, 32, 64, 128] {
            let scores = core::array::from_fn(|i| base[i] + net_points(w * net_shares[i]));
            let vals = leaf::shares(scores, live);
            let gap = vals[0] - vals[1];
            if w == 0 {
                assert_eq!(gap, 0);
            } else {
                assert!(
                    gap > prev_gap,
                    "w={w}: gap {gap} did not strictly increase over {prev_gap} (scores={scores:?}, vals={vals:?})"
                );
            }
            prev_gap = gap;
        }
    }
}
