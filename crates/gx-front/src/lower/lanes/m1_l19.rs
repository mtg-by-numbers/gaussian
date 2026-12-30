//! `gx-front::lower::lanes::m1_l19`: the M1L-19 lane's lowering: the object a
//! move made, read by a later instruction (CR 400.7, 400.7e, 603.10a, 608.2c).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | `Result { phase: After, result: r, index: 0 }` of an earlier `Move` of one target `i` to exile, a graveyard or the battlefield | `ObjRef::TargetBecame(i)` | 400.7, 608.2c |
//! | `Result { phase: After, result: r, index: 0 }` of a `Move` of one target made by the action of a `PayCost`, read in the `then` of an `If` on `PaymentChosen` of that payment | `ObjRef::TargetBecame(i)` | 118.1, 400.7, 608.2c |
//! | `Result { phase: Before \| After, result: r, index: 0 }` of an earlier `Move` of one target `i`, a card in a graveyard, to a hand | `ObjRef::Target(i)` | 608.2c |
//! | `If` after an `Optional` body whose move of one target `i` it reads | the `If` inside the body, its `Result` as `ObjRef::TargetBecame(i)` (`m1_l19_fold`) | 608.2c |
//! | `Result { phase: After }` in a gift's promised or unpromised `Spell` branch | the same, per branch (`branch`, asked by `lower::gift`) | 702.174a, 608.2c |
//! | `Result { phase: After, result: r, index: 0 }` of an earlier `Move` of the one card a reveal of the top card showed (`Observed`) to the battlefield | `ObjRef::Returned(n)`, in the body and in a delayed trigger it creates (`m1p_delayed`) | 701.20a, 400.7, 603.7c, 608.2c |
//! | `Result { phase: After, result: r, index: 0 }` of an earlier amass (`Keyword { Amass }`) | `ObjRef::Picked(n)`, the Army the amass chose, counted among the body's picks (`m1_l19_made::amass_result`) | 701.47a, 608.2c |
//! | `Result { phase: After }` in a spree mode's `Spell` | the same, per mode (`branch`, asked by `lower::spree`) | 702.172a, 608.2c |
//! | `AuraAfterEnchantedLeft { aura: Source, host: EventSubject }` | `ObjRef::SourceBecame` | 400.7, 603.10a, 704.5m |
//! | `EventDestination`, or `Query { index: 0, InZone(One(EventDestination), z) }`, in a trigger of the source's own move to a graveyard or exile `z` | `ObjRef::SourceBecame` | 400.7e, 603.6, 603.10a |
//! | the same, in a trigger of another object's move from the battlefield to `z`, or of its sacrifice | `ObjRef::EventDestination` | 400.7e, 603.6c, 603.10a, 701.21a |
//! | `One(` the same `)`, in a trigger of a move to `z` from a library or from anywhere | `ObjSet::EventGroup`: that trigger does not look back, so its object is the card in `z`; without the `One`, `ObjRef::EventSubject` | 603.6c, 603.10 |
//!
//! The release names the moving instruction by its `result` id; the IR names
//! the target the move named. The `ability` hook resolves every id of a spell,
//! a trigger or an activated ability's own body before the shared lowering
//! runs, as the "this way" lane does (`m1_thisway`): it walks the body's
//! instructions in order (into the bodies of an `If`), notes each `Move` of one
//! target, and hands the shared lowering a copy of the ability whose `Result`
//! nodes carry that target in a `became` member. The `obj_ref` hook reads the
//! member; a `Result` without one (no such instruction, a later object of the
//! result, a move to a hidden zone, a move of anything but one target) refuses
//! `shape:result after`, a `Result` before the move `shape:result before`, and
//! an Aura read for any other host `shape:aura after`.
//!
//! A trigger of the source's own leaving to a graveyard (it dies) or to exile
//! names the object its event made as the card the source became: both zones
//! are public, so the trigger can find the new object (CR 400.7e). The
//! `ability` hook marks those nodes (`became` set to the source) when the
//! ability's event is such a move. "When this dies or is put into exile" is
//! split by `anyof` before the `ability` hook runs (`dedup::push_ability`), so
//! each half reaches the `triggered` hook alone, as a plain self-move, and is
//! marked there. A trigger of another object's move from the battlefield to a
//! graveyard or exile ("when enchanted creature dies") marks the same nodes as
//! `ObjRef::EventDestination`: the compiler reads it with `FOLLOW` on the
//! event's subject, which finds the new object only while it is still in that
//! zone (CR 400.7, 400.7e, 603.10a). In any other ability they keep their
//! refusal.
//!
//! A move to a hidden zone leaves no object a later instruction can find (CR
//! 400.2, 400.7): a move to a library refuses. A move to a hand is read as the
//! target itself, before or after it, only when the target is announced as a
//! card in a graveyard: it has the same characteristics in the hand (a test of
//! its subtype after the move). A permanent may have others there (its colours
//! changed, or it was a copy; CR 400.7, 608.2h), so one from any other zone
//! keeps the refusal `shape:result before`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::m1_thisway::{Swap, body_map_with, modal_map, own_ins, with};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::ability as lower_ability;
use crate::lower::{args, kind, shape};
use gx_ir::ability::Ability;
use gx_ir::filter::{ObjRef, ObjSet};

/// This lane's hooks: each set hook is asked before the shared lowering, and its `None` leaves today's lowering
/// and refusal. [`ability`] is asked by name, before a word of targets is spread (`xrun::hook`).
pub const HOOKS: Hooks = Hooks {
    triggered: Some(triggered),
    obj_ref: Some(obj_ref),
    set: Some(set),
    ..Hooks::NONE
};

/// The member a resolved `Result` carries: the target its move named.
const BECAME: &str = "became";

/// The target whose move made the object that the marked node `v` names, and the result of that move.
pub(super) fn became(v: &Value) -> Option<(u8, &Value)> {
    let i = v.get(BECAME)?.int()?;
    Some((u8::try_from(i).ok()?, args(v).get("result")?))
}

/// The member a `Before` `Result` of a move from a graveyard to a hand carries:
/// the target moved.
const BEFORE: &str = "before";

/// The member an event-destination node of a self-dying trigger carries.
const OF_SOURCE: &str = "became_source";

/// The member an event-destination node of another object's leaving carries.
const OF_EVENT: &str = "became_event";

/// The member an event-destination node carries in a trigger of another card's
/// move to a graveyard or exile that does not look back (CR 603.10): its object
/// is that card as it is there.
const ARRIVED: &str = "arrived";

/// Whether `x` carries one of the marks.
fn marked(x: &Value) -> bool {
    [OF_SOURCE, OF_EVENT, ARRIVED].iter().any(|k| x.get(k).is_some())
}

/// The one card a trigger that does not look back is about (CR 603.6c, 603.10),
/// where its move put it.
fn set(v: &Value) -> Answer<ObjSet> {
    let arrived = kind(v) == Some("One") && args(v).get(ARRIVED).is_some();
    arrived.then_some(Ok(ObjSet::EventGroup))
}

/// An ability whose body reads what an earlier move made: lowered from a copy
/// whose `Result` nodes carry the target; `None` for any other.
pub(in crate::lower) fn ability(a: &Value) -> Answer<Ability> {
    let to = self_leaves(a);
    if !refers(a, to) {
        return None;
    }
    let of = targets_marked(a);
    // Each mode of a modal ability is a body of its own (CR 700.2).
    let own = body_map_with(&of, &|i, _| walk(i, &mut Seen::new(), to));
    match own.and_then(|own| own.map_or_else(|| modal_map(&of, rewrite), |new| Ok(Some(new)))) {
        Ok(Some(copy)) => {
            let since = crate::fields::mark();
            let lowered = lower_ability(&copy);
            if lowered.is_ok() {
                // The copy's marked `Result` nodes the lowering read are the original's (#3536).
                crate::fields::read_rewritten(since, a, &copy);
                super::m1_l19_fold::credit(since, own_ins(a), own_ins(&copy));
            }
            Some(lowered)
        }
        Ok(None) => None,
        Err(e) => Some(Err(e)),
    }
}

/// One alternative `ev` of a split "dies or is put into exile" trigger (CR
/// 603.2c): its body lowered from a copy whose event destinations are marked
/// when `ev` is the source's own move to a graveyard or exile.
fn triggered(x: &Value, ev: &Value) -> Answer<Ability> {
    let to = moved_to(ev)?;
    let a = Value::Obj(vec![
        ("args".into(), with(x, "event", ev.clone())),
        ("kind".into(), Value::Str("Triggered".into())),
    ]);
    if !refers(&a, Some(to)) {
        return None;
    }
    match body_map_with(&targets_marked(&a), &|i, _| walk(i, &mut Seen::new(), Some(to))) {
        Ok(Some(copy)) => {
            let since = crate::fields::mark();
            let lowered = lower_ability(&copy);
            if lowered.is_ok() {
                // #3536: as [`ability`]'s, on the half `a` of the split trigger.
                crate::fields::read_rewritten(since, &a, &copy);
                super::m1_l19_fold::credit(since, own_ins(&a), own_ins(&copy));
            }
            Some(lowered)
        }
        Ok(None) => None,
        Err(e) => Some(Err(e)),
    }
}

/// A gift's promised or unpromised `Spell` branch (CR 702.174a) with the
/// `Result` nodes of its own moves marked, as the spell's own are; `None` when
/// it reads none. Each branch is a body of its own, lowered by the gift family.
pub(in crate::lower) fn branch(spell: &Value) -> Swap<Value> {
    if !refers(spell, None) {
        return Ok(None);
    }
    body_map_with(&targets_marked(spell), &|i, _| rewrite(i))
}

/// An `ObjectRef` that names the object a move made.
fn obj_ref(v: &Value) -> Answer<ObjRef> {
    match kind(v) {
        Some("Result") => Some(result(v)),
        Some("Query" | "EventDestination") if v.get(OF_SOURCE).is_some() => {
            Some(Ok(ObjRef::SourceBecame))
        }
        // CR 400.7e: `FOLLOW` on the resolving trigger's subject.
        Some("Query" | "EventDestination") if v.get(OF_EVENT).is_some() => {
            // Wrong lowering (scenario mutant): the trigger's own source card.
            Some(Ok(if crate::toggle::on("event-destination-reads-source") {
                ObjRef::SourceBecame
            } else {
                ObjRef::EventDestination
            }))
        }
        // CR 603.10: that trigger looks at the card where it is now.
        Some("Query" | "EventDestination") if v.get(ARRIVED).is_some() => {
            Some(Ok(ObjRef::EventSubject))
        }
        Some("AuraAfterEnchantedLeft") => Some(aura(args(v))),
        _ => None,
    }
}

/// The node of the card that the source of an ability became as the cost was paid, [`ObjRef::SourceBecame`]
/// (CR 400.7j).
pub(super) fn source_moved() -> Value {
    let member = |k: &str, v: Value| (k.to_owned(), v);
    Value::Obj(vec![
        member("kind", Value::Str("Result".into())),
        member("args", Value::Obj(vec![member("phase", Value::Str("After".into()))])),
        member(OF_SOURCE, Value::Bool(true)),
    ])
}

/// The object a resolved `Result` node names.
fn result(v: &Value) -> Result<ObjRef, crate::lower::Refusal> {
    // CR 400.7j: the source's own card where the move of it put it.
    if v.get(OF_SOURCE).is_some() {
        return Ok(ObjRef::SourceBecame);
    }
    // CR 608.2c: the card a move from a graveyard to a hand took, as it was
    // before it moved: the target itself, whose characteristics a hand keeps.
    // Read after the move ("if that card is a Goblin card") it is the same card.
    if let Some(i) = v.get(BEFORE).and_then(Value::int) {
        // Wrong lowering (scenario mutant): the card is read as the source.
        if crate::toggle::on("hand-read-uses-source") {
            return Ok(ObjRef::Source);
        }
        return u8::try_from(i).map(ObjRef::Target).map_err(|_| shape("result before"));
    }
    if args(v).get("phase").and_then(Value::str) != Some("After") {
        return Err(shape("result before"));
    }
    if let Some(n) = v.get(MANIFESTED).and_then(Value::int) {
        return u8::try_from(n)
            .map(ObjRef::Manifested)
            .map_err(|_| shape("result after"));
    }
    if let Some(n) = v.get(EXILED).and_then(Value::int) {
        return u8::try_from(n)
            .map(ObjRef::Exiled)
            .map_err(|_| shape("result after"));
    }
    if let Some(n) = v.get(RETURNED).and_then(Value::int) {
        return u8::try_from(n)
            .map(ObjRef::Returned)
            .map_err(|_| shape("result after"));
    }
    if let Some(n) = v.get(PICKED).and_then(Value::int) {
        return u8::try_from(n)
            .map(ObjRef::Picked)
            .map_err(|_| shape("result after"));
    }
    v.get(BECAME)
        .and_then(Value::int)
        .and_then(|i| u8::try_from(i).ok())
        // Wrong lowering (scenario mutant): the object made is read as the source.
        .map(|i| if crate::toggle::on("move-read-uses-source") { ObjRef::Source } else { ObjRef::TargetBecame(i) })
        .ok_or_else(|| shape("result after"))
}

/// CR 400.7, 603.10a: the Aura's own card after the host it enchanted left,
/// read by the trigger of that host's leaving (the event subject).
fn aura(a: &Value) -> Result<ObjRef, crate::lower::Refusal> {
    let of = |k: &str| a.get(k).and_then(|x| x.get("kind")).and_then(Value::str);
    if of("aura") == Some("Source") && of("host") == Some("EventSubject") {
        Ok(ObjRef::SourceBecame)
    } else {
        Err(shape("aura after"))
    }
}

/// Whether `v` holds a `Result` after a move that no `became` member resolves,
/// or (`to`, the zone the source left to) an event destination no mark names.
fn refers(v: &Value, to: Leaves) -> bool {
    match v {
        Value::Obj(m) => {
            (kind(v) == Some("Result")
                && match args(v).get("phase").and_then(Value::str) {
                    Some("After") => {
                        v.get(BECAME).is_none()
                            && v.get(OF_SOURCE).is_none()
                            && v.get(BEFORE).is_none()
                            && v.get(MANIFESTED).is_none()
                            && v.get(EXILED).is_none()
                            && v.get(RETURNED).is_none()
                            && v.get(PICKED).is_none()
                    }
                    _ => v.get(BEFORE).is_none(),
                })
                || to.is_some_and(|z| of_source(v, z.zone).is_some_and(|x| !marked(x)))
                || m.iter().any(|(_, x)| refers(x, to))
        }
        Value::Arr(xs) => xs.iter().any(|x| refers(x, to)),
        _ => false,
    }
}

/// The zone the trigger's event moved an object to, and whether that object is
/// the source itself; `None` for an ability of any other event.
type Leaves = Option<Moved>;

/// What [`Leaves`] holds.
#[derive(Clone, Copy)]
struct Moved {
    zone: &'static str,
    /// The mark of its references: whose move it was ([`OF_SOURCE`], [`OF_EVENT`], [`ARRIVED`]).
    key: &'static str,
}

/// `v` itself when it is an object reference to the object the triggering
/// event made: a bare `EventDestination`, or the query for the one object it
/// became in `zone`, the zone the event moved the source to.
fn of_source<'v>(v: &'v Value, zone: &str) -> Option<&'v Value> {
    let a = args(v);
    let query = kind(v) == Some("Query")
        && a.get("index").and_then(Value::int) == Some(0)
        && a.get("objects").is_some_and(|o| {
            let one = args(o).get("objects").unwrap_or(&Value::Null);
            kind(o) == Some("InZone")
                && args(o).get("zone").and_then(Value::str) == Some(zone)
                && kind(one) == Some("One")
                && kind(args(one)) == Some("EventDestination")
        });
    (query || kind(v) == Some("EventDestination")).then_some(v)
}

/// The zone of the ability's event when that event is its source's own move
/// to a graveyard (it dies, CR 700.4) or to exile, through a presentation
/// wrapper.
fn self_leaves(a: &Value) -> Leaves {
    let x = args(a);
    match kind(a) {
        Some("WithPresentation") => self_leaves(x.get("ability").unwrap_or(&Value::Null)),
        Some("Triggered") => moved_to(x.get("event")?),
        _ => None,
    }
}

/// Whether `who` names only the source itself: `SameObject(Source)`, or
/// `AllOf` containing `SameObject(Source)` and otherwise only tautological
/// `OwnedBy(All)` ("put into any graveyard", CR 108.3).
pub(in crate::lower) fn is_self_object(who: &Value) -> bool {
    let same_src = |v: &Value| kind(v) == Some("SameObject") && kind(args(v)) == Some("Source");
    let owned_all = |v: &Value| kind(v) == Some("OwnedBy") && kind(args(v)) == Some("All");
    if same_src(who) {
        return true;
    }
    kind(who) == Some("AllOf")
        && args(who).arr().is_some_and(|xs| {
            xs.iter().any(same_src) && xs.iter().all(|x| same_src(x) || owned_all(x))
        })
}

/// The public zone, `Graveyard` or `Exile`, an event `ev` moved an object to,
/// where a trigger finds the new object (CR 400.7e); a move to a hand or a
/// library leaves none (CR 400.7). The source's own move may come from
/// anywhere; another object's comes from the battlefield, where the trigger's
/// subject was a permanent, or from a library or anywhere, where the trigger
/// looks at the card after the move (603.6c).
///
/// A sacrifice moves a permanent from the battlefield to its owner's graveyard (CR 701.21a), the
/// source or another one.
fn moved_to(ev: &Value) -> Leaves {
    if let Some(c) = ev.get("Caused").and_then(|c| c.get("event")) {
        return moved_to(c);
    }
    if let Some(f) = ev.get("Filtered").and_then(|f| f.get("event")) {
        return moved_to(f);
    }
    if let Some(p) = ev.get("Player") {
        let sacrificed = p.get("event").and_then(Value::str) == Some("Sacrifices");
        let own = p.get("objects").is_some_and(is_self_object);
        let key = if own { OF_SOURCE } else { OF_EVENT };
        return sacrificed.then_some(Moved { zone: "Graveyard", key });
    }
    // "From anywhere other than the battlefield" is a card's move (CR 603.6c).
    let elsewhere = ev.get("ZoneChangeFromElsewhere");
    let z = elsewhere.or_else(|| ev.get("ZoneChange"))?;
    let who = z.get("objects").unwrap_or(&Value::Null);
    // From anywhere is a null; an origin of another form is not read.
    let from = z.get("from").filter(|f| !f.is_null());
    let key = match from.map(Value::str) {
        Some(None) => return None,
        _ if is_self_object(who) => OF_SOURCE,
        Some(Some("Battlefield")) => OF_EVENT,
        None | Some(Some("Library")) => ARRIVED,
        Some(Some(_)) => return None,
    };
    let zone = match z.get("to").and_then(Value::str)? {
        "Graveyard" => "Graveyard",
        "Exile" => "Exile",
        _ => return None,
    };
    Some(Moved { zone, key })
}

/// A move seen so far: the `result` id of its instruction, the target it
/// moved, and whether it moved it from a graveyard to a hand (no object a later
/// instruction can find; the card itself is read).
///
/// The third member is [`MOVE`], [`HAND`], [`MADE`] for a manifest, cloak or
/// manifest dread (CR 701.40a, 701.58a, 701.62a), or [`EXILED_TOP`] for a
/// single-card top-of-library exile (CR 406.1, 406.2, 608.2c): the second then
/// counts it among the body's such instructions.
type Seen = Vec<(i64, u8, u8)>;

/// A move whose object a later instruction reads where it went.
const MOVE: u8 = 0;
/// A move from a graveyard to a hand.
const HAND: u8 = 1;
/// A manifest, cloak or manifest dread of one card.
const MADE: u8 = 2;
/// A face-up exile of the top card of a library.
const EXILED_TOP: u8 = 3;
/// A return of the source, or of the object an event moved, to the battlefield.
const RETURN: u8 = 4;
/// A one-object choice of a permanent that a later instruction reads
/// (`crate::lower::picks`, CR 608.2c, 608.2d).
const PICKED_ONE: u8 = 5;
/// A face-up exile of the source, or of the card its own event made.
const SELF: u8 = 6;

/// The member a `Result` after such a choice carries: its place among the
/// body's picks, read as `ObjRef::Picked`.
const PICKED: &str = "picked";

/// The member a `Result` after a manifest carries: its place among the body's
/// manifests, read as `ObjRef::Manifested`.
const MANIFESTED: &str = "manifested";

/// The member a `Result` after a single-card top-of-library exile carries: its
/// place among the body's such exiles, read as `ObjRef::Exiled`.
const EXILED: &str = "exiled";

/// The member a `Result` after a return of one object to the battlefield
/// carries: its place among the body's such returns, read as
/// `ObjRef::Returned` (CR 400.7, 608.2c).
const RETURNED: &str = "returned";

/// The body's instructions with every resolvable `Result` marked.
fn rewrite(ins: &[Value]) -> Swap<Vec<Value>> {
    walk(ins, &mut Seen::new(), None)
}

/// `ins` with each instruction's `Result` nodes marked against the moves
/// before it; an instruction's own move is noted after its references.
fn walk(ins: &[Value], seen: &mut Seen, to: Leaves) -> Swap<Vec<Value>> {
    let folded = super::m1_l19_fold::fold_optional(ins);
    let mut changed = folded.is_some();
    let ins = folded.as_deref().unwrap_or(ins);
    let mut out = ins.to_vec();
    // The moves of each payment made so far: `(its result id, moves)`.
    let mut paid: Vec<(i64, Seen)> = Vec::new();
    for (j, inst) in ins.iter().enumerate() {
        let gate = paid_gate(inst).and_then(|k| paid.iter().find(|(id, _)| *id == k));
        let marked = match gate {
            Some((_, moves)) => mark(inst, &[seen.as_slice(), moves].concat(), to)?,
            None => mark(inst, seen, to)?,
        };
        if let Some(new) = marked {
            out[j] = new;
            changed = true;
        }
        if let Some((id, slot, hand)) = moved_target(inst) {
            seen.push((id, slot, u8::from(hand)));
        } else if let Some((id, slot)) = super::m1_l19_made::moved_back(inst, |r| moved_by(seen, r)) {
            seen.push((id, slot, MOVE));
        } else if let Some(moves) = paid_moves(inst, seen, &paid)? {
            paid.push(moves);
        } else if let Some((id, slot, _)) = super::m1_l19_fold::optional_moved(inst).filter(|_| super::m1_l19_fold::left_outside()) {
            seen.push((id, slot, MOVE));
        } else if let Some(id) = super::m1_l19_made::exile_self_result(&out[j], OF_SOURCE) {
            seen.push((id, 0, SELF));
        } else if let Some(id) = super::m1_l19_made::manifest_result(inst) {
            let n = seen.iter().filter(|e| e.2 == MADE).count();
            seen.push((id, u8::try_from(n).map_err(|_| shape("result after"))?, MADE));
        } else if let Some(id) = super::m1_l19_made::return_result(inst) {
            let n = seen.iter().filter(|e| e.2 == RETURN).count();
            seen.push((id, u8::try_from(n).map_err(|_| shape("result after"))?, RETURN));
        } else if let Some(id) = super::m1_l19_made::amass_result(inst)
            .or_else(|| crate::lower::picks::is_pick(ins, j))
        {
            let n = seen.iter().filter(|e| e.2 == PICKED_ONE).count();
            seen.push((id, u8::try_from(n).map_err(|_| shape("result after"))?, PICKED_ONE));
        } else if let Some(id) = super::m1_l19_made::exile_top_result(inst) {
            let n = seen.iter().filter(|e| e.2 == EXILED_TOP).count();
            seen.push((
                id,
                u8::try_from(n).map_err(|_| shape("result after"))?,
                EXILED_TOP,
            ));
        }
    }
    Ok(changed.then_some(out))
}

/// `v` with each `Result` node marked, into nested bodies (which see the moves
/// before them, and their own). `None` when nothing was marked.
fn mark(v: &Value, seen: &Seen, to: Leaves) -> Swap<Value> {
    if let Some(new) = resolve(v, seen).or_else(|| to.and_then(|z| source_of(v, z))) {
        return Ok(Some(new));
    }
    match v {
        Value::Obj(m) => {
            let mut out: Option<Vec<(String, Value)>> = None;
            for (i, (k, x)) in m.iter().enumerate() {
                let new = match (k.as_str(), x) {
                    ("instructions", Value::Arr(xs)) => {
                        walk(xs, &mut seen.clone(), to)?.map(Value::Arr)
                    }
                    _ => mark(x, seen, to)?,
                };
                if let Some(new) = new {
                    out.get_or_insert_with(|| m.clone())[i].1 = new;
                }
            }
            Ok(out.map(Value::Obj))
        }
        Value::Arr(xs) => {
            let mut out: Option<Vec<Value>> = None;
            for (i, x) in xs.iter().enumerate() {
                if let Some(new) = mark(x, seen, to)? {
                    out.get_or_insert_with(|| xs.clone())[i] = new;
                }
            }
            Ok(out.map(Value::Arr))
        }
        _ => Ok(None),
    }
}

/// The target the earlier move of result `r` put where a later instruction finds it.
fn moved_by(seen: &Seen, r: i64) -> Option<u8> {
    seen.iter().rev().find(|e| e.0 == r).filter(|e| e.2 == MOVE).map(|e| e.1)
}

/// The marked copy of a `Result` node `v` that reads the first object of an
/// earlier move, else `None`.
fn resolve(v: &Value, seen: &Seen) -> Option<Value> {
    let a = args(v);
    if kind(v) != Some("Result")
        || v.get(BECAME).is_some()
        || v.get(OF_SOURCE).is_some()
        || v.get(BEFORE).is_some()
        || v.get(MANIFESTED).is_some()
        || v.get(EXILED).is_some()
        || v.get(RETURNED).is_some()
        || v.get(PICKED).is_some()
        || a.get("index").and_then(Value::int) != Some(0)
    {
        return None;
    }
    let r = a.get("result").and_then(Value::int)?;
    let &(_, target, hand) = seen.iter().rev().find(|(id, ..)| *id == r)?;
    match (a.get("phase").and_then(Value::str)?, hand) {
        ("After", MADE) => Some(with(v, MANIFESTED, Value::Int(i64::from(target)))),
        ("After", RETURN) => Some(with(v, RETURNED, Value::Int(i64::from(target)))),
        ("After", EXILED_TOP) => Some(with(v, EXILED, Value::Int(i64::from(target)))),
        ("After", PICKED_ONE) => Some(with(v, PICKED, Value::Int(i64::from(target)))),
        ("After", SELF) => Some(with(v, OF_SOURCE, Value::Bool(true))),
        ("After", MOVE) => Some(with(v, BECAME, Value::Int(i64::from(target)))),
        ("Before" | "After", HAND) => Some(with(v, BEFORE, Value::Int(i64::from(target)))),
        _ => None,
    }
}

/// The marked copy of an event-destination reference `v` in a trigger of the
/// source's move to `zone`, else `None`.
fn source_of(v: &Value, to: Moved) -> Option<Value> {
    of_source(v, to.zone)
        .filter(|x| !marked(x))
        .map(|x| with(x, to.key, Value::Bool(true)))
}

/// The member a `Targets` node carries when its word has at most one target.
const SINGLE: &str = "single";

/// The slots of `a`'s targets that hold at most one target ("up to one", or
/// exactly one), through a presentation wrapper.
fn single_slots(a: &Value) -> Vec<i64> {
    let x = args(a);
    if kind(a) == Some("WithPresentation") {
        return single_slots(x.get("ability").unwrap_or(&Value::Null));
    }
    let specs = x.get("announcement").and_then(|n| n.get("targets"));
    let one = |t: &Value| {
        let c = t.get("count")?;
        let c = c.get("Exactly").or_else(|| c.get("UpTo"))?;
        (kind(c) == Some("Constant") && args(c).int() == Some(1)).then_some(())
    };
    specs
        .and_then(Value::arr)
        .unwrap_or(&[])
        .iter()
        .filter(|t| one(t).is_some())
        .filter_map(|t| t.get("slot")?.int())
        .collect()
}

/// `a` with each `Targets` node of a one-target word marked [`SINGLE`].
fn single_marked(a: &Value) -> Value {
    fn go(v: &Value, slots: &[i64]) -> Value {
        match v {
            Value::Obj(m) => {
                let out = Value::Obj(m.iter().map(|(k, x)| (k.clone(), go(x, slots))).collect());
                match args(v).int() {
                    Some(s) if kind(v) == Some("Targets") && slots.contains(&s) => {
                        with(&out, SINGLE, Value::Bool(true))
                    }
                    _ => out,
                }
            }
            Value::Arr(xs) => Value::Arr(xs.iter().map(|x| go(x, slots)).collect()),
            _ => v.clone(),
        }
    }
    let slots = single_slots(a);
    if slots.is_empty() {
        return a.clone();
    }
    go(a, &slots)
}

/// The member a `Target` or `Targets` node carries when its word is announced
/// as a card in a graveyard.
const IN_GRAVEYARD: &str = "in_graveyard";

/// `a` with its body's target nodes marked [`SINGLE`] and [`IN_GRAVEYARD`].
fn targets_marked(a: &Value) -> Value {
    graveyard_marked(&single_marked(a))
}

/// `a` with each node of its body that names a target announced as a card in a
/// graveyard, and in no other zone, marked [`IN_GRAVEYARD`]. A nested ability
/// has targets of its own, so nothing inside one is marked.
fn graveyard_marked(a: &Value) -> Value {
    fn go(v: &Value, slots: &[i64]) -> Value {
        match v {
            Value::Obj(_) if v.get("announcement").is_some() => v.clone(),
            Value::Obj(m) => {
                let out = Value::Obj(m.iter().map(|(k, x)| (k.clone(), go(x, slots))).collect());
                let slot = match kind(v) {
                    Some("Target") => args(v).get("slot").and_then(Value::int),
                    Some("Targets") => args(v).int(),
                    _ => None,
                };
                match slot {
                    Some(s) if slots.contains(&s) => with(&out, IN_GRAVEYARD, Value::Bool(true)),
                    _ => out,
                }
            }
            Value::Arr(xs) => Value::Arr(xs.iter().map(|x| go(x, slots)).collect()),
            _ => v.clone(),
        }
    }
    let x = args(a);
    if kind(a) == Some("WithPresentation") {
        return match x.get("ability") {
            Some(inner) => with(a, "args", with(x, "ability", graveyard_marked(inner))),
            None => a.clone(),
        };
    }
    let only_graveyard = |t: &&Value| {
        let zones = t.get("kind").and_then(|k| k.get("Object")?.get("zones")?.arr());
        matches!(zones, Some([z]) if z.str() == Some("Graveyard"))
    };
    let targets = x.get("announcement").and_then(|n| n.get("targets"));
    let slots: Vec<i64> = targets
        .and_then(Value::arr)
        .unwrap_or(&[])
        .iter()
        .filter(only_graveyard)
        .filter_map(|t| t.get("slot")?.int())
        .collect();
    match x.get("body") {
        Some(body) if !slots.is_empty() => with(a, "args", with(x, "body", go(body, &slots))),
        _ => a.clone(),
    }
}

/// The `result` id and target of an instruction that moves one target to a
/// public zone, exile (face up), a graveyard or the battlefield (CR 400.2), or
/// from a graveyard to a hand (the third member true).
pub(super) fn moved_target(inst: &Value) -> Option<(i64, u8, bool)> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let op = a.get("operation")?;
    let m = args(op);
    let (public, hand) = match m.get("destination")?.obj()? {
        [(k, d)] => match k.as_str() {
            "OwnersGraveyard" | "Battlefield" => (true, false),
            "Exile" => (d.get("visibility").and_then(Value::str) == Some("FaceUp"), false),
            "OwnersHand" => (true, true),
            _ => (false, false),
        },
        _ => (false, false),
    };
    let one = m.get("objects")?;
    let target = args(one);
    if kind(op) != Some("Move") || !public {
        return None;
    }
    if hand && one.get(IN_GRAVEYARD).or_else(|| target.get(IN_GRAVEYARD)).is_none() {
        return None;
    }
    // "Up to one target" names its target as the word (`Targets(slot)`).
    let slot = match (kind(one), kind(target)) {
        (Some("One"), Some("Target")) => target_index(args(target))?,
        (Some("Targets"), _) if one.get(SINGLE).is_some() => u8::try_from(args(one).int()?).ok()?,
        _ => return None,
    };
    Some((a.get("result")?.int()?, slot, hand))
}

/// The result id of the payment an `If` tests with `PaymentChosen`.
fn paid_gate(inst: &Value) -> Option<i64> {
    let c = args(inst).get("condition")?;
    (kind(inst) == Some("If") && kind(c) == Some("PaymentChosen")).then(|| args(c).int())?
}

/// The result id of a payment whose own action moves one target or picks one
/// battlefield permanent (CR 118.1, 608.2c, 608.2d), and those results. Only
/// the `then` of an `If` on that payment reads what they made: a declined
/// payment moves or picks nothing.
fn paid_moves(inst: &Value, seen: &Seen, paid: &[(i64, Seen)]) -> Result<Option<(i64, Seen)>, crate::lower::Refusal> {
    if kind(inst) != Some("Effect") {
        return Ok(None);
    }
    let a = args(inst);
    let Some(op) = a.get("operation") else {
        return Ok(None);
    };
    if kind(op) != Some("PayCost") {
        return Ok(None);
    }
    let Some(parts) = args(op).get("cost").and_then(|c| c.get("parts")).and_then(Value::arr) else {
        return Ok(None);
    };
    let mut moves: Vec<_> = parts
        .iter()
        .filter_map(|p| p.get("PlayerAction")?.get("body")?.get("instructions")?.arr())
        .flatten()
        .filter_map(moved_target)
        .map(|(id, slot, hand)| (id, slot, u8::from(hand)))
        .collect();
    // CR 608.2d: an optional battlefield pick inside a `PlayerAction` whose
    // result the following `If(PaymentChosen)` reads as `ObjRef::Picked`.
    if let [part] = parts
        && let Some([one]) = part
            .get("PlayerAction")
            .and_then(|pa| pa.get("body"))
            .and_then(|b| b.get("instructions"))
            .and_then(Value::arr)
        && let Some(id) = crate::lower::picks::pick_id(one)
    {
        let prior = seen.iter().filter(|e| e.2 == PICKED_ONE).count()
            + paid
                .iter()
                .flat_map(|(_, s)| s.iter())
                .filter(|e| e.2 == PICKED_ONE)
                .count();
        let n = u8::try_from(prior).map_err(|_| shape("result after"))?;
        moves.push((id, n, PICKED_ONE));
    }
    Ok((!moves.is_empty())
        .then(|| a.get("result").and_then(Value::int).map(|r| (r, moves)))
        .flatten())
}

/// The target slot of a `Target { index: 0, slot }` reference.
fn target_index(t: &Value) -> Option<u8> {
    match (t.get("index")?.int()?, t.get("slot")?.int()?) {
        (0, s) => u8::try_from(s).ok(),
        _ => None,
    }
}
