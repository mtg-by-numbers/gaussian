//! `gx-front::lower::player_rule::permit`: a permission a player has to play cards from a zone (CR 601.3,
//! 118.9, 305.2, 401.5, 609.4b), printed or given for a time ([`super::turn`]).
//!
//! The rules of one static that say so, whatever others it has ([`changes`]):
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `PlayPermission` of the top card of the library, `origins` `Library` | `Change::PlayFromTop { filter, .. }` | 601.3, 401.5 |
//! | `PlayPermission` `CastSpell` of cards in the hand, `cost` `Free` | `Change::CastFromHandFree(filter)` | 118.9, 601.3 |
//! | `PlayPermission` `Either` of cards in the graveyard, `limit` `OnePerCardType` `Permanent`, `during` the controller's turns | `Change::PlayFromGraveyardPerType` | 305.2, 601.3, 205.2a |
//! | `PlayPermission` `PlayLand` of cards in the graveyard | `Change::PlayLandsFromGraveyard(filter)` | 305.1, 305.2, 601.3 |
//! | `PlayPermission` `CastSpell` of cards in the graveyard, the hand (`cost` `Free`) or the top card of the library, `limit` `EachTurn` 1 | `Change::PlayLimited { .. }` | 118.9, 601.3, 514.2 |
//! | the same `Either` of cards in the graveyard: one use, for a land or a spell | the same with `lands` | 305.1, 601.1a |
//! | the same of cards in the graveyard, with no limit | the same with `any_number` | 601.3 |
//! | the terms' `cost` `Additional` or `Alternate`, of the top card or of cards in the graveyard | `Change::CastCost { .. }` beside the permission, a `PlayLimited` ([`cast_cost`]) | 118.8, 118.9, 601.2b |
//! | `PlayPermission` of cards in exile: those exiled with this, or those a filter names by owner or counter | `Change::PlayFromExile { .. }`, one for lands and spells ([`exiled`]) | 305.1, 601.3, 607.2a |
//! | `Visibility` of the top card to the affected player | `look` of the static's first top permission | 401.5 |
//! | `Visibility` of creatures others control to the affected player | `Change::LookFaceDown` | 708.5 |
//! | `Visibility` of the cards exiled with this to the affected player | `Change::LookExiled` | 406.3, 607.2a |
//! | `SpellCost` `Alternate` or `AlternateDuring` ([`instead`]) | `Change::CostInstead { .. }` | 118.9, 601.2b |
//! | the same of the active player who has cast no spell this turn ([`first_each`]) | every player's `Change::CostInstead` with `your_turn` and `first` | 118.9, 102.1 |
//! | `SpendManaAs` over the spells of a top permission | its `any_mana_type` or `any_colour` | 609.4b |
//!
//! `PlayLand` over the top card is the first row limited to land cards, and `Either` (lands and spells) is two
//! permissions: a cast permission never plays a land (CR 305.9).
//!
//! The first row's terms may also carry the one rider "gains a keyword until
//! end of turn" (`SpellEffect` `AddAbilityUntil` of a plain keyword and
//! `EndOfTurn`, CR 611.2c), which lowers to `Change::PlayFromTopGrant`.
//!
//! Refused by shape (never dropped): any other rider in the terms' `effects`
//! (`shape:play permission rider`), any other term (`shape:play permission terms`), a spend-as
//! over other spells than the permission's (`shape:spend mana as`), a
//! `Visibility` that is not the top card of the library to its controller
//! (`shape:library visibility`; with no permission beside it the look is `Change::PlayRevealed`, `alone`) and a permission with cast effects or a counter
//! payment (`shape:play permission cast effects`, `shape:play permission
//! counter payment`: its own rule until schema 238, which nothing lowers).
//! A permission over other cards (this card, cards an instruction moved) is not read here ([`owned`]).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::only;
use crate::json::Value;
use crate::lower::filter::{filter, is_linked, linked_set};
use crate::lower::{Refusal, args, kind, null, shape};
use gx_ir::ability::{Ability, ObjectDeed, TriggerEvent};
use gx_ir::casting::{AltCost, Casting};
use gx_ir::change::{Change, GivenCost};
use gx_ir::effect::Counter;
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerSet, Zone};
use gx_ir::keyword::Keyword;
use gx_ir::rule::Rule;
use gx_ir::statics::{Scope, StaticAbility};

/// The payload of a `PlayerRule` change and its key.
fn payload(c: &Value) -> Option<(&str, &Value)> {
    (kind(c) == Some("PlayerRule"))
        .then(|| only(args(c)))
        .flatten()
}

/// Refuses a permission whose cast effects or counter payment would be
/// dropped (never lowered: each was its own rule until schema 238).
fn no_extras(p: &Value) -> Result<(), Refusal> {
    for extra in ["cast_effects", "counter_payment"] {
        if !null(p.get(extra)) {
            return Err(shape(&format!(
                "play permission {}",
                extra.replace('_', " ")
            )));
        }
    }
    Ok(())
}

/// Whether `c` is a rule of this module: a permission over a zone of the affected player's, a look
/// at the top card of the library, or mana spent as another kind.
pub(super) fn owned(c: &Value) -> bool {
    match payload(c) {
        Some(("Visibility", v)) => {
            let cards = v.get("objects").unwrap_or(&Value::Null);
            revealed(c).is_none()
                && (top_card(cards) || others_creatures(cards) || linked_look(cards).is_some())
        }
        Some(("SpendManaAs", _)) => true,
        Some(("SpecialAction", v)) => played(v).is_some(),
        Some(("SpellCost", v)) => alternate(v).is_some(),
        Some(("PlayPermission", p)) => {
            let cards = p.get("cards").unwrap_or(&Value::Null);
            origin(p).is_some_and(|z| match z {
                "Library" => top_card(cards),
                "Exile" => exile_cards(cards).is_some(),
                _ => zone_filter(cards, z).is_some() || every_yard(cards).is_some(),
            })
        }
        _ => false,
    }
}

/// "[Players] play with the top card of their libraries revealed", or with their hands revealed (CR
/// 401.5, 402.3): cards of the affected player's that every player sees.
pub(super) fn revealed(c: &Value) -> Option<Change> {
    let ("Visibility", v) = payload(c)? else {
        return None;
    };
    let all = v.obj()?.len() == 2 && v.get("audience")?.str() == Some("Everyone");
    let cards = v.get("objects").filter(|_| all)?;
    let hand = zone_cards(cards, "Hand");
    let alone = false;
    (hand || top_card(cards)).then_some(Change::PlayRevealed { hand, alone })
}

/// "Creatures you don't control" or "creatures your opponents control", the same players in a
/// free-for-all. Every player sees a face-up one, so a look at them is one at the face-down ones.
fn others_creatures(v: &Value) -> bool {
    let whose = |f: &Value| {
        kind(f) == Some("ControlledBy")
            && matches!(kind(args(f)), Some("OthersThan" | "OpponentsOf"))
            && kind(args(args(f))) == Some("AbilityController")
    };
    let creature = |f: &Value| kind(f) == Some("CardType") && args(f).str() == Some("Creature");
    let face_down = |f: &Value| kind(f) == Some("State") && args(f).str() == Some("FaceDown");
    let z = args(v);
    let shared = |s| matches!(only(s), Some(("Shared", x)) if x.str() == Some("Battlefield"));
    let f = z.get("filter").unwrap_or(&Value::Null);
    kind(v) == Some("Zone")
        && kind(z) == Some("Permanent")
        && z.get("scope").is_some_and(shared)
        && kind(f) == Some("AllOf")
        && match args(f).arr() {
            Some([c, w]) => creature(c) && whose(w),
            Some([c, fd, w]) => creature(c) && face_down(fd) && whose(w),
            _ => false,
        }
}

/// Whether `c` is a permission over cards in exile ([`exiled`]).
pub(super) fn over_exile(c: &Value) -> bool {
    matches!(payload(c), Some(("PlayPermission", p)) if origin(p) == Some("Exile")) && owned(c)
}

/// The set `v` when it is cards in the shared exile, "the card exiled with this" said as the one of its
/// set too (CR 607.3).
fn exile_cards(v: &Value) -> Option<&Value> {
    let v = match kind(v) {
        Some("One") if kind(args(v)) == Some("Query") => {
            let q = args(args(v));
            let set = q.get("objects")?;
            (q.get("index").and_then(Value::int) == Some(0) && is_linked(set)).then_some(set)?
        }
        _ => v,
    };
    let scope = args(v).get("scope").and_then(|s| s.get("Shared"));
    let exile = kind(v) == Some("Zone") && scope.and_then(Value::str) == Some("Exile");
    (exile && kind(args(v)) == Some("Card")).then_some(v)
}

/// The cards of a look at those exiled with this (CR 607.2a). A look at others by what they are, or by who
/// exiled them, is not read: the reader names the cards as a permission to play them does.
fn linked_look(v: &Value) -> Option<Result<ObjSet, Refusal>> {
    linked_set(exile_cards(v)?)
}

/// `PlayFromExile` of the permission `p` (CR 305.1, 601.3, 607.2a): at the cards' own costs, with mana of
/// any type and as though they had flash where the terms say so. Any other term refuses by shape, a
/// limit to a number of spells each turn (`shape:play permission limit`) too.
fn exiled(p: &Value, (lands, casts): (bool, bool)) -> Result<Change, Refusal> {
    let set = exile_cards(p.get("cards").unwrap_or(&Value::Null));
    let set = set.ok_or_else(|| shape("play permission"))?;
    let cards = match linked_set(set) {
        Some(s) => s?,
        None => ObjSet::Zone {
            zone: Zone::Exile,
            players: None,
            filter: filter(args(set).get("filter").unwrap_or(&Value::Null))?,
        },
    };
    let spells = spells(p)?;
    let (mut any_mana_type, mut flash) = (false, false);
    if let Some(t) = terms(p) {
        if !null(t.get("limit")) {
            return Err(shape("play permission limit"));
        }
        plain_terms(t, &["cost", "spend_as", "flash", "effects"])?;
        any_mana_type = match t.get("spend_as").and_then(Value::str) {
            None if null(t.get("spend_as")) => false,
            Some("AnyType") => true,
            _ => return Err(shape("spend mana as")),
        };
        flash = matches!(t.get("flash"), Some(Value::Bool(true)));
        // CR 118.9: another cost rather than the mana cost is a change beside this one ([`cast_cost`]).
        let own = t.get("cost").and_then(Value::str) == Some("Normal");
        let priced = || cost_instead(p).is_some() || cost_added(p);
        if !own && (!casts || flash || any_mana_type || !priced()) {
            return Err(shape("play permission terms"));
        }
    }
    Ok(Change::PlayFromExile {
        cards: Box::new(cards),
        spells: Box::new(spells),
        lands,
        casts,
        any_mana_type,
        flash,
    })
}

/// The one origin zone of a permission.
fn origin(p: &Value) -> Option<&str> {
    match p.get("origins")?.arr()? {
        [Value::Str(z)] => Some(z),
        _ => None,
    }
}

/// Whether `v` is "the affected player's" zone `zone`: any card of it.
fn zone_cards(v: &Value, zone: &str) -> bool {
    zone_filter(v, zone).is_some_and(|f| kind(f) == Some("Any"))
}

/// The filter of a `Zone` of the affected player's cards in `zone`, when it is
/// that shape (any filter: the caller judges it).
fn zone_filter<'a>(v: &'a Value, zone: &str) -> Option<&'a Value> {
    if kind(v) != Some("Zone") {
        return None;
    }
    let z = args(v);
    let ok = kind(z) == Some("Card")
        && z.get("scope")
            .and_then(|s| s.get("Players"))
            .is_some_and(|p| {
                p.get("zone").and_then(Value::str) == Some(zone)
                    && kind(p.get("players").unwrap_or(&Value::Null)) == Some("One")
                    && matches!(
                        kind(args(p.get("players").unwrap_or(&Value::Null))),
                        Some("Affected" | "AbilityController")
                    )
            });
    ok.then(|| z.get("filter").unwrap_or(&Value::Null))
}

/// Land subtypes (CR 205.3i): a `Subtype` filter of one of these passes lands only.
const LAND_SUBTYPES: &[&str] = &[
    "Plains",
    "Island",
    "Swamp",
    "Mountain",
    "Forest",
    "Desert",
    "Gate",
    "Lair",
    "Locus",
    "Mine",
    "Power-Plant",
    "Tower",
    "Urza's",
    "Cave",
    "Town",
    "Sphere",
];

/// Whether `f` (a parser filter) passes only lands: the land type, a land
/// subtype, or an `AllOf`/`AnyOf` whose every (or, for `AllOf`, some) member does.
fn only_lands(f: &Value) -> bool {
    match kind(f) {
        Some("CardType") => args(f).str() == Some("Land"),
        Some("Subtype") => args(f).str().is_some_and(|n| LAND_SUBTYPES.contains(&n)),
        Some("AllOf") => args(f).arr().is_some_and(|m| m.iter().any(only_lands)),
        Some("AnyOf") => args(f)
            .arr()
            .is_some_and(|m| !m.is_empty() && m.iter().all(only_lands)),
        _ => false,
    }
}

/// Whether `v` is the top card of the affected player's library.
fn top_card(v: &Value) -> bool {
    kind(v) == Some("Take")
        && args(v).get("from").and_then(Value::str) == Some("Top")
        && kind(args(v).get("count").unwrap_or(&Value::Null)) == Some("Constant")
        && args(args(v).get("count").unwrap_or(&Value::Null)).int() == Some(1)
        && zone_cards(args(v).get("objects").unwrap_or(&Value::Null), "Library")
}

/// The rule that lets a player plot the cards `v` names out of the library, one at a time from the top (CR 116.2k,
/// 702.170a). Another keyword, zone or time refuses.
pub(super) fn plots(v: &Value) -> Result<Rule, Refusal> {
    let bad = || shape("keyword access");
    crate::lower::statics::check_keys(v, &["cards", "during", "from", "keyword"])
        .map_err(|_| bad())?;
    let word = |k: &str| v.get(k).and_then(Value::str);
    if word("from") != Some("Library") || word("keyword") != Some("Plot") || !null(v.get("during"))
    {
        return Err(bad());
    }
    filter(v.get("cards").unwrap_or(&Value::Null)).map(|f| Rule::PlotsTop(Some(f)))
}

/// The rule of a static with the arguments `x` that gives plot, for the mana cost, to whichever card is on top
/// (CR 702.170a, 202.1); `None` for any other static.
pub(super) fn top_has_plot(x: &Value) -> Option<Result<Ability, Refusal>> {
    let [one] = x.get("changes").and_then(Value::arr)? else {
        return None;
    };
    let word = args(one);
    let plot = kind(one) == Some("GrantAbility")
        && kind(word) == Some("Mechanic")
        && args(word).get("mechanic").and_then(Value::str) == Some("Plot");
    if !plot || !top_card(x.get("affected")?.get("Objects")?) {
        return None;
    }
    let own_cost = |c: &Value| match c.get("parts").and_then(Value::arr) {
        Some([p]) => matches!(only(p), Some(("ManaCostOf", of)) if kind(of) == Some("Source")),
        _ => false,
    };
    Some((|| {
        crate::lower::statics::check_keys(x, &["kind", "affected", "changes"])?;
        let m = args(word);
        crate::lower::statics::check_keys(m, &["amount", "cost", "filter", "mechanic"])?;
        if !null(m.get("amount")) || !null(m.get("filter")) || !m.get("cost").is_some_and(own_cost)
        {
            return Err(shape("plot of the top card"));
        }
        Ok(Ability::Static(StaticAbility {
            scope: Scope::Players(super::YOU),
            changes: vec![Change::Rule(Box::new(Rule::PlotsTop(None)))],
            cond: None,
        }))
    })())
}

/// The terms of a permission, every one at its default except those the caller
/// names (`cost`, `during` and `limit` are read by the caller).
fn plain_terms(t: &Value, read: &[&str]) -> Result<(), Refusal> {
    let Some(entries) = t.obj() else {
        return Err(shape("play permission terms"));
    };
    for (k, v) in entries {
        if read.contains(&k.as_str()) {
            continue;
        }
        let inert =
            v.is_null() || matches!(v, Value::Bool(false)) || v.arr().is_some_and(<[_]>::is_empty);
        if inert {
            continue;
        }
        // CR 611.2c: a granted effect on the cast spell has no IR node here.
        return Err(shape(if k == "effects" {
            "play permission rider"
        } else {
            "play permission terms"
        }));
    }
    // Each other term was judged at its default here (CR 601.2, 118.9), so read: by its name, which holds for the
    // original too where `t` is a copy of a copy.
    for (k, _) in entries.iter().filter(|(k, _)| !read.contains(&k.as_str())) {
        t.get(k).into_iter().for_each(crate::fields::read);
    }
    Ok(())
}

/// A permission's terms (`None` for a bare one).
fn terms(p: &Value) -> Option<&Value> {
    p.get("terms").filter(|t| !t.is_null())
}

/// The spell filter of a permission over cards in zone `zone`.
fn spells(p: &Value) -> Result<Filter, Refusal> {
    filter(p.get("filter").unwrap_or(&Value::Null))
}

/// What a static says of the top card beside a permission: whether the player may look at it, and
/// how mana may be spent on which spells.
#[derive(Clone, Copy, Default)]
struct Beside<'a> {
    look: bool,
    spend: Option<&'a Value>,
}

/// The mana of any type and of any colour that `spend` lets pay for the spells of the permission `p`:
/// over exactly the spells it covers (CR 609.4b).
fn spends(p: &Value, spend: Option<&Value>) -> Result<(bool, bool), Refusal> {
    let Some(s) = spend else {
        return Ok((false, false));
    };
    let how = s.get("spend_as").and_then(Value::str);
    let same = s
        .get("on")
        .and_then(|o| o.get("Spells"))
        .zip(p.get("filter"))
        .is_some_and(|(a, b)| a == b);
    match how {
        Some("AnyType") if same => Ok((true, false)),
        Some("AnyColor") if same => Ok((false, true)),
        _ => Err(shape("spend mana as")),
    }
}

/// `PlayFromTop` of the spells of the permission `p` over the top card (CR 601.3, 401.5, 609.4b),
/// or of its lands (CR 305.1).
fn top(p: &Value, lands: bool, beside: Beside<'_>) -> Result<Change, Refusal> {
    let mut grant = None;
    if let Some(t) = terms(p) {
        plain_terms(t, &["cost", "effects", "flash"])?;
        // CR 305.1: a land is played for no cost, whatever a spell costs.
        if !lands && t.get("cost").and_then(Value::str) != Some("Normal") {
            return Err(shape("play permission terms"));
        }
        // An entering rider is added beside the top permission by [`cast_enters`], not here.
        if entering_with(t, true)?.is_none() {
            grant = granted(t.get("effects"))?;
        }
    }
    if lands && grant.is_some() {
        return Err(shape("play permission"));
    }
    let own = spells(p)?;
    let filter = Box::new(if lands { land_of(own) } else { own });
    let (look, (any_mana_type, any_colour)) = (beside.look, spends(p, beside.spend)?);
    Ok(match grant {
        None => Change::PlayFromTop {
            filter,
            look,
            any_mana_type,
            any_colour,
        },
        Some(grant) => Change::PlayFromTopGrant {
            filter,
            look,
            any_mana_type,
            any_colour,
            grant,
        },
    })
}

/// `PlayLimited` with no limit from a `CastSpell` permission over the top card of the library for a cost
/// ([`cast_cost`]; CR 118.8, 118.9, 601.3).
fn top_for(p: &Value, beside: Beside<'_>) -> Result<Change, Refusal> {
    if let Some(t) = terms(p) {
        plain_terms(t, &["cost"])?;
    }
    if beside.look || spends(p, beside.spend)? != (false, false) {
        return Err(shape("play permission"));
    }
    Ok(Change::PlayLimited {
        from: Zone::Library,
        filter: Box::new(spells(p)?),
        free: false,
        your_turn: false,
        any_number: true,
        lands: false,
    })
}

/// "As though it had flash" of a permission's terms, as what goes with a spell cast by it (CR 601.3e). It goes with
/// each permission of its face, so the compiler refuses a face with another.
fn flashed(p: &Value) -> Option<Change> {
    let flash = terms(p)?.get("flash") == Some(&Value::Bool(true));
    flash.then_some(Change::CastEnters {
        tapped: false,
        finality: false,
        plus: false,
        exiled: false,
        heard: false,
        flash,
    })
}

/// The keyword a permission's `effects` grant the cast spell until end of turn
/// (CR 611.2c): exactly one `SpellEffect` `AddAbilityUntil` term whose operands
/// are a plain keyword and the `EndOfTurn` duration. Any other effect or
/// operand refuses by name (`shape:play permission rider`), never dropped.
fn granted(effects: Option<&Value>) -> Result<Option<Keyword>, Refusal> {
    let Some(list) = effects.filter(|e| !e.is_null() && e.arr().is_none_or(|l| !l.is_empty()))
    else {
        return Ok(None);
    };
    let bad = || shape("play permission rider");
    let [one] = list.arr().ok_or_else(bad)? else {
        return Err(bad());
    };
    let (Some("List"), [term]) = (kind(one), args(one).arr().unwrap_or(&[])) else {
        return Err(bad());
    };
    let t = args(term);
    let [what, how] = t.get("operands").and_then(Value::arr).ok_or_else(bad)? else {
        return Err(bad());
    };
    let named = kind(term) == Some("Term")
        && t.get("family").and_then(Value::str) == Some("SpellEffect")
        && t.get("form").and_then(Value::str) == Some("AddAbilityUntil")
        && kind(how) == Some("Duration")
        && args(how).str() == Some("EndOfTurn")
        && kind(what) == Some("Ability");
    let word = args(what);
    let keyword = kind(word) == Some("Keyword");
    let name = kind(args(word)).and_then(Keyword::of);
    match (named && keyword, name) {
        (true, Some(k)) => Ok(Some(k)),
        _ => Err(bad()),
    }
}

/// The cards of the affected player's graveyard that both the zone's own filter and the
/// permission's pass.
fn joined(p: &Value) -> Result<Filter, Refusal> {
    let zone = zone_filter(p.get("cards").unwrap_or(&Value::Null), "Graveyard")
        .ok_or_else(|| shape("play permission"))?;
    both(zone, p)
}

/// The filter `zone` of the cards of a permission `p` and the one of its spells, as one.
fn both(zone: &Value, p: &Value) -> Result<Filter, Refusal> {
    let mut all = Vec::new();
    let members = match kind(zone) {
        Some("AllOf") => args(zone).arr().unwrap_or(&[]),
        _ => core::slice::from_ref(zone),
    };
    // A member that says again that the card is in that graveyard adds nothing (CR 109.2).
    for m in members.iter().filter(|m| !in_own_graveyard(m)) {
        all.push(filter(m)?);
    }
    all.push(spells(p)?);
    all.retain(|f| *f != Filter::Any);
    Ok(match all.len() {
        0 => Filter::Any,
        1 => all.remove(0),
        _ => Filter::AllOf(all),
    })
}

/// Whether the filter `f` says "in the player's graveyard" and nothing else.
fn in_own_graveyard(f: &Value) -> bool {
    kind(f) == Some("InZone")
        && args(f).get("Players").is_some_and(|z| {
            let who = z.get("players").unwrap_or(&Value::Null);
            z.get("zone").and_then(Value::str) == Some("Graveyard")
                && kind(who) == Some("One")
                && matches!(kind(args(who)), Some("Affected" | "AbilityController"))
        })
}

/// `PlayLandsFromGraveyard` from a `PlayLand` permission over the affected player's graveyard
/// (the zone's own filter must pass lands only), bare or with the normal cost and nothing else
/// (CR 305.1, 305.2, 601.3): a term that limits or times it refuses by shape.
fn yard_lands(p: &Value) -> Result<Change, Refusal> {
    let zone = zone_filter(p.get("cards").unwrap_or(&Value::Null), "Graveyard");
    if !zone.is_some_and(|z| kind(z) == Some("Any") || only_lands(z)) {
        return Err(shape("play permission"));
    }
    own_cost(p)?;
    Ok(Change::PlayLandsFromGraveyard(Box::new(joined(p)?)))
}

/// Refuses any term of the permission `p` but the card's own cost.
fn own_cost(p: &Value) -> Result<(), Refusal> {
    own_cost_beside(p, &["cost"])
}

/// [`own_cost`] beside the terms `read` that the caller judges.
fn own_cost_beside(p: &Value, read: &[&str]) -> Result<(), Refusal> {
    let Some(t) = terms(p) else {
        return Ok(());
    };
    plain_terms(t, read)?;
    match t.get("cost") {
        None | Some(Value::Null) => Ok(()),
        Some(Value::Str(c)) if c == "Normal" => Ok(()),
        // CR 118.8, 601.2f: any other cost is paid, so it is never dropped.
        Some(c) => Err(match c.obj() {
            Some([(name, _)]) => format!("PlayCost::{name}"),
            _ => shape("play permission terms"),
        }),
    }
}

/// `PlayLimited` with no limit from a `CastSpell` permission over the affected player's graveyard at
/// the cards' own costs (CR 601.3).
fn yard_spells(p: &Value) -> Result<Change, Refusal> {
    if cast_cost(p)?.is_none() {
        own_cost_beside(p, &["cost", "effects", "into_exile"])?;
    } else if let Some(t) = terms(p) {
        plain_terms(t, &["cost", "effects", "into_exile"])?;
    }
    Ok(Change::PlayLimited {
        from: Zone::Graveyard,
        filter: Box::new(joined(p)?),
        free: false,
        your_turn: false,
        any_number: true,
        lands: false,
    })
}

/// The filter of the cards in every player's graveyard, when `cards` is that.
fn every_yard(cards: &Value) -> Option<&Value> {
    let (z, scope) = (args(cards), args(cards).get("scope")?.get("Players")?);
    let all = kind(cards) == Some("Zone")
        && kind(z) == Some("Card")
        && scope.get("zone").and_then(Value::str) == Some("Graveyard")
        && kind(scope.get("players")?) == Some("All");
    all.then(|| z.get("filter").unwrap_or(&Value::Null))
}

/// `PlayFromYards` from a permission to play one land, or to cast one spell, each turn from among the cards
/// `zone` of every graveyard for its own costs (CR 305.1, 601.3).
fn from_yards(p: &Value, t: &Value, zone: &Value) -> Result<Change, Refusal> {
    let lands = match plays_and_casts(p)? {
        (true, false) => true,
        (false, true) => false,
        _ => return Err(shape("play permission")),
    };
    plain_terms(t, &["cost", "limit"])?;
    let once = t.get("limit").and_then(|l| l.get("EachTurn"));
    if once.and_then(Value::int) != Some(1) || t.get("cost").and_then(Value::str) != Some("Normal")
    {
        return Err(shape("play permission terms"));
    }
    let filter = both(zone, p)?;
    Ok(Change::PlayFromYards {
        filter: Box::new(if lands { land_of(filter) } else { filter }),
        lands,
    })
}

/// `PlayLimited` from a `CastSpell` permission limited to one use each
/// turn, or an `Either` one over the graveyard, over the affected player's graveyard, hand (for free) or
/// the top card of their library (CR 118.9, 601.3, 514.2); "during each of your
/// turns" or no `during`. Any other term refuses by shape.
fn limited(p: &Value, t: &Value) -> Result<Change, Refusal> {
    let cards = p.get("cards").unwrap_or(&Value::Null);
    let from = match origin(p) {
        Some("Graveyard") if let Some(zone) = every_yard(cards) => return from_yards(p, t, zone),
        Some("Graveyard") => Zone::Graveyard,
        Some("Hand") if zone_cards(cards, "Hand") => Zone::Hand,
        Some("Library") if top_card(cards) => Zone::Library,
        _ => return Err(shape("play permission")),
    };
    let lands = match plays_and_casts(p)? {
        (false, true) => false,
        // CR 601.1a: to play a card is to play it as a land or to cast it, one use for either.
        (true, true) if from == Zone::Graveyard => true,
        _ => return Err(shape("play permission")),
    };
    plain_terms(t, &["cost", "during", "limit", "effects", "into_exile"])?;
    let once = t
        .get("limit")
        .and_then(|l| l.get("EachTurn"))
        .and_then(Value::int)
        == Some(1);
    let free = match t.get("cost").and_then(Value::str) {
        Some("Normal") => false,
        Some("Free") => true,
        _ if cast_cost(p)?.is_some() => false,
        _ => return Err(shape("play permission terms")),
    };
    let your_turn = match t.get("during").unwrap_or(&Value::Null) {
        Value::Null => false,
        d if own_turn(d) => true,
        _ => return Err(shape("play permission terms")),
    };
    // A hand card is cast for its own cost anyway: only the free cast is a permission.
    if !once || (from == Zone::Hand && !free) {
        return Err(shape("play permission terms"));
    }
    Ok(Change::PlayLimited {
        from,
        filter: Box::new(match from {
            Zone::Graveyard => joined(p)?,
            _ => spells(p)?,
        }),
        free,
        your_turn,
        any_number: false,
        lands,
    })
}

/// What a once-a-turn action of a player plays ([`played`]).
struct Played<'a> {
    from: Zone,
    /// The cards that may be played.
    cards: &'a Value,
    /// A land may be played too.
    lands: bool,
    /// The `PlayCards`.
    play: &'a Value,
    /// Something follows "when you do" ([`when_you_do`]).
    then: bool,
}

/// The one operation of the action `v` of a player.
fn action(v: &Value) -> Option<&Value> {
    let body = v.get("body").filter(|b| kind(b) == Some("Program"))?;
    let [one] = args(body).get("instructions")?.arr()? else {
        return None;
    };
    (kind(one) == Some("Effect"))
        .then(|| args(one).get("operation"))
        .flatten()
}

/// What the action `v` plays: spells out of your graveyard or your hand, or lands and spells from the top of your library, with or
/// without an ability that hears its use (CR 603.12).
fn played(v: &Value) -> Option<Played<'_>> {
    let op = action(v)?;
    let then = kind(op) == Some("WithReflexive");
    let op = if then {
        let x = args(op);
        x.get("when").filter(|w| w.str() == Some("YouDo"))?;
        x.get("body").filter(|b| kind(b) == Some("Program"))?;
        x.get("action")?
    } else {
        op
    };
    let play = (kind(op) == Some("PlayCards")).then(|| args(op))?;
    let (cards, action) = (play.get("cards")?, play.get("action")?.str()?);
    let top =
        |c: &Value| kind(c) == Some("Matching") && args(c).get("objects").is_some_and(top_card);
    let zone = |z| zone_filter(cards, z);
    let (from, cards, lands) = match (action, zone("Graveyard"), zone("Hand")) {
        ("CastSpell", Some(spells), _) => (Zone::Graveyard, spells, false),
        ("CastSpell", None, Some(spells)) => (Zone::Hand, spells, false),
        ("Either", None, _) if top(cards) => (
            Zone::Library,
            land_or_spell(args(cards).get("filter")?)?,
            true,
        ),
        _ => return None,
    };
    Some(Played {
        from,
        cards,
        lands,
        play,
        then,
    })
}

/// What a card must be, when `f` is "a land that is that, or a nonland card that is that" (CR 601.1a).
fn land_or_spell(f: &Value) -> Option<&Value> {
    let two = |f: &'_ Value| kind(f) == Some("AllOf");
    let [a, b] = (kind(f) == Some("AnyOf")).then(|| args(f).arr())?? else {
        return None;
    };
    if !two(a) || !two(b) {
        return None;
    }
    let land = |v: &Value| kind(v) == Some("CardType") && args(v).str() == Some("Land");
    let not = |v: &Value| kind(v) == Some("Not") && land(args(v));
    let rest = |f: &'_ Value, is: &dyn Fn(&Value) -> bool| match args(f).arr() {
        Some([x, y]) if is(x) => Some(y.clone()),
        Some([x, y]) if is(y) => Some(x.clone()),
        _ => None,
    };
    let (x, y) = (rest(a, &land)?, rest(b, &not)?);
    if x != y {
        return None;
    }
    args(a).arr()?.iter().find(|v| **v == x)
}

/// The abilities of a static permission with "when you do [...]" behind it (CR 603.12): the permission, whose use is
/// heard, and the ability of the same permanent that hears it. `None` when `a` is no such ability.
pub(in crate::lower) fn when_you_do(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    if kind(a) != Some("Static") {
        return None;
    }
    let [c] = args(a).get("changes")?.arr()? else {
        return None;
    };
    let (_, v) = payload(c).filter(|(k, _)| *k == "SpecialAction")?;
    let then = args(action(v).filter(|_| played(v).is_some_and(|p| p.then))?);
    let body = then.get("body")?;
    if let Err(r) = crate::lower::statics::check_keys(then, &["action", "body", "when"]) {
        return Some(Err(r));
    }
    let both = || {
        let permission = crate::lower::ability::ability(a)?;
        let body = crate::lower::ability::body(Some(args(body)), Vec::new())?;
        let event = TriggerEvent::ActsOn {
            deed: ObjectDeed::LendsPlay,
            objects: Filter::SameObject(ObjRef::Source),
            others: Filter::Any,
        };
        Ok(vec![permission, Ability::Triggered { event, body }])
    };
    Some(both())
}

/// "Once [during each of your turns], you may cast [a spell] from your graveyard", and it is exiled where it
/// would be put into that graveyard (CR 601.3, 614.1a): the permission of [`limited`] and its rider. Or a card from
/// the top of your library ([`played`]), and its use is heard ([`when_you_do`]). The same of a spell from the hand "by
/// paying" another cost is a [`Change::CostInstead`] (CR 118.9).
fn once(v: &Value) -> Result<Vec<Change>, Refusal> {
    use crate::lower::statics::check_keys;
    let deny = || shape("play permission");
    let p = played(v).ok_or_else(deny)?;
    let play = p.play;
    check_keys(v, &["body", "during", "instant_speed", "limit"])?;
    check_keys(play, &["action", "actor", "cards", "count", "terms"])?;
    let counts = |n: Option<&Value>, name: &str| {
        let n = n.and_then(only).filter(|(k, _)| *k == name);
        let one = |v: &Value| {
            v.int().or_else(|| {
                (kind(v) == Some("Constant"))
                    .then(|| args(v).int())
                    .flatten()
            })
        };
        n.is_some_and(|(_, n)| one(n) == Some(1))
    };
    let your_turn = match v.get("during") {
        None | Some(Value::Null) => false,
        Some(d) if own_turn(d) => true,
        _ => return Err(shape("play permission terms")),
    };
    let t = play.get("terms").ok_or_else(deny)?;
    let fits = counts(v.get("limit"), "EachTurn")
        && v.get("instant_speed") == Some(&Value::Bool(false))
        && play.get("actor").is_some_and(own_turn);
    if !fits {
        return Err(shape("play permission terms"));
    }
    let one = counts(play.get("count"), "Exactly");
    if p.from == Zone::Hand && one && !p.then {
        plain_terms(t, &["cost"])?;
        return Ok(vec![Change::CostInstead {
            cost: given_cost(t.get("cost").ok_or_else(deny)?)?,
            spells: Box::new(from_hand(filter(p.cards)?)),
            once: true,
            your_turn,
            first: false,
        }]);
    }
    if p.from == Zone::Hand
        || !(one || counts(play.get("count"), "UpTo"))
        || t.get("cost").and_then(Value::str) != Some("Normal")
    {
        return Err(shape("play permission terms"));
    }
    plain_terms(t, &["cost", "into_exile"])?;
    let mut out = vec![Change::PlayLimited {
        from: p.from,
        filter: Box::new(filter(p.cards)?),
        free: false,
        your_turn,
        any_number: false,
        lands: p.lands,
    }];
    let exiled = t.get("into_exile") == Some(&Value::Bool(true));
    if exiled || p.then {
        out.push(Change::CastEnters {
            tapped: false,
            finality: false,
            plus: false,
            exiled,
            heard: p.then,
            flash: false,
        });
    }
    Ok(out)
}

/// The [`Change::CastEnters`] of a permission's `effects`: the permanent a spell cast by it becomes
/// enters tapped, or with a finality counter (CR 614.1c, 614.1d, 122.1h), and the spell is exiled where it would
/// be put into a graveyard (`into_exile`, CR 614.1a). None for a bare permission, and any other effect refuses.
fn cast_enters(p: &Value, grants: bool) -> Result<Option<Change>, Refusal> {
    let is = |k: &str| terms(p).and_then(|t| t.get(k)) == Some(&Value::Bool(true));
    let exiled = is("into_exile");
    let terms = match terms(p).map_or(Ok(None), |t| entering_with(t, grants))? {
        Some(t) => t,
        None if exiled => EnterTerms::default(),
        None => return Ok(None),
    };
    let (finality, plus) = match (terms.creature, terms.counters.as_slice()) {
        (false, []) => (false, false),
        (false, [Counter::Finality]) => (true, false),
        (true, [Counter::PlusOne]) => (false, true),
        _ => return Err(shape("play permission rider")),
    };
    if terms.creature && !plus {
        return Err(shape("play permission rider"));
    }
    Ok(Some(Change::CastEnters {
        tapped: terms.tapped,
        finality,
        plus,
        exiled,
        heard: false,
        flash: false,
    }))
}

/// What a permission's `effects` say of a spell cast by it and of the permanent it becomes.
#[derive(Default)]
pub(in crate::lower) struct EnterTerms {
    /// It enters tapped (CR 614.1d).
    pub tapped: bool,
    /// The counters it enters with (CR 614.1c).
    pub counters: Vec<Counter>,
    /// The rider holds only for a creature spell (CR 614.1c).
    pub creature: bool,
}

/// "If you do, it enters tapped" or "with a counter on it", of a permission's terms `t`: whether tapped,
/// one counter of each kind, and whether the spell's kind is tested. `None` for terms with no such rider; any other
/// refuses.
pub(in crate::lower) fn entering(t: &Value) -> Result<Option<EnterTerms>, Refusal> {
    entering_with(t, false)
}

/// [`entering`], accepting a keyword grant term (`grants`) as no entering rider, for the top permission where
/// [`granted`] owns it.
fn entering_with(t: &Value, grants: bool) -> Result<Option<EnterTerms>, Refusal> {
    let deny = || shape("play permission rider");
    let Some((list, creature)) = rider_outer(t)? else {
        return Ok(None);
    };
    let list = (kind(list) == Some("List"))
        .then(|| args(list).arr())
        .flatten()
        .ok_or_else(deny)?;
    if let [term] = list
        && is_grant_term(term)
    {
        return if grants { Ok(None) } else { Err(deny()) };
    }
    let (tapped, counters) = rider_list(list)?;
    if !tapped && counters.is_empty() {
        return Err(deny());
    }
    crate::fields::read(t.get("effects").unwrap_or(&Value::Null));
    Ok(Some(EnterTerms {
        tapped,
        counters,
        creature,
    }))
}

/// The one list `effects` of a permission terms `t` names, and whether it is tested on a creature spell.
fn rider_outer(t: &Value) -> Result<Option<(&Value, bool)>, Refusal> {
    let deny = || shape("play permission rider");
    let outer = match t.get("effects") {
        None | Some(Value::Null) => return Ok(None),
        Some(e) => e.arr().ok_or_else(deny)?,
    };
    match outer {
        [] => Ok(None),
        [one] => Ok(Some((one, false))),
        [cond, one] => {
            let a = args(cond);
            if kind(cond) != Some("Filter")
                || a.get("kind").and_then(Value::str) != Some("CardType")
                || a.get("args").and_then(Value::str) != Some("Creature")
            {
                return Err(deny());
            }
            Ok(Some((one, true)))
        }
        _ => Err(deny()),
    }
}

/// Whether `term` is the keyword grant a permission's effects carry instead of an entering rider.
fn is_grant_term(term: &Value) -> bool {
    let a = args(term);
    kind(term) == Some("Term")
        && a.get("family").and_then(Value::str) == Some("SpellEffect")
        && a.get("form").and_then(Value::str) == Some("AddAbilityUntil")
}

/// The entering rider terms in `list`: whether tapped, and one counter of each kind.
fn rider_list(list: &[Value]) -> Result<(bool, Vec<Counter>), Refusal> {
    let deny = || shape("play permission rider");
    let (mut tapped, mut counters) = (false, Vec::new());
    for term in list {
        let a = (kind(term) == Some("Term"))
            .then(|| args(term))
            .filter(|a| {
                matches!(
                    a.get("family").and_then(Value::str),
                    Some("SpellEffect" | "EnterFlag")
                )
            })
            .ok_or_else(deny)?;
        let operands = a.get("operands").and_then(Value::arr).ok_or_else(deny)?;
        match (a.get("form").and_then(Value::str), operands) {
            (Some("EntersTapped"), []) => tapped = true,
            (Some("EntersWithACounter"), [c]) => counters.push(rider_counter(c)?),
            _ => return Err(deny()),
        }
    }
    Ok((tapped, counters))
}

/// A rider's counter operand `c`, its member kind agreeing with its form.
fn rider_counter(c: &Value) -> Result<Counter, Refusal> {
    let form = args(c).get("form").and_then(Value::str);
    let agrees = match form {
        Some("PTCounter") => kind(c) == Some("Term"),
        Some(_) => kind(c) == Some("Vocabulary"),
        None => false,
    };
    if !agrees {
        return Err(shape("play permission rider"));
    }
    super::super::enter::counter(c)
}

/// Whether `d` is "during your turn": the affected player is the controller.
fn own_turn(d: &Value) -> bool {
    kind(d) == Some("One") && matches!(kind(args(d)), Some("AbilityController" | "Affected"))
}

/// Whether the permission `p` is to play lands, and whether to cast spells (CR 601.1a).
fn plays_and_casts(p: &Value) -> Result<(bool, bool), Refusal> {
    Ok(match p.get("action").and_then(Value::str) {
        Some("PlayLand") => (true, false),
        Some("CastSpell") => (false, true),
        Some("Either") => (true, true),
        _ => return Err(shape("play permission")),
    })
}

/// The changes one permission is, what the static says of the top card beside it.
fn permission(p: &Value, beside: Beside<'_>) -> Result<Vec<Change>, Refusal> {
    no_extras(p)?;
    let (lands, casts) = plays_and_casts(p)?;
    if origin(p) == Some("Exile") {
        let mut out = vec![exiled(p, (lands, casts))?];
        out.extend(cast_cost(p)?);
        out.extend(cast_enters(p, false)?);
        return Ok(out);
    }
    let costs = cast_cost(p)?;
    // CR 305.1: a land is played for nothing, so what a card played costs is only said where it can be a spell.
    if lands && matches!(costs, Some(Change::CastCost { added, .. }) if added || !casts) {
        return Err(shape("play permission terms"));
    }
    let limit = terms(p).and_then(|t| Some((t, t.get("limit")?)));
    let each_turn = |l: &Value| l.get("EachTurn").is_some();
    if let Some((t, _)) = limit.filter(|(_, l)| each_turn(l)) {
        let mut out = vec![limited(p, t)?];
        out.extend(costs);
        out.extend(cast_enters(p, false)?);
        return Ok(out);
    }
    let deny = || shape("play permission");
    let mut out = Vec::new();
    match origin(p) {
        // CR 118.9: cast from the hand without paying the mana cost.
        Some("Hand") if !lands && zone_cards(p.get("cards").unwrap_or(&Value::Null), "Hand") => {
            let t = terms(p).ok_or_else(deny)?;
            if t.get("cost").and_then(Value::str) != Some("Free") {
                return Err(deny());
            }
            plain_terms(t, &["cost"])?;
            out.push(Change::CastFromHandFree(Box::new(spells(p)?)));
        }
        Some("Graveyard") if limit.is_some_and(|(_, l)| l.get("OnePerCardType").is_some()) => {
            out.push(per_type(p, lands && casts)?);
        }
        Some("Graveyard") => {
            if lands {
                out.push(match casts {
                    true => Change::PlayLandsFromGraveyard(Box::new(land_of(joined(p)?))),
                    false => yard_lands(p)?,
                });
            }
            if casts {
                out.push(yard_spells(p)?);
                out.extend(costs);
                out.extend(cast_enters(p, false)?);
            }
        }
        Some("Library") => out.extend(from_top(p, (lands, casts), costs, beside)?),
        _ => return Err(deny()),
    }
    Ok(out)
}

/// A permission over the top card of the library: to play it as a land (CR 305.1), and to cast it for its cost or for
/// `costs`.
fn from_top(
    p: &Value,
    (lands, casts): (bool, bool),
    costs: Option<Change>,
    beside: Beside<'_>,
) -> Result<Vec<Change>, Refusal> {
    let mut out = Vec::new();
    if lands {
        let spend = None;
        out.push(top(p, true, Beside { spend, ..beside })?);
    }
    // The look goes with the permission to play lands where there is one.
    let look = beside.look && !lands;
    if let Some(cost) = costs.filter(|_| casts) {
        out.extend([top_for(p, Beside { look, ..beside })?, cost]);
    } else if casts {
        out.push(top(p, false, Beside { look, ..beside })?);
        out.extend(flashed(p));
        out.extend(cast_enters(p, true)?);
    }
    Ok(out)
}

/// The lands `f` passes.
fn land_of(f: Filter) -> Filter {
    match f {
        Filter::Any => Filter::Type(CardType::Land),
        f => Filter::AllOf(vec![Filter::Type(CardType::Land), f]),
    }
}

/// CR 305.2, 601.3: a land and one permanent spell of each type, each of the controller's turns,
/// from the graveyard.
fn per_type(p: &Value, either: bool) -> Result<Change, Refusal> {
    let t = terms(p).ok_or_else(|| shape("play permission"))?;
    let limit = t.get("limit").and_then(|l| l.get("OnePerCardType"));
    let fits = either
        && zone_cards(p.get("cards").unwrap_or(&Value::Null), "Graveyard")
        && kind(p.get("filter").unwrap_or(&Value::Null)) == Some("Any")
        && t.get("cost").and_then(Value::str) == Some("Normal")
        && limit.and_then(Value::str) == Some("Permanent")
        && t.get("during").is_some_and(own_turn);
    if !fits {
        return Err(shape("play permission"));
    }
    plain_terms(t, &["cost", "during", "limit"])?;
    Ok(Change::PlayFromGraveyardPerType)
}

/// The look of a `Visibility` that is a rule of its own; `None`: at the top card of the library, which goes
/// with the permission beside it (CR 401.5).
fn look(v: &Value) -> Result<Option<Change>, Refusal> {
    if v.get("audience").and_then(Value::str) != Some("AffectedPlayer") {
        return Err(shape("library visibility"));
    }
    let cards = v.get("objects").unwrap_or(&Value::Null);
    // CR 708.5: a look at others' face-down creatures is no part of a permission.
    if others_creatures(cards) {
        return Ok(Some(Change::LookFaceDown));
    }
    // CR 406.3: a look at the cards exiled with this is one too.
    let linked = linked_look(cards).transpose()?;
    Ok(linked.map(|c| Change::LookExiled(Box::new(c))))
}

/// The terms of the `SpellCost` rule `v` when it is a cost paid rather than the mana cost (CR 118.9).
fn alternate(v: &Value) -> Option<&Value> {
    match only(v.get("modifier")?)? {
        ("Alternate" | "AlternateDuring", t) => Some(t),
        _ => None,
    }
}

/// The [`Change::CostInstead`] of the `SpellCost` rule `v` (CR 118.9, 601.2b): how often and in whose turns are
/// read, and any other term refuses.
fn instead(v: &Value) -> Result<Change, Refusal> {
    let bad = || shape("cost instead");
    let terms = alternate(v).ok_or_else(bad)?;
    let keys = crate::lower::statics::check_keys;
    keys(v, &["modifier", "spells"]).map_err(|_| bad())?;
    keys(terms, &["cost", "during", "limit"]).map_err(|_| bad())?;
    let spells = v.get("spells").ok_or_else(bad)?;
    let once = match terms.get("limit") {
        None | Some(Value::Null) => false,
        Some(l) if l.get("EachTurn").and_then(Value::int) == Some(1) => true,
        Some(_) => return Err(shape("cost instead limit")),
    };
    let your_turn = match terms.get("during") {
        None | Some(Value::Null) => false,
        Some(d) if own_turn(d) => true,
        Some(_) => return Err(shape("cost instead turn")),
    };
    Ok(Change::CostInstead {
        cost: given_cost(terms.get("cost").ok_or_else(bad)?)?,
        spells: Box::new(match hand_or_top(spells) {
            true => Filter::AnyOf(vec![
                from_hand(Filter::Any),
                Filter::CastFrom(Zone::Library),
            ]),
            false => filter(spells)?,
        }),
        once,
        your_turn,
        first: false,
    })
}

/// A cost instead of the mana cost for each player's first spell in a turn of their own (CR 118.9): a rule of the
/// active player if they have cast none this turn, so of every player for the first spell of their own turn.
pub(super) fn first_each(affected: &Value, changes: &[Value]) -> Option<Result<Ability, Refusal>> {
    let [one] = changes else { return None };
    let ("SpellCost", v) = payload(one)? else {
        return None;
    };
    alternate(v).filter(|_| firsts(affected).is_some())?;
    Some(instead(v).and_then(|c| match c {
        Change::CostInstead {
            cost,
            spells,
            once: false,
            your_turn: false,
            first: false,
        } => Ok(Ability::Static(StaticAbility {
            scope: Scope::Players(PlayerSet::All),
            changes: vec![Change::CostInstead {
                cost,
                spells,
                once: false,
                your_turn: true,
                first: true,
            }],
            cond: None,
        })),
        _ => Err(shape("cost instead limit")),
    }))
}

/// "Cards in your hand have warp [cost]", "cards in your graveyard have sneak [cost]" (CR 702.185a, 702.190a, 113.10):
/// the cost is one that their owner may pay rather than the mana cost of the spells they cast from that zone, and a
/// spell cast for it is cast for that keyword's cost. `None` for any other static.
pub(super) fn keyword_in_zone(x: &Value, changes: &[Value]) -> Option<Result<Ability, Refusal>> {
    let ([change], affected) = (changes, x.get("affected")?) else {
        return None;
    };
    let ability = of(change, "GrantAbility")?;
    let (keyword, from) = match args(ability).get("mechanic").and_then(Value::str)? {
        "Warp" => (AltCost::Warp, Zone::Hand),
        "Sneak" => (AltCost::Sneak, Zone::Graveyard),
        _ => return None,
    };
    let set = of(affected.get("Objects")?, "Zone")?;
    let scope = set.get("scope")?.get("Players")?;
    let cards = set.get("filter")?;
    let zone = match from {
        Zone::Hand => "Hand",
        _ => "Graveyard",
    };
    let mine = scope.get("zone").and_then(Value::str) == Some(zone)
        && scope
            .get("players")
            .and_then(|p| of(p, "One"))
            .and_then(kind)
            == Some("AbilityController")
        && set.get("kind").and_then(Value::str) == Some("Card");
    mine.then(|| {
        let keys = crate::lower::statics::check_keys;
        keys(x, &["kind", "affected", "changes"])?;
        given_keyword(keyword, ability, (from, cards))
    })
}

/// [`keyword_in_zone`] of `keyword`, the ability `a`, over the cards in `from` that `cards` describes: its cost is what
/// it is where a card prints it.
fn given_keyword(
    keyword: AltCost,
    a: &Value,
    (from, cards): (Zone, &Value),
) -> Result<Ability, Refusal> {
    let printed =
        crate::lower::mech::kw2::dash::abilities(a).ok_or_else(|| shape("keyword cost"))??;
    let cost = printed.into_iter().find_map(|a| match a {
        Ability::Casting(c) => match *c {
            Casting::AlternativeCost(c) => Some(c),
            _ => None,
        },
        _ => None,
    });
    Ok(Ability::Static(StaticAbility {
        scope: Scope::Players(PlayerSet::One(gx_ir::filter::PlayerRef::You)),
        changes: vec![Change::CostInstead {
            cost: GivenCost::Keyword(keyword, cost.ok_or_else(|| shape("keyword cost"))?),
            // Wrong lowering (scenario mutant, CR 113.10): every card of the zone has it.
            spells: Box::new(own_from(
                from,
                match crate::toggle::on("granted-warp-of-any-card") {
                    true => Filter::Any,
                    false => filter(cards)?,
                },
            )),
            once: false,
            your_turn: false,
            first: false,
        }],
        cond: None,
    }))
}

/// The arguments of `v`, a term of kind `k`.
fn of<'a>(v: &'a Value, k: &str) -> Option<&'a Value> {
    (kind(v) == Some(k)).then(|| args(v))
}

/// Whether `affected` is the active player where that player has cast no spell this turn.
fn firsts(affected: &Value) -> Option<()> {
    let [active, none] = of(affected.get("Players")?, "Intersection")?.arr()? else {
        return None;
    };
    let one = |v: &Value, k: &str| of(v, "One").is_some_and(|p| kind(p) == Some(k));
    let test = of(none, "Matching")?;
    let c = of(of(test.get("condition")?, "Not")?, "Compare")?;
    let least = of(c.get("test")?, "Compare")?;
    let n = of(least.get("value")?, "Constant")?;
    let past = of(c.get("left")?, "EventHistory")?;
    let cast = past.get("event")?.get("Spell")?;
    let who = cast.get("players")?;
    (one(active, "Active")
        && least.get("comparison").and_then(Value::str) == Some("GreaterOrEqual")
        && n.int() == Some(1)
        && past.get("measure").and_then(Value::str) == Some("Occurrences")
        && past.get("window").and_then(Value::str) == Some("ThisTurn")
        && cast.get("event").and_then(Value::str) == Some("Cast")
        && cast.get("spells").and_then(kind) == Some("Any")
        && one(who, "Bound")
        && args(args(who)).int() == test.get("binding").and_then(Value::int))
    .then_some(())
}

/// The spells of `f` that their caster casts from their own hand (CR 601.2a, 402.1).
fn from_hand(f: Filter) -> Filter {
    own_from(Zone::Hand, f)
}

/// The spells of `f` that their caster casts from their own `zone` (CR 601.2a).
fn own_from(zone: Zone, f: Filter) -> Filter {
    let mut all = vec![
        Filter::CastFrom(zone),
        Filter::Owner(gx_ir::filter::Relation::You),
    ];
    if f != Filter::Any {
        all.push(f);
    }
    Filter::AllOf(all)
}

/// Whether `v` are the spells of the payer's hand and of the top of their library: what is cast from a library is
/// its top card (CR 401.5).
fn hand_or_top(v: &Value) -> bool {
    let union = (kind(v) == Some("InSet")).then(|| args(v)).map(|set| {
        let of = (kind(set) == Some("Union")).then(|| args(set).arr());
        of.flatten().unwrap_or(&[])
    });
    matches!(union, Some([hand, top]) if zone_cards(hand, "Hand") && top_card(top))
}

/// Whether the cost `c` is `{0}`.
fn is_zero(c: &Value) -> bool {
    let term = |t: &Value| {
        let a = args(t);
        let n = a.get("operands").and_then(Value::arr);
        let said = |k: &str| a.get(k).and_then(Value::str);
        (said("family"), said("form")) == (Some("ManaSymbol"), Some("ManaCostGeneric"))
            && matches!(n, Some([n]) if kind(n) == Some("Integer") && args(n).int() == Some(0))
    };
    kind(c) == Some("List") && matches!(args(c).arr(), Some([t]) if term(t))
}

/// Whether `n` is the mana value of the spell that a rule is about.
fn is_mana_value(n: &Value) -> bool {
    let of = args(n);
    let said = |k: &str, want: &str| of.get(k).and_then(Value::str) == Some(want);
    match kind(n) {
        Some("ObjectProperty") => {
            said("property", "ManaValue")
                && said("information", "CurrentOrLastKnown")
                && kind(of.get("object").unwrap_or(&Value::Null)) == Some("Scoped")
        }
        Some("Earlier") => {
            let what = of.get("measure").and_then(only);
            said("what", "It") && matches!(what, Some(("Of", p)) if p.str() == Some("ManaValue"))
        }
        _ => false,
    }
}

/// What the terms of the permission `p` say that a spell cast by it costs (CR 118.8, 118.9): `None` for its own cost
/// alone.
fn cast_cost(p: &Value) -> Result<Option<Change>, Refusal> {
    let cost = terms(p).and_then(|t| t.get("cost"));
    let Some(cost) = cost.filter(|c| !c.is_null() && c.str().is_none()) else {
        return Ok(None);
    };
    let (parts, added) = match only(cost) {
        Some(("Additional", c)) if kind(c) == Some("Cost") => (args(c), true),
        Some(("Alternate", c)) if kind(c) == Some("Cost") => (args(c), false),
        // CR 118.9b: the permission asks for a cost of that keyword.
        Some(("Using", k)) if k.str() == Some("Sneak") => {
            let cost = GivenCost::Using(AltCost::Sneak);
            return Ok(Some(Change::CastCost { cost, added: false }));
        }
        Some((name, _)) => return Err(format!("PlayCost::{name}")),
        None => return Err(shape("play permission terms")),
    };
    // CR 701.61a, 122.1: a spell can be cast by foraging besides, or by taking counters from among permanents, never
    // for one of them rather than its mana cost.
    let besides = |k: &str, x: &Value| {
        k == "Keyword" && x.get("action").and_then(Value::str) == Some("Forage")
            || k == "RemoveCounters"
    };
    let cost = match parts.get("parts").and_then(Value::arr) {
        Some([one]) if added && only(one).is_some_and(|(k, x)| besides(k, x)) => {
            GivenCost::Parts(Box::new(gx_ir::cost::Cost {
                parts: vec![crate::lower::ability::cost_part(one)?],
            }))
        }
        _ => given_parts(parts)?,
    };
    Ok(Some(Change::CastCost { cost, added }))
}

/// The cost that the permission `p` over cards in exile has its spells cast for rather than their mana cost (CR 118.9):
/// life equal to their mana value alone. The listing has one entry for that cost, so two permissions for one card never
/// name two costs of which it would show the first; another cost needs an entry of its own.
pub(super) fn cost_instead(p: &Value) -> Option<GivenCost> {
    match cast_cost(p) {
        Ok(Some(Change::CastCost { cost, added })) if !added => {
            Some(cost).filter(|c| *c == GivenCost::LifeOfManaValue)
        }
        _ => None,
    }
}

/// Whether the permission `p` over cards in exile has its spells cast for a cost beside their own (CR 118.8).
fn cost_added(p: &Value) -> bool {
    matches!(cast_cost(p), Ok(Some(Change::CastCost { added: true, .. })))
}

/// The cost `v` that is paid rather than a mana cost: nothing, the parts that a card's own alternative
/// cost may have, or life equal to the spell's mana value.
pub(in crate::lower) fn given_cost(v: &Value) -> Result<GivenCost, Refusal> {
    if v.str() == Some("Free") {
        return Ok(GivenCost::Parts(Box::default()));
    }
    let cost = match only(v) {
        Some(("Alternate", c)) if is_zero(c) => return Ok(GivenCost::Parts(Box::default())),
        Some(("Alternate", c)) if kind(c) == Some("Cost") => args(c),
        _ => return Err(shape("cost instead")),
    };
    given_parts(cost)
}

/// The parts `cost` of a cost that is given to a spell.
fn given_parts(cost: &Value) -> Result<GivenCost, Refusal> {
    if let Some([part]) = cost.get("parts").and_then(Value::arr) {
        let mana = |m: &Value| {
            let syms = m.get("mana").and_then(Value::arr);
            matches!(syms, Some([x]) if x.str() == Some("X"))
                && m.get("x").is_some_and(is_mana_value)
        };
        match only(part) {
            _ if part.str() == Some("LifeEqualToOwnManaValue") => {
                return Ok(GivenCost::LifeOfManaValue);
            }
            _ if part.str() == Some("EnergyEqualToOwnManaValue") => {
                return Ok(GivenCost::EnergyOfManaValue);
            }
            Some(("Life", n)) if is_mana_value(n) => return Ok(GivenCost::LifeOfManaValue),
            Some(("Life", n)) if kind(n) == Some("ObjectProperty") => {
                return Err(shape("cost instead"));
            }
            Some(("ManaWithX", m)) if mana(m) => return Ok(GivenCost::ManaOfManaValue),
            _ => {}
        }
    }
    match crate::lower::casting::alternative(cost)? {
        Casting::AlternativeCost(c) => Ok(GivenCost::Parts(c)),
        _ => Err(shape("cost instead")),
    }
}

/// The changes that `rules`, the rules of one static this module owns, lower to: each permission in
/// its order, the look and the way mana is spent as a part of the one they belong to.
pub(super) fn changes<'a>(rules: impl Iterator<Item = &'a Value>) -> Result<Vec<Change>, Refusal> {
    let (mut perms, mut beside) = (Vec::new(), Beside::default());
    let mut out = Vec::new();
    for (k, v) in rules.filter_map(payload) {
        match k {
            "PlayPermission" => perms.push(v),
            "SpecialAction" => out.extend(once(v)?),
            "SpellCost" => out.push(instead(v)?),
            "Visibility" => {
                let more = look(v)?;
                if more.is_none() && core::mem::replace(&mut beside.look, true) {
                    return Err(shape("library visibility"));
                }
                out.extend(more);
            }
            _ if beside.spend.is_none() => beside.spend = Some(v),
            _ => return Err(shape("play permission")),
        }
    }
    // One for a cost is no part of the rule that lets a player look.
    let own = |t: &Value| {
        t.get("cost")
            .is_none_or(|c| c.is_null() || c.str().is_some())
    };
    let on_top = |p: &&&Value| {
        origin(p) == Some("Library") && terms(p).is_none_or(|t| null(t.get("limit")) && own(t))
    };
    let casts = |p: &&&Value| p.get("action").and_then(Value::str) != Some("PlayLand");
    let looks = perms.iter().find(on_top).map(|p| core::ptr::from_ref(*p));
    let pays = perms
        .iter()
        .filter(on_top)
        .find(casts)
        .map(|p| core::ptr::from_ref(*p));
    if beside.spend.is_some() && pays.is_none() {
        return Err(shape("spend mana as"));
    }
    // CR 401.5: a look at the top card alone, with no permission to join.
    if beside.look && looks.is_none() {
        let (hand, alone) = (false, true);
        out.push(Change::PlayRevealed { hand, alone });
    }
    for p in perms {
        let at = Some(core::ptr::from_ref(p));
        out.extend(permission(
            p,
            Beside {
                look: beside.look && at == looks,
                spend: beside.spend.filter(|_| at == pays),
            },
        )?);
    }
    Ok(out)
}
