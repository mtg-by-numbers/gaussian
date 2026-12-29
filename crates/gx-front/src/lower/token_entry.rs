//! `gx-front::lower::token_entry`: how a token enters, the one reader of the `entry` of a
//! `CreateTokens`, whatever its recipe (CR 111.1, 303.4f, 508.4, 509.4, 614.1d).
//!
//! | `entry` | [`Entry`] | CR |
//! |---|---|---|
//! | `tapped` | `tapped`, which the token's face or the copy itself holds | 614.1d |
//! | `states` of one `AttachedTo` | `EnterState::AttachedTo(host)` | 303.4f, 303.7 |
//! | `states` of one `AttachedToPlayer` that names a target | `EnterState::AttachedToPlayer(player)` | 303.4f, 702.5d |
//! | one `Attacking` naming no player | `EnterState::Attacking(None)`: each token's controller chooses | 508.4 |
//! | one `Attacking` naming the loop's player, the event's or the source's defending player | `EnterState::Attacking(Some(p))` | 508.4, 603.2, 608.2c |
//! | the same "or a planeswalker they control" | `EnterState::AttackingOrWalker(p)` | 508.4, 508.7 |
//! | `counters` | the creation, then one `AddCounters` over its `ObjSet::Entering` for each kind ([`with_more`]) | 122.6, 614.1c |
//! | `states` of one `ChangesUntil` | the creation, then its `Continuous` over the same set ([`with_more`]) | 611.2e |
//! | one `Blocking` naming a target, the creature a block names or the loop's object | `EnterState::Blocking(attacker)` | 509.4 |
//!
//! Refused `engine:token entry`: another controller, two states, counters with a state or for
//! several players or kinds of token, a tapped blocker, "or a
//! planeswalker" with no player.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::filter::{obj_ref, player_ref};
use super::lanes::m1_thisway::with;
use super::library::arrival_counter;
use super::{Refusal, empty, null};
use crate::json::Value;
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef};
use gx_ir::tokens::{EnterState, TokensEnter};

/// How the tokens of one instruction enter.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Entry {
    /// Tapped (CR 614.1d: a replacement as they enter, no `Tap`).
    pub tapped: bool,
    /// Attached, attacking or blocking.
    pub state: Option<EnterState>,
}

impl Entry {
    /// `make`, with its tokens in this state.
    pub fn of(self, make: Effect) -> Effect {
        match self.state {
            None => make,
            Some(state) => Effect::TokensEnter(Box::new(TokensEnter { make, state })),
        }
    }

    /// Whether the tokens are in the combat as they enter.
    pub const fn fights(self) -> bool {
        !matches!(
            self.state,
            None | Some(EnterState::AttachedTo(_) | EnterState::AttachedToPlayer(_))
        )
    }
}

fn refuse() -> Refusal {
    "engine:token entry".to_owned()
}

/// The effects of a `CreateTokens` whose tokens enter with counters, or changed for a time: the creation at
/// index `at` of its body, then the counters of each kind and the changes on what it makes, as it enters (CR
/// 122.6, 611.2e, 614.1c). `None` for any other operation.
pub(super) fn with_more(op: &Value, at: usize) -> Option<Result<Vec<Effect>, Refusal>> {
    let a = super::args(op);
    let entry = a.get("entry")?;
    if super::kind(op) != Some("CreateTokens") {
        return None;
    }
    let of = |k: &str| entry.get(k).and_then(Value::arr).unwrap_or(&[]);
    let until = match of("states") {
        [s] => s.get("ChangesUntil"),
        _ => None,
    };
    let list = of("counters");
    if list.is_empty() && until.is_none() {
        return None;
    }
    let since = crate::fields::mark();
    let none = || Value::Arr(Vec::new());
    let mut entered = with(entry, "counters", none());
    if until.is_some() {
        entered = with(&entered, "states", none());
    }
    let plain = with(a, "entry", entered);
    Some((|| {
        let mut out = super::tokens::effects(&plain)?;
        crate::fields::read_rewritten(since, a, &plain);
        if !matches!(
            out[..],
            [Effect::CreateTokens(_) | Effect::CreateTokenCopies(_)]
        ) {
            return Err(refuse());
        }
        let on = ObjSet::Entering(u8::try_from(at).map_err(|_| refuse())?);
        for one in list {
            let one = with(entry, "counters", Value::Arr(vec![one.clone()]));
            let (counter, count) = arrival_counter(&one)?.ok_or_else(refuse)?;
            out.push(Effect::AddCounters {
                on: on.clone(),
                counter,
                count,
            });
        }
        if let Some(x) = until {
            let what = |k: &str| x.get(k).unwrap_or(&Value::Null);
            let changes = super::lanes::arrive_changes::changes_for;
            out.extend(changes(what("changes"), what("duration"), at)?);
        }
        Ok(out)
    })())
}

/// The `entry` of `a`, the arguments of a `CreateTokens`.
pub(super) fn read(a: &Value) -> Result<Entry, Refusal> {
    let e = a.get("entry").unwrap_or(&Value::Null);
    if !(null(e.get("controller")) && empty(e.get("counters"))) {
        return Err(refuse());
    }
    let tapped = matches!(e.get("tapped"), Some(Value::Bool(true)));
    let state = match e.get("states").and_then(Value::arr) {
        _ if empty(e.get("states")) => None,
        Some([s]) => Some(state(s)?),
        _ => return Err(refuse()),
    };
    if tapped && matches!(state, Some(EnterState::Blocking(_))) {
        return Err(refuse());
    }
    Ok(Entry { tapped, state })
}

/// One state of an entry.
fn state(s: &Value) -> Result<EnterState, Refusal> {
    match s.obj() {
        Some([(k, h)]) if k == "AttachedTo" => obj_ref(h).map(EnterState::AttachedTo),
        Some([(k, p)]) if k == "AttachedToPlayer" => match player_ref(p)? {
            p @ PlayerRef::Target(_) => Ok(EnterState::AttachedToPlayer(p)),
            _ => Err(refuse()),
        },
        Some([(k, x)]) if k == "Attacking" && x.obj().is_some() => {
            Ok(match defender_or_walker(x)? {
                (Some(p), true) => EnterState::AttackingOrWalker(p),
                (p, _) => EnterState::Attacking(p),
            })
        }
        Some([(k, x)]) if k == "Blocking" => match obj_ref(x)? {
            o @ (ObjRef::Target(_) | ObjRef::EventSubject | ObjRef::Bound(_)) => {
                Ok(EnterState::Blocking(o))
            }
            _ => Err(refuse()),
        },
        _ => Err(refuse()),
    }
}

/// The player an `Attacking` state names, and whether "or a planeswalker they
/// control" follows: none, the loop's bound player, the player the event
/// names, or the source's defending player (CR 508.4).
pub(super) fn defender_or_walker(s: &Value) -> Result<(Option<PlayerRef>, bool), Refusal> {
    let who = s.get("player").unwrap_or(&Value::Null);
    let walker = matches!(s.get("or_planeswalker"), Some(Value::Bool(true)));
    if null(Some(who)) {
        return if walker {
            Err(refuse())
        } else {
            Ok((None, false))
        };
    }
    let who = match super::players::player(who) {
        Some(p) => p?,
        None => player_ref(who)?,
    };
    match who {
        p @ (PlayerRef::Bound(_)
        | PlayerRef::EventSubject
        | PlayerRef::DefendingPlayerOf(ObjRef::Source)) => Ok((Some(p), walker)),
        _ => Err(refuse()),
    }
}

/// [`defender_or_walker`] for a lowering that has no "or a planeswalker" form.
pub(super) fn defender(s: &Value) -> Result<Option<PlayerRef>, Refusal> {
    match defender_or_walker(s)? {
        (at, false) => Ok(at),
        _ => Err(refuse()),
    }
}
