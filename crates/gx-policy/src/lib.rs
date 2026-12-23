//! `gx-policy`: a bot is a [`Policy`]: it answers one decision from its
//! seat's view.
//!
//! Design: `docs/hld/26-policies.md` (and `docs/hld/00-overview.md`, row `gx-policy`).
//!
//! A policy gets the seat's [`SeatView`] (what that seat may know, CR 400.2),
//! the [`Pending`] decision (its legal list, in canonical order) and a
//! [`Ctx`] the driver fills, and answers the index of one legal action. It
//! owns no game state and no generator: the only randomness is [`draw`], a
//! pure function of `(game seed, seat, decision ordinal, salt)` (see
//! [`seed`] for the whole contract), so the same game gives the same
//! answers alone or beside others.
//!
//! # The hidden-information fence
//!
//! A [`Policy`] is handed a `&SeatView`. A `SeatView` keeps its board
//! private, never hands out a slot number and lists another seat's hand and
//! every library as counts only, so a masked policy has no path to a hidden
//! card. A cheating bot is a different trait, [`ClairvoyantPolicy`], over
//! [`gx_encode::FullView`] (every hidden zone filled; only `gx-encode`
//! builds one), so it is visible in its signature, and the driver picks the
//! mode at run time ([`ViewMode`]; masked by default). The fence is the type:
//!
//! ```compile_fail,E0308
//! use gx_encode::{FullView, Pending};
//! use gx_policy::{Ctx, Policy};
//!
//! fn leak<P: Policy>(p: &mut P, f: &FullView<'_>, d: &Pending<'_>, cx: &Ctx) -> u16 {
//!     p.choose(f, d, cx) // a masked policy takes a SeatView, not a FullView
//! }
//! ```
//!
//! ```compile_fail,E0616
//! fn peek(v: &gx_encode::SeatView<'_>) {
//!     let _ = &v.b; // the board behind a seat view is private
//! }
//! ```
//!
//! # Modules
//!
//! [`seed`] is the seeding contract and [`draw`] the one draw; [`first`],
//! [`random`], [`replay`], [`fixed`], [`heuristic`] and [`hbot`] are the baselines; [`registry`] finds the
//! baselines by name; [`mode`] is the view and play mode; [`clairvoyant`] is the
//! cheating trait and its call; [`obs`] is the generic observability sink and
//! trace v2 record grammar.

#![forbid(unsafe_code)]

pub mod clairvoyant;
pub mod coverage;
pub mod draw;
pub mod first;
pub mod fixed;
pub mod hbot;
pub mod heuristic;
pub mod mode;
pub mod obs;
pub mod random;
pub mod registry;
pub mod repeat;
pub mod replay;
pub mod seed;
pub mod watch;
pub mod with_facts;

use gx_core::control::{Decision, DecisionKind};
use gx_encode::facts::CardFacts;
use gx_encode::{Board, Pending, SeatView};
use gx_state::event::EmitStore;
use gx_view::derive::View;

pub use clairvoyant::{ClairvoyantPolicy, answer_clairvoyant, answer_clairvoyant_with_names};
pub use coverage::Coverage;
pub use draw::draw;
pub use first::First;
pub use fixed::Fixed;
pub use hbot::Hbot;
pub use heuristic::Heuristic;
pub use mode::{
    AutoDecision, CombatDamageMode, ElideCounts, ElideReason, ManaMode, PlayMode, PriorityPass,
    ViewMode,
};
pub use random::Random;
pub use registry::{Baseline, Policies, RegisterError, baseline, info, names};
pub use replay::Replay;
pub use with_facts::WithFacts;

/// What the driver tells a policy about one decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ctx {
    /// The game seed.
    pub seed: u64,
    /// The answering seat (absolute).
    pub seat: u8,
    /// That seat's decision ordinal in the game: 0 for its first decision.
    pub ordinal: u32,
    /// The turn number.
    pub turn: u32,
}

/// How far a policy is trusted to be a yardstick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    /// Pinned: its answers are a contract and other policies are measured
    /// against it.
    Baseline,
    /// Free to change between versions.
    Experimental,
}

/// What a driver needs to know about a policy before it plays one.
#[derive(Debug, PartialEq, Eq)]
pub struct Info {
    /// The name the registry and a trace header use.
    pub name: &'static str,
    /// Its tier.
    pub tier: Tier,
    /// It does not pay for spells itself: the game must run with automatic
    /// payment.
    pub needs_autopay: bool,
    /// It reads derived numbers (power, toughness, types, mana value): the
    /// driver must pull `chars` before every decision.
    pub needs_chars: bool,
    /// The bytes of per-game memory it keeps, cleared by `reset`.
    pub memory_bytes: u16,
}

/// A bot: answers one decision from its seat's view.
///
/// Object safe, so a host may hold a `dyn Policy`. There is no `Clone`
/// supertrait, but every policy in this crate derives `Clone`, and a driver
/// that forks a game bounds `P: Policy + Clone`.
///
/// `choose` must not allocate, read a clock or panic. It returns an index
/// below `p.codes.len()` (the driver also clamps it, see [`answer`]), and
/// 0 when in doubt. Memory kept between decisions is fixed-size, counted in
/// [`Info::memory_bytes`] and cleared by `reset`. The only randomness is
/// [`draw`].
pub trait Policy {
    /// What this policy is.
    fn info(&self) -> &'static Info;
    /// Starts a game: clears all memory. `seed` is the game seed, `seat`
    /// the seat it will answer for.
    fn reset(&mut self, seed: u64, seat: u8);
    /// The index in `p.codes` of the action to take.
    fn choose(&mut self, v: &SeatView<'_>, p: &Pending<'_>, cx: &Ctx) -> u16;
    /// Optional metadata describing the last [`Self::choose`] call.
    ///
    /// Non-generic so [`Policy`] stays object safe (`dyn Policy`).
    fn note(&self) -> obs::Note {
        obs::Note::NONE
    }
    /// A decision of `kind` with exactly one legal action, offered without a
    /// view: `true` means the policy has updated its memory exactly as
    /// [`Self::choose`] would have at that decision, and the driver answers
    /// it 0 (the only index [`answer`] can return there) without calling
    /// `choose`. `false`, the default, asks for a `choose` as usual. A
    /// driver may skip only this call, never the derived pull it makes for
    /// [`Info::needs_chars`]; [`Self::note`] after `true` reports nothing
    /// for the skipped decision. Allocates nothing.
    fn forced(&mut self, _kind: DecisionKind) -> bool {
        false
    }
    /// Turns the policy's own per-turn repeat check ([`repeat`]) on or off. A
    /// search's walk policies are off: the searcher keeps the seat's turn
    /// history at its roots, so the walks hash no view for it. The default
    /// does nothing.
    fn track_repeat(&mut self, _on: bool) {}
    /// Copies `src` into `self` for a walk resumed from a saved point: like
    /// `clone_from`, but a policy may leave out memory that only guards the
    /// real game, which the search's own root check covers (the turn history
    /// of [`repeat`]: an empty one costs a few stores, not a copy of its
    /// arrays). The default is `clone_from`.
    fn fork_from(&mut self, src: &Self)
    where
        Self: Sized + Clone,
    {
        self.clone_from(src);
    }
}

/// The one call every driver makes: builds the board, the seat view of
/// `d.answerer` and the pending decision over `codes`, asks `p`, and clamps
/// the answer below `d.count` (and `codes.len()`), so a policy that is off
/// by one cannot stall a game. `chars` is the current derived view, for a
/// policy whose [`Info::needs_chars`] is set. Allocates nothing.
pub fn answer<P: Policy + ?Sized, G: EmitStore + ?Sized>(
    p: &mut P,
    g: &mut G,
    chars: Option<View<'_>>,
    d: &Decision,
    codes: &[u32],
    cx: &Ctx,
) -> u16 {
    answer_with_names(p, g, chars, d, codes, cx, &[])
}

/// What a driver attaches to the [`Pending`] decision beside its legal list:
/// the choosable card-name shortlist (`Program::choosable_names`, CR 201.4,
/// 709.4a) and, for a policy that reads them, the printed card facts
/// ([`CardFacts`], HB1b). One argument rather than two, because a `Policy`
/// call is at the 7-argument limit `clippy.toml` pins; a driver that needs
/// neither passes [`Attach::NONE`].
#[derive(Clone, Copy, Default)]
pub struct Attach<'a> {
    /// The choosable card-name shortlist.
    pub names: &'a [u32],
    /// The table of printed card facts, `None` while no policy reads them.
    pub facts: Option<&'a CardFacts>,
}

impl<'a> Attach<'a> {
    /// Nothing attached.
    pub const NONE: Attach<'static> = Attach {
        names: &[],
        facts: None,
    };

    /// The name shortlist only: what [`answer`] attaches.
    pub const fn names(names: &'a [u32]) -> Self {
        Attach { names, facts: None }
    }
}

/// [`answer`] with `names` (`Program::choosable_names`) attached to the
/// [`Pending`] decision so `Choose` (`kind::NAME`) options decode to their
/// stable `u32` name ids (CR 201.4, 709.4a). Allocates nothing.
#[inline]
pub fn answer_with_names<P: Policy + ?Sized, G: EmitStore + ?Sized>(
    p: &mut P,
    g: &mut G,
    chars: Option<View<'_>>,
    d: &Decision,
    codes: &[u32],
    cx: &Ctx,
    names: &[u32],
) -> u16 {
    answer_with_facts(p, g, chars, d, codes, cx, Attach::names(names))
}

/// [`answer_with_names`] with `attach` attached to the [`Pending`] decision:
/// the name shortlist, and the printed card facts a policy reads through
/// [`SeatView::facts_of`] (HB1b). The fence stays: `facts_of` answers `None`
/// for an object the seat does not know, so a table of the whole program
/// leaks nothing about a hidden card. Allocates nothing.
pub fn answer_with_facts<P: Policy + ?Sized, G: EmitStore + ?Sized>(
    p: &mut P,
    g: &mut G,
    chars: Option<View<'_>>,
    d: &Decision,
    codes: &[u32],
    cx: &Ctx,
    attach: Attach<'_>,
) -> u16 {
    let v = SeatView::new(Board::new(g, chars), d.answerer);
    let pending = Pending::of(d, codes).with_names(attach.names);
    let pending = match attach.facts {
        Some(f) => pending.with_facts(f),
        None => pending,
    };
    clamp(p.choose(&v, &pending, cx), d, codes)
}

/// Answers a decision like [`answer`], then reports it to `sink` when
/// `K::ON` is `true`.
///
/// With [`obs::NoSink`] (`ON = false`), the reporting branch compiles out
/// completely. Allocates nothing.
pub fn answer_with<P: Policy + ?Sized, G: EmitStore + ?Sized, K: obs::Sink>(
    p: &mut P,
    g: &mut G,
    chars: Option<View<'_>>,
    d: &Decision,
    codes: &[u32],
    cx: &Ctx,
    sink: &mut K,
) -> u16 {
    let chosen = answer(p, g, chars, d, codes, cx);
    if K::ON {
        let info = p.info();
        let note = p.note();
        let n = d.count.min(u16::try_from(codes.len()).unwrap_or(u16::MAX));
        sink.decision(&obs::DecisionRec {
            g: 0,
            k: cx.ordinal,
            seat: d.answerer,
            policy: info.name,
            digest: obs::info_digest(info),
            native: chosen,
            n,
            level: note.level,
            exact: note.is_exact(),
        });
        if note.has_eval() {
            sink.eval(&obs::EvalRec {
                g: 0,
                k: cx.ordinal,
                evals: note.evals,
                batch: note.batch,
                top: note.top,
                value: note.value,
                seats: note.seats,
            });
        }
    }
    chosen
}

/// `i` clamped to the last legal index of `d` over `codes`; 0 when there
/// is none.
pub(crate) fn clamp(i: u16, d: &Decision, codes: &[u32]) -> u16 {
    let n = d.count.min(u16::try_from(codes.len()).unwrap_or(u16::MAX));
    i.min(n.saturating_sub(1))
}
