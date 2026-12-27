//! `gx-front::lower::lanes::m1_t15`: choosing objects during resolution (CR
//! 608.2d, 700.2): the sole-kind seat's `Operation::ChooseObjects` shapes.
//!
//! | Instruction pair | Lowers to |
//! |---|---|
//! | `ChooseObjects { player: you, objects: battlefield Permanent set (you control), count: AsManyAsCan 1 }` then `Move { Selected(r) -> OwnersHand }` | `Effect::ChooseMove { player: You, set, to: Hand }` |
//! | `ChooseObjects { player: you, objects: your-hand Card set, count: AsManyAsCan 1 }` then `Move { Selected(r) -> Battlefield[tapped] (you control) }` | `Effect::PutFromHand { filter, upto: 1, tapped }` |
//! | `ChooseObjects { player: you, objects: your-hand Card set, count: AsManyAsCan 1 }` then `Move { Selected(r) -> Battlefield[tapped, states: [Attacking { player: null, or_planeswalker: false }]] (you control) }` | `Effect::PutAttacking { from: filter }` (CR 508.4, 506.3) |
//! | `CreateTokens` (one token, result `r`), `ChooseObjects { player: you, objects: Created(r), count: AsManyAsCan 1 }`, `Attach { attachments: One(Source), host: Result(choice) }` | `Effect::CreateTokenAndAttach` (CR 701.3a, 111.1) |
//! | `ChooseObjects { player: p, objects: p's hand or graveyard Card set, count: AsManyAsCan\|Exactly\|UpTo n \| AnyNumber }` then `Move { Selected(r) -> a zone \| Battlefield[tapped] (you control, p is you) }` (any other pair over cards) | `Effect::ChooseCards { player: p, set, n, upto, to, tapped }` (CR 608.2d, 400.3, 609.3) |
//! | the same over cards of any player's graveyard, the chooser any player; a plain arrival under the controller is `Destination::BattlefieldYours` when the chooser is not the controller | `Effect::ChooseCards { set: Zone { Graveyard, players }, to: None \| Some(BattlefieldYours) }` (CR 608.2d, 110.2a, 400.3) |
//! | `ChooseObjects { player: you, objects: Matching { filter, Transition { After, r } }, count }` then `Move { Selected(r) -> OwnersHand }` (a creature card among the cards milled by the earlier instruction) | `Effect::ChooseCards { player: You, set: MovedWhere(i, filter), n, upto, to: Some(Hand) }` (CR 608.2c, 608.2d, 701.17a) |
//! | `ChooseObjects { player: you, objects: battlefield Permanent set, count: UpTo n }` then `SetTapped { Selected(r), tapped: false }` | `Effect::Untap(ObjSet::ChosenUpTo { player: You, set, n })` (CR 608.2d, 609.3, 701.26b) |
//!
//! Two more shapes ride the same hooks, each accepted by [`exempt`] only where
//! every use of its kind in the ability is the shape:
//!
//! | Operation | Lowers to |
//! |---|---|
//! | `Sacrifice { players: One(AbilityController), objects: battlefield Zone, choose: AnyNumber }` (`Count::AnyNumber`; lowered by `lower::sacrifice`) | `Effect::SacrificeAny` (CR 701.21a, 608.2d) |
//! | `SetTapped { objects: One(AttachedToCurrentOrLastKnown(Source)), tapped: true }` | `Effect::Tap(One(AttachedToSourceLki))` (CR 608.2h, 303.4) |
//!
//! The pair is matched in [`pair`] (asked from `ability::instructions`, before
//! the single-instruction arms) and [`exempt`] lets `lower::judge` accept the
//! kind inside an ability whose every `ChooseObjects` is such a pair. Any other
//! `ChooseObjects` keeps its refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::destination;
use crate::lower::filter::{player_ref, set, set_list};
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::effect::{ChooseCards, Destination, Effect};
use gx_ir::filter::{ChosenUpTo, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};

/// The parser kinds this lane lowers (joined to `lower::lowered`): none, the
/// pair is accepted through [`exempt`] so a lone `ChooseObjects` still refuses.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    exempt: Some(exempt),
    ..Hooks::NONE
};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Whether `v` is absent, `null`, or the empty array.
fn empty(v: Option<&Value>) -> bool {
    v.is_none_or(|x| matches!(x, Value::Null) || x.arr().is_some_and(<[Value]>::is_empty))
}

/// An `Effect` instruction's `(result, operation kind, operation arguments)`.
pub(in crate::lower) fn effect_op(inst: &Value) -> Option<(Option<i64>, &str, &Value)> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let op = field(a, "operation");
    Some((a.get("result").and_then(Value::int), kind(op)?, args(op)))
}

/// The pieces of a `ChooseObjects` + `Move` pair this lane takes, before the
/// object set is lowered.
pub(in crate::lower) struct Pair<'a> {
    objects: &'a Value,
    /// Who chooses (the operation's `player`).
    player: &'a Value,
    /// How many: `(n, up to)`.
    count: (u8, bool),
    /// Cards of the chooser's own zone: `Effect::ChooseCards`.
    pub(in crate::lower) cards: bool,
    /// Where the move sends the pick: to its owner's hand, onto the
    /// battlefield (tapped or not), or another zone.
    to: To<'a>,
    /// `ChooseObjects` carried `CanMoveTo` for the battlefield destination
    /// (CR 608.2d, 304.4, 307.4): restrict the pick filter to permanent cards.
    can_move_battlefield: bool,
    /// The move's destination.
    dest: &'a Value,
}

/// What the pair's `Move` names.
enum To<'a> {
    /// `OwnersHand`.
    Hand,
    /// `Battlefield`, entering tapped when `true`.
    Battlefield { tapped: bool },
    /// `Battlefield`, tapped and attacking (CR 508.4): [`attacking_arrival`].
    Attacking,
    /// `Battlefield` under the controller, another player picking (CR 110.2a).
    Yours { tapped: bool },
    /// `Battlefield`, attached to the source (CR 303.4h): [`arrives_attached`].
    Attached,
    /// Any other destination, lowered by `ability::destination`.
    Zone(&'a Value),
}

/// The pick count of a `ChooseObjects`: "a"/"two" (as many as it can, CR
/// 609.3), exactly `n`, or up to `n`, each a constant from 1; any number is
/// `(0, true)`, up to all there are.
fn pick_count(count: &Value) -> Option<(u8, bool)> {
    if count.str() == Some("AnyNumber") {
        return Some((0, true));
    }
    let (n, upto) = match count.obj()? {
        [(k, n)] if k == "AsManyAsCan" || k == "Exactly" => (n, false),
        [(k, n)] if k == "UpTo" => (n, true),
        _ => return None,
    };
    if kind(n) != Some("Constant") {
        return None;
    }
    let n = u8::try_from(args(n).int()?).ok().filter(|n| *n > 0)?;
    Some((n, upto))
}

/// Whether `objects` is a `Zone` set over some players' hand or graveyard.
fn players_cards(objects: &Value) -> bool {
    // CR 608.2d, 400.3: "from your hand or graveyard", the two zones' sets.
    if kind(objects) == Some("Union") {
        return matches!(
            args(objects).arr(),
            Some([a, b]) if a != b && [a, b].iter().all(|z| players_cards(z) && kind(z) == Some("Zone"))
        );
    }
    kind(objects) == Some("Zone")
        && matches!(
            field(field(args(objects), "scope"), "Players")
                .get("zone")
                .and_then(Value::str),
            Some("Hand" | "Graveyard")
        )
}

/// Whether `objects` is an "after" `Transition` (or `Matching` over one)
/// reading cards milled by an earlier instruction.
fn milled(objects: &Value) -> bool {
    let t = match kind(objects) {
        Some("Matching") => field(args(objects), "objects"),
        Some("Transition") => objects,
        _ => return false,
    };
    kind(t) == Some("Transition") && args(t).get("phase").and_then(Value::str) == Some("After")
}

/// Whether `objects` is a `Zone` set with the `Shared` scope `zone`.
fn shared_zone(objects: &Value, zone: &str) -> bool {
    kind(objects) == Some("Zone")
        && field(args(objects), "scope")
            .get("Shared")
            .and_then(Value::str)
            == Some(zone)
}

/// Whether `objects` is a `Zone` set over some players' `Hand`.
fn players_hand(objects: &Value) -> bool {
    kind(objects) == Some("Zone")
        && field(field(args(objects), "scope"), "Players")
            .get("zone")
            .and_then(Value::str)
            == Some("Hand")
}

/// A `Move` destination that is a plain arrival under the ability
/// controller's control: `(tapped)`, or `None` for any other shape.
pub(super) fn plain_arrival(dest: &Value) -> Option<bool> {
    arrival_under(dest, |ctl| kind(ctl) == Some("AbilityController"))
}

/// A plain arrival under the control of `chooser`, who picks from their own
/// hand: `(tapped)`, or `None` (CR 110.2a, 608.2d).
fn chooser_arrival(dest: &Value, chooser: &Value) -> Option<bool> {
    arrival_under(dest, |ctl| ctl == chooser)
}

/// A plain arrival whose controlling player passes `who`.
fn arrival_under(dest: &Value, who: impl Fn(&Value) -> bool) -> Option<bool> {
    let b = dest.get("Battlefield")?;
    // CR 110.2a: under whose control it enters; only the named player's own
    // put from their hand is a plain arrival.
    let ctl = field(b, "controller");
    if !who(field(ctl, "Player")) {
        return None;
    }
    let arrival = field(b, "arrival");
    // A per-arrival controller overrides the destination's.
    if !matches!(arrival.get("controller"), None | Some(Value::Null))
        || !empty(arrival.get("counters"))
        || !empty(arrival.get("states"))
    {
        return None;
    }
    match arrival.get("tapped") {
        None | Some(Value::Null | Value::Bool(false)) => Some(false),
        Some(Value::Bool(true)) => Some(true),
        Some(_) => None,
    }
}

/// The `To` of a card pick's `Move` that is no plain arrival of the controller:
/// another player's own put (CR 110.2a), attached to the source (CR 303.4h), or
/// a zone `ability::destination` lowers; any other arrival keeps its refusal.
fn other_to<'a>(dest: &'a Value, player: &Value, you: bool) -> Option<To<'a>> {
    if !you && let Some(tapped) = chooser_arrival(dest, player) {
        return Some(To::Battlefield { tapped });
    }
    if you && arrives_attached(dest) {
        return Some(To::Attached);
    }
    dest.get("Battlefield").is_none().then_some(To::Zone(dest))
}

/// Whether `dest` is an arrival under the ability controller's control, tapped
/// and attacking, the controller choosing what it attacks (CR 508.4, 506.3):
/// the one state `Attacking` with no named player and no planeswalker option,
/// and nothing else about how it enters. Any other state keeps its refusal.
pub(super) fn attacking_arrival(dest: &Value) -> bool {
    let Some(b) = dest.get("Battlefield") else {
        return false;
    };
    let arrival = field(b, "arrival");
    let one_state = matches!(
        field(arrival, "states").arr(),
        Some([s]) if s.get("Attacking").is_some_and(|a| {
            matches!(a.get("or_planeswalker"), Some(Value::Bool(false)))
                && field(a, "player").is_null()
        })
    );
    kind(field(field(b, "controller"), "Player")) == Some("AbilityController")
        && field(arrival, "controller").is_null()
        && empty(arrival.get("counters"))
        && matches!(arrival.get("tapped"), Some(Value::Bool(true)))
        && one_state
}

/// Whether a single-card hand-to-battlefield pick stays on `single_to`
/// (`PutFromHand` / `PutAttacking`) rather than `ChooseCards`.
fn single_hand_bf(you: bool, one: bool, objects: &Value, dest: &Value) -> bool {
    you && one
        && players_hand(objects)
        && dest.get("Battlefield").is_some()
        && !arrives_attached(dest)
}

/// Matches the pair at `ins[at]` and `ins[at + 1]`: a choice of exactly the
/// one object the ability's controller picks from a set, then a move of that
/// choice to its owner's hand or onto the battlefield.
pub(in crate::lower) fn matched(ins: &[Value], at: usize) -> Option<Pair<'_>> {
    let (Some(res), "ChooseObjects", ca) = effect_op(ins.get(at)?)? else {
        return None;
    };
    let can_move_dest = match field(ca, "constraints").arr()? {
        [] => None,
        [one] => Some(one.get("CanMoveTo")?.get("destination")?),
        _ => return None,
    };
    let player = field(ca, "player");
    let you = kind(player) == Some("AbilityController");
    let count = pick_count(field(ca, "count"))?;
    // "A": as many as it can, up to one.
    let one = field(ca, "count").get("AsManyAsCan").is_some() && count.0 == 1;
    let (_, "Move", ma) = effect_op(ins.get(at + 1)?)? else {
        return None;
    };
    let sel = field(ma, "objects");
    if kind(sel) != Some("Selected")
        || args(sel).int() != Some(res)
        || !field(ma, "qualifiers")
            .arr()
            .is_some_and(<[Value]>::is_empty)
    {
        return None;
    }
    let dest = field(ma, "destination");
    // Any number: the owner orders them in a library (CR 401.4); `pick_set` has the rest.
    if count.0 == 0 && dest.get("Library").is_none() {
        return None;
    }
    if let Some(cd) = can_move_dest
        && (cd != dest
            || plain_arrival(dest)
                .or(chooser_arrival(dest, player))
                .is_none())
    {
        return None;
    }
    let can_move_battlefield = can_move_dest.is_some();
    let objects = field(ca, "objects");
    let pair = |cards, to| Pair {
        objects,
        player,
        count,
        cards,
        to,
        can_move_battlefield,
        dest,
    };
    // CR 608.2d, 400.3: cards a player picks from a hand or graveyard go to
    // any zone `ability::destination` lowers, or onto the battlefield; any
    // other set keeps the refusal by kind.
    // CR 608.2c, 701.17a: the controller's pick among the cards milled by an
    // earlier instruction goes the same way.
    if you && milled(objects) {
        let to = match plain_arrival(dest) {
            Some(tapped) => To::Battlefield { tapped },
            None if dest.get("Battlefield").is_some() => return None,
            None => To::Zone(dest),
        };
        return Some(pair(true, to));
    }
    if players_cards(objects) && !single_hand_bf(you, one, objects, dest) {
        let to = match plain_arrival(dest) {
            Some(tapped) if you => To::Battlefield { tapped },
            Some(tapped) if super::each_pick::graveyards(objects) => To::Yours { tapped },
            Some(_) => return None,
            None => other_to(dest, player, you)?,
        };
        return Some(pair(true, to));
    }
    if !(you && one) {
        return None;
    }
    Some(pair(false, single_to(dest, objects)?))
}

/// Where the controller's one pick of `objects` goes: a permanent to its
/// owner's hand, or a card from a hand onto the battlefield (attacking or not).
fn single_to<'a>(dest: &Value, objects: &Value) -> Option<To<'a>> {
    Some(match dest.get("OwnersHand") {
        Some(h) => {
            if !empty(h.get("counters"))
                || !empty(h.get("states"))
                || !shared_zone(objects, "Battlefield")
            {
                return None;
            }
            To::Hand
        }
        None => {
            if !players_hand(objects) {
                return None;
            }
            if attacking_arrival(dest) {
                To::Attacking
            } else {
                To::Battlefield {
                    tapped: plain_arrival(dest)?,
                }
            }
        }
    })
}

/// Whether `f` holds only of permanents the ability's controller controls:
/// it is, or conjoins, `Controller(You)`.
fn you_control(f: &Filter) -> bool {
    match f {
        Filter::Controller(Relation::You) => true,
        Filter::AllOf(v) => v.iter().any(you_control),
        _ => false,
    }
}

/// Whether `ins[at..at + 3]` is "create a token, then attach this to it":
/// `CreateTokens` (result `r`), a choice of one of `Created(r)` by the
/// controller (result `s`), and `Attach` of the source to `Result(s)`.
pub(super) fn create_and_attach(ins: &[Value], at: usize) -> bool {
    let shape = || {
        let (Some(r), "CreateTokens", _) = effect_op(ins.get(at)?)? else {
            return None;
        };
        let (Some(s), "ChooseObjects", ca) = effect_op(ins.get(at + 1)?)? else {
            return None;
        };
        let created = field(ca, "objects");
        let one = field(ca, "count").get("AsManyAsCan").map(|c| args(c).int());
        let (_, "Attach", aa) = effect_op(ins.get(at + 2)?)? else {
            return None;
        };
        let what = field(aa, "attachments");
        let host = field(aa, "host");
        Some(
            kind(field(ca, "player")) == Some("AbilityController")
                && empty(ca.get("constraints"))
                && kind(created) == Some("Created")
                && args(created).int() == Some(r)
                && one == Some(Some(1))
                && kind(what) == Some("One")
                && kind(args(what)) == Some("Source")
                && kind(host) == Some("Result")
                && field(args(host), "result").int() == Some(s)
                && field(args(host), "index").int() == Some(0),
        )
    };
    shape() == Some(true)
}

/// "Create a token, then attach this Equipment to it" (CR 701.3a, 111.1):
/// the one token the instruction makes, `Effect::CreateTokenAndAttach`.
fn token_and_attach(op: &Value) -> Result<Effect, Refusal> {
    match crate::lower::ability::effects(op)?.as_slice() {
        // Test-only wrong lowering (docs/hld/16-scenarios.md, "Oracle
        // faces"): the token is made and nothing is attached.
        [e @ Effect::CreateTokens(_)] if crate::toggle::on("created-token-attach-dropped") => {
            Ok(e.clone())
        }
        [Effect::CreateTokens(k)] if k.count == gx_ir::value::Value::Fixed(1) => {
            Ok(Effect::CreateTokenAndAttach(k.clone()))
        }
        _ => Err(shape("create and attach")),
    }
}

/// Matches "untap up to `n` [permanents]" at `ins[at]` and `ins[at + 1]`: the
/// ability's controller chooses up to a constant `n` of a battlefield set,
/// then the choice untaps. Returns `n` and the set's JSON.
pub(super) fn untap_up_to(ins: &[Value], at: usize) -> Option<(u8, &Value)> {
    let (Some(res), "ChooseObjects", ca) = effect_op(ins.get(at)?)? else {
        return None;
    };
    let (_, "SetTapped", ta) = effect_op(ins.get(at + 1)?)? else {
        return None;
    };
    let sel = field(ta, "objects");
    let objects = field(ca, "objects");
    let (n, true) = pick_count(field(ca, "count"))? else {
        return None;
    };
    (kind(field(ca, "player")) == Some("AbilityController")
        && empty(ca.get("constraints"))
        && shared_zone(objects, "Battlefield")
        && kind(sel) == Some("Selected")
        && args(sel).int() == Some(res)
        && matches!(ta.get("tapped"), Some(Value::Bool(false))))
    .then_some((n, objects))
}

/// "Untap up to `n` lands" (CR 608.2d, 609.3, 701.26b): the controller
/// chooses up to `n` permanents of the set, whoever controls them, as the
/// ability resolves, and those untap.
fn untap_chosen(n: u8, objects: &Value) -> Result<Effect, Refusal> {
    let s = set(objects)?;
    if !matches!(
        s,
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            ..
        }
    ) {
        return Err(shape("choose objects set"));
    }
    Ok(Effect::Untap(ObjSet::ChosenUpTo(Box::new(ChosenUpTo {
        player: PlayerRef::You,
        set: s,
        n,
    }))))
}

/// The effect the pair at `ins[at]` lowers to and the instructions it uses,
/// or `None` for any other instruction (CR 608.2d).
pub(crate) fn pair(ins: &[Value], at: usize) -> Option<(usize, Result<Effect, Refusal>)> {
    // "Untap them", or another effect on "those creatures", after an effect on
    // a set (`super::sb_affected`).
    if let Some(r) = super::sb_affected::again(ins, at) {
        return Some(r);
    }
    // "That land's controller attaches this to a land of their choice."
    if let Some(r) = super::sb_host::pair(ins, at) {
        return Some(r);
    }
    // "A card exiled with this": one pick of the linked set (CR 607.2a).
    if let Some(r) = super::linked_pick::pair(ins, at) {
        return Some(r);
    }
    if create_and_attach(ins, at) {
        return Some((3, token_and_attach(field(args(&ins[at]), "operation"))));
    }
    if let Some((n, objects)) = untap_up_to(ins, at) {
        return Some((2, untap_chosen(n, objects)));
    }
    let p = matched(ins, at)?;
    if p.cards {
        // Two choices of cards in a row may be one action ("return a creature
        // card and a land card", CR 608.2c) or two ("then do the same"); the
        // parse does not tell them apart, so neither lowers.
        let next = |j: usize| matched(ins, j).is_some_and(|q| q.cards);
        if next(at + 2) || at.checked_sub(2).is_some_and(next) {
            return Some((2, Err(shape("choose cards twice"))));
        }
        return Some((2, cards(&p)));
    }
    let lowered = set(p.objects).and_then(|s| match (&s, p.to) {
        (
            ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter,
            },
            To::Hand,
        ) if you_control(filter) => Ok(Effect::ChooseMove {
            player: PlayerRef::You,
            set: s.clone(),
            to: Destination::Hand,
        }),
        // CR 608.2d: the chooser picks one card of their own hand; CR 614.1d:
        // it enters tapped when the move says so.
        (
            ObjSet::Zone {
                zone: Zone::Hand,
                players: Some(PlayerSet::One(PlayerRef::You)),
                filter,
            },
            To::Battlefield { tapped },
        ) => Ok(Effect::PutFromHand {
            filter: if p.can_move_battlefield {
                crate::lower::library::look::restrict_to_permanent(filter.clone())
            } else {
                filter.clone()
            },
            upto: 1,
            tapped,
        }),
        // CR 508.4: tapped and attacking, put by the controller from their hand.
        (
            ObjSet::Zone {
                zone: Zone::Hand,
                players: Some(PlayerSet::One(PlayerRef::You)),
                filter,
            },
            To::Attacking,
        ) => Ok(Effect::PutAttacking {
            from: filter.clone(),
        }),
        _ => Err(shape("choose objects set")),
    });
    Some((2, lowered))
}

/// A choice of cards from the chooser's own hand or graveyard and their move
/// (CR 608.2d, 400.3): `Effect::ChooseCards`. The set must be the chooser's
/// own zone; anything else refuses by shape.
pub(in crate::lower) fn cards(p: &Pair<'_>) -> Result<Effect, Refusal> {
    let since = crate::fields::mark();
    let player = player_ref(p.player)?;
    // CR 110.2a: an arrival's controller matched equal to the chooser is the
    // chooser, so what lowering the chooser read is that player, read (#3536).
    if let Some(ctl) = field(field(p.dest, "Battlefield"), "controller").get("Player")
        && ctl == p.player
    {
        crate::fields::read_rewritten(since, ctl, p.player);
    }
    let mut set = if kind(p.objects) == Some("Union") {
        // "From your hand or graveyard": each zone's set, in order.
        let mut arms = Vec::new();
        set_list(p.objects, &mut arms)?;
        ObjSet::Union(arms)
    } else {
        set(p.objects)?
    };
    if p.can_move_battlefield {
        set = crate::lower::library::look::permanent_cards(set);
    }
    let own = match &set {
        ObjSet::Zone {
            zone: Zone::Graveyard,
            players: Some(_),
            ..
        } => true,
        ObjSet::Zone {
            zone: Zone::Hand,
            players: Some(PlayerSet::One(q)),
            ..
        } => *q == player,
        // The chooser's hand and graveyard, one pick list (`gx-compile`
        // `put_from_hand::hand_or_grave` refuses any other pair).
        ObjSet::Union(arms) => matches!(
            arms.as_slice(),
            [
                ObjSet::Zone { zone: za, players: Some(PlayerSet::One(a)), .. },
                ObjSet::Zone { zone: zb, players: Some(PlayerSet::One(b)), .. },
            ] if *a == player
                && *b == player
                && matches!((za, zb), (Zone::Hand, Zone::Graveyard) | (Zone::Graveyard, Zone::Hand))
        ),
        ObjSet::Moved(_) | ObjSet::MovedWhere(..) => player == PlayerRef::You,
        _ => false,
    };
    if !own {
        return Err(shape("choose cards set"));
    }
    // Wrong lowering (scenario mutant): the pick is over the ability
    // controller's hand, not the chooser's own.
    if crate::toggle::on("that-player-pick-from-controller")
        && let ObjSet::Zone { players, .. } = &mut set
    {
        *players = Some(PlayerSet::One(PlayerRef::You));
    }
    let (to, tapped) = match p.to {
        To::Battlefield { tapped } => (None, tapped),
        To::Zone(d) => (Some(destination(d)?), false),
        To::Attached => (
            Some(Destination::BattlefieldAttached(ObjRef::Source)),
            false,
        ),
        To::Yours { tapped } => (Some(Destination::BattlefieldYours), tapped),
        To::Hand | To::Attacking => return Err(shape("choose cards set")),
    };
    let (n, upto) = p.count;
    Ok(Effect::ChooseCards(Box::new(ChooseCards {
        player,
        set,
        n,
        upto,
        to,
        tapped,
    })))
}

/// Whether `a` (a `SetTapped`'s arguments) taps the one object the source is
/// attached to or was last attached to.
pub(super) fn taps_last_known_host(a: &Value) -> bool {
    let o = field(a, "objects");
    let r = args(o);
    kind(o) == Some("One")
        && kind(r) == Some("AttachedToCurrentOrLastKnown")
        && kind(args(r)) == Some("Source")
        && matches!(a.get("tapped"), Some(Value::Bool(true)))
}

/// A `SetTapped` of the source's current-or-last-known host (CR 608.2h,
/// 303.4); any other operation keeps today's lowering.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    (k == "SetTapped" && taps_last_known_host(a))
        .then_some(Ok(Effect::Tap(ObjSet::One(ObjRef::AttachedToSourceLki))))
}

/// Whether the kind `k` is lowered here inside ability `a`: every
/// `ChooseObjects` instruction is a pair [`pair`] takes, every `AnyNumber`
/// count a controller's sacrifice, every last-known host the tap [`effect`] takes.
fn exempt(a: &Value, k: &str) -> bool {
    match k {
        "Operation::ChooseObjects" => super::m1_t15_exempt::all_paired(a),
        // CR 608.2d, 304.4, 307.4: `CanMoveTo` lowers only inside a paired
        // `ChooseObjects` + battlefield `Move` (`matched`).
        "SelectionConstraint::CanMoveTo" => super::m1_t15_exempt::can_move_only_in_paired(a),
        // CR 701.21a, 608.2d: a count of "any number" lowers only as the
        // controller's sacrifice of battlefield permanents.
        "Count::AnyNumber" => super::m1_t15_exempt::any_number_only_in_sacrifice(a),
        // CR 608.2h, 303.4: the reference lowers only as the one tap of it.
        "ObjectRef::AttachedToCurrentOrLastKnown" => super::m1_t15_exempt::host_only_in_tap(a),
        _ => false,
    }
}

fn bare(v: Option<&Value>) -> bool {
    v.is_none_or(|x| matches!(x, Value::Null) || x.arr().is_some_and(<[Value]>::is_empty))
}

/// Whether `dest` is a battlefield arrival under the ability controller's
/// control, untapped, whose one state is "attached to the source" and nothing
/// else about how it enters (CR 303.4h).
fn arrives_attached(dest: &Value) -> bool {
    let Some(b) = dest.get("Battlefield") else {
        return false;
    };
    let a = field(b, "arrival");
    kind(field(field(b, "controller"), "Player")) == Some("AbilityController")
        && field(a, "controller").is_null()
        && bare(a.get("counters"))
        && matches!(a.get("tapped"), None | Some(Value::Null | Value::Bool(false)))
        && matches!(
            field(a, "states").arr(),
            Some([s]) if kind(field(s, "AttachedTo")) == Some("Source") && args(field(s, "AttachedTo")).is_null()
        )
}
