//! `gx-front::lower::arith`: the arith lowering family: numbers computed from other numbers (CR 107.1).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | `Multiply`, `Add`, `Subtract` | `Expr::Mul`, `Add`, `Sub` over two numbers | 107.1 |
//! | `Maximum`, `Minimum`, `Exponentiate` | `Expr::Max`, `Expr::Min`, `Expr::Pow` of two numbers | 107.1 |
//! | `Game` of `PlayersWhoLost` | `Expr::PlayersLost` | 104.3, 800.4a |
//! | `CastX`, or `ObjectProperty` of `SpellX`, of the spell a cast trigger is about | `Expr::CastSpellX` | 107.3e, 601.2b |
//! | `EventActivationX` in a trigger of a card being cycled | `Expr::CastSpellX`, the X of the cycling ability | 107.3a, 702.29c |
//! | `Conditional` of two constants | `Expr::Add` of the smaller and `Value::When` the condition holds, the rest | 608.2h |
//! | `AmongPlayers` of life, cards in hand or permanents over all players or your opponents | `Expr::AmongPlayers`, `Expr::LowestLife` | 102.1, 119.1, 402, 110.2 |
//! | `Divide` | `Expr::Div`, `Rounding::Up` or `Down` (none given: down) | 107.1a |
//! | `Aggregate` of `Maximum` or `Sum` | `Expr::Most`, `Sum` over a set of a power, toughness or mana value | 208.1, 202.3 |
//! | `Aggregate` of `Minimum` | `Expr::Least` over battlefield permanents, the same characteristics | 208.1, 202.3 |
//! | `CountPlayers` of all players or the opponents of you | `Expr::Players` | 102.1 |
//! | `PlayerNumber` `Life` of a player the lowering names | `Expr::Life` | 119.1 |
//! | `CountPlayers` of `OpponentsAttackedBy` the ability's controller, `ThisTurn` | `Expr::OpponentsAttacked` | 508.6, 500.4 |
//! | `PlayerNumber` `CardsInHand` or `Permanents` of a player | `Value::Count` (`super::players::object_count`) | 402, 110.2 |
//! | `PartySize` of a player | `Expr::PartySize` | 700.8a, 700.8b |
//! | `PlayerNumber` of a player's speed | `Expr::Speed` | 702.179f |
//! | `PlayerNumber` `UnspentMana` of a player | `Expr::Unspent` | 106.4 |
//! | `PlayerNumber` `Descended` of the ability's controller this turn | `Expr::TurnHistory` of `History::Descended` | 700.11 |
//! | `PlayerNumber` `CommanderColorIdentity` of the ability's controller | `Expr::IdentityColours` | 903.4, 903.4f |
//! | `ObjectProperty` `CurrentOrLastKnown` of `Power`, `Toughness` or `ManaValue` of `Source`, `Target` or `Paid` (the object a cost sacrificed, CR 400.7j) | `Expr::Of` | 608.2h, 208.1, 202.3, 400.7j |
//! | `ObjectProperty` `CurrentOrLastKnown` of `Power`, `Toughness` or `ManaValue` of `EventSubject` | `Expr::Sum` over the one-member event group (also of a block pair's "that creature") | 603.2, 608.2h, 208.1, 202.3 |
//! | `ObjectProperty` `CurrentOrLastKnown` of `ColorCount` of `EventSubject`, `Source`, `Target`, `TargetBecame`, `Picked` or `Bound` ("the number of that spell's/creature's colors") | `Expr::Sum(Prop::ColorCount, EventGroup)` or `Expr::Of(Prop::ColorCount, o)` | 603.2, 105.2, 202.2, 608.2h |
//! | `ObjectProperty` `CurrentOrLastKnown` of `Power`, `Toughness` or `ManaValue` of `Query { index: 0, Transition }` an earlier sacrifice moved ("that creature's toughness") | `Expr::Sum` over `ObjSet::Moved(i)` (the compile reads it before the move) | 608.2c, 608.2h, 208.1, 202.3 |
//! | `ObjectProperty` `CurrentOrLastKnown` of `Power`, `Toughness` or `ManaValue` of a `Result` after an earlier move of one target (`ObjRef::TargetBecame`) | `Expr::Of` | 608.2c, 400.7, 208.1, 202.3 |
//! | `TimesKicked` of `Source` | `Value::Kicks` | 702.33d |
//! | `ObjectProperty` of `Loyalty` of `Source` or `Target` | `Expr::CountersOn` of its loyalty counters | 306.5c, 122.1 |
//! | `TimesResolvedThisTurn`, or `Game` of `ResolutionsThisTurn` | `Expr::TimesResolved` (this ability's resolutions this turn, now included) | 603.7h |
//! | `TimesActivatedThisTurn` | `Expr::TimesActivated` (this ability's activations this turn) | 602.2, 602.5b |
//! | `ConvokeCount` of `Source` | `Expr::ConvokeCount` (an entry's counter amount) | 702.51c |
//! | `ManaSpent` of `Source`, `EventSubject` or `Target` (`Count`, `DistinctColors`, `MaximumPerColor`) | `Expr::ManaSpent`, `ManaSpentColours`, `ManaSpentMaxColour` | 601.2h, 207.2c, 105.4 |
//! | `CountDistinct` of `Powers`, `BasicLandTypes`, `CardTypes`, `PermanentTypes` or `Colors` over a set | `Expr::Distinct` | 208.1, 305.6, 205.2a, 110.4, 105.2 |
//! | `CountCounters` of one kind, or of every kind (`null`), on one object | `Expr::CountersOn` | 122.1, 608.2h |
//! | the same over a zone's objects or the object the trigger fired for | `Expr::CountersIn` | 122.1, 603.10a, 608.2h |
//! | `EventHistory` of the `DistinctSources` that crewed one object this turn | `Expr::CrewedBy` | 702.122b |
//! | `Earlier` of the `Count` of the creatures `Devoured` by the source | `Expr::Devoured` | 702.82b |
//! | `EventHistory` | `super::history::number`, the one reader of a history | 500.4, 903.8 |
//! | `Stickers` of a measure | `Expr::NameStickers`, `Expr::StickerTotal`; of "that sticker" `Value::Bound` (`super::sticker`) | 123.6, 123.8 |
//! | `DieResult` | `Value::Bound`, the result `super::dice` kept | 706.4 |
//! | `CountCounters` of `PoisonCounter`, `RadCounter`, `ExperienceCounter` or `TicketCounter` on `Players` (`CurrentOrLastKnown`) | `Expr::PlayerCounters` | 122.1f, 122.1i |
//!
//! Operands lower through `super::filter::number`, so a number nests; a
//! tree deeper than [`DEPTH`] refuses `shape:expression depth`. Any other
//! `Expr::` kind, and a set or player this family does not take, give
//! `None`: today's refusal by the kind.
//!
//! CR 400.7j: the object an activated cost moved is the `Query`
//! `CostObjects{component: [k], payment: Activation, phase: Before, view:
//! Inputs}`, whose four kinds this family registers so the census does not
//! refuse the card by its kind scan; `Paid` is read only as a property.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::{comparison, number as operand, obj_ref, player_ref, player_set, set};
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::arith::{DistinctProp, Expr, Round};
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop};
use gx_ir::flow::{Cond, Measure};
use gx_ir::value::{Cmp, Value as Num};

/// The deepest nesting of computed numbers a card may use.
pub const DEPTH: usize = 4;

/// Lowers an `Effect` instruction whose operation is `BindValue` (CR 608.2h).
pub fn bind_value(a: &Value) -> Result<Effect, Refusal> {
    let id = a
        .get("result")
        .and_then(Value::int)
        .and_then(|n| u8::try_from(n).ok())
        .ok_or_else(|| shape("bound value id"))?;
    let val = a
        .get("operation")
        .map(args)
        .and_then(|o| o.get("value"))
        .unwrap_or(&Value::Null);
    Ok(Effect::BindValue(id, operand(val)?))
}

/// A number of the game: how often this ability has resolved this turn, which two nodes ask, or the
/// players who have lost; `None` for any other.
fn of_the_game(v: &Value) -> Option<Expr> {
    match args(v).str().filter(|_| kind(v) == Some("Game")) {
        None if kind(v) != Some("Game") => Some(Expr::TimesResolved),
        Some("ResolutionsThisTurn") => Some(Expr::TimesResolved),
        Some("PlayersWhoLost") => Some(Expr::PlayersLost),
        // CR 607.2d: the number kept of `Choose::AnyLife`.
        Some("LifePaid") => Some(Expr::ChosenNumber),
        _ => None,
    }
}

/// A number that is on something outside the cards: coins, dice, stickers.
fn kept(v: &Value) -> Option<Result<Num, Refusal>> {
    match kind(v)? {
        // CR 705.2: the flips won, or that came up heads, kept as the coins were flipped.
        "CountCoinOutcomes" => Some(super::lanes::coin_flip::count(args(v))),
        // CR 706.4: the result kept as the die was rolled.
        "DieResult" => Some(super::dice::id(args(v).int()).map(Num::Bound)),
        // CR 123.6, 123.8a: what is on the stickers.
        _ => super::sticker::number(v),
    }
}

/// The number an `Expr` `v` lowers to, or `None` for today's refusal by
/// its `Expr::` kind (`super::filter::number`, its last arm).
pub fn number(v: &Value) -> Option<Result<Num, Refusal>> {
    if kind(v) == Some("BoundValue") {
        return Some(
            args(v)
                .int()
                .and_then(|n| u8::try_from(n).ok())
                .map(Num::Bound)
                .ok_or_else(|| shape("bound value id")),
        );
    }
    // CR 702.33d: the number of times this object was kicked.
    if kind(v) == Some("TimesKicked") {
        return Some(match kind(args(v)) {
            Some("Source") => Ok(Num::Kicks),
            _ => Err("Expr::TimesKicked".to_owned()),
        });
    }
    if let Some(r) = kept(v) {
        return Some(r);
    }
    // CR 702.51c: the creatures that convoked this object's spell.
    if kind(v) == Some("ConvokeCount") {
        return Some(match kind(args(v)) {
            Some("Source") => Ok(Num::Expr(Box::new(Expr::ConvokeCount(ObjRef::Source)))),
            _ => Err("Expr::ConvokeCount".to_owned()),
        });
    }
    // CR 402, 110.2: a player's number that is a count of objects.
    if kind(v) == Some("PlayerNumber")
        && let Some(r) = super::players::object_count(args(v))
    {
        return Some(r);
    }
    if let Some(r) = super::players::secret::times(v) {
        return Some(r.map(|e| Num::Expr(Box::new(e))));
    }
    let e = match kind(v)? {
        k @ ("Multiply" | "Add" | "Subtract" | "Minimum" | "Exponentiate") => pair(k, args(v)),
        "Divide" => divide(args(v)),
        "Aggregate" => aggregate(args(v))?,
        "AmongPlayers" => {
            super::players::secret::among(args(v)).unwrap_or_else(|| among_players(args(v)))
        }
        "Maximum" => maximum_of_most(args(v)).unwrap_or_else(|| pair("Maximum", args(v))),
        "Conditional" => conditional(args(v)),
        "CountPlayers" if kind(args(v)) == Some("OpponentsAttackedBy") => {
            opponents_attacked(args(args(v)))
        }
        "CountPlayers" if super::results::hurt(args(v)).is_some() => super::results::hurt(args(v))?,
        "CountPlayers" => match player_set(args(v)) {
            Ok(p @ (PlayerSet::All | PlayerSet::Opponents(gx_ir::filter::PlayerRef::You))) => {
                Ok(Expr::Players(p))
            }
            _ => return super::players::who::count(v),
        },
        "PlayerNumber" => {
            super::players::secret::number(args(v)).or_else(|| player_number(args(v)))?
        }
        // CR 603.7h: the times this ability has resolved this turn, now included.
        "TimesResolvedThisTurn" | "Game" => Ok(of_the_game(v)?),
        "TimesMutated" => Ok(of_itself(args(v), Expr::TimesMutated)?),
        "TimesActivatedThisTurn" => Ok(Expr::TimesActivated), // CR 602.2, 602.5b
        "ChosenNumber" => Ok(Expr::ChosenNumber),             // CR 607.2d, 608.2d
        "StartingLife" => Ok(Expr::StartingLife(player_ref(args(v)).ok()?)),
        "ObjectProperty" => Ok(object_property(args(v))?),
        "CastX" | "EventActivationX" => Ok(event_x(v)?),
        "ManaSpent" => Ok(mana_spent(args(v))?),
        "ManaSpentFrom" => mana_from(args(v).get("object"), args(v).get("sources")),
        "CountCounters" => counters(args(v)),
        "Earlier" => devoured(args(v))?,
        "EventHistory" => return crewed_by(args(v)).or_else(|| super::history::number(v)),
        "CountDistinct" => distinct(args(v))?,
        "LargestSharedGroup" => largest_group(args(v)),
        "PartySize" => player_ref(args(v)).map(Expr::PartySize), // CR 700.8
        "AsOf" => as_of(args(v))?,
        _ => return None,
    };
    Some(e.and_then(|e| {
        let n = Num::Expr(Box::new(e));
        if depth(&n) > DEPTH {
            Err(shape("expression depth"))
        } else {
            Ok(n)
        }
    }))
}

/// A value read as it was at an earlier moment (`Expr::AsOf`, CR 500.1, 601.2i, 608.2h):
/// per-seat snapshots as the turn began, or instant/sorcery spells cast before the event's spell.
fn as_of(a: &Value) -> Option<Result<Expr, Refusal>> {
    let moment = a.get("moment").unwrap_or(&Value::Null);
    let val = a.get("value").unwrap_or(&Value::Null);
    if moment.str() == Some("TurnBegan") {
        return as_of_turn_began(val);
    }
    if moment.get("Cast").and_then(kind) == Some("EventSubject") {
        return as_of_cast_subject(val);
    }
    None
}

/// `AsOf { moment: Cast(EventSubject), value: EventHistory(Instant|Sorcery cast ThisTurn) }`.
fn as_of_cast_subject(val: &Value) -> Option<Result<Expr, Refusal>> {
    if kind(val) != Some("EventHistory") {
        return None;
    }
    let h = args(val);
    if h.get("measure").and_then(Value::str) != Some("Occurrences")
        || h.get("window").and_then(Value::str) != Some("ThisTurn")
    {
        return None;
    }
    let sp = h.get("event")?.get("Spell")?;
    if sp.get("event").and_then(Value::str) != Some("Cast") {
        return None;
    }
    let spells = sp.get("spells").unwrap_or(&Value::Null);
    let items = (kind(spells) == Some("AnyOf")).then(|| args(spells).arr())??;
    let is_type = |v: &Value, t: &str| kind(v) == Some("CardType") && args(v).str() == Some(t);
    let inst_sorc = items.len() == 2
        && items.iter().any(|v| is_type(v, "Instant"))
        && items.iter().any(|v| is_type(v, "Sorcery"));
    if !inst_sorc {
        return None;
    }
    let players = sp.get("players").unwrap_or(&Value::Null);
    let all_players = match kind(players)? {
        "All" => true,
        "One" if kind(args(players)) == Some("AbilityController") => false,
        _ => return None,
    };
    Some(Ok(Expr::CastInstantsBefore { all_players }))
}

/// `AsOf { moment: "TurnBegan", value }`: life total, cards in hand, or untapped lands controlled.
fn as_of_turn_began(val: &Value) -> Option<Result<Expr, Refusal>> {
    use gx_ir::arith::TurnStart;
    match kind(val)? {
        "PlayerNumber" => {
            let va = args(val);
            let what = match va.get("number").and_then(Value::str)? {
                "Life" => TurnStart::Life,
                "CardsInHand" => TurnStart::CardsInHand,
                _ => return None,
            };
            let p = player_ref(va.get("player").unwrap_or(&Value::Null)).ok()?;
            Some(Ok(Expr::AtTurnStart(what, p)))
        }
        "CountObjects" => as_of_untapped_lands(args(val)),
        _ => None,
    }
}

/// `CountObjects(Zone(Battlefield, Permanent, AllOf([Land, ControlledBy(One(p)), Not(Tapped)])))`.
fn as_of_untapped_lands(z: &Value) -> Option<Result<Expr, Refusal>> {
    if kind(z) != Some("Zone") {
        return None;
    }
    let za = args(z);
    let bf = za
        .get("scope")
        .and_then(|s| s.get("Shared"))
        .and_then(Value::str)
        == Some("Battlefield");
    if !bf || za.get("kind").and_then(Value::str) != Some("Permanent") {
        return None;
    }
    let f = za.get("filter").unwrap_or(&Value::Null);
    let parts = (kind(f) == Some("AllOf")).then(|| args(f).arr())??;
    if parts.len() != 3 {
        return None;
    }
    let (mut land, mut untapped, mut who) = (false, false, None);
    for p in parts {
        match kind(p) {
            Some("CardType") if args(p).str() == Some("Land") => land = true,
            Some("Not") if kind(args(p)) == Some("Tapped") => untapped = true,
            Some("ControlledBy") if kind(args(p)) == Some("One") => {
                who = player_ref(args(args(p))).ok();
            }
            _ => return None,
        }
    }
    (land && untapped)
        .then(|| who.map(|p| Ok(Expr::AtTurnStart(gx_ir::arith::TurnStart::UntappedLands, p))))
        .flatten()
}

/// A number a player has that no object count gives: their life, their speed, or how many colours
/// their commanders' identity has.
fn player_number(a: &Value) -> Option<Result<Expr, Refusal>> {
    let of = || player_ref(a.get("player").unwrap_or(&Value::Null)).ok();
    let e = match a.get("number").and_then(Value::str)? {
        // CR 903.4, 903.4f: the cost pays one life per colour in the activator's commanders' colour
        // identity, so only the activator itself is this family's.
        "CommanderColorIdentity" => Expr::IdentityColours(of().filter(|p| *p == PlayerRef::You)?),
        "Life" => Expr::Life(of()?),
        "Speed" => Expr::Speed(of()?), // CR 702.179f
        // CR 701.52a: each Attraction once.
        "AttractionsVisitedThisTurn" if of() == Some(PlayerRef::You) => Expr::Watched {
            edge: gx_ir::arith::WatchEdge::Visited,
            filter: Box::new(gx_ir::filter::Filter::Any),
        },
        // CR 702.29a: to cycle a card is to discard it.
        "CardsCycledOrDiscardedThisTurn" if of() == Some(PlayerRef::You) => Expr::Watched {
            edge: gx_ir::arith::WatchEdge::Discarded,
            filter: Box::new(gx_ir::filter::Filter::Any),
        },
        "UnspentMana" => Expr::Unspent(of()?), // CR 106.4
        // CR 700.11: permanent cards put into that player's graveyard this turn from anywhere.
        "DescentsThisTurn" if of() == Some(PlayerRef::You) => Expr::TurnHistory(
            gx_ir::filter::PlayerSet::One(PlayerRef::You),
            if crate::toggle::on("descents-this-turn-reads-creatures-entered") {
                gx_ir::arith::History::CreatureEntered
            } else {
                gx_ir::arith::History::Descended
            },
        ),
        _ => return None,
    };
    Some(Ok(e))
}

/// CR 508.6, 500.4: `OpponentsAttackedBy` of the ability's controller this
/// turn is the number of different opponents it attacked. Another attacker or
/// another window refuses by the set's name, as does the set used as players
/// (`player_set`).
fn opponents_attacked(a: &Value) -> Result<Expr, Refusal> {
    let by = player_ref(a.get("attacker").unwrap_or(&Value::Null));
    match (by, a.get("window").and_then(Value::str)) {
        (Ok(PlayerRef::You), Some("ThisTurn")) => Ok(Expr::OpponentsAttacked(PlayerRef::You)),
        _ => Err("PlayerSet::OpponentsAttackedBy".to_owned()),
    }
}

/// The opponents you attacked, asked of each player as "you attacked that player" (CR 508.6): the player `b`
/// binds, one or more times this turn or this combat (CR 702.121a). `None` for any other condition `c`.
pub(super) fn attacked_by_you(b: &Value, c: &Value) -> Option<Result<Expr, Refusal>> {
    let at = |v: &'_ Value, k: &str| v.get(k).cloned().unwrap_or(Value::Null);
    let h = args(c)
        .get("left")
        .filter(|h| kind(h) == Some("EventHistory"))?;
    let batch = args(h).get("event")?.get("Batch")?;
    let a = batch.get("event")?.get("Attack")?;
    let read = || {
        let refuse = || shape("players you attacked");
        let one = at(&at(a, "defenders"), "Players");
        let theirs = kind(&one) == Some("One")
            && kind(args(&one)) == Some("Bound")
            && args(args(&one)).int() == b.int();
        let plain = at(batch, "count").is_null()
            && at(batch, "including").is_null()
            && at(batch, "per").str() == Some("Defender")
            && kind(&at(a, "attackers")) == Some("Any")
            && at(args(h), "measure").str() == Some("Occurrences");
        let by = player_set(a.get("by").unwrap_or(&Value::Null))?;
        if !theirs || !plain || by != PlayerSet::One(PlayerRef::You) {
            return Err(refuse());
        }
        super::players::dealt::at_least_one(args(c).get("test").unwrap_or(&Value::Null))?;
        match at(args(h), "window").str() {
            Some("ThisTurn") => Ok(Expr::OpponentsAttacked(PlayerRef::You)),
            Some("ThisCombat") => Ok(Expr::OpponentsAttackedThisCombat(PlayerRef::You)),
            _ => Err(refuse()),
        }
    };
    Some(read())
}

/// Whether a number is "two to the power of N, less one".
fn is_doublings(v: &Value) -> bool {
    kind(v) == Some("Subtract")
        && args(v)
            .arr()
            .and_then(|a| a.first())
            .is_some_and(|p| kind(p) == Some("Exponentiate"))
}

/// `Multiply`, `Add`, `Subtract`, `Maximum`, `Minimum` or `Exponentiate` of two numbers.
fn pair(k: &str, a: &Value) -> Result<Expr, Refusal> {
    let [l, r] = a.arr().unwrap_or(&[]) else {
        return Err(shape("operands"));
    };
    let doubled = is_doublings(l) || is_doublings(r);
    let (l, r) = (operand(l)?, operand(r)?);
    // CR 701.10c, 107.1b: a size below zero that is doubled goes down, and a number that is worked out
    // is 0 there, so "doubled X times" (`size * (2^X - 1)`) is not that number.
    if k == "Multiply" && doubled {
        return Err(shape("a size doubled a number of times"));
    }
    Ok(match k {
        "Multiply" => Expr::Mul(l, r),
        "Add" => Expr::Add(l, r),
        "Maximum" => Expr::Max(l, r),
        "Minimum" => Expr::Min(l, r),
        "Exponentiate" => Expr::Pow(l, r),
        _ => Expr::Sub(l, r),
    })
}

/// `Divide`: numerator over denominator, rounded as the text says (CR 107.1a).
fn divide(a: &Value) -> Result<Expr, Refusal> {
    let round = match a.get("rounding") {
        None | Some(Value::Null) => Round::Down,
        Some(r) => match r.str() {
            Some("Down") => Round::Down,
            Some("Up") => Round::Up,
            other => return Err(format!("Rounding::{}", other.unwrap_or("?"))),
        },
    };
    let n = operand(a.get("numerator").unwrap_or(&Value::Null))?;
    let d = operand(a.get("denominator").unwrap_or(&Value::Null))?;
    Ok(Expr::Div(n, d, round))
}

/// `Aggregate`: the greatest, the least or the total of a characteristic over a set;
/// any other aggregation or property gives `None`.
fn aggregate(a: &Value) -> Option<Result<Expr, Refusal>> {
    let p = property(a).filter(|p| *p != Prop::ColorCount)?;
    let of: fn(Prop, ObjSet) -> Expr = match a.get("aggregation").and_then(Value::str)? {
        "Maximum" => Expr::Most,
        "Minimum" => Expr::Least,
        "Sum" => Expr::Sum,
        _ => return None,
    };
    let summed = a.get("aggregation").and_then(Value::str) == Some("Sum");
    Some(
        set(a.get("objects").unwrap_or(&Value::Null))
            .map(|s| if summed { sum(p, s) } else { of(p, s) }),
    )
}

/// `p` of each object of `set`, added up: of the cards exiled with the source too (CR 607.3).
fn sum(p: Prop, set: ObjSet) -> Expr {
    let exiled = matches!(
        set,
        ObjSet::Zone {
            filter: Filter::ExiledWith { .. },
            ..
        }
    );
    // Wrong lowering (scenario mutant, CR 607.3): one card's mana value, the greatest, not the sum.
    if exiled && p == Prop::ManaValue && crate::toggle::on("linked-exile-mana-value-of-one") {
        return Expr::Most(p, set);
    }
    Expr::Sum(p, set)
}

/// `Maximum` of two `Aggregate(Maximum, P, set)` expressions of the same
/// property (CR 202.3: "the greatest mana value among permanents you control
/// and cards in your graveyard"): folded into `Expr::Most(P, Union[a, b])`.
/// Any other `Maximum` gives `None`: the larger of two numbers.
fn maximum_of_most(a: &Value) -> Option<Result<Expr, Refusal>> {
    let [l, r] = a.arr()? else {
        return None;
    };
    if kind(l) != Some("Aggregate") || kind(r) != Some("Aggregate") {
        return None;
    }
    let (al, ar) = (args(l), args(r));
    if al.get("aggregation").and_then(Value::str) != Some("Maximum")
        || ar.get("aggregation").and_then(Value::str) != Some("Maximum")
    {
        return None;
    }
    let (pl, pr) = (
        al.get("property").and_then(Value::str)?,
        ar.get("property").and_then(Value::str)?,
    );
    if pl != pr {
        return None;
    }
    Some(match (aggregate(al)?, aggregate(ar)?) {
        (Ok(Expr::Most(p, sa)), Ok(Expr::Most(_, sb))) => {
            Ok(Expr::Most(p, ObjSet::Union(vec![sa, sb])))
        }
        (Err(e), _) | (_, Err(e)) => Err(e),
        _ => return None,
    })
}

/// `AmongPlayers`: the greatest or least of one number over all players or over
/// your opponents (CR 102.1, 102.3), the number read as the ability's
/// controller's own.
fn among_players(a: &Value) -> Result<Expr, Refusal> {
    let greatest = match text(a, "aggregation") {
        Some("Maximum") => true,
        Some("Minimum") => false,
        other => return Err(format!("Aggregation::{}", other.unwrap_or("?"))),
    };
    let players = a.get("players").unwrap_or(&Value::Null);
    let who = match kind(players) {
        // Every other player is an opponent in a free-for-all game (CR 102.3).
        Some("OthersThan") if kind(args(players)) == Some("AbilityController") => {
            PlayerSet::Opponents(PlayerRef::You)
        }
        _ => player_set(players)?,
    };
    if !matches!(who, PlayerSet::All | PlayerSet::Opponents(PlayerRef::You)) {
        return Err(shape("among players"));
    }
    let m = super::players::who::measure_named(a.get("number").unwrap_or(&Value::Null))?;
    if !greatest && m == Measure::Life && who == PlayerSet::All {
        return Ok(Expr::LowestLife);
    }
    Ok(Expr::AmongPlayers(greatest, m, who))
}

/// `Conditional` of two constants: the smaller, and the difference while the
/// condition holds (or, when `then` is the smaller, while it does not).
fn conditional(a: &Value) -> Result<Expr, Refusal> {
    let holds = super::flow::condition(a.get("condition").unwrap_or(&Value::Null))?;
    let then = operand(a.get("then").unwrap_or(&Value::Null))?;
    let otherwise = operand(a.get("otherwise").unwrap_or(&Value::Null))?;
    if let (Num::Fixed(t), Num::Fixed(o)) = (&then, &otherwise) {
        let holds = if t < o {
            Cond::Not(Box::new(holds))
        } else {
            holds
        };
        let more = Num::Fixed((t - o).abs());
        return Ok(Expr::Add(
            Num::Fixed((*t).min(*o)),
            Num::When(Box::new(holds), Box::new(more)),
        ));
    }
    Ok(Expr::Add(
        Num::When(Box::new(holds.clone()), Box::new(then)),
        Num::When(Box::new(Cond::Not(Box::new(holds))), Box::new(otherwise)),
    ))
}

/// The number of an object that `property` of a node's arguments names (CR 208.1,
/// 202.3; the number of its colours, CR 105.2, 202.2); `None` for any other.
fn property(a: &Value) -> Option<Prop> {
    named(a.get("property").and_then(Value::str)?)
}

/// The number called `name` (CR 208.1, 202.3).
pub(crate) fn named(name: &str) -> Option<Prop> {
    match name {
        "Power" => Some(Prop::Power),
        "Toughness" => Some(Prop::Toughness),
        "ManaValue" => Some(Prop::ManaValue),
        "ColorCount" => Some(Prop::ColorCount),
        _ => None,
    }
}

/// `n`, which the ability's own source has; `None` for that of another object, which nothing reads.
fn of_itself(object: &Value, n: Expr) -> Option<Expr> {
    (kind(object) == Some("Source")).then_some(n)
}

/// The number `v` reads of the object the effect acts on, as it is or was last (CR
/// 608.2f, 613.4c): an `ObjectProperty` of `Affected`. Only an effect that takes its
/// objects one by one asks; the reference means nothing elsewhere.
pub(super) fn own_property(v: &Value) -> Option<Prop> {
    let a = (kind(v) == Some("ObjectProperty")).then(|| args(v))?;
    (a.get("information").and_then(Value::str) == Some("CurrentOrLastKnown")
        && kind(a.get("object")?) == Some("Affected"))
    .then(|| property(a))?
}

/// The X of the event: of the ability the event's card was cycled with (CR 107.3a, 702.29c), or [`cast_x`].
fn event_x(v: &Value) -> Option<Expr> {
    match kind(v) {
        Some("EventActivationX") => super::evsubj::in_discard_body().then_some(Expr::CastSpellX),
        _ => cast_x(args(v)),
    }
}

/// The X announced for the spell a cast trigger is about (CR 107.3e, 601.2b): of the
/// event's own spell, or of the source in a trigger of the source's own cast. The trigger
/// takes the number as the spell is cast (`gx-core::trigger::cast_amount`); `None` anywhere else.
fn cast_x(object: &Value) -> Option<Expr> {
    let the_spell = match kind(object) {
        Some("EventSubject") => super::evsubj::in_cast_body(),
        Some("Source") => super::evsubj::own_cast(),
        _ => false,
    };
    the_spell.then_some(Expr::CastSpellX)
}

/// `ObjectProperty`: one object's power, toughness, mana value or number of
/// colours (CR 105.2), current or
/// last known (CR 608.2h, 208.1, 202.3); any other information, property or
/// object reference gives `None`. The object a trigger fired for is read as
/// the total over its one-member event group (CR 603.2).
fn object_property(a: &Value) -> Option<Expr> {
    if a.get("information").and_then(Value::str) != Some("CurrentOrLastKnown") {
        return None;
    }
    if text(a, "property") == Some("SpellX") {
        return cast_x(a.get("object")?);
    }
    let object = a.get("object").unwrap_or(&Value::Null);
    // CR 306.5c, 608.2h: a planeswalker's loyalty is its loyalty counters, now or as it left.
    if text(a, "property") == Some("Loyalty") {
        return match obj_ref(object).ok()? {
            o @ (ObjRef::Source | ObjRef::Target(_)) => {
                Some(Expr::CountersOn(Some(gx_ir::effect::Counter::Loyalty), o))
            }
            _ => None,
        };
    }
    let p = property(a)?;
    // CR 603.2, 608.2h: a single-event trigger's group has one member, and a
    // member that has left is read from its held image (`gx-core::exec::each`).
    if kind(object) == Some("EventSubject") {
        return Some(Expr::Sum(p, ObjSet::EventGroup));
    }
    // CR 509.3d, 603.2: "that creature" of a block pair is the same one-member group.
    if kind(object) == Some("BlockPair") && obj_ref(object).is_ok_and(|o| o == ObjRef::EventSubject)
    {
        return Some(Expr::Sum(p, ObjSet::EventGroup));
    }
    // CR 607.2a, 607.3: "the exiled card's power / mana value", the card exiled with the source
    // (0 when no card is exiled with it, or when the exiled card has no such value).
    if let Some(all) = super::filter::linked_one(object) {
        let set = super::filter::set(all).ok()?;
        // Wrong lowering (scenario mutant): reads 0 instead of the exiled card's property.
        if crate::toggle::on("linked-exile-property-zero") {
            return Some(Expr::Add(Num::Fixed(0), Num::Fixed(0)));
        }
        return Some(sum(p, set));
    }
    // CR 608.2c, 608.2h: "that creature", the one an earlier instruction of
    // the body moved (`m1_thisway` marks the `Transition`), as it last existed.
    if let Some(s) = moved_one(a.get("object").unwrap_or(&Value::Null)) {
        return Some(Expr::Sum(p, s));
    }
    let o = match obj_ref(object).ok()? {
        // A paid object's leg carries only power, toughness or mana value.
        ObjRef::Paid(_) if p == Prop::ColorCount => return None,
        // `TargetBecame`: the object an earlier move of target `i` made (CR 400.7,
        // 608.2c); the compiler reads the register that move left.
        o @ (ObjRef::Source
        | ObjRef::Target(_)
        | ObjRef::Paid(_)
        | ObjRef::TargetBecame(_)
        | ObjRef::Exiled(_)
        | ObjRef::Picked(_)
        // CR 303.4, 301.5, 608.2h: the object the source is, or was last, attached to.
        | ObjRef::AttachedToSourceLki
        // CR 509.1b: "the enchanted creature's toughness" as creatures are declared.
        | ObjRef::AttachedToSource
        | ObjRef::RingBearer
        | ObjRef::Bound(_)
        | ObjRef::EventOther) => o,
        // No routine operand: the source's card is a filter atom.
        ObjRef::SourceCard
        | ObjRef::Moved(_)
        | ObjRef::HostOfTarget(_)
        | ObjRef::HostOfSourceHost
        | ObjRef::GrantingObject
        | ObjRef::SourceOf(_)
        | ObjRef::HostOfBound(_) => return None,
        // M1L-19 (seam M1-IR2): not lowered here until that lane builds them.
        ObjRef::SourceBecame | ObjRef::EventDestination => return None,
        // SK-E1 (seam 12-04): read above as the one-member event group.
        ObjRef::EventSubject
        | ObjRef::EventSpellSoleTarget
        | ObjRef::Manifested(_)
        | ObjRef::Returned(_) => return None,
    };
    Some(Expr::Of(p, o))
}

/// The filter "no mana was spent to cast it" or "mana was spent to cast it", of the comparison `c`
/// of the mana spent on the candidate with 0 or 1 (CR 601.2h); `None` for any other number, or for
/// mana of a kind.
pub(super) fn was_mana_spent(c: &Value) -> Option<Filter> {
    let spent = args(c.get("left")?);
    let source = Value::Obj(vec![("kind".into(), Value::Str("Source".into()))]);
    let of_source = super::anyof::with(spent, "object", &source);
    (kind(spent.get("object")?) == Some("Candidate")).then_some(())?;
    let since = crate::fields::mark();
    let any = mana_spent(&of_source)?;
    crate::fields::read_rewritten(since, spent, &of_source);
    (any == Expr::ManaSpent(ObjRef::Source, 0x3F)).then_some(())?;
    let test = args(c.get("test").filter(|t| kind(t) == Some("Compare"))?);
    let n = operand(test.get("value")?).ok()?;
    let some = match (comparison(test.get("comparison")?).ok()?, n) {
        (Cmp::Eq | Cmp::Le, Num::Fixed(0)) | (Cmp::Lt, Num::Fixed(1)) => false,
        (Cmp::Gt | Cmp::Ne, Num::Fixed(0)) | (Cmp::Ge, Num::Fixed(1)) => true,
        _ => return None,
    };
    Some(match some {
        true => Filter::ManaWasSpent,
        false => Filter::Not(Box::new(Filter::ManaWasSpent)),
    })
}

/// The mana spent to cast the object `o` that came from `sources` (CR 106.3, 601.2h).
fn mana_from(o: Option<&Value>, sources: Option<&Value>) -> Result<Expr, Refusal> {
    let none = || shape("mana of no source");
    let o = o.ok_or_else(none)?;
    let o = match kind(o) {
        Some("EventSubject") => ObjRef::EventSubject,
        _ => match obj_ref(o)? {
            o @ (ObjRef::Source | ObjRef::Target(_)) => o,
            _ => return Err(shape("mana spent on another object")),
        },
    };
    let of = match super::filter::filter(sources.ok_or_else(none)?)? {
        // "Using mana produced by this": of a permanent of this face's name, and of this very one.
        it @ gx_ir::filter::Filter::SameObject(ObjRef::Source) if o == ObjRef::EventSubject => {
            let name = super::statics::self_name().ok_or_else(none)?;
            gx_ir::filter::Filter::AllOf(vec![gx_ir::filter::Filter::Named(name), it])
        }
        of => of,
    };
    Ok(Expr::ManaSpentFrom(o, Box::new(of)))
}

/// The test of the mana spent on the object `o` that the filter `f` makes (CR 601.2h): that some of it, or at
/// least a number of it, came from sources of a kind. `None` for any other filter.
pub(super) fn spent_test(o: &Value, f: &Value) -> Option<Result<Cond, Refusal>> {
    let a = args(f);
    let test = |sources, cmp, n| {
        let spent = Num::Expr(Box::new(mana_from(Some(o), sources)?));
        Ok(Cond::Compare(spent, cmp, n))
    };
    let counted = || {
        if ["color", "payers"]
            .iter()
            .any(|k| a.get(k) != Some(&Value::Null))
        {
            return Err(shape("mana spent by colour or payer"));
        }
        let (Some(cmp), Some(n)) = (a.get("comparison"), a.get("value")) else {
            return Err(shape("mana spent"));
        };
        test(a.get("sources"), comparison(cmp)?, operand(n)?)
    };
    match kind(f)? {
        "ManaSpentFrom" => Some(test(Some(a), Cmp::Ge, Num::Fixed(1))),
        "ManaSpent" => Some(counted()),
        _ => None,
    }
}

/// `ManaSpent`: mana or distinct colours spent to cast `object` matching
/// `filter` (CR 601.2h, 207.2c, 105.4). Any other object reference (such as
/// `Candidate`), filter combination or aggregation gives `None`.
fn mana_spent(a: &Value) -> Option<Expr> {
    let obj = a.get("object")?;
    let o = match kind(obj)? {
        "Source" => ObjRef::Source,
        "EventSubject" => ObjRef::EventSubject,
        "Target" => match obj_ref(obj).ok()? {
            o @ ObjRef::Target(_) => o,
            _ => return None,
        },
        _ => return None,
    };
    let flt = a.get("filter")?;
    let snow = match flt.get("snow")? {
        Value::Bool(b) => *b,
        _ => return None,
    };
    let colors = flt.get("colors")?;
    let plain = matches!(colors, Value::Null) && !snow;
    let mask = match (colors, snow) {
        (Value::Null, false) => 0x3F,
        (Value::Null, true) => 0x40,
        (Value::Arr(cs), false) if !cs.is_empty() => {
            let mut m = 0u8;
            for c in cs {
                m |= match c.str()? {
                    "White" => 1 << 0,
                    "Blue" => 1 << 1,
                    "Black" => 1 << 2,
                    "Red" => 1 << 3,
                    "Green" => 1 << 4,
                    "Colorless" => 1 << 5,
                    _ => return None,
                };
            }
            m
        }
        _ => return None,
    };
    match a.get("aggregation").and_then(Value::str)? {
        "Count" => Some(Expr::ManaSpent(o, mask)),
        "DistinctColors" if plain => Some(Expr::ManaSpentColours(o)),
        "MaximumPerColor" if plain => Some(Expr::ManaSpentMaxColour(o)),
        _ => None,
    }
}

/// `CountDistinct`: how many different values of a property the objects have (CR 208.1, 305.6,
/// 205.2a, 105.2, 201.2, 202.3, 205.3j, 205.3m). Any other property gives `None`: its refusal by kind.
fn distinct(a: &Value) -> Option<Result<Expr, Refusal>> {
    let p = match a.get("property").and_then(Value::str)? {
        "Powers" => DistinctProp::Powers,
        "BasicLandTypes" => DistinctProp::BasicLandTypes,
        "CardTypes" => DistinctProp::CardTypes,
        "PermanentTypes" => DistinctProp::PermanentTypes,
        "Colors" | "Colours" => DistinctProp::Colours,
        "Names" => DistinctProp::Names,
        "ManaValues" => DistinctProp::ManaValues,
        "CreatureTypes" => DistinctProp::CreatureTypes,
        "ColorPairs" => DistinctProp::ColourPairs,
        "CounterTypes" => DistinctProp::CounterKinds,
        "PlaneswalkerTypes" => DistinctProp::PlaneswalkerTypes,
        "UnlockedDoorNames" => DistinctProp::DoorNames,
        _ => return None,
    };
    let of = a.get("objects").unwrap_or(&Value::Null);
    // CR 105.5: only an object of exactly two colours is of a pair, so the text's "that are exactly
    // two colors" says nothing the property does not.
    if p != DistinctProp::ColourPairs {
        return Some(set(of).map(|s| Expr::Distinct(s, p)));
    }
    let copy = without_two_colours(of);
    let since = crate::fields::mark();
    let pairs = set(&copy).map(|s| Expr::Distinct(s, p));
    crate::fields::read_rewritten(since, of, &copy);
    Some(pairs)
}

/// `v`, a set of objects, without the test "exactly two colors" that must hold of all of them. One
/// under an "or" or a "not" stays, and refuses.
fn without_two_colours(v: &Value) -> Value {
    let two = |f: &Value| {
        let (a, t) = (args(f), args(f).get("test").unwrap_or(&Value::Null));
        kind(f) == Some("Property")
            && a.get("property").and_then(Value::str) == Some("ColorCount")
            && kind(t) == Some("Compare")
            && args(t).get("comparison").and_then(Value::str) == Some("Equal")
            && matches!(args(t).get("value").map(operand), Some(Ok(Num::Fixed(2))))
    };
    let said = |f: &Value| {
        let two = two(f);
        if two {
            crate::fields::consume(f, "CR 105.5: only two colours are a pair");
        }
        two
    };
    match v {
        Value::Obj(pairs) if matches!(kind(v), None | Some("Zone" | "Permanent" | "AllOf")) => {
            Value::Obj(
                (pairs.iter())
                    .map(|(k, x)| (k.clone(), without_two_colours(x)))
                    .collect(),
            )
        }
        Value::Arr(all) => Value::Arr(
            (all.iter().filter(|f| !said(f)))
                .map(without_two_colours)
                .collect(),
        ),
        _ => v.clone(),
    }
}

/// "Each creature it devoured" (CR 702.82b), or a number of the card its cost showed; `None` for a read of
/// another instruction. Creatures of a kind are refused: their types as they were sacrificed are not kept.
fn devoured(a: &Value) -> Option<Result<Expr, Refusal>> {
    if text(a, "what") == Some("LeftGraveyard") {
        let null = |k: &str| super::null(a.get(k));
        let plain = null("by") && null("filter") && null("result");
        let mv = a
            .get("measure")
            .and_then(|m| m.get("Greatest"))
            .and_then(Value::str)
            == Some("ManaValue");
        return Some(if plain && mv {
            Ok(Expr::Most(Prop::ManaValue, ObjSet::EventGroup))
        } else {
            Err(shape("earlier read"))
        });
    }
    if text(a, "what") != Some("Devoured") {
        return super::lanes::paid_cast::shown(a);
    }
    let null = |k: &str| super::null(a.get(k));
    let creature = a
        .get("filter")
        .is_some_and(|f| kind(f) == Some("CardType") && args(f).str() == Some("Creature"));
    let plain = null("by") && null("result") && text(a, "measure") == Some("Count");
    Some(if creature && plain {
        Ok(Expr::Devoured(ObjRef::Source))
    } else {
        Err(shape("devoured creatures of a kind"))
    })
}

/// "Each creature that crewed it this turn" (CR 702.122b): the sources of the crewing of one object, each
/// once; `None` for another history.
fn crewed_by(h: &Value) -> Option<Result<Num, Refusal>> {
    let pair = h.get("event")?.get("Pair")?;
    if text(pair, "event") != Some("Crews") {
        return None;
    }
    let of = pair.get("others").filter(|o| kind(o) == Some("SameObject"));
    let any = pair.get("objects").is_some_and(|o| kind(o) == Some("Any"));
    Some(match of {
        Some(of)
            if any
                && text(h, "measure") == Some("DistinctSources")
                && text(h, "window") == Some("ThisTurn") =>
        {
            super::filter::obj_ref(args(of)).map(|o| Num::Expr(Box::new(Expr::CrewedBy(o))))
        }
        _ => Err(shape("history of crewing")),
    })
}

/// `LargestSharedGroup`: how many objects of the set have one name (CR 201.2), one creature
/// type (CR 205.3m) or one card type (CR 205.2a) in common, at most.
fn largest_group(a: &Value) -> Result<Expr, Refusal> {
    match distinct(a) {
        Some(Ok(Expr::Distinct(
            s,
            p @ (DistinctProp::Names | DistinctProp::CreatureTypes | DistinctProp::CardTypes),
        ))) => Ok(Expr::LargestGroup(s, p)),
        Some(Err(why)) => Err(why),
        _ => Err(shape("largest shared group")),
    }
}

/// `SubsetMeets`: a condition on how many cards of a set have the same card types (CR 205.2a): so many
/// objects of the set have the same card types, no more and no fewer.
pub(super) fn subset(a: &Value) -> Result<gx_ir::flow::Cond, Refusal> {
    let one = match a.get("constraints").and_then(Value::arr) {
        Some([c]) => text(c, "AllSameProperty") == Some("CardTypes"),
        _ => false,
    };
    if !one || text(a, "comparison") != Some("GreaterOrEqual") {
        return Err("Condition::SubsetMeets".into());
    }
    let of = set(a.get("objects").unwrap_or(&Value::Null))?;
    let group = Expr::LargestGroup(of, DistinctProp::CardTypeSets);
    let least = super::filter::number(a.get("amount").unwrap_or(&Value::Null))?;
    Ok(gx_ir::flow::Cond::Compare(
        Num::Expr(Box::new(group)),
        gx_ir::value::Cmp::Ge,
        least,
    ))
}

/// `CountCounters`: the counters of one kind on a player or summed across a
/// player set (CR 122.1f), or those of one kind, or of every kind (`null`), on
/// one object or over a set of them (CR 122.1, 608.2h).
fn counters(a: &Value) -> Result<Expr, Refusal> {
    use gx_ir::effect::Counter;
    if text(a, "information") != Some("CurrentOrLastKnown") {
        return Err(shape("counter information"));
    }
    let rec = a.get("recipients").unwrap_or(&Value::Null);
    let k = a.get("kind").filter(|k| !k.is_null());
    match kind(rec) {
        Some("Players") => match k.map(super::counter::kind).transpose()? {
            Some(k @ (Counter::Poison | Counter::Rad | Counter::Experience | Counter::Ticket)) => {
                Ok(Expr::PlayerCounters(k, player_set(args(rec))?))
            }
            _ => Err(shape("player counter kind")),
        },
        Some("Objects") => {
            let k = k.map(super::counter::object_kind).transpose()?;
            match set(args(rec))? {
                ObjSet::One(o) => Ok(Expr::CountersOn(k, o)),
                s @ (ObjSet::Zone { .. } | ObjSet::EventGroup) => Ok(Expr::CountersIn(k, s)),
                _ => Err(shape("counted counters' object")),
            }
        }
        _ => Err(shape("counted counters' object")),
    }
}

/// Member `k` of `v` as text.
fn text<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::str)
}

/// `Moved(i)` when `v` is `Query { index: 0, objects: Transition }` whose
/// `Transition` the `m1_thisway` lane resolved to effect `i` (or an `Observed`
/// the `reveal_top` lane marked); `None` for any
/// other object or an unresolved reference (its kind keeps the refusal).
fn moved_one(v: &Value) -> Option<ObjSet> {
    let a = args(v);
    let objects = a.get("objects")?;
    if kind(v) != Some("Query")
        || a.get("index").and_then(Value::int) != Some(0)
        || !matches!(kind(objects), Some("Transition" | "Observed"))
    {
        return None;
    }
    match set(objects) {
        Ok(s @ ObjSet::Moved(_)) => Some(s),
        _ => None,
    }
}

/// The nesting of computed numbers in `n`: 0 for a plain number.
fn depth(n: &Num) -> usize {
    let Num::Expr(e) = n else { return 0 };
    1 + match &**e {
        Expr::Mul(a, b)
        | Expr::Add(a, b)
        | Expr::Sub(a, b)
        | Expr::Div(a, b, _)
        | Expr::Max(a, b)
        | Expr::Min(a, b)
        | Expr::Pow(a, b) => depth(a).max(depth(b)),
        _ => 0,
    }
}
