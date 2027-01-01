//! `gx-front::lower::evsubj`: the object a single-object trigger fired for,
//! named inside its own body (CR 603.2, 603.10a, 120.3).
//!
//! A trigger on a creature entering or attacking whose body has it deal damage
//! names the event's object as the damage source (`DamageFrom { source: EventSubject }`), and
//! "that player" for the controller of the object an event is about names the
//! seat the event recorded (`ControllerOf(EventSubject)` lowers to
//! [`PlayerRef::EventSubject`], the controller the object had at the event).
//! Both read the trigger's own single event, so they lower only while the body
//! of a single-object trigger whose runtime row carries that subject is being
//! lowered ([`body`]); in any other body the kind keeps its refusal.
//!
//! When a becomes-a-target trigger listens only for the source itself
//! (`SameObject(Source)`), `EventSubject` in its body is the source (CR 603.2).

use crate::json::Value;
use crate::lower::{Refusal, args, kind, shape};
use core::cell::Cell;
use gx_ir::ability::{ObjectDeed, TriggerEvent};
use gx_ir::dmgtrig::{DamageEvent, Per, Recipients, Subject};
use gx_ir::filter::{Filter, ObjRef, Zone};

std::thread_local! {
    /// Whether the body being lowered belongs to a single zone-change trigger
    /// (its `ControllerOf(EventSubject)` reads `PlayerRef::EventSubject`).
    static IN_BODY: Cell<bool> = const { Cell::new(false) };
    /// Whether the body belongs to another single-object trigger whose object
    /// is read from its event group for live-or-LKI controller (CR 608.2h).
    static IN_OBJ_BODY: Cell<bool> = const { Cell::new(false) };
    /// Whether the event of the body being lowered names one object, of whatever sort ([`named`]).
    static NAMED: Cell<bool> = const { Cell::new(false) };
    /// Whether the body being lowered belongs to a becomes-a-target trigger.
    static IN_TARGET_BODY: Cell<bool> = const { Cell::new(false) };
    /// Whether the body belongs to a "whenever a player casts a spell" trigger, whose event is
    /// about that one spell ([`in_cast_body`]).
    static IN_CAST_BODY: Cell<bool> = const { Cell::new(false) };
    /// Whether it is that of "whenever a player discards a card" ([`in_discard_body`]).
    static IN_DISCARD_BODY: Cell<bool> = const { Cell::new(false) };
    /// Whether it is that of a trigger on a card being put into a graveyard ([`in_graveyard_body`]).
    static IN_GRAVEYARD_BODY: Cell<bool> = const { Cell::new(false) };
    /// Whether it is that of a trigger on an object that leaves the battlefield ([`subject_left`]).
    static LEFT: Cell<bool> = const { Cell::new(false) };
    /// Whether that spell is the source ("when you cast this spell"; [`own_cast`]).
    static OWN_CAST: Cell<bool> = const { Cell::new(false) };
    /// Whether the triggering event's subject is necessarily `ObjRef::Source`.
    static SUBJECT_IS_SOURCE: Cell<bool> = const { Cell::new(false) };
    /// Whether the body belongs to the source's own enters-the-battlefield
    /// trigger (`ZoneChange { to: Battlefield, filter: SameObject(Source) }`,
    /// CR 603.6a), where `EventSubject` is `ObjRef::Source`.
    static SELF_ENTER: Cell<bool> = const { Cell::new(false) };
    /// Whether the body belongs to a trigger of the source's own attack
    /// (`On::Attacks`, whose stack object keeps the defending seat, CR 508.5).
    static SOURCE_ATTACKS: Cell<bool> = const { Cell::new(false) };
    /// Whether the body belongs to a trigger of some creature's attack, whose
    /// event subject is the attacker (its defending seat is kept the same way).
    static ANY_ATTACKS: Cell<bool> = const { Cell::new(false) };
    /// The block pair the body belongs to, as `(it is a "blocks" row, its
    /// creature is the source alone)` (CR 509.3a, 509.3d); [`pair`].
    static PAIR: Cell<Option<(bool, bool)>> = const { Cell::new(None) };
    /// What the attachment the event is about is put on or comes off ([`host`]).
    static HOST: Cell<Option<ObjRef>> = const { Cell::new(None) };
    /// Whether the body belongs to a "whenever enchanted player is attacked"
    /// trigger, whose event player is the enchanted player (CR 508.3b, 303.4).
    static ENCHANTED_ATTACKED: Cell<bool> = const { Cell::new(false) };
    /// Whether the event of the trigger being lowered is a player's attack on a
    /// player, whose event player is the attacker (CR 508.3e; [`naming_attacker`]).
    static ATTACKER_NAMED: Cell<bool> = const { Cell::new(false) };
    /// Whether the event of the trigger being lowered is an attack on players, all of it one event ([`naming_attacker`]).
    static BATCH_ATTACK_PLAYERS: Cell<bool> = const { Cell::new(false) };
    /// Whose step the trigger being lowered waits for the beginning of: `Some(true)` its controller's,
    /// `Some(false)` each player's (CR 603.2b; [`naming_attacker`]).
    static STEP_OF: Cell<Option<bool>> = const { Cell::new(None) };
    /// Whether the filter being lowered is asked only of what the active player controls ([`active_players`]).
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    /// Whether the trigger being lowered is a delayed one that holds one object
    /// its body names ([`holding`]).
    static HOLDS_ONE: Cell<bool> = const { Cell::new(false) };
    /// Whether the body belongs to such a trigger ([`in_held_body`]).
    static IN_HELD: Cell<bool> = const { Cell::new(false) };
    /// Whether the body belongs to a trigger on an attack, a block, a tap, a
    /// leave or a move of the source alone ([`own_event`]).
    static OWN_EVENT: Cell<bool> = const { Cell::new(false) };
}

/// Runs `f`, the lowering of a delayed trigger, with the one object it holds
/// nameable as its event's object when `one` (CR 603.7c): the group of such a
/// trigger is what it holds.
pub(crate) fn holding<T>(one: bool, f: impl FnOnce() -> T) -> T {
    let before = HOLDS_ONE.with(|c| c.replace(one));
    let out = f();
    HOLDS_ONE.with(|c| c.set(before));
    out
}

/// Whether the trigger being lowered names one object it holds ([`holding`]).
pub(crate) fn holds_one() -> bool {
    HOLDS_ONE.with(Cell::get)
}

/// Whether the body being lowered is that of a delayed trigger whose event's
/// object is the one it holds ([`holding`]).
pub(crate) fn in_held_body() -> bool {
    IN_HELD.with(Cell::get)
}

/// Whether the body being lowered belongs to a trigger whose event is about the
/// source and nothing else, so that "it" is the source (CR 603.2).
pub(crate) fn own_event() -> bool {
    OWN_EVENT.with(Cell::get)
}

/// Whether `ev` is about one object that is always the source.
fn about_source(ev: &TriggerEvent) -> bool {
    match ev {
        TriggerEvent::ZoneChange { objects: f, .. }
        | TriggerEvent::Leaves(f)
        | TriggerEvent::LeavesAlive(f)
        | TriggerEvent::BecomesTapped(f)
        | TriggerEvent::BecomesUntapped(f)
        | TriggerEvent::Attacks(f)
        | TriggerEvent::AttacksAlone(f, _)
        | TriggerEvent::NthCounterPut { objects: f, .. }
        | TriggerEvent::Blocks(f) => is_self_source(f),
        _ => false,
    }
}

/// Restores the previous flags when dropped.
struct Guard(bool, bool, bool, bool, bool, bool, bool);

impl Drop for Guard {
    fn drop(&mut self) {
        IN_BODY.with(|c| c.set(self.0));
        IN_OBJ_BODY.with(|c| c.set(self.1));
        IN_TARGET_BODY.with(|c| c.set(self.2));
        SUBJECT_IS_SOURCE.with(|c| c.set(self.3));
        SOURCE_ATTACKS.with(|c| c.set(self.4));
        ANY_ATTACKS.with(|c| c.set(self.5));
        SELF_ENTER.with(|c| c.set(self.6));
    }
}

/// Whether `f` matches only `ObjRef::Source` (modulo tautological `Filter::Any`).
pub(crate) fn is_self_source(f: &Filter) -> bool {
    match f {
        Filter::SameObject(ObjRef::Source) => true,
        Filter::AllOf(xs) => {
            xs.contains(&Filter::SameObject(ObjRef::Source))
                && xs
                    .iter()
                    .all(|x| matches!(x, Filter::Any | Filter::SameObject(ObjRef::Source)))
        }
        _ => false,
    }
}

/// Unwraps per-turn wrappers without unwrapping `Batch` (CR 603.2c).
fn single_event(mut ev: &TriggerEvent) -> &TriggerEvent {
    loop {
        match ev {
            TriggerEvent::OnceEachTurn(inner)
            | TriggerEvent::OnceEver(inner)
            | TriggerEvent::NthEachTurn(inner, _)
            | TriggerEvent::FromNthEachTurn(inner, _)
            | TriggerEvent::NthOfTurn(inner, _)
            | TriggerEvent::PairOther(inner, _) => ev = inner,
            _ => return ev,
        }
    }
}

/// Whether `event` names exactly one object, so a condition on "it" or "that
/// creature" in its body reads one object of the event group (CR 603.2,
/// 608.2h): a zone change, a leave, a tap, an attack or block declaration, a
/// spell cast or copied (the spell or the copy is the subject) and damage with one object
/// named by it (the one source, or the one recipient). Not a turn event (no object), a [`TriggerEvent::Batch`] ("one or
/// more", CR 603.2c) nor damage from or to several objects at once.
pub fn names_one_object(event: &TriggerEvent) -> bool {
    match single_event(event) {
        TriggerEvent::ZoneChange { .. }
        | TriggerEvent::Leaves(_)
        | TriggerEvent::LeavesAlive(_)
        | TriggerEvent::Sacrifices { .. }
        | TriggerEvent::BecomesTapped(_)
        | TriggerEvent::Taps { .. }
        | TriggerEvent::TurnsFaceUp { .. }
        | TriggerEvent::BecomesPlotted(_)
        | TriggerEvent::BecomesUntapped(_)
        | TriggerEvent::Attacks(_)
        | TriggerEvent::AttacksAlone(..)
        | TriggerEvent::AttacksDefender { .. }
        | TriggerEvent::AttacksEnchanted { .. }
        | TriggerEvent::Blocks(_)
        | TriggerEvent::BlocksAttacker(_)
        | TriggerEvent::BecomesBlockedBy(_)
        | TriggerEvent::BecomesBlocked(_)
        | TriggerEvent::AttacksUnblocked(_)
        | TriggerEvent::BecomesMonstrous(_)
        | TriggerEvent::Visited(_)
        | TriggerEvent::Stickered { .. }
        | TriggerEvent::Connives(_)
        | TriggerEvent::Explores(_)
        | TriggerEvent::Fights(_)
        | TriggerEvent::TurnedFaceUp(_)
        | TriggerEvent::CountersPut { .. }
        | TriggerEvent::EachCounterPut { .. }
        | TriggerEvent::Cast { .. }
        | TriggerEvent::Copies { .. }
        | TriggerEvent::CastGiven { .. } => true,
        // The group names the dealing source for a source's trigger (one
        // source unless several deal at once, `Per::Recipient`) and the
        // recipient object for a recipient's (one unless it is dealt to
        // several at once, `Per::Source`).
        TriggerEvent::Damage(d) => match d.subject {
            Subject::Source => d.per != Per::Recipient,
            Subject::Recipient => {
                matches!(d.recipients, Recipients::Objects(_)) && d.per != Per::Source
            }
        },
        _ => false,
    }
}

/// Whether the side the damage trigger `d` is about is surely the one permanent its body names: a
/// recipient object, or a source with a tested kind. A source of any kind may be a spell, whose
/// controller stays refused (`dmgtrig` lowers that source with [`Filter::Any`] only). An event
/// that tests what the recipient is names the recipient in its row (`gx-compile::dmgtrig::row`).
fn names_side(d: &DamageEvent) -> bool {
    let tests_recipient = matches!(&d.recipients, Recipients::Objects(f) if *f != Filter::Any);
    d.subject == Subject::Recipient || (d.sources != Filter::Any && !tests_recipient)
}

/// Runs `f`, the lowering of a trigger's body, with the event's object
/// nameable when `event` is one single-object event (CR 603.2, 608.2h).
pub fn body<T>(event: &TriggerEvent, f: impl FnOnce() -> T) -> T {
    let ev = single_event(event);
    // A trigger inside this body holds nothing of this one's.
    let held = HOLDS_ONE.with(|c| c.replace(false));
    let inside = IN_HELD.with(|c| c.replace(held));
    let own = OWN_EVENT.with(|c| c.replace(about_source(ev)));
    let cast = IN_CAST_BODY.with(|c| c.replace(matches!(ev, TriggerEvent::Cast { .. })));
    let own_cast = matches!(ev, TriggerEvent::Cast { spells, .. } if is_self_source(spells));
    let own_cast = OWN_CAST.with(|c| c.replace(own_cast));
    let thrown = matches!(ev, TriggerEvent::Discarded { .. });
    let thrown = IN_DISCARD_BODY.with(|c| c.replace(thrown));
    let gy = matches!(
        ev,
        TriggerEvent::ZoneChange {
            to: Zone::Graveyard,
            ..
        }
    );
    let gy = IN_GRAVEYARD_BODY.with(|c| c.replace(gy));
    let gone = matches!(
        ev,
        TriggerEvent::ZoneChange {
            from: Some(Zone::Battlefield),
            ..
        } | TriggerEvent::Leaves(_)
            | TriggerEvent::LeavesAlive(_)
    );
    let gone = LEFT.with(|c| c.replace(gone));
    let out = object_scope(ev, held, f);
    LEFT.with(|c| c.set(gone));
    IN_GRAVEYARD_BODY.with(|c| c.set(gy));
    IN_DISCARD_BODY.with(|c| c.set(thrown));
    OWN_CAST.with(|c| c.set(own_cast));
    IN_CAST_BODY.with(|c| c.set(cast));
    HOLDS_ONE.with(|c| c.set(held));
    IN_HELD.with(|c| c.set(inside));
    OWN_EVENT.with(|c| c.set(own));
    out
}

/// [`body`] with the event's object nameable; `held`: the trigger holds one
/// object, which is then the one it names.
fn object_scope<T>(ev: &TriggerEvent, held: bool, f: impl FnOnce() -> T) -> T {
    let zc = matches!(ev, TriggerEvent::ZoneChange { .. });
    let one = names_one_object(ev);
    let obj = held
        || one
            && match ev {
                TriggerEvent::ZoneChange { .. }
                | TriggerEvent::Cast { .. }
                | TriggerEvent::Copies { .. }
                | TriggerEvent::CastGiven { .. } => false,
                TriggerEvent::Damage(d) => names_side(d),
                _ => true,
            };
    let target = matches!(
        ev,
        TriggerEvent::BecomesTarget { .. }
            | TriggerEvent::PlayerBecomesTarget { .. }
            | TriggerEvent::Activated { .. }
    );
    let self_subj = matches!(
        ev,
        TriggerEvent::BecomesTarget { objects, .. } if is_self_source(objects)
    );
    let source_attacks = matches!(
        ev,
        TriggerEvent::Attacks(f)
            | TriggerEvent::AttacksAlone(f, _)
            | TriggerEvent::BecomesBlocked(f)
            | TriggerEvent::AttacksUnblocked(f)
            if is_self_source(f)
    );
    let any_attacks = matches!(
        ev,
        TriggerEvent::Attacks(_)
            | TriggerEvent::AttacksAlone(..)
            | TriggerEvent::BecomesBlocked(_)
            | TriggerEvent::AttacksUnblocked(_)
    );
    let self_enter = matches!(
        ev,
        TriggerEvent::ZoneChange { to: Zone::Battlefield, objects, .. } if is_self_source(objects)
    );
    let _guard = Guard(
        IN_BODY.with(|c| c.replace(zc)),
        IN_OBJ_BODY.with(|c| c.replace(obj)),
        IN_TARGET_BODY.with(|c| c.replace(target)),
        SUBJECT_IS_SOURCE.with(|c| c.replace(self_subj)),
        SOURCE_ATTACKS.with(|c| c.replace(source_attacks)),
        ANY_ATTACKS.with(|c| c.replace(any_attacks)),
        SELF_ENTER.with(|c| c.replace(self_enter)),
    );
    let pair = match ev {
        TriggerEvent::Blocks(o) | TriggerEvent::BlocksAttacker(o) => {
            Some((true, is_self_source(o)))
        }
        TriggerEvent::BecomesBlockedBy(o) => Some((false, is_self_source(o))),
        _ => None,
    };
    let before = PAIR.with(|c| c.replace(pair));
    let named = NAMED.with(|c| c.replace(one || held || target));
    let host = HOST.with(|c| c.replace(host_of(ev)));
    let out = enchanted_scope(ev, f);
    HOST.with(|c| c.set(host));
    NAMED.with(|c| c.set(named));
    PAIR.with(|c| c.set(before));
    out
}

/// What an attachment is put on or comes off, or a creature does something to, as the body of `ev` names it (CR
/// 603.2). Of one that comes off that is what the source was attached to as it did (CR 603.10c), whatever it is on
/// by now.
fn host_of(ev: &TriggerEvent) -> Option<ObjRef> {
    match ev {
        TriggerEvent::BecomesAttached { .. }
        | TriggerEvent::ActsOn { .. }
        | TriggerEvent::Exploits(_) => Some(ObjRef::EventOther),
        TriggerEvent::BecomesUnattached(f) if is_self_source(f) => Some(ObjRef::AttachedToSource),
        _ => None,
    }
}

/// "That creature" in the body of "whenever this becomes attached to a creature" ([`host_of`]).
pub(crate) fn host() -> Option<ObjRef> {
    HOST.with(Cell::get)
}

/// Runs `f` with [`enchanted_attacked`] set when `ev` is the enchanted player's attack.
fn enchanted_scope<T>(ev: &TriggerEvent, f: impl FnOnce() -> T) -> T {
    let on = matches!(
        ev,
        TriggerEvent::AttacksEnchantedPlayer { .. } | TriggerEvent::AttacksEnchanted { .. }
    );
    let before = ENCHANTED_ATTACKED.with(|c| c.replace(on));
    let out = f();
    ENCHANTED_ATTACKED.with(|c| c.set(before));
    out
}

/// Whether the body being lowered is that of "whenever enchanted player is
/// attacked": "that player" is the player the source is attached to.
pub fn enchanted_attacked() -> bool {
    ENCHANTED_ATTACKED.with(Cell::get)
}

/// Whether we are lowering the body of a `Batch` `Attack` (`per: Whole`) trigger over players.
pub(super) fn batch_attack_players() -> bool {
    BATCH_ATTACK_PLAYERS.with(Cell::get)
}

/// Runs `f`, the lowering of the body of a trigger on the `EventSpec` `ev`, with
/// the attacking player as its event's player when `ev` is "whenever a player
/// attacks [a player]" (CR 508.3e): a batch of one attacked player whose attack
/// names who attacks (`by`). One that names nobody ("whenever [a player] is
/// attacked", CR 508.3b) has the attacked player as its event's player.
pub fn naming_attacker<T>(ev: &Value, f: impl FnOnce() -> T) -> T {
    let by = |b: &Value| {
        super::lanes::m1p_combat::per_player(b)
            && b.get("event")
                .and_then(|e| e.get("Attack")?.get("by"))
                .is_some_and(|x| !x.is_null())
    };
    // CR 508.3d: "whenever a player attacks" names that player only.
    let declares = |p: &Value| p.get("event").and_then(Value::str) == Some("Attacks");
    let named = ev.get("Batch").is_some_and(by) || ev.get("Player").is_some_and(declares);
    let turn = ev.get("Turn").and_then(|t| t.get("players"));
    let batch_attack = ev
        .get("Batch")
        .and_then(|b| b.get("event")?.get("Attack"))
        .is_some();
    let step = turn
        .and_then(|p| match kind(p) {
            Some("All") => Some(false),
            Some("One") if kind(args(p)) == Some("AbilityController") => Some(true),
            _ => None,
        })
        .or_else(|| batch_attack.then_some(false));
    let step = STEP_OF.with(|c| c.replace(step));
    let whole_players = ev.get("Batch").is_some_and(|b| {
        b.get("per").and_then(Value::str) == Some("Whole")
            && b.get("event")
                .and_then(|e| e.get("Attack")?.get("defenders")?.get("Players"))
                .is_some_and(|p| kind(p) == Some("All"))
    });
    let before = ATTACKER_NAMED.with(|c| c.replace(named));
    let before_batch = BATCH_ATTACK_PLAYERS.with(|c| c.replace(whole_players));
    let own = OWN_EVENT.with(|c| c.replace(c.get() || entry_of_source(ev)));
    let (source, any) = attack_of(ev);
    let source = SOURCE_ATTACKS.with(|c| c.replace(source));
    let any = ANY_ATTACKS.with(|c| c.replace(any));
    let out = f();
    SOURCE_ATTACKS.with(|c| c.set(source));
    ANY_ATTACKS.with(|c| c.set(any));
    OWN_EVENT.with(|c| c.set(own));
    BATCH_ATTACK_PLAYERS.with(|c| c.set(before_batch));
    ATTACKER_NAMED.with(|c| c.set(before));
    STEP_OF.with(|c| c.set(step));
    out
}

/// Whether the `EventSpec` `ev` is an attack of the source, and of one creature: a condition on it may name that
/// attacker's defending player, as the body may (CR 508.5, 603.4).
fn attack_of(ev: &Value) -> (bool, bool) {
    let o = ev.get("Object").unwrap_or(&Value::Null);
    let any = matches!(
        o.get("event").and_then(Value::str),
        Some("Attacks" | "BecomesBlocked" | "AttacksAndIsNotBlocked")
    );
    let who = o.get("objects").unwrap_or(&Value::Null);
    let own = kind(who) == Some("SameObject") && kind(args(who)) == Some("Source");
    (any && own, any)
}

/// Runs `f`, the lowering of a filter asked of the source when `own`, else of what "that player" controls: of the
/// active player alone, in a trigger on a step of its controller's or of each player's turn (CR 603.2b, 102.1),
/// or on an attack trigger naming the attacking player (CR 508.1a).
pub(super) fn active_players<T>(own: bool, f: impl FnOnce() -> T) -> T {
    let active = STEP_OF.with(Cell::get) == Some(own) || (!own && ATTACKER_NAMED.with(Cell::get));
    let before = ACTIVE.with(|c| c.replace(active));
    let out = f();
    ACTIVE.with(|c| c.set(before));
    out
}

/// [`active_players`] for a filter asked of the object `o`: the source.
pub(super) fn of_object<T>(o: ObjRef, f: impl FnOnce() -> T) -> T {
    if o == ObjRef::Source {
        active_players(true, f)
    } else {
        f()
    }
}

/// Whether the filter being lowered is asked only of what the active player controls ([`active_players`]).
pub(super) fn of_active_player() -> bool {
    ACTIVE.with(Cell::get)
}

/// Whether the `EventSpec` `ev` is the source's own entry from some zones, so that "it" in its condition is the
/// source (CR 603.2).
fn entry_of_source(ev: &Value) -> bool {
    ev.get("ZoneChangeFromElsewhere")
        .and_then(|z| z.get("objects"))
        .is_some_and(|o| kind(o) == Some("SameObject") && kind(args(o)) == Some("Source"))
}

/// Whether "that player" of the body being lowered is the attacking player
/// ([`naming_attacker`]).
pub fn attacker_named() -> bool {
    ATTACKER_NAMED.with(Cell::get)
}

/// The block pair of the body being lowered: `(a "blocks" row, its creature
/// is the source alone)` (CR 509.3a, 509.3d); `None` outside one.
pub fn pair() -> Option<(bool, bool)> {
    PAIR.with(Cell::get)
}

/// Whether the body being lowered is a single-object trigger's (group-carrying).
pub fn in_body() -> bool {
    IN_BODY.with(Cell::get) || IN_OBJ_BODY.with(Cell::get)
}

/// Whether "it" of the body being lowered is one object of the trigger's event: a permanent, a spell or a
/// source of damage (CR 603.2). What is read of one that has left is what it last was (CR 608.2h).
pub(super) fn named() -> bool {
    NAMED.with(Cell::get)
}

/// Whether the body being lowered is a cast trigger's, whose event subject is the spell.
/// The spell is no permanent, so each form that names it says so (CR 603.2, 608.2h).
pub fn in_cast_body() -> bool {
    IN_CAST_BODY.with(Cell::get)
}

/// Whether the body being lowered is that of a trigger on one card's discard, whose event subject
/// is that card where the discard put it (CR 603.10, 701.9a): the trigger does not look back.
pub fn in_discard_body() -> bool {
    IN_DISCARD_BODY.with(Cell::get)
}

/// Whether the body being lowered belongs to a trigger on a card being put into a graveyard.
pub fn in_graveyard_body() -> bool {
    IN_GRAVEYARD_BODY.with(Cell::get)
}

/// Whether the body being lowered is that of a trigger of the source's own cast (CR 601.2i).
pub fn own_cast() -> bool {
    OWN_CAST.with(Cell::get)
}

/// Whether the body belongs to a zone-change trigger (reads `ctx.event_a`).
pub fn in_zone_change_body() -> bool {
    IN_BODY.with(Cell::get)
}

/// Whether the event's object has left the battlefield: what it was there no longer changes (CR 603.10a,
/// 608.2h).
pub(crate) fn subject_left() -> bool {
    LEFT.with(Cell::get)
}

/// Whether the body belongs to a non-zone-change single-object trigger
/// (reads live-or-LKI controller from the event group, CR 608.2h).
pub fn in_obj_body() -> bool {
    IN_OBJ_BODY.with(Cell::get)
}

/// Runs `f`, the lowering of a text that names an object beside its event's ([`in_target_body`]).
pub(super) fn beside<T>(f: impl FnOnce() -> T) -> T {
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            IN_TARGET_BODY.with(|c| c.set(self.0));
        }
    }
    let _back = Back(IN_TARGET_BODY.with(|c| c.replace(true)));
    f()
}

/// Whether the body being lowered is a becomes-a-target trigger's, whose
/// event stack object is the targeting spell or ability (CR 115.1, 603.2).
pub fn in_target_body() -> bool {
    IN_TARGET_BODY.with(Cell::get)
}

/// Whether the body being lowered is a self-only becomes-a-target trigger
/// whose `EventSubject` is necessarily `ObjRef::Source` (CR 603.2).
pub fn subject_is_source() -> bool {
    SUBJECT_IS_SOURCE.with(Cell::get)
}

/// Whether the body being lowered is the source's own enters-the-battlefield
/// trigger (`ZoneChange` to battlefield of `Source`, CR 603.6a).
pub fn self_enter() -> bool {
    SELF_ENTER.with(Cell::get)
}

/// Whether the body being lowered is the trigger of the source's own attack
/// ("whenever this creature attacks", "becomes blocked", "attacks and isn't blocked"),
/// whose defending player the stack object keeps after the source leaves combat
/// (CR 508.5, 509.3c, 509.3g, 113.7a).
pub fn source_attacks() -> bool {
    SOURCE_ATTACKS.with(Cell::get)
}

/// Whether the body being lowered is the trigger of one creature's attack
/// ("whenever a creature you control attacks", or becomes blocked or is not), whose event subject is that
/// attacker and whose stack object keeps its defending seat (CR 508.5).
pub fn attacker_event() -> bool {
    ANY_ATTACKS.with(Cell::get)
}

/// Refuses the trigger `x` on `event`, a player who becomes a target, when it names that player: the
/// event's player is who targets, not "that player". So too one on a card revealed as it is drawn that names it.
pub(super) fn names_no_targeted_player(event: &TriggerEvent, x: &Value) -> Result<(), Refusal> {
    match event {
        TriggerEvent::PlayerBecomesTarget { .. } if holds(x, "EventSubject") => {
            Err(shape("the player that becomes the target"))
        }
        // The subject of the event as the parser has it is the card; here it is the permanent whose rule it is.
        TriggerEvent::ActsOn {
            deed: ObjectDeed::RevealsDrawn,
            ..
        } if holds(x, "EventSubject") => Err(shape("the card revealed as it was drawn")),
        _ => Ok(()),
    }
}

/// Whether a node of kind `k` is anywhere in `v`.
fn holds(v: &Value, k: &str) -> bool {
    kind(v) == Some(k)
        || match v {
            Value::Arr(xs) => xs.iter().any(|x| holds(x, k)),
            Value::Obj(m) => m.iter().any(|(_, x)| holds(x, k)),
            _ => false,
        }
}
