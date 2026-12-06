//! `gx-server::bot`: bot seats that play from the wire messages alone.
//!
//! A bot reads the same `decision` line a person's client reads and answers
//! with one option id, so a bot seat exercises the protocol end to end.
//!
//! - [`Policy::Fixed`] is the bench driver's fixed policy
//!   (`gx-bench::real_game`): keep; play a land at the first precombat-main
//!   priority of its own turn with an empty stack (CR 116.2a, 305.1), cast
//!   the first castable spell at its postcombat-main priority with an empty
//!   stack, pass otherwise; pay from the mana window in listed order, but
//!   never with a mana option already taken in the same payment; target
//!   an opponent seat, then an object an opponent owns; attack with
//!   everything, block nothing. Played over the wire it gives the driver's
//!   game exactly.
//!
//!   The payment rule: a mana ability with a mana cost that does not tap
//!   (`{1}: add one`) is listed again in the window that pays its own
//!   cost. Taking it there is legal (CR 605.3a) but nests for ever, and
//!   the cast's undo mark fills (a counted capacity stall). So the policy
//!   remembers the mana option ids (an id is the source slot and ability,
//!   04) it took since the last decision that was not a mana window, and
//!   in a mana window with no `done` and no `abandon` takes the first mana
//!   option not among them. A window that lists `abandon` is one the
//!   engine found unpayable by every source that only taps (CR 601.2g):
//!   the policy takes it (CR 601.2h) and casts nothing more that turn. The
//!   mana options listed beside it are sources that cost mana (`{2}: add
//!   one`), and trying them rolls the cast back anyway, so without the
//!   abandon the cast, rollback and recast would repeat for ever. (A
//!   source that adds more than it costs is therefore not used: a declared
//!   limit of this policy.) A tapping ability is never listed twice in one
//!   payment, so on decks without a costed source the answers are the
//!   driver's.
//! - [`Policy::Random`] picks a listed option uniformly, from its own
//!   seeded generator (deterministic per seed and seat).
//! - [`Policy::Native`] is a `gx_policy` baseline (`native-<name>`, any name
//!   of `gx_policy::registry::names()`). It does not read the wire: the
//!   session answers for it from the seat's own view
//!   ([`crate::session::Session::native_choose`]). A host can seat only a
//!   masked baseline this way (a clairvoyant policy is not a `Policy`, and
//!   a table that names one is refused, see `table::refusal`).
//! - [`Policy::Search`] is a hosted search seat (`search`, or
//!   `search[k=v;...]` for its settings, [`crate::search_settings`]). It runs
//!   `gx-search` from the session's live position at a searched decision and
//!   answers with its choice; every other decision, and every decision once
//!   the game's simulations are spent, is its base policy's
//!   (`native-hbot`), answered as a native seat is
//!   ([`crate::session::Session::search_choose`]). The tree walks with
//!   `hbot` and the program's card facts, and its base answers with the
//!   facts attached, as the pair arm does (D26); `walk = "heuristic"` walks
//!   with the heuristic and answers the base without facts, the seat before
//!   D26 reached the server. A search runs without the caller's lock through
//!   [`crate::session::SearchJob`].
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_core::control::step::id as stepid;
use gx_encode::facts::CardFacts;
use gx_policy::Policy as _;
use gx_policy::registry::{self, Baseline};
use gx_search::tree::macros::Variant;
use gx_state::rng::Xoshiro256;

use crate::search_settings::{self, SearchCaps, SearchSettings};
use crate::session::Answer;
use crate::wire::{Ask, Opt};

/// The base policy of a search seat: it answers every unsearched decision,
/// and every decision once the game's simulations are spent.
pub const BASE: &str = "hbot";

/// What the fixed policy remembers between decisions.
#[derive(Clone, Debug, Default)]
pub struct Memory {
    /// The turn this bot last played a land in.
    pub land_turn: Option<i64>,
    /// Mana option ids taken since the last decision that was not a mana
    /// window (the payment rule).
    pub paid: Vec<u32>,
    /// The turn a cast was abandoned in: nothing more is cast in it.
    pub no_cast: Option<i64>,
}

/// A bot's policy and its own memory.
#[derive(Clone, Debug)]
pub enum Policy {
    /// The bench driver's policy and its memory.
    Fixed(Memory),
    /// Uniform over the listed options.
    Random(Xoshiro256),
    /// A `gx_policy` baseline, answered in process from the seat view.
    Native(Box<Baseline>),
    /// A hosted search seat ([`SearchSeat`]).
    Search(Box<SearchSeat>),
}

/// What a hosted search seat keeps over one game.
#[derive(Clone, Debug)]
pub struct SearchSeat {
    /// Its checked settings.
    pub settings: SearchSettings,
    /// Its table's caps.
    pub caps: SearchCaps,
    /// The table's bot seed: every decision seed of the search is its child
    /// (`gx_policy::seed::decision_seed`), never the game seed's.
    pub seed: u64,
    /// Simulations it has run in this game: the game cap's counter.
    pub used: u64,
    /// The base policy: the seat's answer at every decision it does not
    /// search, and after its simulations are spent.
    pub base: Baseline,
    /// The macro variant the tree chose at the declaration in progress, if
    /// any ([`crate::session::Session::search_choose`]): the seat plays the
    /// declaration's later decisions with it.
    pub(crate) decl: Option<Variant>,
    /// The program's printed card facts, built at the seat's first answer
    /// when it walks with `hbot` ([`SearchSettings::hbot`]), then kept for
    /// the game.
    pub(crate) facts: Option<Box<CardFacts>>,
}

impl Policy {
    /// The fixed policy.
    pub fn fixed() -> Self {
        Policy::Fixed(Memory::default())
    }

    /// The random policy, seeded by `seed` and `seat`.
    pub fn random(seed: u64, seat: u8) -> Self {
        Policy::Random(Xoshiro256::from_seed(
            seed ^ (u64::from(seat) + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15),
        ))
    }

    /// The native policy `name` (a name of `gx_policy::registry::names()`),
    /// reset for a game of `seed` at `seat`.
    pub fn native(name: &str, seed: u64, seat: u8) -> Option<Self> {
        let mut b = registry::baseline(name)?;
        b.reset(seed, seat);
        Some(Policy::Native(Box::new(b)))
    }

    /// The search seat `text` (`search` or `search[k=v;...]`), checked
    /// against `caps`, with its base reset for a game of `seed` at `seat`.
    pub fn search(text: &str, caps: &SearchCaps, seed: u64, seat: u8) -> Result<Self, String> {
        let settings = search_settings::parse(text, caps)?;
        let mut base = registry::baseline(BASE)
            .ok_or_else(|| format!("{BASE:?} is not a registered base policy"))?;
        base.reset(seed, seat);
        Ok(Policy::Search(Box::new(SearchSeat {
            settings,
            caps: *caps,
            seed,
            used: 0,
            base,
            decl: None,
            facts: None,
        })))
    }

    /// The policy named `name`: `fixed`, `random`, a `search` seat (its
    /// settings `search[k=v;...]`, with [`SearchCaps::DEFAULT`]), or
    /// `native-<name>` for a registered baseline.
    pub fn named(name: &str, seed: u64, seat: u8) -> Option<Self> {
        match name {
            "fixed" => Some(Self::fixed()),
            "random" => Some(Self::random(seed, seat)),
            _ if name.starts_with("search") => {
                Self::search(name, &SearchCaps::DEFAULT, seed, seat).ok()
            }
            _ => Self::native(name.strip_prefix("native-")?, seed, seat),
        }
    }

    /// Whether this policy needs the table's automatic payment: a native
    /// baseline that pays for no spell itself (`Info::needs_autopay`), and a
    /// search seat, which pays through its base policy.
    pub fn needs_autopay(&self) -> bool {
        match self {
            Policy::Native(b) => b.info().needs_autopay,
            Policy::Search(_) => true,
            _ => false,
        }
    }

    /// The answer to `ask`. A native policy or a search seat has no wire
    /// answer: it gets no ids, which the session refuses (the host answers it
    /// through `Session::native_choose` or `Session::search_choose`, never by
    /// this call).
    pub fn choose(&mut self, ask: &Ask) -> Answer {
        let i = match self {
            Policy::Native(_) | Policy::Search(_) => {
                return Answer {
                    tag: ask.tag,
                    ids: Vec::new(),
                };
            }
            Policy::Fixed(m) => fixed(m, ask),
            Policy::Random(r) => {
                let n = ask.options.len().max(1) as u64;
                (r.next_u64() % n) as usize
            }
        };
        let id = ask
            .options
            .get(i)
            .or(ask.options.first())
            .map_or(0, |o| o.id);
        Answer {
            tag: ask.tag,
            ids: vec![id],
        }
    }
}

fn find(o: &[Opt], act: &str) -> Option<usize> {
    o.iter().position(|x| x.act == act)
}

/// The fixed policy's index into `ask.options` (the driver's `choose`,
/// with the payment rule).
fn fixed(m: &mut Memory, ask: &Ask) -> usize {
    let o = &ask.options;
    let window = ask.kind == "choose" && find(o, "mana").is_some();
    if !window {
        m.paid.clear();
    }
    match ask.kind.as_str() {
        "mulligan" => find(o, "keep").unwrap_or(0),
        "priority" => priority(m, ask),
        "declare_attackers" => find(o, "attack").or(find(o, "done")).unwrap_or(0),
        "declare_blockers" => find(o, "done").unwrap_or(0),
        "choose" => find(o, "done")
            .or_else(|| abandon(m, ask))
            .or_else(|| mana(&mut m.paid, o))
            .unwrap_or_else(|| target(ask)),
        _ => 0,
    }
}

/// A mana window's pick under the payment rule (see the module doc): the
/// first mana option not yet taken in this payment.
fn mana(paid: &mut Vec<u32>, o: &[Opt]) -> Option<usize> {
    let i = o
        .iter()
        .position(|x| x.act == "mana" && !paid.contains(&x.id))?;
    paid.push(o.get(i)?.id);
    Some(i)
}

/// Gives up the cast (CR 601.2h) when the window lists `abandon`: the
/// engine found that no mana source that taps can pay it.
fn abandon(m: &mut Memory, ask: &Ask) -> Option<usize> {
    let i = find(&ask.options, "abandon")?;
    m.no_cast = Some(ask.turn);
    Some(i)
}

fn priority(m: &mut Memory, ask: &Ask) -> usize {
    let mine = i64::from(ask.seat) == ask.active && ask.stack == 0;
    if mine && ask.step == i64::from(stepid::MAIN1) && m.land_turn != Some(ask.turn) {
        m.land_turn = Some(ask.turn);
        find(&ask.options, "play_land").unwrap_or(0)
    } else if mine && ask.step == i64::from(stepid::MAIN2) && m.no_cast != Some(ask.turn) {
        find(&ask.options, "cast").unwrap_or(0)
    } else {
        0
    }
}

/// A target: an opponent seat, then an object an opponent owns.
fn target(ask: &Ask) -> usize {
    let seat = i64::from(ask.seat);
    let choose = |x: &&Opt| x.act == "choose";
    let opp_seat = ask
        .options
        .iter()
        .position(|x| choose(&x) && x.n.is_some_and(|n| n < 16 && n != seat));
    let opp_obj = || {
        ask.options.iter().position(|x| {
            choose(&x) && x.n.is_some_and(|n| n >= 16 && n - 16 < 0xffff) && x.own != Some(seat)
        })
    };
    opp_seat.or_else(opp_obj).unwrap_or(0)
}
