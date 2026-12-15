//! `gx-search::eval`: the leaf evaluator a search seat names in its `eval`
//! role (`leaf = "mix"`): named signals read through the searching seat's
//! view of the world, a mixer to a score per seat, a normaliser to a value per
//! seat.
//!
//! Design: [the leaf evaluator](../../../docs/search-bot.md#the-leaf-evaluator); module map row in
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

mod ask;
pub mod mix;
pub mod net;
pub mod signals;

use std::sync::Arc;

use gx_encode::SeatView;
use gx_encode::facts::CardFacts;
use gx_encode::view::Board;
use gx_state::play::scratch::Scratch;
use gx_view::ce::part::Program;
use gx_view::chars;

use crate::determinise::{Dv, St};
use crate::sim::SEATS;
use crate::sim::leaf;
use crate::tree::node::ONE;

pub use ask::Ask;
pub use mix::{Mixer, Normalise};
pub use net::{Head, Net, PriorError};
pub use signals::{COUNT, NETS, PLAYED, SLOTS, Signal};

use ask::pending;
use mix::net_points;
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

/// The default `base_prior_own` in Q16 (0.7; D31).
pub const BASE_PRIOR_OWN: u32 = 45_875;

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
    prior_base: [u32; 2],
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
        prior_base: [BASE_PRIOR_OWN, 0],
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

    /// Sets the base-policy prior share in Q16 (`0`..=`ONE`) for own/opponent points.
    pub fn set_prior_base(&mut self, own_q16: Option<u32>, opp_q16: Option<u32>) {
        self.prior_base[0] = own_q16.map_or(self.prior_base[0], |v| v.min(ONE as u32));
        self.prior_base[1] = opp_q16.map_or(self.prior_base[1], |v| v.min(ONE as u32));
    }

    /// The base-policy prior share at own points in Q16 (`0` = off).
    pub fn prior_base(&self) -> u32 {
        self.prior_base[0]
    }

    /// The base-policy prior share at opponent points in Q16 (`0` = off).
    pub fn prior_base_opp(&self) -> u32 {
        self.prior_base[1]
    }

    /// This spec with the leaf's keys at their defaults: its prior and, with
    /// a net prior, its net only. What a leaf other than `mix` may write.
    pub fn leafless(&self) -> Spec {
        let mut s = Spec::DEFAULT;
        s.prior_base = self.prior_base;
        if self.prior == Prior::Net {
            s.prior = Prior::Net;
            s.net = self.net;
            s.prior_temp = self.prior_temp;
            s.prior_mix = self.prior_mix;
        }
        s
    }

    /// Sets the normaliser (`normalise`).
    pub fn set_normalise(&mut self, n: Normalise) {
        self.normalise = n;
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
        mix::check_direct(self)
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
            prior_base: self.prior_base,
            mixer: self.mixer,
            normalise: self.normalise,
        }
    }

    /// [`Evaluator::hash`] of the evaluator this spec names, with no net
    /// buffers made for it.
    pub fn hash(&self) -> u64 {
        let (core, net, facts) = (self.core(), None, None);
        Evaluator { core, net, facts }.hash()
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
    prior_base: [u32; 2],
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
        // Always folded: the default moved from 0 to `BASE_PRIOR_OWN`, so a
        // hash that skipped the share would keep its old value for a different
        // searcher.
        b"base_prior_own".iter().for_each(|&b| eat(b));
        c.prior_base[0].to_le_bytes().into_iter().for_each(&mut eat);
        if c.prior_base[1] != 0 {
            b"base_prior_opp".iter().for_each(|&b| eat(b));
            c.prior_base[1].to_le_bytes().into_iter().for_each(&mut eat);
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

    /// The base-policy prior share at own points in Q16 (`0` = off).
    pub fn prior_base(&self) -> u32 {
        self.core.prior_base[0]
    }

    /// The base-policy prior share at opponent points in Q16 (`0` = off).
    pub fn prior_base_opp(&self) -> u32 {
        self.core.prior_base[1]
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
        self.value_with(g, d, program, x, seat, (None, None)).0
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
        self.value_with(g, d, program, x, seat, (Some(ask), None))
    }

    /// [`Evaluator::value`], and the prior at `ask` when given (its seat is
    /// `seat`): one `eval` when the value reads the net. Given `held` heads,
    /// the net is not read.
    fn value_with(
        &mut self,
        g: &mut St,
        d: &mut Dv,
        program: &dyn Program,
        x: &mut Scratch,
        seat: u8,
        (ask, held): (Option<Ask<'_>>, Option<&[PerSeat; NETS]>),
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
        // `direct` keeps the net's shares as they are; `shares` rounds to points.
        let direct = c.normalise == Normalise::Direct;
        let pts = |x| if direct { x } else { net_points(x) };
        let add = |rel: &mut [i64; SEATS], h: &[PerSeat; NETS]| {
            for (r, x) in rel.iter_mut().zip(c.mixer.score(h, &nw)) {
                *r += pts(x);
            }
        };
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
                add(&mut rel, &heads);
            }
            (Some(net), None) if current && reads => {
                let mut heads: [PerSeat; NETS] = [[0; SEATS]; NETS];
                match held {
                    Some(h) => heads = *h,
                    None => net.read(&v, &mut heads),
                }
                add(&mut rel, &heads);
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

#[cfg(test)]
mod tests;
