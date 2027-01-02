//! `gx-front::lower::filter`: oracle-grammar object filters, object and
//! player references and sets, and numbers, lowered to `gx-ir::filter` and
//! `gx-ir::value`.
//!
//! Each function returns the IR or the refusal: the kind name of the first
//! node it has no lowering for (`ObjectFilter::Counters`), or a `shape:`
//! reason when every kind lowers but the arrangement does not.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::players::chosen::{is_kept, is_kept_object};
use super::{Refusal, args, field, kind, shape};
use crate::json::Value;
use core::cell::Cell;
use gx_ir::filter::{
    CardType, ChosenQuality, Colour, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation,
    StackAbility, Supertype, Zone,
};
use gx_ir::keyword::Keyword;
use gx_ir::value::{Cmp, Value as Num};

std::thread_local! {
    /// The zone a self zone-change trigger's source moved to, while that
    /// trigger's announcement and body are lowered (CR 400.7e, 603.6).
    static SELF_MOVED_TO: Cell<Option<(Zone, ObjRef)>> = const { Cell::new(None) };
}

/// Restores the previous [`SELF_MOVED_TO`] when dropped, so an early `?`
/// return cannot leave a zone set for the next trigger.
pub struct SelfMovedTo(Option<(Zone, ObjRef)>);

impl Drop for SelfMovedTo {
    fn drop(&mut self) {
        SELF_MOVED_TO.with(|c| c.set(self.0));
    }
}

/// Sets [`SELF_MOVED_TO`] for the rest of the caller's scope, returning it to
/// what it was after ([`SelfMovedTo`]).
pub fn self_moved_to(zone: Option<(Zone, ObjRef)>) -> SelfMovedTo {
    SelfMovedTo(SELF_MOVED_TO.with(|c| c.replace(zone)))
}

pub(super) fn refuse<T>(ty: &str, v: &Value) -> Result<T, Refusal> {
    Err(format!(
        "{ty}::{}",
        kind(v).or_else(|| v.str()).unwrap_or("?")
    ))
}

/// A card type name.
pub fn card_type(n: &str) -> Result<CardType, Refusal> {
    use CardType as T;
    Ok(match n {
        "Artifact" => T::Artifact,
        "Battle" => T::Battle,
        "Conspiracy" => T::Conspiracy,
        "Creature" => T::Creature,
        "Dungeon" => T::Dungeon,
        "Enchantment" => T::Enchantment,
        "Instant" => T::Instant,
        "Kindred" | "Tribal" => T::Kindred,
        "Land" => T::Land,
        "Phenomenon" => T::Phenomenon,
        "Plane" => T::Plane,
        "Planeswalker" if crate::toggle::on("permanent-card-planeswalker-as-sorcery") => T::Sorcery,
        "Planeswalker" => T::Planeswalker,
        "Scheme" => T::Scheme,
        "Sorcery" => T::Sorcery,
        "Vanguard" => T::Vanguard,
        _ => return Err(format!("CardType::{n}")),
    })
}

/// A supertype name.
pub fn supertype(n: &str) -> Result<Supertype, Refusal> {
    use Supertype as S;
    Ok(match n {
        "Basic" => S::Basic,
        "Legendary" => S::Legendary,
        "Ongoing" => S::Ongoing,
        "Snow" => S::Snow,
        "World" => S::World,
        _ => return Err(format!("Supertype::{n}")),
    })
}

mod aliases;
mod paid;
pub use aliases::{SUBTYPE_ALIASES, subtype};
pub(crate) use paid::cost_objects;

/// A colour name; colourless is not a colour (CR 105.1).
pub fn colour(n: &str) -> Option<Colour> {
    Some(match n {
        "White" => Colour::W,
        "Blue" => Colour::U,
        "Black" => Colour::B,
        "Red" => Colour::R,
        "Green" => Colour::G,
        _ => return None,
    })
}

/// A zone name.
pub fn zone(n: Option<&str>) -> Result<Zone, Refusal> {
    Ok(match n {
        Some("Battlefield") => Zone::Battlefield,
        Some("Graveyard") => Zone::Graveyard,
        Some("Hand") => Zone::Hand,
        Some("Library") => Zone::Library,
        Some("Exile") => Zone::Exile,
        Some("Stack") => Zone::Stack,
        Some("Command") => Zone::Command,
        other => return Err(format!("EventZone::{}", other.unwrap_or("?"))),
    })
}

/// An `Expr` that is a number the engine reads: a constant or X.
pub fn number(v: &Value) -> Result<Num, Refusal> {
    // An M1 lane's lowering (SEAM-M1), else today's arms.
    if let Some(r) = super::lanes::number(v).or_else(|| super::results::number(v)) {
        return r;
    }
    match kind(v) {
        Some("Constant") => args(v)
            .int()
            .and_then(|n| i32::try_from(n).ok())
            .map(Num::Fixed)
            .ok_or_else(|| shape("constant")),
        Some("AnnouncedX") => Ok(Num::X),
        // CR 107.3m: the X the source's spell was cast with (an enters trigger
        // or entry replacement reads it; `gx-compile` refuses it elsewhere).
        Some("CastX") if kind(args(v)) == Some("Source") => Ok(Num::X),
        Some("CountObjects") => count_objects(args(v)),
        Some("PaidCountersRemoved") => {
            super::lanes::paid_cast::counters_removed(args(v)).map_or_else(|| refuse("Expr", v), Ok)
        }
        // In a damage trigger's body only (the dmgtrig family).
        Some("EventAmount") => super::dmgtrig::amount().map_or_else(|| refuse("Expr", v), Ok),
        Some("EventActivationCountersRemoved") => {
            super::dmgtrig::loyalty_removed(args(v)).map_or_else(|| refuse("Expr", v), Ok)
        }
        // CR 603.7c: the number a delayed trigger keeps, marked by the `m1p_delayed` lane.
        Some(super::lanes::m1p_delayed::HELD_NUMBER) => {
            Ok(Num::Expr(Box::new(gx_ir::arith::Expr::EventAmount)))
        }
        // The arith family, else today's refusal by the `Expr::` kind.
        _ => super::arith::number(v).unwrap_or_else(|| refuse("Expr", v)),
    }
}

/// A `Comparison`.
pub fn comparison(v: &Value) -> Result<Cmp, Refusal> {
    Ok(match v.str() {
        Some("Equal") => Cmp::Eq,
        Some("NotEqual") => Cmp::Ne,
        Some("Less") => Cmp::Lt,
        Some("LessOrEqual") => Cmp::Le,
        Some("Greater") => Cmp::Gt,
        Some("GreaterOrEqual") => Cmp::Ge,
        _ => return refuse("Comparison", v),
    })
}

/// An `ObjectRef`.
pub fn obj_ref(v: &Value) -> Result<ObjRef, Refusal> {
    // An M1 lane's lowering (SEAM-M1), else today's arms.
    if let Some(r) = super::lanes::obj_ref(v) {
        return r;
    }
    match kind(v) {
        Some("Source") => Ok(ObjRef::Source),
        Some("Target") => target_index(args(v)).map(ObjRef::Target),
        // CR 113.7a: the source of the ability that is a target.
        Some("SourceOf") if kind(args(v)) == Some("Target") => {
            target_index(args(args(v))).map(ObjRef::SourceOf)
        }
        // CR 113.10, 201.5a: the object that gives the ability, never the one that has it.
        Some("GrantingObject") => Ok(ObjRef::GrantingObject),
        // CR 701.54e: "your Ring-bearer"; another player's is no text yet.
        Some("RingBearer") if kind(args(v)) == Some("AbilityController") => Ok(ObjRef::RingBearer),
        // CR 603.2, 608.2h: the spell or ability that a permanent or a player became the target of,
        // or the ability that was activated.
        Some("EventStackObject") if super::evsubj::in_target_body() => Ok(ObjRef::EventOther),
        Some("EventOther") if let Some(o) = super::evsubj::host() => Ok(o),
        Some("Damage") => {
            super::dmgtrig::dealer(args(v)).map_or_else(|| refuse("ObjectRef", v), Ok)
        }
        // CR 608.2c: the object the enclosing "for each object" is at.
        Some("Bound") => super::each_object::bound(v).map_or_else(|| refuse("ObjectRef", v), Ok),
        Some("AttachedTo" | "AttachedToCurrentOrLastKnown") => host_ref(v),
        Some("Earlier")
            if args(v).get("what").and_then(Value::str) == Some("Sacrificed")
                && super::null(args(v).get("by"))
                && super::lanes::paid_cast::has_additional() =>
        {
            Ok(ObjRef::Paid(0))
        }
        // CR 400.7j, 608.2c: the one object an earlier instruction moved.
        Some(super::result_set::kept::KEPT_ONE) => super::result_set::kept::object(v),
        // CR 603.10, 701.9a: "that card", where the discard put it.
        Some("Discarded") if super::evsubj::in_discard_body() => Ok(ObjRef::EventSubject),
        // CR 603.2, 608.2h: "that creature", the one object the trigger's event is about.
        Some("EventSubject") if super::evsubj::named() => Ok(ObjRef::EventSubject),
        Some("EventSubject") if super::evsubj::own_event() => Ok(ObjRef::Source),
        // CR 400.7j: the object an activated ability's cost moved (as paid, or
        // what the payment made of it).
        Some("Query") => query_ref(v),
        _ => refuse("ObjectRef", v),
    }
}

/// The object a `Query` names (CR 400.7j, 608.2h): the creature attached to the source, or the
/// cost part that paid part `k` of this activated ability.
fn query_ref(v: &Value) -> Result<ObjRef, Refusal> {
    if attached_creature_query(v) {
        return Ok(ObjRef::AttachedToSource);
    }
    paid_object(v, ("Before", "Inputs"))
        .or_else(|| paid_object(v, ("After", "Performed")))
        .map_or_else(|| refuse("ObjectRef", v), |k| Ok(ObjRef::Paid(k)))
}

/// The one creature attached to the source: `Query{index: 0, objects: Matching{objects:
/// One(AttachedTo(Source)), filter: CardType Creature}}` (CR 301.5, 303.4, 608.2h).
fn attached_creature_query(v: &Value) -> bool {
    let a = args(v);
    if a.get("index").and_then(Value::int) != Some(0) {
        return false;
    }
    let Some(o) = a.get("objects") else {
        return false;
    };
    let oa = args(o);
    let Some(one) = oa.get("objects") else {
        return false;
    };
    let f = oa.get("filter").unwrap_or(&Value::Null);
    kind(o) == Some("Matching")
        && kind(one) == Some("One")
        && kind(args(one)) == Some("AttachedTo")
        && kind(args(args(one))) == Some("Source")
        && kind(f) == Some("CardType")
        && args(f).str() == Some("Creature")
}

/// The object that `v` says another one is attached to (CR 301.5, 303.4).
fn host_ref(v: &Value) -> Result<ObjRef, Refusal> {
    let of = args(v);
    let other = || shape("attached to another object");
    match (kind(v), kind(of)) {
        (Some("AttachedTo"), Some("Source")) => Ok(ObjRef::AttachedToSource),
        (Some("AttachedTo"), Some("Bound")) => super::each_object::host(of).ok_or_else(other),
        // CR 608.2h: the host of a target (live, else last known), or of the source's host
        // ("the creature enchanted Equipment is attached to").
        (Some("AttachedTo"), Some("Target")) => target_index(args(of)).map(ObjRef::HostOfTarget),
        (Some("AttachedTo"), Some("AttachedToCurrentOrLastKnown"))
            if kind(args(of)) == Some("Source") =>
        {
            Ok(ObjRef::HostOfSourceHost)
        }
        // CR 608.2h, 303.4: the source's host now, or the one it last had
        // once the source left (an Aura sacrificed as the cost).
        (Some("AttachedToCurrentOrLastKnown"), Some("Source")) => Ok(ObjRef::AttachedToSourceLki),
        _ => Err(other()),
    }
}

/// The cost part index of the object that paid cost part `k` of this
/// activated ability (CR 400.7j), when `v` is exactly that query:
/// `Query{index: 0, objects: CostObjects{component: [k], payment: Activation,
/// phase, view}}`: `Before, Inputs` as it was paid, `After, Performed` what the
/// payment made of it. Any other `Query` or `CostObjects` form is `None`.
pub(crate) fn paid_object(v: &Value, (want_phase, want_view): (&str, &str)) -> Option<u8> {
    let a = args(v);
    if a.get("index").and_then(Value::int) != Some(0) {
        return None;
    }
    let (payment, k, phase, view) = paid::cost_objects(a.get("objects")?)?;
    (super::lanes::paid_cast::is_payment(payment) && phase == want_phase && view == want_view)
        .then_some(k)
}

/// A `SameObject` object filter: an `ObjectRef`, or the card a trigger's source
/// became in the zone it moved to (CR 400.7: "not the card this became in the
/// graveyard", 400.7e, 603.6), or the card the object of its event became there.
/// Those only lower inside a trigger on that zone change, [`SELF_MOVED_TO`];
/// anywhere else the query keeps [`obj_ref`]'s refusal. "The creature [this] is paired with" (CR
/// 702.95b) is a test, not an object held; what anything else is paired with refuses.
fn same_object(v: &Value) -> Result<Filter, Refusal> {
    if kind(v) == Some("PairedWith") && kind(args(v)) == Some("Source") {
        return Ok(Filter::Paired { with_source: true });
    }
    match (source_card_zone(v), SELF_MOVED_TO.with(Cell::get)) {
        (Some(z), Some((to, card))) if z == to => Ok(Filter::SameObject(card)),
        _ => Ok(Filter::SameObject(obj_ref(v)?)),
    }
}

/// The filter `f` of cards in zone `z`: in a trigger on its source's own move there, "another" is no
/// test of the object that moved but of the card it became (CR 400.7e).
fn another(z: Zone, f: Filter) -> Filter {
    let moved = SELF_MOVED_TO.with(Cell::get) == Some((z, ObjRef::SourceCard));
    // Wrong lowering (scenario mutant): the source's own card is offered.
    if !moved || z == Zone::Battlefield || crate::toggle::on("own-card-is-another") {
        return f;
    }
    let not = |o| Filter::Not(Box::new(Filter::SameObject(o)));
    match f {
        f if f == not(ObjRef::Source) => not(ObjRef::SourceCard),
        Filter::AllOf(fs) => Filter::AllOf(fs.into_iter().map(|f| another(z, f)).collect()),
        f => f,
    }
}

/// The zone of the one object the triggering event's subject became here,
/// when `v` is exactly that query: `Query{index: 0, objects: InZone{objects:
/// One(EventDestination), zone: Z}}`. Anything else is `None`.
fn source_card_zone(v: &Value) -> Option<Zone> {
    if kind(v) != Some("Query") {
        return None;
    }
    let a = args(v);
    if a.get("index").and_then(Value::int) != Some(0) {
        return None;
    }
    let set = a.get("objects")?;
    if kind(set) != Some("InZone") {
        return None;
    }
    let sa = args(set);
    let one = sa.get("objects")?;
    if kind(one) != Some("One") || kind(args(one)) != Some("EventDestination") {
        return None;
    }
    zone(sa.get("zone").and_then(Value::str)).ok()
}

/// The set of the one object `o`: that of the event, a block pair's other creature (CR 509.3d) or
/// the card discarded, is the one-member group its trigger carries.
pub(super) fn one(o: ObjRef) -> ObjSet {
    match o {
        ObjRef::EventSubject => ObjSet::EventGroup,
        o => ObjSet::One(o),
    }
}

/// The register of `Target { slot, index }`: the slot's target, index 0
/// (the lowering keeps one target per slot, slot = announcement order).
pub fn target_index(a: &Value) -> Result<u8, Refusal> {
    let slot = a.get("slot").and_then(Value::int);
    let index = a.get("index").and_then(Value::int);
    match (slot, index) {
        (Some(s), Some(0)) => u8::try_from(s).map_err(|_| shape("target slot")),
        _ => Err(shape("target index")),
    }
}

/// A `PlayerRef`.
pub fn player_ref(v: &Value) -> Result<PlayerRef, Refusal> {
    match kind(v) {
        Some("AbilityController") => Ok(PlayerRef::You),
        // CR 607.2d: a player chosen inside a resolution was named by `players::chosen` before.
        Some("Chosen") if super::statics::is_inert(args(v)) => Ok(PlayerRef::Chosen),
        // CR 603.7c: the player a delayed trigger keeps, marked by the
        // `m1p_delayed` lane (never in parsed card data).
        Some(super::lanes::m1p_delayed::HELD_PLAYER) => Ok(PlayerRef::Held),
        Some("Target") => target_index(args(v)).map(PlayerRef::Target),
        Some("ControllerOf") => controller_of(args(v)),
        // CR 608.2c, 608.2h: "that opponent", who controlled the target before this spell took
        // it: the compile holds the controller a target has before the body changes it.
        Some("AsOf")
            if args(v).get("moment").and_then(Value::str) == Some("ThisSpellCast")
                && args(v).get("player").and_then(kind) == Some("ControllerOf") =>
        {
            match args(v).get("player").map(player_ref) {
                Some(Ok(p @ PlayerRef::ControllerOf(ObjRef::Target(_)))) => Ok(p),
                _ => refuse("PlayerRef", v),
            }
        }
        Some("OwnerOf") => obj_ref(args(v)).map(PlayerRef::OwnerOf),
        // The gifted seat (CR 702.174a); the toggle gives the gift to the caster.
        Some("GiftedPlayer") if crate::toggle::on("gift-to-caster") => Ok(PlayerRef::You),
        Some("GiftedPlayer") => Ok(PlayerRef::GiftedPlayer),
        // CR 102.1: choosing one player from a singleton player set is that player.
        Some("OneOf") if kind(args(v)) == Some("One") => player_ref(args(args(v))),
        // A bound or affected player: the players family, else today's refusal.
        _ => super::players::player(v).unwrap_or_else(|| refuse("PlayerRef", v)),
    }
}

fn controller_of(a: &Value) -> Result<PlayerRef, Refusal> {
    match kind(a) {
        // CR 508.3a, 603.2c: on a batched attack-defender trigger, the
        // attacking creatures' shared controller is the active player.
        Some("EventSubject") if super::atkdef::reads_event_subject() => Ok(PlayerRef::ActivePlayer),
        // CR 603.10a: in a zone-change trigger the controller the object had
        // at the event, which the pending trigger carries.
        // Wrong lowering (scenario mutant): the watcher's own controller.
        Some("EventSubject") if super::evsubj::in_zone_change_body() => {
            Ok(if crate::toggle::on("event-subject-controller-is-you") {
                PlayerRef::You
            } else {
                PlayerRef::EventSubject
            })
        }
        // CR 603.2, 608.2h: on a single-object trigger (including
        // `AttacksDefender`), read the object's current controller if still
        // live, else its last-known controller.
        // Wrong lowering (scenario mutant): read the active player at
        // trigger time instead of the attacking creature's resolution-time
        // controller.
        Some("EventSubject") if super::evsubj::in_obj_body() => {
            Ok(if crate::toggle::on("attack-controller-is-active") {
                PlayerRef::ActivePlayer
            } else {
                PlayerRef::ControllerOf(ObjRef::EventSubject)
            })
        }
        // CR 603.2, 608.2h: in a becomes-a-target trigger the controller of
        // the targeting spell or ability, the event's player, which the
        // pending trigger carries.
        Some("EventStackObject") if super::evsubj::in_target_body() => Ok(PlayerRef::EventSubject),
        _ => obj_ref(a).map(PlayerRef::ControllerOf),
    }
}

/// Flattens a `PlayerSet` (including nested `Union`) into `out`, collapsing
/// duplicates and full-table unions (`All`, or `One(You)` + `Opponents(You)`).
pub fn player_set_list(v: &Value, out: &mut Vec<PlayerSet>) -> Result<(), Refusal> {
    fn collect(v: &Value, out: &mut Vec<PlayerSet>) -> Result<(), Refusal> {
        if kind(v) == Some("Union") {
            let xs = args(v).arr().unwrap_or(&[]);
            if xs.is_empty() {
                return Err(shape("player set union"));
            }
            for x in xs {
                collect(x, out)?;
            }
            return Ok(());
        }
        let s = player_set(v)?;
        if !out.contains(&s) {
            out.push(s);
        }
        Ok(())
    }
    let start = out.len();
    collect(v, out)?;
    let slice = &out[start..];
    let has_all = slice.contains(&PlayerSet::All)
        || (slice.contains(&PlayerSet::One(PlayerRef::You))
            && slice.contains(&PlayerSet::Opponents(PlayerRef::You)));
    if has_all {
        out.truncate(start);
        out.push(PlayerSet::All);
    }
    Ok(())
}

/// The words for the one player whose `zone` the plain card set `v` is (any card, no other filter): a
/// player the text names, or a choice of one of a set.
pub(super) fn zone_owner<'v>(v: &'v Value, zone: &str) -> Option<&'v Value> {
    let a = (kind(v) == Some("Zone")).then(|| args(v))?;
    if !matches!(field(a, "kind").str(), Some("Card" | "Any"))
        || kind(field(a, "filter")) != Some("Any")
    {
        return None;
    }
    let p = field(a, "scope")
        .get("Players")
        .filter(|p| field(p, "zone").str() == Some(zone))?;
    let one = field(p, "players");
    (kind(one) == Some("One")).then(|| args(one))
}

/// A `PlayerSet`.
pub fn player_set(v: &Value) -> Result<PlayerSet, Refusal> {
    match kind(v) {
        Some("One") => player_ref(args(v)).map(PlayerSet::One),
        Some("All") => Ok(PlayerSet::All),
        // CR 102.3: in a free-for-all game every player other than a player is an opponent.
        Some("OpponentsOf") | Some("OthersThan") => player_ref(args(v)).map(PlayerSet::Opponents),
        Some("Targets") => args(v)
            .int()
            .and_then(|s| u8::try_from(s).ok())
            .map(|s| PlayerSet::One(PlayerRef::Target(s)))
            .ok_or_else(|| shape("player targets")),
        Some("Intersection") => opponents_except(args(v)),
        // CR 102.3: in a free-for-all game a player's team is that player.
        Some("Matching") if your_team(v) => Ok(PlayerSet::One(PlayerRef::You)),
        Some("Matching") if is_kept(v) => Ok(PlayerSet::One(PlayerRef::Chosen)),
        Some("Union") => {
            let mut sets = Vec::new();
            player_set_list(v, &mut sets)?;
            match sets.as_slice() {
                [one] => Ok(*one),
                _ => Err(shape("player set union")),
            }
        }
        _ => refuse("PlayerSet", v),
    }
}

/// Whether `v` is "your team": the players on one team with the ability's controller.
/// Read for free-for-all games only, where each player is a team of one, so the callers take it as
/// the controller alone. Team games are deferred (D23); landing them needs a set that reads the
/// seat's `team` field here (CR 102.3, 808).
pub(super) fn your_team(v: &Value) -> bool {
    let (m, c) = (args(v), args(v).get("condition").unwrap_or(&Value::Null));
    let candidate = |p: &Value| {
        kind(p) == Some("Bound")
            && args(p).int().is_some()
            && args(p).int() == m.get("binding").and_then(Value::int)
    };
    kind(v) == Some("Matching")
        && kind(c) == Some("SameTeam")
        && args(c).get("player").is_some_and(candidate)
        && args(c).get("other").and_then(kind) == Some("AbilityController")
}

/// "Each opponent other than <player>" (CR 102.3, 603.2): the intersection
/// of `OthersThan(X)` and `OpponentsOf(AbilityController)`, in either order.
/// Any other intersection refuses `shape:player set Intersection`.
fn opponents_except(members: &Value) -> Result<PlayerSet, Refusal> {
    let you = |p: &Value| kind(p) == Some("AbilityController");
    let [a, b] = members.arr().unwrap_or(&[]) else {
        return Err(shape("player set Intersection"));
    };
    let (other, mine) = match (kind(a), kind(b)) {
        (Some("OthersThan"), Some("OpponentsOf")) => (a, b),
        (Some("OpponentsOf"), Some("OthersThan")) => (b, a),
        _ => return Err(shape("player set Intersection")),
    };
    if !you(args(mine)) {
        return Err(shape("player set Intersection"));
    }
    match player_ref(args(other))? {
        PlayerRef::You => Ok(PlayerSet::Opponents(PlayerRef::You)),
        x => Ok(PlayerSet::OpponentsExcept(x)),
    }
}

/// Whether the player `p` is the source's defending player (CR 506.2, 508.5).
fn is_source_defender(p: &Value) -> bool {
    kind(p) == Some("DefendingPlayerOf") && kind(args(p)) == Some("Source")
}

/// The relation to the ability's controller of the one player `p` whose permanents are asked about
/// (CR 109.5, 608.2c, 506.2, 603.2): the player of a loop, the source's defending player, or the
/// player the event names.
pub fn relation_of_player(p: &Value) -> Option<Relation> {
    if is_source_defender(p) {
        return Some(Relation::DefendingPlayerOfSource);
    }
    relation_of(PlayerSet::One(player_ref(p).ok()?))
}

/// A `PlayerSet` in `ControlledBy`, including `DefendingPlayerOf(Source)`
/// (CR 506.2) which `players::player` only lowers inside attack triggers.
fn controlled_player_set(v: &Value) -> Result<PlayerSet, Refusal> {
    if kind(v) == Some("One") && is_source_defender(args(v)) {
        return Ok(PlayerSet::One(PlayerRef::DefendingPlayerOf(ObjRef::Source)));
    }
    // "That player controls" of these two attack triggers: the event's seat is the defender's,
    // and an Aura that left names nobody (CR 508.3a-b, 508.3e, 608.2h). Not settled, so refused.
    if kind(v) == Some("One")
        && kind(args(v)) == Some("EventSubject")
        && (super::evsubj::enchanted_attacked() || super::atkdef::reads_attacking_player())
    {
        return Err(shape("relation"));
    }
    player_set(v)
}

/// The relation of a `PlayerSet` to the ability's controller (CR 108.3, 109.5,
/// 115.1, 303.4, 506.2, 603.2, 608.2c): the one player-set-to-relation mapping.
pub(crate) fn relation_of(p: PlayerSet) -> Option<Relation> {
    Some(match p {
        PlayerSet::One(PlayerRef::You) => Relation::You,
        PlayerSet::Opponents(PlayerRef::You) => Relation::Opponent,
        PlayerSet::One(PlayerRef::Target(k)) => Relation::TargetPlayer(k),
        PlayerSet::One(PlayerRef::EventSubject) => Relation::EventSubject,
        PlayerSet::One(PlayerRef::DefendingPlayerOf(ObjRef::Source)) => {
            Relation::DefendingPlayerOfSource
        }
        PlayerSet::One(PlayerRef::EnchantedBy(ObjRef::Source)) => Relation::EnchantedPlayer,
        PlayerSet::One(PlayerRef::Chosen) => Relation::ChosenPlayer,
        PlayerSet::One(PlayerRef::Bound(k)) => Relation::Bound(k),
        PlayerSet::One(PlayerRef::ControllerOf(o)) => Relation::ControllerOf(o),
        PlayerSet::One(PlayerRef::DefendingPlayerOf(o)) => Relation::DefendingPlayerOf(o),
        _ => return None,
    })
}

fn prop(v: &Value) -> Result<Prop, Refusal> {
    Ok(match v.str() {
        Some("Power") => Prop::Power,
        Some("Toughness") => Prop::Toughness,
        Some("ManaValue") => Prop::ManaValue,
        _ => return refuse("Property", v),
    })
}

/// A `ColorCount` test as the colour-count atoms the filter has (CR 105.2a,
/// 105.2b, 105.2c): none is colourless, one is monocoloured (neither
/// multicoloured nor colourless), two or more is multicoloured, and one or
/// more is not colourless. Five is every colour (CR 105.1). Any other count
/// names no atom and refuses, "not all five" among them: it has a clause for each colour.
fn colour_count(c: Cmp, n: Num) -> Result<Filter, Refusal> {
    const COLOURS: [Colour; 5] = [Colour::W, Colour::U, Colour::B, Colour::R, Colour::G];
    let is = |want: i32| matches!(n, Num::Fixed(k) if k == want);
    Ok(match c {
        Cmp::Eq if is(0) => Filter::Colourless,
        Cmp::Eq if is(1) => Filter::AllOf(vec![
            Filter::Not(Box::new(Filter::Multicoloured)),
            Filter::Not(Box::new(Filter::Colourless)),
        ]),
        Cmp::Gt if is(1) => Filter::Multicoloured,
        Cmp::Ge if is(2) => Filter::Multicoloured,
        Cmp::Ge if is(1) => Filter::Not(Box::new(Filter::Colourless)),
        Cmp::Eq | Cmp::Ge if is(5) => {
            Filter::AllOf(COLOURS.into_iter().map(Filter::Colour).collect())
        }
        _ => return Err(shape("color count")),
    })
}

fn all(v: &Value) -> Result<Vec<Filter>, Refusal> {
    v.arr().unwrap_or(&[]).iter().map(filter).collect()
}

/// A `ZoneScope`: the zone and whose.
pub fn scope(v: &Value) -> Result<(Zone, Option<PlayerSet>), Refusal> {
    if let Some(z) = v.get("Shared") {
        return Ok((zone(z.str())?, None));
    }
    if let Some(p) = v.get("Players") {
        let z = zone(p.get("zone").and_then(Value::str))?;
        let who = player_set(p.get("players").unwrap_or(&Value::Null))?;
        return Ok((z, Some(who)));
    }
    Err("ZoneScope::?".into())
}

/// Whether `f` asks that the object is not on the battlefield.
pub(super) fn off_field(f: &Filter) -> bool {
    match f {
        Filter::AllOf(all) => all.iter().any(off_field),
        Filter::Not(z) => **z == Filter::Zone(Zone::Battlefield),
        _ => false,
    }
}

/// The filter that matches nothing (`Not(Any)`).
fn nothing() -> Filter {
    Filter::Not(Box::new(Filter::Any))
}

/// "With power greater than its base power" (CR 208.4b): the power of the object asked against that
/// object's own base power, both as it is or was last (CR 608.2h).
fn power_vs_base(p: &Value, test: &Value) -> Option<Result<Filter, Refusal>> {
    let v = test.get("value")?;
    let a = args(v);
    let own = kind(v) == Some("ObjectProperty")
        && a.get("property").and_then(Value::str) == Some("BasePower")
        && a.get("object").and_then(kind) == Some("Candidate")
        && a.get("information").and_then(Value::str) == Some("CurrentOrLastKnown");
    (own && p.str() == Some("Power")).then(|| {
        let c = comparison(test.get("comparison").unwrap_or(&Value::Null))?;
        Ok(Filter::BaseSize(Prop::Power, c, None))
    })
}

/// The filter of a `Property` test: a characteristic against a number (CR 105.2a: a colour count is
/// one of the colour atoms, not a number this filter compares).
fn property(a: &Value) -> Result<Filter, Refusal> {
    let p = a.get("property").unwrap_or(&Value::Null);
    let t = a.get("test").unwrap_or(&Value::Null);
    // "With mana value 2 or 3": one of the tests holds.
    if kind(t) == Some("AnyOf") {
        let mut each = args(t).arr().unwrap_or(&[]);
        if crate::toggle::on("takes-the-first-number-alone") {
            each = each.get(..1).unwrap_or(each);
        }
        let each: Result<Vec<Filter>, Refusal> = each.iter().map(|t| tested(p, t)).collect();
        return each.map(Filter::AnyOf);
    }
    tested(p, t)
}

/// The filter of one comparison `t` of the characteristic `p` ([`property`]).
fn tested(p: &Value, t: &Value) -> Result<Filter, Refusal> {
    if kind(t) != Some("Compare") {
        return refuse("NumberTest", t);
    }
    let ta = args(t);
    if let Some(f) = power_vs_base(p, ta) {
        return f;
    }
    let word = ta.get("comparison").and_then(Value::str);
    let same = word == Some("SameParity");
    // CR 607.2d: odd or even as the source's controller chose, or the other of the two.
    if p.str() == Some("ManaValue") && ta.get("value").and_then(kind) == Some("ChosenParity") {
        let chosen = Filter::ChosenQuality(ChosenQuality::Parity);
        return match word {
            Some("SameParity") => Ok(chosen),
            Some("DifferentParity") => Ok(Filter::Not(Box::new(chosen))),
            _ => refuse("Comparison", t),
        };
    }
    let n = number(ta.get("value").unwrap_or(&Value::Null))?;
    // CR 107.1: as odd or as even as that number.
    if same {
        return match (p.str(), n) {
            (Some("Power" | "Toughness" | "ManaValue"), Num::Fixed(n)) => {
                Ok(Filter::Parity(prop(p)?, n & 1 == 1))
            }
            _ => refuse("Comparison", t),
        };
    }
    let c = comparison(ta.get("comparison").unwrap_or(&Value::Null))?;
    // CR 208.4b: a base size is compared with a printed number.
    let base = |size| match n {
        Num::Fixed(n) => Ok(Filter::BaseSize(size, c, Some(n))),
        _ => refuse("Property", p),
    };
    match p.str() {
        Some("ColorCount") => colour_count(c, n),
        Some("BasePower") => base(Prop::Power),
        Some("BaseToughness") => base(Prop::Toughness),
        // CR 208.1: the sum of the two sizes, compared with a fixed number.
        Some("TotalPowerAndToughness") => match n {
            Num::Fixed(n) => Ok(Filter::TotalSize(c, n)),
            _ => refuse("Property", p),
        },
        _ => Ok(Filter::Compare(prop(p)?, c, n)),
    }
}

/// Whether the player `v` is "an opponent": one of the opponents of the ability's controller.
pub(crate) fn an_opponent(v: &Value) -> bool {
    kind(v) == Some("OneOf")
        && kind(args(v)) == Some("OpponentsOf")
        && kind(args(args(v))) == Some("AbilityController")
}

/// "Controlled by" (CR 109.4).
fn controlled_by(a: &Value) -> Result<Filter, Refusal> {
    if let Some(r) = super::players::dealt::controlled_by(a) {
        return r;
    }
    if let Some(r) = super::players::quality::controlled_by(a) {
        return r;
    }
    // CR 601.2c: "they control", of the opponent who chooses the target.
    if kind(a) == Some("One") && an_opponent(args(a)) {
        return Ok(Filter::AllOf(vec![
            Filter::Controller(Relation::Opponent),
            Filter::Controller(Relation::NamedOpponent),
        ]));
    }
    match relation_of(controlled_player_set(a)?) {
        Some(Relation::TargetPlayer(_) | Relation::DefendingPlayerOfSource)
            if kind(a) != Some("One") =>
        {
            Err(shape("relation"))
        }
        r => r.map(Filter::Controller).ok_or_else(|| shape("relation")),
    }
}

/// "Owned by" (CR 108.3).
pub(super) fn owned_by(a: &Value) -> Result<Filter, Refusal> {
    // CR 108.3, 608.2c: "owned by a player other than [the loop's player]".
    if kind(a) == Some("OthersThan") && kind(args(a)) == Some("Bound") {
        let b = super::players::binding(args(args(a)))?;
        return Ok(Filter::Not(Box::new(Filter::Owner(Relation::Bound(b)))));
    }
    Ok(match controlled_player_set(a)? {
        // CR 108.3, 111.2: every object has an owner.
        PlayerSet::All => Filter::Any,
        p => match relation_of(p) {
            Some(r @ (Relation::You | Relation::Opponent)) => Filter::Owner(r),
            // CR 108.3, 115.1: cards or permanents a chosen target player owns.
            // CR 108.3, 608.2c: or the player the enclosing "each player" is at.
            Some(r @ (Relation::TargetPlayer(_) | Relation::Bound(_)))
                if kind(a) == Some("One") =>
            {
                Filter::Owner(r)
            }
            // CR 108.3, 506.2: what the player the source attacks owns; 303.4: what the enchanted player does.
            Some(r @ (Relation::DefendingPlayerOfSource | Relation::EnchantedPlayer))
                if kind(a) == Some("One") =>
            {
                Filter::Owner(r)
            }
            _ => return Err(shape("relation")),
        },
    })
}

/// "In a zone", its owner's when the zone names one (CR 400.1).
fn in_zone(a: &Value) -> Result<Filter, Refusal> {
    let (z, who) = scope(a)?;
    let Some(p) = who else {
        return Ok(Filter::Zone(z));
    };
    Ok(match relation_of(p) {
        Some(r @ (Relation::You | Relation::Opponent | Relation::TargetPlayer(_))) => {
            Filter::AllOf(vec![Filter::Zone(z), Filter::Owner(r)])
        }
        // CR 603.2, 506.2: "that player's graveyard", "defending player's". A card
        // there has no controller, so its owner is read as one (CR 108.4a).
        Some(Relation::DefendingPlayerOf(ObjRef::EventSubject))
            if crate::toggle::on("defending-yard-allows-any-owner") =>
        {
            Filter::Zone(z)
        }
        Some(
            r @ (Relation::EventSubject
            | Relation::DefendingPlayerOfSource
            | Relation::DefendingPlayerOf(ObjRef::EventSubject)),
        ) => Filter::AllOf(vec![Filter::Zone(z), Filter::Controller(r)]),
        _ => return Err(shape("zone owner")),
    })
}

/// A trait of an object on the stack (CR 113.1, 115.9a, 405.1); any other (loyalty, a mana
/// ability) refuses by name.
fn on_stack(a: &Value) -> Result<Filter, Refusal> {
    Ok(match a.str() {
        Some("Activated") => Filter::StackAbility(StackAbility::Activated),
        Some("Triggered") => Filter::StackAbility(StackAbility::Triggered),
        Some("Spell") => Filter::Spell,
        Some("SingleTarget") => Filter::SingleTarget,
        _ => return refuse("StackTrait", a),
    })
}

/// "That targets [objects or players]" (CR 115.9b): permanents that pass a filter, this
/// object, or players in a relation to "you".
fn targets_any(v: &Value) -> Result<Filter, Refusal> {
    match kind(v) {
        Some("Objects") => target_filter(args(v)).map(|f| Filter::HasTargetMatching(Box::new(f))),
        Some("Players") => match player_set(args(v))? {
            PlayerSet::All => Ok(Filter::HasTargetPlayer(None)),
            p => match relation_of(p) {
                Some(r @ (Relation::You | Relation::Opponent)) => {
                    Ok(Filter::HasTargetPlayer(Some(r)))
                }
                _ => Err(shape("spell targets players")),
            },
        },
        _ => Err(shape("spell targets")),
    }
}

/// The objects of a set a spell may target, as a filter (CR 115.9b): this object, or
/// battlefield objects passing a filter.
pub(super) fn target_filter(v: &Value) -> Result<Filter, Refusal> {
    match set(v)? {
        ObjSet::One(ObjRef::Source) => Ok(Filter::SameObject(ObjRef::Source)),
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        } => Ok(and(Filter::Zone(Zone::Battlefield), filter)),
        _ => Err(shape("spell targets set")),
    }
}

/// "That targets only a single [object]" (CR 115.9c): the word counts the objects and players
/// a spell targets, where "with a single target" (CR 115.9a) counts its targets.
pub(super) fn only(f: Filter) -> Filter {
    let Filter::AllOf(mut v) = f else { return f };
    let aims = |x: &Filter| matches!(x, Filter::HasTargetMatching(_) | Filter::HasTargetPlayer(_));
    if v.iter().any(aims) {
        for x in &mut v {
            if *x == Filter::SingleTarget {
                *x = Filter::OneSameTarget;
            }
        }
    }
    Filter::AllOf(v)
}

/// A target or a set that names abilities, and `f` of each (CR 113.1c): a spell is
/// never one of them.
pub(super) fn ability(f: Filter) -> Filter {
    // Scoped wrong lowering (CR 112.1, 113.1): the word takes a spell too.
    if crate::toggle::on("ability-word-takes-spells") {
        return Filter::AnyOf(vec![Filter::Spell, f]);
    }
    and(Filter::StackAbility(StackAbility::Any), f)
}

/// What `v` says the source's controller chose as it entered (CR 607.2).
fn chosen(v: &Value) -> Result<Filter, Refusal> {
    Ok(match args(v).str() {
        Some("CreatureType") => Filter::ChosenType,
        Some("Color") => Filter::ChosenColour,
        Some("CardName") => Filter::ChosenName,
        Some("CardType") => Filter::ChosenQuality(ChosenQuality::CardType),
        Some("LandType") => Filter::ChosenQuality(ChosenQuality::LandType),
        _ => return refuse("ObjectFilter", v),
    })
}

/// Lowers `AllOf(a)`, propagating `ControlledBy(One(AbilityController | EventSubject))` into
/// `evsubj::active_players` so state filters like `ControlledSinceTurnBegan` know the owner.
fn all_of(a: &Value) -> Result<Filter, Refusal> {
    let own = a.arr().and_then(|xs| {
        xs.iter().find_map(|x| {
            (kind(x) == Some("ControlledBy") && kind(args(x)) == Some("One")).then(
                || match kind(args(args(x))) {
                    Some("AbilityController") => Some(true),
                    Some("EventSubject") => Some(false),
                    _ => None,
                },
            )?
        })
    });
    Ok(Filter::AllOf(match own {
        Some(own) => super::evsubj::active_players(own, || all(a))?,
        None => all(a)?,
    }))
}

/// An `ObjectFilter`.
pub fn filter(v: &Value) -> Result<Filter, Refusal> {
    let a = args(v);
    let s = || a.str().unwrap_or("?");
    Ok(match kind(v) {
        Some("Any") => Filter::Any,
        Some("AllOf") => all_of(a)?,
        Some("AnyOf") => super::history::object::any_of(all(a)?),
        Some("Not") => Filter::Not(Box::new(filter(a)?)),
        Some("CardType") => Filter::Type(card_type(s())?),
        Some("Supertype") => Filter::Supertype(supertype(s())?),
        Some("Subtype") => match a.str() {
            Some(name) => Filter::Subtype(subtype(name).to_owned()),
            None => {
                let tag = a
                    .obj()
                    .and_then(|m| m.first().map(|(k, _)| k.as_str()))
                    .unwrap_or("?");
                return Err(format!("SubType::{tag}"));
            }
        },
        Some("Color") => Filter::Colour(colour(s()).ok_or_else(|| format!("Color::{}", s()))?),
        Some("Name") => super::meld::named(a)?,
        Some("Colorless") => Filter::Colourless,
        Some("HasKeyword") if kind(a) == Some("Landwalk") => super::family_filter::landwalk(a)?,
        Some("HasKeyword") => kind(a)
            .and_then(Keyword::of)
            .map(Filter::Keyword)
            .ok_or_else(|| format!("Keyword::{}", kind(a).unwrap_or("?")))?,
        Some("HasKeywordFamily") => super::family_filter::filter(s())?,
        Some("HasActivatedAbility") => super::family_filter::ability(a)?,
        // CR 607.2a: the ability's source exiled it.
        Some("ExiledWith" | "InSet") if link(v) => Filter::ExiledWith { link: 0 },
        Some("InSet") if is_kept_object(a) => Filter::ChosenQuality(ChosenQuality::Object),
        // CR 607.2c: the ability's source created it.
        Some("CreatedWith") if kind(a) == Some("Source") => Filter::CreatedWith,
        Some("ControlledBy") => controlled_by(a)?,
        Some("OwnedBy") => owned_by(a)?,
        Some("Cast") => super::cast_filter::filter(a)?,
        Some("Condition") => super::history::object::candidate(a)?,
        Some("EnteredFrom") => entered_from(v, a)?,
        Some("SameObject") => same_object(a)?,
        Some("InSet") => in_targets(v)?,
        Some("AttachedTo") => super::host_filter::attached_to(a)?,
        // CR 303.4, 603.2: a permanent attached to the named player.
        Some("AttachedToPlayer") => Filter::AttachedToPlayer(player_ref(a)?),
        // CR 301.5, 303.4: a permanent that passes the filter is attached to the object.
        Some("HasAttached") => Filter::HasAttached(Box::new(filter(a)?)),
        // CR 509.1h, 509.2, 608.2h: attacking creature blocked by the named object.
        Some("BlockedByObject") => Filter::BlockedBy(obj_ref(a)?),
        // CR 509.1g: a creature blocking the named object.
        Some("BlockingObject") => Filter::BlockingObject(obj_ref(a)?),
        // CR 201.2a, 105.2, 205.2a: shares a name, a colour or a type with a target or a set.
        Some(k) if super::shares::reads(k) => super::shares::filter(k, a)?,
        Some(super::shares::ALIKE) => super::shares::alike(a)?,
        Some("Property") => property(a)?,
        Some("Token") if crate::toggle::on("token-filter-reads-spell") => Filter::Spell,
        Some("Token") if crate::toggle::on("token-filter-matches-none") => nothing(),
        Some("Token") => Filter::Token,
        // CR 120.3, 608.2c: "dealt damage this way", where no reader of the step's set is.
        Some("DamagedBy") => return Err(shape("damaged this way")),
        Some("Tapped") => Filter::Tapped,
        // CR 700.10, 702.51c, 702.154c, 400.7: object history ("activated this turn", "convoked it", arrivals).
        Some("History" | "ArrivedThisTurn") if let Some(f) = super::history::object::history(v) => {
            f
        }
        // CR 700.9: a counter, an Equipment, or its controller's Aura on it.
        Some("Modified") => Filter::Modified,
        Some("Attacking") => Filter::Attacking,
        Some("AttackingDefender") => attacking(args(v))?,
        Some("Blocking") => Filter::Blocking,
        Some("IsCard") => Filter::Card,
        // CR 701.9c: a face-down card has undefined characteristics; a public or revealed card
        // has defined characteristics.
        Some("HasDefinedCharacteristics") => Filter::Not(Box::new(Filter::FaceDown)),
        Some("HasBasicLandType") => basic_land_type(),
        // CR 607.2: what the source's controller chose as it entered.
        Some("Chosen") => chosen(v)?,
        // CR 123.4: a stickered object, or one with a sticker of a kind.
        Some("State") if let Some(f) = super::sticker::state(a) => f,
        // CR 702.185a: a spell cast for its warp cost.
        Some("State") if a.str() == Some("Warped") => Filter::Warped,
        // The cmdr family, else today's refusal (`ObjectFilter::State`).
        Some("State") => match super::transform::state(v) {
            Some(f) => f,
            None => super::cmdr::state(v).unwrap_or_else(|| refuse("ObjectFilter", v))?,
        },
        Some("NthCast") => super::history::nth_cast(a, "Turn")?,
        Some("InZone") => in_zone(a)?,
        Some("OnStack") => on_stack(a)?,
        // CR 113.7: an ability on the stack of a source that passes the filter.
        Some("AbilityOf") => Filter::AbilityOf(Box::new(filter(a)?)),
        Some("TargetsAny") => targets_any(a)?,
        // CR 122.1. With no comparison it is no filter the parser makes.
        Some("Counters") if a.get("comparison").and_then(Value::str).is_some() => {
            super::counter::filter(a)?
        }
        _ => return refuse("ObjectFilter", v),
    })
}

/// An object with one of the five basic land types (CR 305.6).
fn basic_land_type() -> Filter {
    let types = ["Forest", "Island", "Mountain", "Plains", "Swamp"];
    Filter::AnyOf(types.map(|t| Filter::Subtype(t.to_owned())).to_vec())
}

/// An `ObjectKind` as a filter (CR 109.2: a permanent, a card, a spell).
pub fn object_kind(v: &Value) -> Result<Filter, Refusal> {
    Ok(match v.str() {
        Some("Any") => Filter::Any,
        Some("Permanent") => Filter::Permanent,
        Some("Card") => Filter::Card,
        Some("Spell") => Filter::Spell,
        _ => return refuse("ObjectKind", v),
    })
}

/// Joins two filters, dropping `Any`.
pub fn and(a: Filter, b: Filter) -> Filter {
    match (a, b) {
        (Filter::Any, x) | (x, Filter::Any) => x,
        (Filter::AllOf(mut v), x) => {
            v.push(x);
            Filter::AllOf(v)
        }
        (x, y) => Filter::AllOf(vec![x, y]),
    }
}

/// The Rooms of "unlocked doors among [Rooms]" (CR 709.5): the card data counts the Rooms `v` that have an
/// unlocked door; the text counts the doors, and a Room with both unlocked has two, so it is read as the text has it.
pub(super) fn doors_of(v: &Value) -> Option<&Value> {
    let f = args(v).get("filter")?;
    let doors = kind(v) == Some("Matching")
        && kind(f) == Some("State")
        && args(f).str() == Some("UnlockedDoor");
    args(v).get("objects").filter(|_| doors)
}

/// Counts objects in `v`, summing arms of a `Union` only when every arm
/// targets a distinct zone (guaranteed disjoint, no double counting).
fn count_objects(v: &Value) -> Result<Num, Refusal> {
    if let Some(f) = were_attached(v) {
        return Ok(Num::Expr(Box::new(gx_ir::arith::Expr::WereAttached(
            Box::new(f?),
        ))));
    }
    if let Some(n) = super::lanes::paid_cast::announced(v) {
        return Ok(n);
    }
    if let Some(rooms) = doors_of(v) {
        let doors = gx_ir::arith::Expr::DoorsOf(set(rooms)?);
        return Ok(Num::Expr(Box::new(doors)));
    }
    if kind(v) != Some("Union") {
        return Ok(Num::Count(Box::new(set(v)?)));
    }
    let mut parts = Vec::new();
    set_list(v, &mut parts)?;
    if parts.len() == 1 {
        return Ok(Num::Count(Box::new(parts.pop().unwrap())));
    }
    if !disjoint(&parts) {
        return Err(shape("count union"));
    }
    let mut iter = parts.into_iter().map(|s| Num::Count(Box::new(s)));
    let first = iter.next().ok_or_else(|| shape("count union"))?;
    Ok(iter.fold(first, |acc, x| {
        Num::Expr(Box::new(gx_ir::arith::Expr::Add(acc, x)))
    }))
}

/// The zone an object entered from, whoever's it was (CR 603.6a): a zone of some players refuses.
fn entered_from(v: &Value, a: &Value) -> Result<Filter, Refusal> {
    match scope(a)? {
        (z, None | Some(PlayerSet::All)) => Ok(Filter::EnteredFrom(z)),
        _ => refuse("ObjectFilter", v),
    }
}

/// The filter of what was attached to the creature that died, when that is the set `v` (CR 603.10a);
/// `None` for any other set.
fn were_attached(v: &Value) -> Option<Result<Filter, Refusal>> {
    let a = args(v);
    let test = a
        .get("filter")
        .filter(|f| kind(f) == Some("WasAttachedTo"))?;
    (kind(v) == Some("Matching") && kind(args(test)) == Some("EventSubject")).then_some(())?;
    Some(match set(a.get("objects")?) {
        Ok(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        }) => Ok(filter),
        Ok(_) => Err(shape("were attached")),
        Err(why) => Err(why),
    })
}

/// Whether `parts` are objects of different zones: an object is in one of them alone, so what
/// goes over the arms one by one meets it once (CR 400.1).
fn disjoint(parts: &[ObjSet]) -> bool {
    let zone = |p: &ObjSet| match p {
        ObjSet::Zone { zone, .. } => Some(*zone),
        _ => None,
    };
    // CR 608.2c, 115.1: a chosen target beside a zone, one pick among both, is a target
    // object, and the cards a reveal showed are the moved set, neither a second zone; the
    // union holds each as a set of objects.
    let target = |p: &ObjSet| {
        matches!(
            p,
            ObjSet::One(ObjRef::Target(_))
                | ObjSet::One(ObjRef::TargetBecame(_))
                | ObjSet::Moved(_)
                | ObjSet::MovedWhere(..)
        )
    };
    parts.iter().enumerate().all(|(i, p)| match zone(p) {
        Some(z) => !parts[..i].iter().any(|q| zone(q) == Some(z)),
        None => target(p),
    })
}

/// Whether `v` is a `Zone` object set whose `scope.Players.players` is a `Union`.
pub(super) fn is_zone_player_union(v: &Value) -> bool {
    kind(v) == Some("Zone")
        && args(v)
            .get("scope")
            .and_then(|s| s.get("Players"))
            .and_then(|p| p.get("players"))
            .is_some_and(|p| kind(p) == Some("Union"))
}

/// Flattens an `ObjectSet` (including nested `Union` and a `Zone` whose
/// `scope.Players.players` is a `Union`) into `out`.
pub fn set_list(v: &Value, out: &mut Vec<ObjSet>) -> Result<(), Refusal> {
    // CR 601.2c, 107.3a: the picks of an "X target" word are one set, never flattened.
    if v.get(super::xrun::RUN).is_some() {
        out.push(ObjSet::RunWord);
        return Ok(());
    }
    if kind(v) == Some("Union") {
        let xs = args(v).arr().unwrap_or(&[]);
        if xs.is_empty() {
            return Err(shape("object set union"));
        }
        for x in xs {
            set_list(x, out)?;
        }
        return Ok(());
    }
    if kind(v) == Some("Zone")
        && let Some(p) = args(v).get("scope").and_then(|s| s.get("Players"))
        && let Some(players) = p.get("players").filter(|x| kind(x) == Some("Union"))
    {
        let z = zone(p.get("zone").and_then(Value::str))?;
        let k = object_kind(args(v).get("kind").unwrap_or(&Value::Null))?;
        let f = and(k, filter(args(v).get("filter").unwrap_or(&Value::Null))?);
        let mut who = Vec::new();
        player_set_list(players, &mut who)?;
        if who.len() > 1 && who.iter().any(|s| !matches!(s, PlayerSet::One(_))) {
            return Err(shape("player set union"));
        }
        for pl in who {
            out.push(ObjSet::Zone {
                zone: z,
                players: Some(pl),
                filter: f.clone(),
            });
        }
        return Ok(());
    }
    out.push(set(v)?);
    Ok(())
}

/// The set `all` without `those` (CR 608.2c).
fn all_but(all: ObjSet, those: ObjSet) -> ObjSet {
    // Wrong lowering (scenario mutant): nothing is left out.
    if crate::toggle::on("earlier-beside-ignored") {
        return all;
    }
    ObjSet::Without(Box::new(all), Box::new(those))
}

/// "Other than it": the objects of a zone without one named object, or without what an earlier
/// instruction moved (CR 608.2c), the set `v` with members `a`.
fn without_one(v: &Value, a: &Value) -> Result<ObjSet, Refusal> {
    let out = a.get("excluding").unwrap_or(&Value::Null);
    let all = set(a.get("objects").unwrap_or(&Value::Null));
    if kind(out) != Some("One") {
        return match (all?, set(out)?) {
            (
                all @ (ObjSet::Zone { .. } | ObjSet::Moved(_) | ObjSet::MovedWhere(..)),
                those @ (ObjSet::Moved(_) | ObjSet::MovedWhere(..) | ObjSet::MovedBefore(..)),
            ) => Ok(all_but(all, those)),
            _ => refuse("ObjectSet", v),
        };
    }
    let o = obj_ref(args(out))?;
    match all? {
        ObjSet::Zone {
            zone,
            players,
            filter,
        } => Ok(ObjSet::Zone {
            zone,
            players,
            filter: and(filter, Filter::Not(Box::new(Filter::SameObject(o)))),
        }),
        _ => refuse("ObjectSet", v),
    }
}

/// An `ObjectSet`.
pub fn set(v: &Value) -> Result<ObjSet, Refusal> {
    // An M1 lane's lowering (SEAM-M1), else today's arms.
    if let Some(r) =
        (super::xrun::set(v).or_else(|| super::lanes::set(v))).or_else(|| super::results::set(v))
    {
        return r;
    }
    let a = args(v);
    match kind(v) {
        Some("Union") => match a.arr().unwrap_or(&[]) {
            [one] => set(one),
            // "From your hand or graveyard", "your commander, wherever it is".
            _ => {
                let mut arms = Vec::new();
                set_list(v, &mut arms)?;
                match disjoint(&arms) {
                    true => Ok(ObjSet::Union(arms)),
                    false => Err(shape("object set union")),
                }
            }
        },
        // CR 603.2, 608.2c: the object a trigger fired for, read as a set, is
        // the one-member event group a single-event trigger carries (M1-12a).
        Some("One") if kind(a) == Some("EventSubject") => Ok(ObjSet::EventGroup),
        Some("One") => obj_ref(a).map(one),
        Some("Targets") => a
            .int()
            .and_then(|s| u8::try_from(s).ok())
            .map(|s| ObjSet::One(ObjRef::Target(s)))
            .ok_or_else(|| shape("object targets")),
        Some("Zone") if stack_run_word(a) => Ok(ObjSet::RunWord),
        // CR 108.2b: a token is not a card, so "a card you own named" must
        // not count a token copy; the data says only `Permanent` there.
        Some("Zone") if owned_name_permanent(a) => Err(shape("owned name on the battlefield")),
        // CR 607.2a: "the cards exiled with this".
        Some("Zone") if let Some(linked) = linked_set(v).or_else(|| linked_elsewhere(v)) => linked,
        Some("Zone") => {
            let (zone, players) = scope(a.get("scope").unwrap_or(&Value::Null))?;
            let k = object_kind(a.get("kind").unwrap_or(&Value::Null))?;
            let raw = a.get("filter").unwrap_or(&Value::Null);
            let all = |f| ObjSet::Zone {
                zone,
                players,
                filter: and(k, f),
            };
            match beside(raw) {
                Some(split) => {
                    let (rest, those) = split?;
                    Ok(all_but(all(rest), those))
                }
                None => Ok(all(another(zone, filter(raw)?))),
            }
        }
        // CR 401.1, 404.2: cards taken from an end of a library or graveyard.
        Some("Take") => Ok(ObjSet::Top(Box::new(super::library::top(v)?))),
        Some("Difference") => without_one(v, a),
        Some("Matching") => matching_zone(v, a),
        Some("EventGroup") => Ok(ObjSet::EventGroup),
        // CR 510.2, 608.2c: the sources of a damage trigger's recipient group.
        Some("Damage") => super::dmgtrig::members(a).map_or_else(|| refuse("ObjectSet", v), Ok),
        // CR 111.1, 608.2c: the objects the instruction numbered `args` created.
        Some("Created") => a
            .int()
            .and_then(|n| u8::try_from(n).ok())
            .map(ObjSet::Created)
            .ok_or_else(|| shape("created objects")),
        // CR 607.2a, 607.3: "the exiled card", each card the source exiled that is still there.
        Some("InZone") => still_exiled(a)
            .or_else(|| others_exiled(a))
            .map_or_else(|| refuse("ObjectSet", v), set),
        // CR 903.3, 903.3e: "your commanders", in the command zone or on the
        // battlefield; the compiler reads the commander wherever it is.
        Some("AnyZone") => any_zone_set(a, v),
        _ => refuse("ObjectSet", v),
    }
}

/// The object set of an `AnyZone` filter: a union of its zone arms, else a
/// refusal.
fn any_zone_set(a: &Value, v: &Value) -> Result<ObjSet, Refusal> {
    match any_zone_arms(a) {
        Some(arms) => Ok(ObjSet::Union(arms)),
        None => refuse("ObjectSet", v),
    }
}

/// "Your commanders" in every zone: `AnyZone` of "a commander you own"
/// lowers to one arm for every zone, so the compiler and a routine read the
/// commanders wherever they are (CR 903.3, 903.3e). Any other filter is `None`.
pub(super) fn any_zone_arms(f: &Value) -> Option<Vec<ObjSet>> {
    let filter = filter(f).ok()?;
    let mut has = (false, false);
    if !commander_filter(&filter, &mut has) || has != (true, true) {
        return None;
    }
    let zones: &[Zone] = if crate::toggle::on("any-zone-command-zone-dropped") {
        &[Zone::Battlefield]
    } else {
        &[
            Zone::Library,
            Zone::Hand,
            Zone::Battlefield,
            Zone::Graveyard,
            Zone::Stack,
            Zone::Exile,
            Zone::Command,
        ]
    };
    Some(
        zones
            .iter()
            .copied()
            .map(|zone| ObjSet::Zone {
                zone,
                players: None,
                filter: filter.clone(),
            })
            .collect(),
    )
}

/// Folds one conjunction of a commander set's filter into "is a commander"
/// and "is owned by the ability's controller"; `Card` and `Permanent` name
/// the zone's object kind and carry no further test.
fn commander_filter(f: &Filter, has: &mut (bool, bool)) -> bool {
    match f {
        Filter::AllOf(v) => v.iter().all(|x| commander_filter(x, has)),
        Filter::Commander => {
            has.0 = true;
            true
        }
        Filter::Owner(Relation::You) => {
            has.1 = true;
            true
        }
        Filter::Card | Filter::Permanent => true,
        _ => false,
    }
}

/// The permanents an earlier instruction made that pass the rest of the filter of the `Zone` `v`, an
/// `AllOf` with one `InSet(Created(k))`, whoever's they are (CR 111.1, 608.2c). `None` for any other.
pub(super) fn created_where(v: &Value) -> Option<Result<ObjSet, Refusal>> {
    let a = (kind(v) == Some("Zone")).then(|| args(v))?;
    let f = a.get("filter").filter(|f| kind(f) == Some("AllOf"))?;
    let made = |x: &&Value| kind(x) == Some("InSet") && kind(args(x)) == Some("Created");
    let (those, rest): (Vec<&Value>, Vec<&Value>) = args(f).arr()?.iter().partition(made);
    let n = u8::try_from(args(args(those.first()?)).int()?).ok()?;
    Some((|| {
        let of = scope(a.get("scope").unwrap_or(&Value::Null))?;
        if of != (Zone::Battlefield, None) || those.len() > 1 {
            return Err(shape("created objects set"));
        }
        let rest = Filter::AllOf(rest.into_iter().map(filter).collect::<Result<_, _>>()?);
        let k = object_kind(a.get("kind").unwrap_or(&Value::Null))?;
        Ok(ObjSet::CreatedWhere(n, Box::new(and(k, rest))))
    })())
}

/// The filter `f` of a set that leaves out what an earlier instruction made or moved ("other than
/// those", CR 608.2c), without that test, and the objects it leaves out.
fn beside(f: &Value) -> Option<Result<(Filter, ObjSet), Refusal>> {
    let out = |x: &&Value| {
        let those = args(args(x));
        kind(x) == Some("Not")
            && matches!(kind(args(x)), Some("InSet" | "SameObject"))
            && (kind(those) == Some("Created") && args(those).int().is_some()
                || super::results::marked(those))
    };
    let xs = (kind(f) == Some("AllOf")).then(|| args(f).arr())??;
    let mut those = xs.iter().filter(out);
    let (Some(x), None) = (those.next(), those.next()) else {
        return None;
    };
    let rest = xs.iter().filter(|x| !out(x)).map(filter);
    Some(
        rest.collect::<Result<_, _>>()
            .and_then(|rest| Ok((Filter::AllOf(rest), set(args(args(x)))?))),
    )
}

/// "One of those", the targets of one word (CR 115.1, 608.2c): the object is one of its places.
/// The picks of an "X target" word have no places to name, and every other set stays refused.
fn in_targets(v: &Value) -> Result<Filter, Refusal> {
    let whole = || refuse("ObjectFilter", v);
    let set = args(v);
    let places = match kind(set) {
        Some("Targets") => std::slice::from_ref(set),
        Some("Union") if set.get(super::xrun::RUN).is_none() => args(set).arr().unwrap_or(&[]),
        _ => return whole(),
    };
    let one = |x: &Value| {
        let place = (kind(x) == Some("Targets"))
            .then(|| args(x).int())
            .flatten();
        let place = place.and_then(|p| u8::try_from(p).ok()).map(ObjRef::Target);
        place.map_or_else(whole, |o| Ok(Filter::SameObject(o)))
    };
    let mut any = places.iter().map(one).collect::<Result<Vec<_>, _>>()?;
    match any.len() {
        0 => whole(),
        1 => Ok(any.remove(0)),
        _ => Ok(Filter::AnyOf(any)),
    }
}

/// Whether the `Zone` arguments `a` are the permanents of a name by their
/// owner, whoever controls them.
fn owned_name_permanent(a: &Value) -> bool {
    let Some(f) = a.get("filter").filter(|f| kind(f) == Some("AllOf")) else {
        return false;
    };
    let has = |k| {
        args(f)
            .arr()
            .is_some_and(|x| x.iter().any(|x| kind(x) == Some(k)))
    };
    a.get("kind").and_then(Value::str) == Some("Permanent")
        && has("Name")
        && has("OwnedBy")
        && !has("ControlledBy")
}

/// Whether filter `f` is the link to the source: `ExiledWith(Source)`, or `InSet` of the cards
/// in exile that pass it (CR 607.2a).
fn link(f: &Value) -> bool {
    match kind(f) {
        Some("ExiledWith") => kind(args(f)) == Some("Source"),
        Some("InSet") => {
            exile_cards(args(f)).is_some_and(|g| kind(g) == Some("ExiledWith") && link(g))
        }
        _ => false,
    }
}

/// The filter of the shared exile's cards, `Zone { Card, Shared(Exile) }`.
fn exile_cards(v: &Value) -> Option<&Value> {
    let a = args(v);
    (kind(v) == Some("Zone")
        && a.get("kind").and_then(Value::str) == Some("Card")
        && a.get("scope")
            .and_then(|s| s.get("Shared"))
            .and_then(Value::str)
            == Some("Exile"))
    .then(|| a.get("filter"))
    .flatten()
}

/// Refuses objects exiled with this in a zone other than exile: what this exiled is a card in exile
/// (CR 607.2a), so the test would find nothing there.
fn linked_elsewhere(v: &Value) -> Option<Result<ObjSet, Refusal>> {
    let asks = exile_cards(v).is_none() && super::players::holds(v, "ExiledWith");
    asks.then(|| Err(shape("exiled with outside exile")))
}

/// "The cards exiled with this" (CR 607.1, 607.2a, 607.3), narrowed by the other members of an
/// `AllOf` beside the one link: the exile pool of the face's first link id, 0. `None` for every
/// other set.
pub(super) fn linked_set(objects: &Value) -> Option<Result<ObjSet, Refusal>> {
    let f = exile_cards(objects)?;
    let linked = Filter::ExiledWith { link: 0 };
    let filter = if link(f) {
        Ok(linked)
    } else {
        let xs = (kind(f) == Some("AllOf"))
            .then(|| args(f).arr())
            .flatten()?;
        if xs.iter().filter(|x| link(x)).count() != 1 {
            return None;
        }
        let rest: Result<Vec<Filter>, Refusal> =
            xs.iter().filter(|x| !link(x)).map(filter).collect();
        rest.map(|mut v| {
            v.push(linked);
            Filter::AllOf(v)
        })
    };
    Some(filter.map(|filter| ObjSet::Zone {
        zone: Zone::Exile,
        players: None,
        filter,
    }))
}

/// Every card exiled with this, with no other test (CR 607.2a).
pub(super) fn linked_all() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Exile,
        players: None,
        filter: Filter::ExiledWith { link: 0 },
    }
}

/// Whether `v` is every card exiled with this, with no other test ([`linked_set`]).
pub(super) fn is_linked(v: &Value) -> bool {
    let all = Filter::ExiledWith { link: 0 };
    matches!(linked_set(v), Some(Ok(ObjSet::Zone { filter, .. })) if filter == all)
}

/// The set of `InZone { One(Query(set)), Exile }` when `set` is "the cards exiled with this",
/// which holds cards in exile only. The query's `index` 0 is "the" card of a set of one; when the
/// first ability exiled several, the words mean each of them (CR 607.3), so the whole set is read.
/// Any other index names one card of several and is not taken.
fn still_exiled(a: &Value) -> Option<&Value> {
    let all = the_exiled(a.get("objects")?)?;
    (a.get("zone")?.str() == Some("Exile")).then_some(all)
}

/// "The other cards exiled this way": those an earlier instruction exiled without some of them. A
/// card that left exile since is another object and no member (CR 400.7, 608.2c).
fn others_exiled(a: &Value) -> Option<&Value> {
    let d = a.get("objects").filter(|d| kind(d) == Some("Difference"))?;
    let exiled = super::results::marked(args(d).get("objects")?);
    (exiled && a.get("zone")?.str() == Some("Exile")).then_some(d)
}

/// The one object and the zone of "it, if it is still there": `InZone { One(o), z }`, or the
/// `Query` of index 0 over it.
pub(super) fn one_still_in(v: &Value) -> Option<(&Value, &str)> {
    let q = args(v);
    let set = match (kind(v)?, kind(q)) {
        ("One", Some("Query")) if args(q).get("index").and_then(Value::int) == Some(0) => {
            args(q).get("objects")?
        }
        _ => v,
    };
    let one = args(set)
        .get("objects")
        .filter(|_| kind(set) == Some("InZone"))?;
    let at = args(set).get("zone").and_then(Value::str)?;
    (kind(one) == Some("One")).then_some((one, at))
}

/// The set of `One(Query(set))` as [`still_exiled`] reads it: "the exiled card".
pub(super) fn the_exiled(one: &Value) -> Option<&Value> {
    let one = Some(one).filter(|o| kind(o) == Some("One"))?;
    linked_one(args(one))
}

/// The set of `query` when it is the one card, or each of the cards, exiled with this ([`is_linked`]).
pub(super) fn linked_one(query: &Value) -> Option<&Value> {
    let query = Some(query).filter(|q| kind(q) == Some("Query"))?;
    if args(query).get("index").and_then(Value::int) != Some(0) {
        return None;
    }
    let all = args(query).get("objects")?;
    is_linked(all).then_some(all)
}

/// Whether `a` (the arguments of `ObjectSet::Zone`) is `Zone { Shared("Stack"),
/// Spell, filter: InSet(run_word) }`, where `run_word` is an `xrun` target word
/// (CR 601.2c, 608.2b): returns `ObjSet::RunWord` directly so variable-count
/// spell-exile words resolve with per-target legality recheck.
fn stack_run_word(a: &Value) -> bool {
    let f = a.get("filter").unwrap_or(&Value::Null);
    a.get("scope")
        .and_then(|s| s.get("Shared"))
        .and_then(Value::str)
        == Some("Stack")
        && a.get("kind").and_then(Value::str) == Some("Spell")
        && kind(f) == Some("InSet")
        && args(f).get(super::xrun::RUN).is_some()
}

/// Whether `f` is strictly a present-characteristic or present-status
/// `ObjectFilter` (closed allowlist; CR 508.1a, 608.2i). A zone scan cannot
/// answer past-event filters for objects that have left the zone.
fn present_state_only(f: &Value) -> bool {
    match kind(f) {
        Some("AllOf" | "AnyOf") => args(f)
            .arr()
            .is_some_and(|xs| xs.iter().all(present_state_only)),
        Some("Not") => present_state_only(args(f)),
        Some("ControlledBy" | "OwnedBy") => kind(args(f)) != Some("Matching"),
        Some("State") => matches!(
            args(f).str(),
            Some(
                "Transformed"
                    | "FaceDown"
                    | "Equipped"
                    | "Enchanted"
                    | "Unblocked"
                    | "Commander"
                    | "Suspected"
            )
        ),
        Some(
            "Any"
            | "CardType"
            | "Supertype"
            | "Subtype"
            | "Color"
            | "Colorless"
            | "Name"
            | "HasKeyword"
            | "HasKeywordFamily"
            | "SameObject"
            | "AttachedTo"
            | "HasAttached"
            | "BlockedByObject"
            | "BlockingObject"
            | "SharesNameWith"
            | "Shares"
            | "SharesMostCommonColor"
            | "SharesColorWithAny"
            | "Property"
            | "Token"
            | "Tapped"
            | "Modified"
            | "Attacking"
            | "Blocking"
            | "AttackingDefender"
            | "Counters"
            | "IsCard"
            | "HasBasicLandType"
            | "Chosen",
        ) => true,
        _ => false,
    }
}

/// Whether `f` asks only how an object came to enter: whether and from where it was cast, what was
/// spent, the zone it entered from. None of it changes, so what is asked as the event occurs is not
/// asked again (CR 603.4, 608.2h).
fn how_it_came(f: &Filter) -> bool {
    match f {
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().all(how_it_came),
        Filter::Not(f) => how_it_came(f),
        f => matches!(
            f,
            Filter::WasCast
                | Filter::WasCastByYou
                | Filter::CastFrom(_)
                | Filter::EnteredFrom(_)
                | Filter::ManaWasSpent
        ),
    }
}

/// Lowers `ObjectSet::Matching { filter, objects }` when `filter` passes
/// [`present_state_only`] and `objects` lowers to an [`ObjSet::Zone`] or a set
/// of objects an earlier instruction revealed (CR 109.2, 506.4, 608.2c), or to
/// a union of them, each arm tested.
fn matching_zone(v: &Value, a: &Value) -> Result<ObjSet, Refusal> {
    let f_node = a.get("filter").unwrap_or(&Value::Null);
    if a.get("objects").and_then(kind) == Some("EventGroup") {
        let f = filter(f_node)?;
        return match how_it_came(&f) || present_state_only(f_node) {
            true => Ok(ObjSet::EventGroupWhere(Box::new(f))),
            false => Err(shape("event group test")),
        };
    }
    if !present_state_only(f_node) {
        return refuse("ObjectSet", v);
    }
    let pred = filter(f_node)?;
    let passing = |s: ObjSet| match s {
        ObjSet::Zone {
            zone,
            players,
            filter,
        } => Some(ObjSet::Zone {
            zone,
            players,
            filter: and(filter, pred.clone()),
        }),
        // CR 608.2c: the cards a reveal showed, narrowed by the same test.
        // Wrong lowering (scenario mutant, CR 608.2c): every card revealed passes.
        ObjSet::Moved(k) if crate::toggle::on("shown-hand-filter-ignored") => {
            Some(ObjSet::Moved(k))
        }
        ObjSet::Moved(k) => Some(ObjSet::MovedWhere(k, Box::new(pred.clone()))),
        ObjSet::MovedWhere(k, filter) => {
            Some(match crate::toggle::on("shown-hand-filter-ignored") {
                true => ObjSet::MovedWhere(k, filter),
                false => ObjSet::MovedWhere(k, Box::new(and(*filter, pred.clone()))),
            })
        }
        _ => None,
    };
    let set = match set(a.get("objects").unwrap_or(&Value::Null)) {
        // CR 111.1, 608.2c: "if the token isn't a creature".
        Ok(ObjSet::Created(n)) => Some(ObjSet::CreatedWhere(n, Box::new(pred))),
        Ok(ObjSet::Union(arms)) => {
            let arms: Option<Vec<_>> = arms.into_iter().map(passing).collect();
            arms.map(ObjSet::Union)
        }
        Ok(one) => passing(one),
        Err(_) => None,
    };
    set.map_or_else(|| refuse("ObjectSet", v), Ok)
}

/// The player set of an `AttackingDefender`. CR 508.1b: a creature attacks
/// one player, planeswalker or battle, so "attacking you" is that seat and
/// not a planeswalker the seat controls (`walkers` false); with `walkers` it
/// is that seat or a planeswalker its controller has (CR 506.4c). Every other
/// defender set refuses.
fn attacking(a: &Value) -> Result<Filter, Refusal> {
    let (players, walkers) = match (a.get("Players"), a.get("PlayersAndPlaneswalkers")) {
        (Some(p), None) => (p, false),
        (None, Some(p)) => (p, true),
        _ => return Err(shape("attacking defender")),
    };
    let players = player_set(players)?;
    // CR 508.1b: "attacking a player" and not a planeswalker or a battle, whoever the player is.
    if !walkers && players == PlayerSet::All {
        // Test-only wrong lowering (docs/hld/16-scenarios.md, "Oracle faces").
        if crate::toggle::on("attacking-a-player-is-attacking") {
            return Ok(Filter::Attacking);
        }
        return Ok(Filter::AnyOf(
            [Relation::You, Relation::Opponent]
                .map(Filter::AttackingPlayer)
                .into(),
        ));
    }
    match relation_of(players) {
        Some(r @ (Relation::You | Relation::Opponent)) => Ok(if walkers {
            Filter::AttackingPlayerOrWalker(r)
        } else {
            Filter::AttackingPlayer(r)
        }),
        // CR 603.2, 508.3e: "attacking that player", the one the event names.
        // CR 607.2d: the attacked player is the one that the permanent keeps.
        // CR 608.2c: the player whom a loop over players is at.
        Some(r @ (Relation::EventSubject | Relation::ChosenPlayer | Relation::Bound(_)))
            if !walkers =>
        {
            // Wrong lowering (scenario mutant): any opponent's attackers count for each bound player.
            let r = if matches!(r, Relation::Bound(_))
                && crate::toggle::on("attacking-bound-player-is-any-opponent")
            {
                Relation::Opponent
            } else {
                r
            };
            Ok(Filter::AttackingPlayer(r))
        }
        _ => Err(shape("attacking defender")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;

    fn parse_v(s: &str) -> Value {
        parse(s.as_bytes()).expect("valid json")
    }

    fn matching_bf(f_json: &str) -> Value {
        parse_v(&format!(
            r#"{{"kind":"Matching","args":{{"filter":{f_json},"objects":{{"kind":"Zone","args":{{"scope":{{"Shared":"Battlefield"}},"kind":"Permanent","filter":{{"kind":"CardType","args":"Creature"}}}}}}}}}}"#
        ))
    }

    #[test]
    fn a_set_of_targets_is_its_places_and_a_run_word_the_run() {
        let s = parse_v(
            r#"{"kind":"Zone","args":{"scope":{"Shared":"Stack"},"kind":"Spell","filter":{"kind":"InSet","args":{"kind":"Union","args":[{"kind":"Targets","args":0}],"x_run_word":true}}}}"#,
        );
        assert_eq!(set(&s).unwrap(), ObjSet::RunWord);

        let tgt = parse_v(r#"{"kind":"InSet","args":{"kind":"Targets","args":0}}"#);
        let place = |i| Filter::SameObject(ObjRef::Target(i));
        assert_eq!(filter(&tgt).unwrap(), place(0));
        // Two words' places; the picks of an "X target" word, and any other set, stay refused.
        let two = r#"{"kind":"InSet","args":{"kind":"Union","args":[{"kind":"Targets","args":0},{"kind":"Targets","args":1}]}}"#;
        assert_eq!(
            filter(&parse_v(two)).unwrap(),
            Filter::AnyOf(vec![place(0), place(1)])
        );
        let run = two.replace("]}}", r#"],"x_run_word":true}}"#);
        let made = r#"{"kind":"InSet","args":{"kind":"Created","args":0}}"#;
        for no in [run.as_str(), made] {
            assert_eq!(filter(&parse_v(no)).unwrap_err(), "ObjectFilter::InSet");
        }
    }

    #[test]
    fn matching_zone_lowers_allowed_present_state_filters() {
        let cases = [
            (r#"{"kind":"Attacking"}"#, Filter::Attacking),
            (r#"{"kind":"Blocking"}"#, Filter::Blocking),
            (
                r#"{"kind":"Not","args":{"kind":"HasKeyword","args":{"kind":"Indestructible"}}}"#,
                Filter::Not(Box::new(Filter::Keyword(Keyword::Indestructible))),
            ),
            (
                r#"{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}"#,
                Filter::Controller(Relation::You),
            ),
            (
                r#"{"kind":"State","args":"Transformed"}"#,
                Filter::Transformed,
            ),
        ];
        for (f_json, want) in cases {
            assert_eq!(
                set(&matching_bf(f_json)).unwrap(),
                ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None,
                    filter: Filter::AllOf(vec![
                        Filter::Permanent,
                        Filter::Type(CardType::Creature),
                        want
                    ]),
                },
                "{f_json}"
            );
        }
    }

    #[test]
    fn matching_zone_and_allowlist_refuse_disallowed_filters_and_sets() {
        let refused = [
            r#"{"kind":"ControlledBy","args":{"kind":"Matching","args":{"binding":0,"condition":{"kind":"Compare","args":{"left":{"kind":"EventHistory","args":{}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":1}}}}}}}}"#,
            r#"{"kind":"State","args":"HadToAttack"}"#,
            r#"{"kind":"Cast","args":{"kind":"Any"}}"#,
            r#"{"kind":"InSet","args":{"kind":"Targets","args":0}}"#,
            r#"{"kind":"ExiledWith","args":{"kind":"Source"}}"#,
            r#"{"kind":"InZone","args":{"Shared":"Graveyard"}}"#,
            r#"{"kind":"Condition","args":{"kind":"Compare","args":{"left":{"kind":"EventHistory","args":{"event":{"Object":{"event":"Attacks","objects":{"kind":"SameObject","args":{"kind":"Candidate"}}}},"measure":"Occurrences","window":"ThisTurn"}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":1}}}}}}"#,
            r#"{"kind":"History","args":{}}"#,
            r#"{"kind":"ArrivedThisTurn","args":{}}"#,
            r#"{"kind":"DamagedBy","args":{"kind":"Source"}}"#,
            r#"{"kind":"UnknownFutureFilter","args":{}}"#,
        ];
        for f_json in refused {
            let v = parse_v(f_json);
            assert!(!present_state_only(&v), "allowlist accepted {f_json}");
            assert_eq!(
                set(&matching_bf(f_json)).unwrap_err(),
                "ObjectSet::Matching",
                "{f_json}"
            );
        }

        let created = parse_v(
            r#"{"kind":"Matching","args":{"filter":{"kind":"CardType","args":"Creature"},"objects":{"kind":"Created","args":0}}}"#,
        );
        let creature = Filter::Type(CardType::Creature);
        assert_eq!(
            set(&created).unwrap(),
            ObjSet::CreatedWhere(0, Box::new(creature))
        );
    }
}
