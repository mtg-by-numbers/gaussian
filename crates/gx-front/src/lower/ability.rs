//! `gx-front::lower::ability`: oracle-grammar abilities, costs, targets
//! and effect instructions, lowered to `gx-ir::ability`, `::cost` and
//! `::effect`.
//!
//! A presentation wrapper (an ability word or a reminder, CR 207.2c) is
//! lowered through: it carries no rules meaning. A body lowers when every
//! instruction is one effect of [`effect`]'s list; conditionals, choices and
//! loops are other families and refuse by their kind.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::{filter, number, obj_ref, player_set, set, zone};
use super::{Refusal, args, empty, is_false, kind, null, shape};
use crate::json::Value;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::effect::{
    Body, Chooser, Destination, Effect, Players, Recipient, Target, TargetChooser, TargetKind,
};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::keyword::Keyword;

mod again;
pub(super) mod costs;
pub(super) mod event;
pub(in crate::lower) mod nest;
mod once;
mod parts;
// `judge` asks it where a count of "any number" lowers (CR 702.122a).
pub(crate) mod tapcost;
pub(crate) mod unions;
pub(in crate::lower) use unions::{
    acts, batch, expand_recipients, one_of_yours, recipients_objects_list,
};
pub(in crate::lower) mod ward;

pub use costs::{cost, mana, mana_cost};
pub(in crate::lower) use costs::{cost_part, count_one, is_reveal_hand_action, reveal};
pub use event::trigger_event;
pub use parts::effects_of;

fn null_v() -> &'static Value {
    &Value::Null
}

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(null_v())
}
/// Lowers an `Object` target kind of two distinct zones (CR 113.1, 115.1).
fn either_zone_target(a: &Value, b: &Value, filter: Filter) -> Result<Target, Refusal> {
    use gx_ir::filter::Zone;
    let (a, b) = (zone(a.str())?, zone(b.str())?);
    if a == b {
        return Err(shape("target zones"));
    }
    // Wrong lowering (scenario mutant, CR 115.1): only permanents, or the first zone.
    let kind = if crate::toggle::on("spell-or-permanent-as-permanent") {
        let kept = if a == Zone::Battlefield || b == Zone::Battlefield {
            Zone::Battlefield
        } else {
            a
        };
        TargetKind::Object(kept)
    } else {
        TargetKind::Either(a, b)
    };
    Ok(Target {
        kind,
        filter,
        players: Players::All,
    })
}

/// Lowers an `Object` target kind (single zone, or two zones; CR 113.1, 115.1).
pub(super) fn object_target(tk: &Value, f: Filter) -> Result<Target, Refusal> {
    use gx_ir::filter::Zone;
    if let Some(specs) = tk.get("Union").and_then(Value::arr) {
        return super::lanes::m1p_implied::target(specs);
    }
    let obj = tk
        .get("Object")
        .ok_or_else(|| format!("TargetKind::{}", tk.str().unwrap_or("?")))?;
    let mut f = super::filter::only(f);
    let zones = field(obj, "zones").arr().unwrap_or(&[]);
    if let [a, b] = zones
        && field(obj, "kind").str() == Some("Any")
    {
        return either_zone_target(a, b, f);
    }
    let [z] = zones else {
        return Err(shape("target zones"));
    };
    let z = zone(z.str())?;
    match field(obj, "kind").str() {
        Some("Permanent") if z == Zone::Battlefield => {}
        Some("Card") if z != Zone::Battlefield => {}
        Some("Ability") if z == Zone::Stack => f = super::filter::ability(f),
        Some("Any") if z == Zone::Stack => {}
        Some("Spell") if z == Zone::Stack => {
            f = if f == Filter::Any {
                Filter::Spell
            } else {
                Filter::AllOf(vec![Filter::Spell, f])
            };
        }
        other => return Err(format!("ObjectKind::{}", other.unwrap_or("?"))),
    }
    Ok(Target {
        kind: TargetKind::Object(z),
        filter: f,
        players: Players::All,
    })
}

/// One `TargetSpec` at announcement position `at`; `chosen`: the caller lowers who chooses it
/// ([`chooser`]).
fn target(t: &Value, at: usize, chosen: bool) -> Result<Target, Refusal> {
    if t.get("slot").and_then(Value::int) != Some(at as i64) {
        return Err(shape("target slot order"));
    }
    let one = count_one(field(t, "count")).map_err(|_| shape("target count"))?;
    let free = empty(t.get("constraints")) || chosen && at_random(t);
    if one != 1 || !free || !null(t.get("distribute")) {
        return Err(shape("target count"));
    }
    if !chosen && !null(t.get("chooser")) {
        return Err(shape("target chooser"));
    }
    let f = filter(field(t, "filter"))?;
    let tk = field(t, "kind");
    // CR 115.1: a player of some quality ("target player who ...", "another target player").
    if tk.str() == Some("Player") && f == Filter::Any && !null(t.get("players")) {
        let (players, filter) = super::players::quality::target(field(t, "players"))?;
        return Ok(Target {
            kind: TargetKind::Player,
            filter,
            players,
        });
    }
    // The players a target may name: any player, or an opponent of the
    // controller ("target opponent", CR 102.2, 115.1c); any other set refuses.
    let players = match t.get("players") {
        None => Some(Players::All),
        Some(p) if p.is_null() || kind(p) == Some("All") => Some(Players::All),
        Some(p)
            if matches!(kind(p), Some("OpponentsOf" | "OthersThan"))
                && kind(args(p)) == Some("AbilityController") =>
        {
            Some(Players::Opponents)
        }
        Some(_) => None,
    };
    let tkind = match tk.str() {
        Some("Player") => {
            if players.is_none() || f != Filter::Any {
                return Err(shape("player target"));
            }
            TargetKind::Player
        }
        Some("DamageRecipient") => {
            if players.is_none() {
                return Err(shape("player target"));
            }
            TargetKind::Any
        }
        _ => return object_target(tk, f),
    };
    // An object target names no player: its `players` stays at `All`.
    let players = match tkind {
        TargetKind::Object(_) => Players::All,
        _ => players.unwrap_or_default(),
    };
    Ok(Target {
        kind: tkind,
        filter: f,
        players,
    })
}

/// "Chosen at random", of a target that is otherwise free (CR 601.2c, 603.3d).
fn at_random(t: &Value) -> bool {
    let only = t.get("constraints").and_then(Value::arr);
    matches!(only, Some([c]) if c.str() == Some("AtRandom")) && null(t.get("chooser"))
}

/// Who chooses which targets of the spell or ability with announcement `a` in place of its
/// controller (CR 601.2c, 603.3d); `None` for none. Two such players refuse.
fn chooser(a: Option<&Value>) -> Result<Option<TargetChooser>, Refusal> {
    let mut out: Option<TargetChooser> = None;
    for (i, t) in a
        .and_then(|a| a.get("targets")?.arr())
        .unwrap_or(&[])
        .iter()
        .enumerate()
    {
        let who = match t.get("chooser").filter(|c| !c.is_null()) {
            Some(c) if super::filter::an_opponent(c) => Chooser::AnOpponent,
            Some(c) => Chooser::Player(super::filter::player_ref(c)?),
            None if at_random(t) => Chooser::AtRandom,
            None => continue,
        };
        let places = out.map_or(0, |o| o.places) | 1u8.checked_shl(i as u32).unwrap_or(0);
        if i >= 8 || out.is_some_and(|o| o.who != who) {
            return Err(shape("target chooser"));
        }
        out = Some(TargetChooser { who, places });
    }
    Ok(out)
}

/// The targets of announcement `a` and who chooses them ([`chooser`]).
fn chosen(a: Option<&Value>) -> Result<(Vec<Target>, Option<TargetChooser>), Refusal> {
    let who = chooser(a)?;
    Ok((announced(a, true)?, who))
}

/// A spell ability with no modes (CR 608.2c), "each other" of what it created read as such.
fn spell(x: &Value) -> Result<Ability, Refusal> {
    let Some(said) = super::other_made::spell(x) else {
        return Ok(Ability::Spell(chosen_body(x)?));
    };
    // The copy has no such words left.
    let copy = said?;
    let since = crate::fields::mark();
    let a = spell(&copy)?;
    crate::fields::read_rewritten(since, x, &copy);
    Ok(a)
}

/// The body of the spell or activated ability `x` with no mode (CR 601.2c).
fn chosen_body(x: &Value) -> Result<Body, Refusal> {
    let (targets, chooser) = chosen(x.get("announcement"))?;
    let b = body(x.get("body"), targets)?;
    Ok(Body { chooser, ..b })
}

/// An `Announcement`: its targets (modes are another family).
pub fn announcement(a: Option<&Value>) -> Result<Vec<Target>, Refusal> {
    announced(a, false)
}

/// [`announcement`]; `chosen`: the caller lowers who chooses the targets ([`chooser`]).
fn announced(a: Option<&Value>, chosen: bool) -> Result<Vec<Target>, Refusal> {
    let a = a.unwrap_or(null_v());
    if !null(a.get("modes")) {
        return Err("ModeSelection".into());
    }
    field(a, "targets")
        .arr()
        .unwrap_or(&[])
        .iter()
        .enumerate()
        .map(|(i, t)| target(t, i, chosen))
        .collect()
}

fn recipients_objects(r: &Value) -> Result<ObjSet, Refusal> {
    match kind(r) {
        Some("Objects") => set(args(r)),
        Some("Targets") => args(r)
            .int()
            .and_then(|s| u8::try_from(s).ok())
            .map(|s| ObjSet::One(ObjRef::Target(s)))
            .ok_or_else(|| shape("recipients")),
        Some("Target") => {
            super::filter::target_index(args(r)).map(|i| ObjSet::One(ObjRef::Target(i)))
        }
        _ => Err(format!("Recipients::{}", kind(r).unwrap_or("?"))),
    }
}

fn recipient(r: &Value) -> Result<Recipient, Refusal> {
    match kind(r) {
        Some("Targets") => args(r)
            .int()
            .and_then(|s| u8::try_from(s).ok())
            .map(Recipient::Target)
            .ok_or_else(|| shape("recipients")),
        Some("Target") => super::filter::target_index(args(r)).map(Recipient::Target),
        Some("Objects") => set(args(r)).map(Recipient::Objects),
        Some("Players") => player_set(args(r)).map(Recipient::Players),
        // CR 120.3, 506.3, 508.1b: "the player or planeswalker it's attacking".
        Some("AttackedBy") => match super::filter::obj_ref(args(r))? {
            o @ (ObjRef::Source | ObjRef::EventSubject) => Ok(Recipient::AttackedBy(o)),
            _ => Err(shape("attacked by")),
        },
        _ => Err(format!("Recipients::{}", kind(r).unwrap_or("?"))),
    }
}

pub(crate) fn destination(d: &Value) -> Result<Destination, Refusal> {
    let Some([(k, a)]) = d.obj() else {
        return Err(format!("MovementDestination::{}", d.str().unwrap_or("?")));
    };
    let plain = |a: &Value| {
        let arr = a.get("arrival").unwrap_or(a);
        empty(arr.get("counters")) && empty(arr.get("states"))
    };
    let dest = match k.as_str() {
        "OwnersHand" => Destination::Hand,
        "OwnersGraveyard" => Destination::Graveyard,
        "CommandZone" => Destination::CommandZone,
        "Exile" if field(a, "visibility").str() == Some("FaceUp") => Destination::Exile,
        // CR 406.3: a player looks at such a card only where something lets them.
        "Exile" if field(a, "visibility").str() == Some("FaceDown") => Destination::ExileFaceDown,
        "Library" if placed(a).is_some() => placed(a).unwrap_or(Destination::LibraryTop),
        "Library" => match (field(a, "position").str(), field(a, "order").str()) {
            (Some("Top"), None)
                if kind(field(field(a, "order"), "By")) == Some("AbilityController") =>
            {
                Destination::LibraryTopYourOrder
            }
            (Some("Top"), Some("DestinationDefault")) => Destination::LibraryTop,
            (Some("Bottom"), Some("DestinationDefault")) => Destination::LibraryBottom,
            // CR 401.4: "in a random order", in both of the data's forms.
            (Some("BottomRandom"), Some("DestinationDefault"))
            | (Some("Bottom"), Some("Random")) => Destination::LibraryBottomRandom,
            (Some("Shuffled"), Some("DestinationDefault")) => Destination::LibraryShuffled,
            _ => return Err(shape("library position")),
        },
        other => return Err(format!("MovementDestination::{other}")),
    };
    if dest == Destination::ExileFaceDown && shuffled_pile(a) {
        return Ok(Destination::ExilePileShuffled);
    }
    if !plain(a) {
        return Err(shape("arrival"));
    }
    Ok(dest)
}

/// "In a face-down pile, shuffle that pile": the exile `a` of cards that nobody may look at or tell apart
/// (CR 406.3, 701.24a).
fn shuffled_pile(a: &Value) -> bool {
    let arrival = field(a, "arrival");
    let whole = |s: &Value| {
        s.get("ExilePile")
            .is_some_and(|p| matches!(p.get("shuffled"), Some(Value::Bool(true))))
    };
    empty(arrival.get("counters"))
        && matches!(arrival.get("states").and_then(Value::arr), Some([s]) if whole(s))
}

/// The place in the library that the destination `a` names by a rule and not by a word, in the default
/// order: top or bottom as its owner or the ability's controller chooses (CR 401.4, 608.2d), or `n`th from the top
/// for a constant `n` from 2 to 128 (CR 401.7).
fn placed(a: &Value) -> Option<Destination> {
    let at = field(a, "position");
    if field(a, "order").str() != Some("DestinationDefault") {
        return None;
    }
    if let Some(c) = at.get("TopOrBottom").map(|p| field(p, "chooser")) {
        let you = field(c, "Players");
        let yours = kind(you) == Some("One") && kind(args(you)) == Some("AbilityController");
        return match c.str() {
            Some("Owners") => Some(Destination::LibraryTopOrBottom),
            None if yours => Some(Destination::LibraryTopOrBottomYours),
            _ => None,
        };
    }
    let n = at.get("FromTop").filter(|n| kind(n) == Some("Constant"))?;
    let n = args(n).int().and_then(|n| u8::try_from(n).ok());
    n.filter(|n| (2..=128).contains(n))
        .map(Destination::LibraryFromTop)
}

/// "Into its owner's library just beneath the top X cards" (CR 401.7): the number is bound first, for what
/// moves may count for it (CR 608.2h), then the move reads it. `None`: the move `op` names no such place.
fn beneath(op: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    let a = args(op);
    let lib = a.get("destination")?.get("Library")?;
    let n = field(lib, "position")
        .get("FromTop")
        .filter(|n| kind(n) == Some("Add"))?;
    let above = match args(n).arr()? {
        [x, one] if kind(one) == Some("Constant") && args(one).int() == Some(1) => x,
        _ => return None,
    };
    let arr = field(lib, "arrival");
    let plain = field(lib, "order").str() == Some("DestinationDefault")
        && [arr.get("counters"), arr.get("states"), a.get("qualifiers")]
            .into_iter()
            .all(empty);
    if kind(op) != Some("Move") || !plain {
        return None;
    }
    let bound = gx_ir::effect::BENEATH;
    Some(number(above).and_then(|n| {
        let to = Destination::LibraryBeneath(bound);
        Ok(vec![
            Effect::BindValue(bound, n),
            Effect::Move(set(field(a, "objects"))?, to),
        ])
    }))
}

/// One `Operation`, possibly expanded into multiple sequential effects
/// (`Keyword`) or a simultaneous union batch (`Recipients::Union`, `ObjectSet::Union`; CR 608.2f).
pub fn effects(op: &Value) -> Result<Vec<Effect>, Refusal> {
    super::keyword_act::operation(op).unwrap_or_else(|| unions::expand(op))
}

/// The arguments of one `DealDamage` (CR 120.1).
fn deal_damage(a: &Value) -> Result<Effect, Refusal> {
    if !empty(a.get("additional")) {
        return Err(shape("damage parts"));
    }
    let source = obj_ref(field(a, "source"))?;
    // CR 615.12: wraps the damage (parts: `parts::deal_damage_parts`); no excess form.
    let unpreventable = is_false(a.get("preventable"));
    let to = recipient(field(a, "recipients"))?;
    let amount = number(field(a, "amount"))?;
    if !null(a.get("rider")) {
        return match unpreventable {
            true => Err(shape("unpreventable excess damage")),
            false => excess_rider(a, source, to, amount),
        };
    }
    let unprev = |e| match unpreventable {
        true => Effect::Unpreventable(Box::new(e)),
        false => e,
    };
    Ok(match source {
        ObjRef::Source => unprev(Effect::Damage { to, amount }),
        // CR 120.2, 120.3: the object itself deals the damage.
        source @ (ObjRef::Target(_)
        | ObjRef::EventSubject
        | ObjRef::AttachedToSourceLki
        | ObjRef::GrantingObject
        | ObjRef::Picked(_)
        | ObjRef::Bound(_)) => unprev(Effect::DamageFrom { source, to, amount }),
        // Neither is an object a damage instruction can name.
        _ => return Err(shape("damage source")),
    })
}

/// One `Operation`.
pub fn effect(op: &Value) -> Result<Effect, Refusal> {
    let a = args(op);
    // The library family lowers the ops it takes (`super::library::takes`);
    // `None` keeps today's arm and today's refusal.
    // The pay and discard families ask the same way.
    if let Some(r) = kind(op).and_then(|k| {
        super::library::effect(k, a)
            .or_else(|| super::pay::effect(k, a))
            .or_else(|| super::discard::effect(k, a))
            .or_else(|| super::result_set::effect(k, a))
            .or_else(|| super::counter::effect(k, a))
            .or_else(|| super::sticker::effect(k, a))
            .or_else(|| super::sacrifice::effect(k, a))
            .or_else(|| super::untap_next::effect(k, a))
            .or_else(|| super::attach::effect(k, a))
            .or_else(|| super::players::secret::effect(k, a))
            .or_else(|| super::choose_value::effect(k, a))
            .or_else(|| super::each_object::effect(k, a))
            .or_else(|| super::replace_made::effect(k, a))
            .or_else(|| super::player_rule::turn::effect(k, a))
            .or_else(|| super::player_rule::top::effect(k, a))
            .or_else(|| super::lanes::effect(k, a))
    }) {
        return r;
    }
    let n = |k: &str| number(field(a, k));
    let players = || player_set(field(a, "players"));
    Ok(match kind(op) {
        Some("DealDamage") => deal_damage(a)?,
        Some("Destroy") => destroy(a)?(set(field(a, "objects"))?),
        // CR 701.19a: "regenerate" makes a regeneration shield for the turn.
        Some("CreateRegenerationShields") => Effect::Regenerate(set(field(a, "objects"))?),
        Some("RemoveMarkedDamage") => Effect::RemoveDamage(set(field(a, "objects"))?),
        Some("SetTapped") => {
            let s = set(field(a, "objects"))?;
            match a.get("tapped") {
                Some(Value::Bool(true)) => Effect::Tap(s),
                Some(Value::Bool(false)) => Effect::Untap(s),
                _ => return Err(shape("tapped")),
            }
        }
        Some("Move") if empty(a.get("qualifiers")) => move_to(a)?,
        Some("Meld") => super::meld::meld(a)?,
        Some("PutCounters") => {
            let [p] = field(a, "placements").arr().unwrap_or(&[]) else {
                return Err(shape("placements"));
            };
            let [one] = <[Effect; 1]>::try_from(super::counter::placed(p)?)
                .map_err(|_| "Recipients::Union".to_owned())?;
            one
        }
        Some("Draw") => Effect::Draw(players()?, n("amount")?),
        Some("DrawUpTo") => draw_up_to(players()?, n("amount")?)?,
        Some("GainLife") => Effect::GainLife(players()?, n("amount")?),
        Some("LoseLife") => Effect::LoseLife(players()?, n("amount")?),
        Some("SetLifeTotal") => Effect::SetLife(players()?, n("amount")?),
        Some("ReduceSpeed") => {
            let who = super::filter::player_ref(field(a, "player"))?;
            Effect::ReduceSpeed(who, n("amount")?, n("floor")?)
        }
        Some("Mill") => Effect::Mill(players()?, n("amount")?),
        Some("AddMana") => super::mana::add_mana(a)?,
        Some("CreateTokens") => super::tokens::effect(a)?,
        Some("Keyword") => super::tokens::keyword_action(a)?,
        Some("Manifest") => super::keyword_act::manifest(a)?,
        Some("CreateContinuousEffect") => super::effects::effect(a)?,
        Some("CreateTriggerRule") => super::again::effect(a)?,
        Some("Repeat") => super::effects::repeated(a)?,
        Some("RepeatProcess") => again::effect(a)?,
        Some("ChangeSpell") => super::effects::spell_effect(a)?,
        Some("PlayCards") => super::play::effect(a)?,
        Some("GameEffect") => super::replace_made::game_effect(a)?,
        Some("ChooseAction") => super::flow::choose_action(a)?,
        Some("EffectOn") => super::effect_on::effect(a)?,
        other => return Err(format!("Operation::{}", other.unwrap_or("?"))),
    })
}

/// CR 608.2c, 400.7, 614.6: a move of the event's whole group names no zone the cards are
/// moved from. "Exile them from your graveyard" comes to the front like "exile them", and a
/// card a replacement sent elsewhere would be moved from there, so it refuses by name.
fn move_to(a: &Value) -> Result<Effect, Refusal> {
    let objects = field(a, "objects");
    if kind(objects) == Some("EventGroup") {
        return Err(shape("move the event's cards from an unnamed zone"));
    }
    Ok(Effect::Move(
        set(objects)?,
        destination(field(a, "destination"))?,
    ))
}

/// CR 121.2: "draw up to N" is one player's choice of how many; a set of
/// players refuses.
fn draw_up_to(p: PlayerSet, n: gx_ir::value::Value) -> Result<Effect, Refusal> {
    match p {
        PlayerSet::One(player) => Ok(Effect::DrawUpTo { player, n }),
        _ => Err(shape("players")),
    }
}

/// CR 120.4a: a `DealDamage` whose `ExcessTo` rider sends the part above
/// lethal damage to the damaged creature's controller. The recipient must be
/// one target object and the rider's `ControllerOf` must name that same
/// target; any other rider shape is refused.
fn excess_rider(
    a: &Value,
    source: ObjRef,
    to: Recipient,
    amount: gx_ir::value::Value,
) -> Result<Effect, Refusal> {
    let Some(excess) = a.get("rider").and_then(|r| r.get("ExcessTo")) else {
        return Err("DamageRider::ExcessTo".into());
    };
    if kind(excess) != Some("ControllerOf") {
        return Err(format!("DamageRider::{}", kind(excess).unwrap_or("?")));
    }
    let Ok(rider) = obj_ref(args(excess)) else {
        return Err("DamageRider::ExcessTo".into());
    };
    let (Recipient::Objects(ObjSet::One(ObjRef::Target(j))), ObjRef::Target(k)) = (&to, rider)
    else {
        return Err("DamageRider::ExcessTo".into());
    };
    if *j != k {
        return Err("DamageRider::ExcessTo".into());
    }
    Ok(Effect::DamageExcess {
        source,
        to: ObjRef::Target(*j),
        amount,
    })
}

/// The first lane that lowers a pair (or triple) of instructions at `i`, a flip
/// and the "if you win" after it included (`super::lanes::coin_flip`).
pub(crate) fn lane_pair(ins: &[Value], i: usize) -> Option<(usize, Result<Effect, Refusal>)> {
    super::lanes::m1_t15::pair(ins, i)
        .or_else(|| super::lanes::choose_act::pair(ins, i))
        .or_else(|| super::chosen::split(ins, i))
        .or_else(|| super::replace_made::pair(ins, i))
        .or_else(|| super::lanes::coin_flip::pair(ins, i))
        .or_else(|| super::lanes::meld_chain::triple(ins, i))
        .or_else(|| super::picks::pair(ins, i))
        .or_else(|| super::lanes::each_pick::pair(ins, i))
        .or_else(|| super::pick_together::run(ins, i))
}

/// Lowers a slice of `Instruction` values (shared by [`body`] and
/// `flow::effects`), matching whole look-take, reveal-until and post-search
/// reveal chains (`super::library::look`) before single-instruction arms.
pub(crate) fn instructions(ins: &[Value]) -> Result<Vec<Effect>, Refusal> {
    instructions_at(ins, 0)
}

/// [`instructions`] whose first emitted effect lands at index `offset` of the
/// enclosing flat body (CR 608.2c; used by tail-lowering lanes like `pick_set`).
pub(crate) fn instructions_at(ins: &[Value], offset: usize) -> Result<Vec<Effect>, Refusal> {
    let _scope = super::library::SearchScope::enter();
    let enclosing = nest::enclosing();
    let mut out = Vec::with_capacity(ins.len());
    let mut searched = Vec::new();
    let mut i = 0;
    while i < ins.len() {
        if let Some((used, res)) = super::enter::when::chosen(ins, i) {
            out.extend(res?);
            i += used;
            continue;
        }
        if let Some((used, res)) = super::library::look::lower_at(ins, i, &searched) {
            out.push(res?);
            i += used;
            continue;
        }
        // A player chosen, and the instructions that name them (`super::players::chosen`).
        if let Some(res) = super::players::chosen::rest(ins, i, offset + out.len()) {
            out.extend(res?);
            break;
        }
        // A choice of one permanent and its move (`super::lanes::m1_t15`),
        // of a colour and what it names (`super::chosen`), of a
        // damage source and its next-occurrence prevention
        // (`super::replace_made::pair`), or of a revealed hand and its
        // chosen discard (`super::lanes::hand_discard`).
        if let Some((used, res)) = lane_pair(ins, i) {
            out.push(res?);
            i += used;
            continue;
        }
        // An optional cast with a step per outcome (`super::lanes::pay_by_cast`).
        if let Some((used, res)) = super::lanes::pay_by_cast::pair(ins, i) {
            out.extend(res?);
            i += used;
            continue;
        }
        // "You may [do something]; if you do, ..." where the thing done is an
        // action of the controller (`super::lanes::pay_by_doing`).
        if let Some((used, res)) = super::lanes::pay_by_doing::pair(ins, i) {
            out.extend(res?);
            i += used;
            continue;
        }
        // A card chosen among those a destroy put into graveyards, put onto the
        // battlefield changed (`super::lanes::arrive_changes`); a noted set and
        // the uses that read it again (`super::lanes::note_objects`).
        if let Some((used, res)) = lane_run(ins, i, offset + out.len()) {
            out.extend(res?);
            i += used;
            continue;
        }
        let inst = &ins[i];
        super::library::look::note_search(inst, &mut searched);
        super::library::note_live(inst);
        out.extend(one_at(ins, i, offset + out.len(), enclosing)?);
        i += 1;
    }
    Ok(out)
}

/// The effects of `ins[i]` read alone, the first at index `at` of the enclosing flat body.
fn one_at(
    ins: &[Value],
    i: usize,
    at: usize,
    enclosing: Option<usize>,
) -> Result<Vec<Effect>, Refusal> {
    let still = nest::if_still_there(&ins[i]);
    let inst = still.as_ref().unwrap_or(&ins[i]);
    if kind(inst) != Some("Effect") {
        if let Some(r) = super::players::found_first(inst) {
            return r;
        }
        // A conditional or a choice (CR 608.2c, 608.2d): the flow
        // family, else today's refusal by the instruction's kind.
        return match nest::nested(inst, at, enclosing) {
            // CR 608.2d: nobody is asked whether to do what does nothing.
            Some(Ok(Effect::May(steps) | Effect::MayBy(_, steps)))
                if steps.is_empty() && !crate::toggle::on("choice-of-nothing-asked") =>
            {
                Ok(Vec::new())
            }
            Some(r) => super::result_set::kept::wrap(args(inst), super::players::flipped_first(r?)),
            None => Err(format!("Instruction::{}", kind(inst).unwrap_or("?"))),
        };
    }
    let a = args(inst);
    let op = field(a, "operation");
    if ins[..i].iter().any(|b| may_have_put(b, op, false)) {
        return Err(shape("move after a choice to put"));
    }
    Ok(match kind(op) {
        Some("BindValue") => vec![super::arith::bind_value(a)?],
        Some("FightEach") => vec![super::tokens::fight_each(
            args(op),
            i.checked_sub(1).map(|j| &ins[j]),
        )?],
        _ => super::result_set::kept::wrap(a, nest::effects_at(op, at, enclosing)?)?,
    })
}

/// Whether `v` lets a player put the one object that `op` moves onto the battlefield (CR 608.2c, 608.2d). No
/// text takes it away again whatever they chose: the data left out its "if you don't". `may`: under the choice.
fn may_have_put(v: &Value, op: &Value, may: bool) -> bool {
    let objects = |op| field(args(op), "objects");
    if kind(op) != Some("Move") || kind(objects(op)) != Some("One") {
        return false;
    }
    let may = may || kind(v) == Some("Optional");
    let put = field(args(v), "operation");
    let there = field(args(put), "destination").get("Battlefield").is_some();
    if may && there && kind(put) == Some("Move") && objects(put) == objects(op) {
        return true;
    }
    match v {
        Value::Arr(xs) => xs.iter().any(|x| may_have_put(x, op, may)),
        Value::Obj(kv) => kv.iter().any(|(_, x)| may_have_put(x, op, may)),
        _ => false,
    }
}

/// The first lane that takes the instructions from `ins[i]`: a hand discard, a
/// card put onto the battlefield changed, a noted set.
fn lane_run(ins: &[Value], i: usize, base: usize) -> Option<(usize, Result<Vec<Effect>, Refusal>)> {
    super::lanes::hand_discard::triple(ins, i, base)
        .or_else(|| super::dice::run(ins, i))
        .or_else(|| super::sticker::run(ins, i))
        .or_else(|| super::lanes::coin_flip::run(ins, i))
        .or_else(|| super::lanes::picked_discard::run(ins, i))
        .or_else(|| super::lanes::arrive_changes::run(ins, i))
        .or_else(|| super::lanes::arrive_changes::run_moved(ins, i, base))
        .or_else(|| super::lanes::note_objects::run(ins, i))
        .or_else(|| super::lanes::pick_set::run(ins, i, base))
        .or_else(|| super::library::until::exile(ins, i, base))
        .or_else(|| super::result_set::kept::run(ins, i, base))
}

/// A `Program` of effect instructions.
pub fn body(b: Option<&Value>, targets: Vec<Target>) -> Result<Body, Refusal> {
    let ins = b
        .and_then(|b| b.get("instructions"))
        .and_then(Value::arr)
        .unwrap_or(&[]);
    if ins.is_empty() {
        return Err(shape("empty body"));
    }
    // CR 608.2c: the compiler tests what was made last, so the first instruction makes it, and no other.
    let id = args(&ins[0]).get("result").and_then(Value::int);
    let any = |is: &dyn Fn(&Value) -> bool| ins[1..].iter().any(|x| super::any_node(x, is));
    let other = any(&|v| kind(v) == Some("Created") && args(v).int() != id);
    let alone = super::holds(&ins[0], "CreateTokens") && !any(&|v| kind(v) == Some("CreateTokens"));
    if any(&|v| super::filter::created_where(v).is_some()) && (other || !alone) {
        return Err(shape("created by another instruction"));
    }
    let counted = super::library::zones::body(ins, targets.len());
    let whole = counted.or_else(|| super::players::took::body(ins));
    let mut effects = match whole.or_else(|| super::choose_value::kept(ins)) {
        Some(r) => r?,
        None => {
            use super::result_set::kept::{results, unnamed};
            match crate::fields::attempt(|| Some(instructions(ins)).filter(|r| !unnamed(r))) {
                Some(r) => r?,
                None => results(ins, targets.len()).unwrap_or_else(|| instructions(ins))?,
            }
        }
    };
    super::pay::that_player(&mut effects);
    super::flow::limit_of_added(&mut effects)?;
    Ok(Body {
        targets,
        effects,
        ..Default::default()
    })
}

/// The event `ev` without its test of the zone the spell was cast from, and
/// the leading effect: `lead`, or that test, made as the spell is cast (CR
/// 601.2a, 603.2), or both, of which the test of the event is not made again (CR 603.4).
fn cast_lead(
    ev: &Value,
    lead: Option<Effect>,
) -> Result<(std::borrow::Cow<'_, Value>, Option<Effect>), Refusal> {
    use std::borrow::Cow;
    let Some(r) = super::flow::cast_zone_of_event(ev) else {
        return Ok((Cow::Borrowed(ev), lead));
    };
    let (inner, test) = r?;
    let lead = match (lead, test) {
        // Wrong lowering (scenario mutant): the "if" alone is asked.
        (Some(lead), Some(_)) if crate::toggle::on("cast-zone-lost-beside-an-if") => Some(lead),
        (Some(Effect::Intervening(own)), Some(Effect::Intervening(zone))) => {
            Some(Effect::Intervening(Cond::All(vec![zone, own])))
        }
        (Some(_), Some(_)) => return Err(shape("cast zone with an intervening if")),
        (lead, test) => lead.or(test),
    };
    Ok((Cow::Owned(inner), lead))
}

/// A triggered ability's arguments `x` with the event `ev` (its own
/// `event`, or one event of several for `super::anyof`), checked in today's
/// order: the intervening "if" (the flow family's leading effect, else
/// refused; CR 603.4), the limits, the event, then the targets and body
/// (CR 603.1).
pub fn triggered(x: &Value, ev: &Value) -> Result<Ability, Refusal> {
    // "This ability still resolves if its target becomes illegal" (CR 101.1 before 608.2b): the engine has no
    // such ability.
    if !null(x.get("resolution_exception")) {
        return Err(shape("resolves with illegal targets"));
    }
    if let Some(ev) = event::tested_object(ev) {
        return triggered(x, &ev);
    }
    if let Some(ev) = event::tapped_no_mana_back(x, ev) {
        return triggered(x, &ev);
    }
    if let Some(ev) = x
        .get("intervening_if")
        .and_then(|c| event::nth_cast_subject(ev, c))
    {
        return triggered(&super::anyof::with(x, "intervening_if", &Value::Null), &ev);
    }
    event::tapper_lowered(x, ev, |x| {
        super::dmgtrig::recipient_lowered(x, ev, triggered_as)
    })
}

/// Whether trigger `x` on `ev` puts a leading effect before its body (CR 603.2, 603.4);
/// any event form those steps would refuse (`Some(Err)`) also reports `true`.
pub(in crate::lower) fn trigger_has_lead(x: &Value, ev: &Value) -> bool {
    let mut hit = false;
    crate::fields::attempt(|| {
        hit = !null(x.get("intervening_if"))
            || ev.get("Filtered").is_some()
            || ev.get("Caused").is_some()
            || super::discard::caused(ev).is_some()
            || super::flow::player_batch(ev).is_some()
            || super::flow::group_attack(ev).is_some()
            || ev.get("ExploresCard").is_some()
            || ev.get("WhileActivating").is_some()
            || super::flow::has_cast_lead(ev)
            || super::dmgtrig::matching(ev).is_some()
            || super::atkdef::defender_cond(ev).is_some()
            || super::lossactive::first_loss(ev).is_some();
        None::<()>
    });
    hit
}

/// The public zone that the event's object moves to, and the card it became there.
fn public_move(event: &TriggerEvent) -> Option<(gx_ir::filter::Zone, ObjRef)> {
    match event {
        TriggerEvent::ZoneChange { to, objects, .. }
            if super::evsubj::is_self_source(objects) && is_public_zone(*to) =>
        {
            Some((*to, ObjRef::SourceCard))
        }
        TriggerEvent::ZoneChange {
            from: Some(gx_ir::filter::Zone::Battlefield),
            to,
            ..
        } if is_public_zone(*to) => Some((*to, ObjRef::EventDestination)),
        _ => None,
    }
}

/// [`triggered`] of `x` once a tapped-for-mana trigger's "its controller" is
/// read as the tapper.
fn triggered_as(x: &Value, orig_ev: &Value) -> Result<Ability, Refusal> {
    if let Some((x, limit)) = once::without_limit(x) {
        return triggered(&x, orig_ev).map(|a| once::limited(a, limit));
    }
    if let Some((x, ev)) = event::not_a_mana_ability(x, orig_ev)
        .or_else(|| super::dmgtrig::dealt_by(x, orig_ev))
        .or_else(|| super::dmgtrig::dealt_its_toughness(x, orig_ev))
    {
        return triggered(&x, &ev);
    }
    // An M1 lane's triggered ability (SEAM-M1), else today's order.
    if let Some(r) = super::lanes::triggered(x, orig_ev) {
        return r;
    }
    let lead = match x.get("intervening_if").filter(|c| !c.is_null()) {
        None => None,
        Some(c) => match super::evsubj::naming_attacker(orig_ev, || {
            super::dmgtrig::roll_condition(orig_ev, || super::flow::intervening(c))
        }) {
            Some(r) => Some(r?),
            None => return Err(shape("intervening if")),
        },
    };
    let l = field(x, "limits");
    if !null(l.get("per_turn")) || !null(l.get("total")) {
        return Err(shape("trigger limits"));
    }
    // A trigger event with a condition (CR 603.2): the flow family's
    // leading effect, tested only when the event occurs.
    let (ev, lead) = match super::flow::filtered(orig_ev) {
        None => (std::borrow::Cow::Borrowed(orig_ev), lead),
        Some(_) if lead.is_some() => return Err(shape("filtered event with an intervening if")),
        Some(r) => {
            let (inner, e) = r?;
            (inner, Some(e))
        }
    };
    let (ev, lead) = cast_lead(&ev, lead)?;
    let ev = &*ev;
    // CR 603.2: "deals damage to a player who ...", that player tested at the event.
    let matched = super::dmgtrig::matching(ev).transpose()?;
    let (ev, lead) = match matched {
        Some(_) if lead.is_some() => return Err(shape("filtered event with an intervening if")),
        Some((v, e)) => (std::borrow::Cow::Owned(v), Some(e)),
        None => (std::borrow::Cow::Borrowed(ev), lead),
    };
    let ev = &*ev;
    // CR 702.105a, 508.1, 508.3a: a source attack at a player matching life or
    // object count lowers to the source's attack plus a declaration-time test.
    let (event, lead) = match super::atkdef::defender_cond(ev) {
        Some(_) if lead.is_some() => return Err(shape("filtered event with an intervening if")),
        Some((e, c)) => (e, Some(Effect::Intervening(Cond::OnEvent(Box::new(c))))),
        None => super::lossactive::event(ev, lead)?,
    };
    // A trigger on the source's own move to a public zone holds that zone
    // while the announcement and the body lower, so "not the card this became"
    // there names the source's card (CR 400.2, 400.7e, 406.2, 603.6). Moves to
    // hidden zones (hand, library) cannot track the moved card. A trigger on another
    // permanent's move holds the zone the same way, for the card that one became.
    let event = super::lanes::m1p_combat::pair_subject(event, x.get("body"));
    super::evsubj::names_no_targeted_player(&event, x)?;
    let _moved_to = super::filter::self_moved_to(public_move(&event));
    let mut b = super::atkdef::in_opponents_turn(orig_ev, || triggered_body(x, ev, &event))?;
    own_card_is_no_other(&event, &mut b);
    debug_assert_eq!(lead.is_some(), trigger_has_lead(x, orig_ev));
    if let Some(e) = lead {
        b.effects.insert(0, e);
    }
    super::flow::check_event(&event, &b.effects)?;
    Ok(Ability::Triggered { event, body: b })
}

/// "Another creature card" as the target of a trigger on its source leaving the battlefield: the card the
/// source became is not another one (CR 400.7e), though it is a new object. The enters half of "enters or
/// leaves" is a trigger of its own, whose source is no card in that zone.
fn own_card_is_no_other(event: &TriggerEvent, b: &mut Body) {
    use gx_ir::filter::Zone::Battlefield;
    let left = match event {
        TriggerEvent::Leaves(o) | TriggerEvent::LeavesAlive(o) => o,
        TriggerEvent::ZoneChange {
            from: Some(Battlefield),
            objects,
            ..
        } => objects,
        _ => return,
    };
    // Wrong lowering (scenario mutant): the source's own card is offered.
    if !super::evsubj::is_self_source(left) || crate::toggle::on("own-card-is-another") {
        return;
    }
    let source = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    for t in &mut b.targets {
        if let (TargetKind::Object(z), Filter::AllOf(parts)) = (t.kind, &mut t.filter)
            && z != Battlefield
        {
            for p in parts.iter_mut().filter(|p| **p == source) {
                *p = Filter::Not(Box::new(Filter::SameObject(ObjRef::SourceCard)));
            }
        }
    }
}

/// The body of the trigger `x` on `event`, which the `EventSpec` `ev` lowered to.
/// Lowers a plain triggered ability's announcement and body (no modes, no intervening if,
/// no trigger limits, no resolution exception) for an attached reflexive trigger (CR 603.12).
pub(crate) fn plain_trigger_body(x: &Value) -> Result<Body, Refusal> {
    if !null(x.get("resolution_exception")) || !null(x.get("intervening_if")) {
        return Err(shape("attached trigger"));
    }
    let l = field(x, "limits");
    if !null(l.get("per_turn")) || !null(l.get("total")) {
        return Err(shape("trigger limits"));
    }
    let ann = x.get("announcement");
    if !null(field(x, "announcement").get("modes")) {
        return Err("ModeSelection".into());
    }
    let (targets, chooser) = chosen(ann)?;
    let b = body(x.get("body"), targets)?;
    Ok(Body { chooser, ..b })
}

fn triggered_body(x: &Value, ev: &Value, event: &TriggerEvent) -> Result<Body, Refusal> {
    // A target filter may read the event's amount ("that much") and name its player
    // (`ControllerOf(EventStackObject)`), as the body does (CR 603.2, 603.3d); a mode's
    // targets read no amount (`dmgtrig::outside`).
    super::evsubj::naming_attacker(ev, || {
        super::evsubj::body(event, || {
            let ann = x.get("announcement");
            let ann = super::dmgtrig::body(event, || chosen(ann));
            // CR 508.3a, 603.2c: a batched attack trigger reads "their controller"
            // as the attacking player (the active player); single-creature attack
            // triggers go through `evsubj` to resolve controller at resolution time.
            super::atkdef::body(event, || {
                super::dmgtrig::body(event, || {
                    if !null(field(x, "announcement").get("modes")) {
                        super::modal::trigger(x).unwrap_or_else(|| Err("ModeSelection".into()))
                    } else {
                        let (targets, chooser) = ann?;
                        let b = body(x.get("body"), targets)?;
                        Ok(Body { chooser, ..b })
                    }
                })
            })
        })
    })
}

/// Whether `z` is a public zone (CR 400.2): a zone-change trigger can track
/// the new object its source became only when it moved to a public zone
/// (CR 400.7e).
fn is_public_zone(z: gx_ir::filter::Zone) -> bool {
    use gx_ir::filter::Zone;
    match z {
        Zone::Battlefield | Zone::Graveyard | Zone::Stack | Zone::Exile | Zone::Command => true,
        Zone::Hand | Zone::Library => false,
    }
}

/// A keyword argument without its reminder-text wrapper (CR 702.1).
pub(crate) fn keyword_node(v: &Value) -> &Value {
    if kind(v) == Some("WithReminder") {
        field(args(v), "keyword")
    } else {
        v
    }
}

/// The readers of a whole ability: five rewrites, an M1 lane's ability (SEAM-M1), a named card in a
/// zone; `None` leaves it to the arms of [`ability`].
fn whole(a: &Value) -> Option<Result<Ability, Refusal>> {
    super::players::who::of_one_player(a)
        .or_else(|| super::players::vote::ability(a))
        .or_else(|| super::effect_on::ability(a))
        .or_else(|| super::arrived::ability(a))
        .or_else(|| super::player_rule::replacement(a))
        .or_else(|| super::history::another::ability(a))
        .or_else(|| super::lanes::exiled_tops::ability(a))
        .or_else(|| super::player_rule::named::ability(a))
        .or_else(|| super::player_rule::top::ability(a))
        .or_else(|| super::lanes::m1_l19::ability(a))
        .or_else(|| super::xrun::hook(a))
        .or_else(|| super::lanes::ability(a))
        .or_else(|| super::result_set::ability(a))
}

/// One `Ability`, through any presentation wrapper (CR 207.2c). What no reader takes is asked again of the
/// one of permissions, whose form no reader pairs with the exile before it.
pub fn ability(a: &Value) -> Result<Ability, Refusal> {
    read(a).or_else(|why| {
        let unpaired = || super::player_rule::named::unpaired(a).filter(Result::is_ok);
        crate::fields::attempt(unpaired).unwrap_or(Err(why))
    })
}

fn read(a: &Value) -> Result<Ability, Refusal> {
    if let Some(why) = super::lanes::blocking::refused(a) {
        return Err(why);
    }
    let read = super::play::of_copies(a)
        .or_else(|| super::keyword_act::assimilate::ability(a))
        .or_else(|| again::ability(a));
    if let Some(r) = read {
        return r;
    }
    let implied = super::lanes::m1p_implied::whole(a);
    let _payments = super::pay::number::enter(a);
    if let Some(r) = implied.or_else(|| whole(a)) {
        return r;
    }
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = field(args(a), "ability");
    }
    let x = args(a);
    match kind(a) {
        Some("Keyword") => {
            // Ward carries its cost (CR 702.21a): the ward module's.
            if let Some(w) = ward::ward(x) {
                return w.map(Ability::Keyword);
            }
            let n = kind(keyword_node(x)).unwrap_or("?");
            Keyword::of(n)
                .map(Ability::Keyword)
                .ok_or_else(|| format!("Keyword::{n}"))
        }
        // A modal spell (CR 700.2a): the modal family, else today's refusal.
        Some("Spell") if !null(field(x, "announcement").get("modes")) => {
            super::modal::spell(x).unwrap_or_else(|| Err("ModeSelection".into()))
        }
        Some("Spell") => spell(x),
        Some("Activated") => {
            // Crew is an activated ability like any other (CR 702.122a): its
            // cost prices it, and it may be activated any time its controller
            // has priority.
            let origin = field(x, "origin").str();
            if !matches!(origin, Some("Ordinary" | "Crew")) {
                return Err(format!("ActivationOrigin::{}", origin.unwrap_or("?")));
            }
            if origin == Some("Ordinary")
                && let Some(r) = super::cycling::yard_only(x, activated)
            {
                return r;
            }
            activated(x).map(|a| tapcost::crewed(a, origin == Some("Crew")))
        }
        Some("Triggered") => triggered(x, field(x, "event")),
        Some("Static") => super::statics::by_family(x),
        // "As long as" and "unless" on a static (CR 611.3a): one condition on
        // the one static its `then` carries (`lower::statics`).
        Some("Conditional") => super::statics::conditional(x),
        // How a permanent enters (CR 614.1c): the enter family, else
        // today's refusal.
        Some("Replacement") => super::enter::ability(x)
            .or_else(|| super::replace::ability(x))
            .unwrap_or_else(|| Err("Ability::Replacement".into())),
        Some("AsEvent") => super::enter::as_event(x),
        // Abilities of another zone and ways to cast: the cycling and
        // casting families, else today's refusal by the kind.
        Some("Scoped") => super::yard_cast::ability(x)
            .or_else(|| super::cycling::ability(x))
            .unwrap_or_else(|| Err("Ability::Scoped".into())),
        Some(k @ ("Casting" | "CostBranch")) => {
            super::casting::ability(x).unwrap_or_else(|| Err(format!("Ability::{k}")))
        }
        // CR 603.2d: an ability that makes another trigger an additional time.
        Some("TriggerRule") => super::again::ability(x),
        Some("DamageCantBePrevented") => super::replace::not_prevented(x),
        Some("Prototype") => super::proto::ability(x),
        Some("OpeningHand") => super::opening::ability(x),
        Some("Backup") => super::backup::ability(x),
        Some("Visit") => super::attraction::visit(x),
        // CR 702.172a, 702.183a: any number of the modes (at least one), or exactly one.
        Some(k @ ("Spree" | "Tiered")) => super::spree::ability(x, k == "Tiered"),
        other => Err(format!("Ability::{}", other.unwrap_or("?"))),
    }
}

/// An activated ability's cost, limits and body; a "could produce" mana body
/// gates it (CR 106.7, 602.5b).
/// CR 605.1a, 613.1b: "add {B}{B}{B}{B}; target opponent gains control of this". The control
/// change walks the source as a set, a part the mana potential does not fill, so an ability
/// that does both refuses by name.
fn mana_beside_control(body: &Body) -> Result<(), Refusal> {
    let has = |f: fn(&Effect) -> bool| body.effects.iter().any(f);
    if has(|e| matches!(e, Effect::AddMana(..)))
        && has(|e| matches!(e, Effect::GainControlThen(..)))
    {
        return Err(shape("control change beside added mana"));
    }
    Ok(())
}

fn activated(x: &Value) -> Result<Ability, Refusal> {
    let mut cost = cost(field(x, "cost"))?;
    let (mut limits, red) = super::activators::limits_for(x.get("limits"), Some(&mut cost))?;
    cost.parts.extend(red);
    let scope = super::mana::could_scope();
    let body = super::lanes::paid_cast::with_cost(field(x, "cost"), || {
        super::modal::trigger(x).unwrap_or_else(|| chosen_body(x))
    })?;
    if let Some(reads) = scope.take() {
        if limits.cond.is_some() {
            return Err(shape("mana could produce"));
        }
        if !crate::toggle::on("could-produce-gate-dropped") {
            limits.cond = Some(reads);
        }
    }
    mana_beside_control(&body)?;
    Ok(Ability::Activated { cost, limits, body })
}

/// The destroy effect `Destroy`'s `regeneration` asks for (CR 701.8): `true`
/// is a plain destroy, `false` ("It can't be regenerated") one no
/// regeneration shield replaces (CR 701.19c, #2146).
pub(super) fn destroy(a: &Value) -> Result<fn(ObjSet) -> Effect, Refusal> {
    if crate::toggle::on("destroy-drops-regeneration") {
        return Ok(Effect::Destroy);
    }
    match a.get("regeneration") {
        None | Some(Value::Bool(true)) => Ok(Effect::Destroy),
        Some(Value::Bool(false)) => Ok(Effect::DestroyNoRegen),
        Some(_) => Err(shape("destroy regeneration")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_ir::{filter::PlayerRef, value::Value as Num};

    #[test]
    fn cast_from_graveyard_trigger_shifts_earlier_result_index() {
        let raw = concat!(
            r#"{"kind":"Triggered","args":{"announcement":{"modes":null,"targets":[]},"#,
            r#""event":{"Spell":{"event":"Cast","players":{"kind":"One","args":{"kind":"AbilityController"}},"#,
            r#""spells":{"kind":"Cast","args":{"by":null,"from":{"Players":{"players":{"kind":"One","args":"#,
            r#"{"kind":"CasterOf","args":{"kind":"Candidate"}}},"zone":"Graveyard"}}}}}},"#,
            r#""intervening_if":null,"limits":{"per_turn":null,"total":null},"body":{"instructions":["#,
            r#"{"kind":"Effect","args":{"result":0,"operation":{"kind":"Sacrifice","args":{"choose":"#,
            r#"{"AsManyAsCan":{"kind":"Constant","args":1}},"objects":{"kind":"Zone","args":{"filter":"#,
            r#"{"kind":"CardType","args":"Creature"},"kind":"Permanent","scope":{"Shared":"Battlefield"}}},"#,
            r#""players":{"kind":"One","args":{"kind":"AbilityController"}}}}}},"#,
            r#"{"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"Draw","args":{"amount":"#,
            r#"{"kind":"CountObjects","args":{"kind":"Transition","args":{"phase":"Before","result":0}}},"#,
            r#""players":{"kind":"One","args":{"kind":"AbilityController"}}}}}}]}}}"#,
        );
        let v = crate::json::parse(raw.as_bytes()).expect("json parses");
        let Ability::Triggered { body, .. } = ability(&v).expect("trigger lowers") else {
            panic!("expected triggered ability");
        };
        let want = Effect::Draw(
            PlayerSet::One(PlayerRef::You),
            Num::Count(Box::new(ObjSet::Moved(1))),
        );
        assert!(matches!(body.effects[0], Effect::Intervening(_)));
        assert!(matches!(body.effects[1], Effect::Sacrifice { .. }));
        assert_eq!(body.effects[2], want);
    }
}
