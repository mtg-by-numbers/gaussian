//! `gx-front::lower::flow`: the flow lowering family: conditions, "if" and "you may" instructions and intervening "if" (CR 608.2c, 608.2d, 603.4).
//!
//! An `If` instruction lowers to `Effect::If` (its condition, then its
//! `then` and `otherwise` bodies, CR 608.2c), an `Optional` one whose
//! decider is the ability's controller to `Effect::May` (608.2d), a `ChooseOne` or `ChooseAction` to one choice of a list by the player it names (608.2d, 701.55a), and a
//! triggered ability's intervening "if" to a leading `Effect::Intervening` (603.4). A trigger event with a condition (`EventSpec::Filtered`) lowers
//! its event as any other and its condition to the same leading effect, wrapped in [`Cond::OnEvent`]: tested when the event occurs, never again
//! on resolution (603.2). A condition is one of [`condition`]'s kinds;
//! every other refuses by its `Condition::` kind.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::{and, comparison, filter, number, obj_ref, player_ref};
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::{Step, TriggerEvent};
use gx_ir::arith::{Expr, History};
use gx_ir::casting::{AltCost, Pips};
use gx_ir::effect::{Counter, Effect};
use gx_ir::filter::{
    Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, SeatDesignation, Zone,
};
use gx_ir::flow::{CausedBy, Cond, DayNight};
use gx_ir::value::{Cmp, Value as Num};
use std::borrow::Cow;
use std::cell::RefCell;

/// The alternative cost a question about how a spell was cast names: one that names the record of
/// the face it is printed on ([`super::mech::alt_cost`]), madness (CR 702.35a), or a word of its own
/// for an escape (CR 702.138b) or a foretold card (CR 702.143c).
fn cast_how(name: &str) -> Option<AltCost> {
    match name {
        "Madness" => Some(AltCost::Madness),
        "Escaped" => Some(AltCost::Escape),
        "Foretold" => Some(AltCost::Foretell),
        _ => super::mech::alt_cost(name),
    }
}

/// A source state "kicked", "kicked twice" (CR 702.33d), "bargained" (CR 702.166a), "alternative cost
/// paid" (CR 702.137a), the same of this turn, or "tribute wasn't paid" (CR 702.104b).
fn paid_state(f: &Value) -> Option<Cond> {
    if args(f).str() == Some("Bargained") && toggle::on("bargain-always-bargained") {
        return Some(Cond::All(Vec::new()));
    }
    match args(f).str() {
        Some("Kicked" | "Bargained") => return Some(Cond::Kicked),
        Some("TributeNotPaid") => return Some(Cond::TributeNotPaid),
        // CR 702.33d: each kicker cost is paid once, so of two costs both were.
        Some("KickedTwice") => {
            if toggle::on("kicked-twice-asks-one-kick") {
                return Some(Cond::Kicked);
            }
            let both = || Cond::All(vec![Cond::KickedWith(0), Cond::KickedWith(1)]);
            return KICKERS.with(|k| k.borrow().len() == 2).then(both);
        }
        Some(w @ ("Escaped" | "Foretold")) => return cast_how(w).map(Cond::AltCostPaid),
        _ => {}
    }
    let paid = |w: &str| {
        let name = args(f).get(w).and_then(Value::str)?;
        cast_how(name).map(Cond::AltCostPaid)
    };
    // A spell resolves in the turn it was cast in, so the permanent whose cost was paid this turn
    // entered this turn (CR 500.2, 400.7).
    let this_turn = || {
        let cost = paid("CostPaidThisTurn")?;
        if toggle::on("cost-paid-this-turn-any-turn") {
            return Some(cost);
        }
        let entered = Cond::Is(ObjRef::Source, Filter::EnteredThisTurn);
        Some(Cond::All(vec![cost, entered]))
    };
    paid("CostPaid").or_else(this_turn)
}

std::thread_local! {
    /// The kicker costs of the face being lowered, in card order (CR
    /// 702.33b); set by [`with_kickers`], read by [`kicked_with`].
    static KICKERS: RefCell<Vec<Pips>> = const { RefCell::new(Vec::new()) };
}

/// Runs `f` with `kickers` as the kicker costs of the face it lowers, so a
/// "kicked with its {cost} kicker" condition names its kicker's index (CR
/// 702.33f); the previous costs come back afterwards.
pub(crate) fn with_kickers<R>(kickers: Vec<Pips>, f: impl FnOnce() -> R) -> R {
    struct Restore(Vec<Pips>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let old = std::mem::take(&mut self.0);
            KICKERS.with(|k| *k.borrow_mut() = old);
        }
    }
    let _restore = Restore(KICKERS.with(|k| k.replace(kickers)));
    f()
}

/// The W, U, B, R, G, C symbols and the generic mana of a list of `ManaSymbol` terms (CR 107.4); `None` for any
/// other symbol.
pub(super) fn symbols(list: &Value) -> Option<([u8; 6], u8)> {
    const FORMS: [&str; 6] = [
        "ManaCostW",
        "ManaCostU",
        "ManaCostB",
        "ManaCostR",
        "ManaCostG",
        "ManaCostC",
    ];
    let (mut pips, mut generic) = ([0u8; 6], 0u8);
    for t in list.arr()? {
        let a = args(t);
        if kind(t) != Some("Term") || field(a, "family").str() != Some("ManaSymbol") {
            return None;
        }
        match (field(a, "form").str()?, field(a, "operands").arr()) {
            ("ManaCostGeneric", Some([n])) if kind(n) == Some("Integer") => {
                generic = generic.checked_add(u8::try_from(args(n).int()?).ok()?)?;
            }
            (form, None | Some([])) => {
                let p = pips.get_mut(FORMS.iter().position(|x| *x == form)?)?;
                *p = p.checked_add(1)?;
            }
            _ => return None,
        }
    }
    Some((pips, generic))
}

/// The index of the face's kicker whose cost the `KickedWith` filter `f`
/// names (CR 702.33b, 702.33f: 0 for the first kicker cost, 1 for the
/// second); a cost no single kicker of the first two has, or a symbol that
/// is not a fixed W, U, B, R, G, C or generic pip ([`symbols`]), refuses by its kind.
fn kicked_with(f: &Value) -> Result<u8, Refusal> {
    let refuse = || "ObjectFilter::KickedWith".to_owned();
    let (pips, generic) = symbols(args(f)).ok_or_else(refuse)?;
    let want = super::mech::pips(&pips, generic);
    KICKERS.with(|k| {
        let k = k.borrow();
        let mut hits = k.iter().enumerate().filter(|(_, p)| **p == want);
        match (hits.next(), hits.next()) {
            (Some((i, _)), None) if i < 2 => u8::try_from(i).map_err(|_| refuse()),
            _ => Err(refuse()),
        }
    })
}

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The effects of a nested `Program` (`{"instructions": [...]}`): each an
/// `Effect` instruction through `super::ability::instructions`, or a flow
/// instruction through [`instruction`]. Empty is allowed: "if X, Y" has no
/// `otherwise`.
fn effects(b: &Value) -> Result<Vec<Effect>, Refusal> {
    super::ability::instructions(field(b, "instructions").arr().unwrap_or(&[]))
}

/// The effect a body instruction `i` that is not an `Effect` lowers to (an
/// `If`, an `Optional`; CR 608.2c, 608.2d), or `None` for today's
/// `Instruction::<kind>` refusal (`super::ability::body`).
pub fn instruction(i: &Value) -> Option<Result<Effect, Refusal>> {
    let a = args(i);
    match kind(i) {
        Some("If") => Some(if_effect(a)),
        // CR 608.2d: the controller chooses, else the player the decider names.
        Some("Optional") => Some(optional(a)),
        // CR 608.2d: the controller chooses one of two instruction lists.
        Some("ChooseOne") => Some(choose_one(a)),
        // A for-each-object instruction, or the players family's, else `None`.
        _ => super::each_object::instruction(i).or_else(|| super::players::instruction(i)),
    }
}

/// An `Optional` instruction's arguments `a` (CR 608.2d): `May` for the
/// controller, `MayBy` for another player the decider names.
fn optional(a: &Value) -> Result<Effect, Refusal> {
    let d = field(a, "decider");
    let who = if kind(d) == Some("AbilityController") {
        None
    } else {
        Some(super::filter::player_ref(d).map_err(|_| shape("optional decider"))?)
    };
    let mut steps = effects(field(a, "body"))?;
    super::lanes::copy_spell::optional(&mut steps);
    if let Some(one) = super::picks::up_to(who, &mut steps) {
        return Ok(one);
    }
    if who.is_none() && super::lanes::copy_spell::only_new_targets(&steps) {
        return Ok(steps.remove(0));
    }
    // CR 107.1, 608.2d: "you may move any number" is one choice, and 0 is the number of who does not.
    if who.is_none() && matches!(&steps[..], [Effect::PickedCounters(x)] if x.most.is_none()) {
        return Ok(steps.remove(0));
    }
    // CR 608.2d, 608.2g: "you may cast up to two of them" asks at each cast, and once is enough.
    if who.is_none()
        && let [Effect::May(cast)] = &steps[..]
        && matches!(cast[..], [Effect::PlayCards(_)])
    {
        return Ok(steps.remove(0));
    }
    Ok(match who {
        None => Effect::May(steps),
        Some(who) => Effect::MayBy(who, steps),
    })
}

/// A `ChooseOne` instruction's arguments `a` (CR 608.2d): one player's choice of an instruction
/// list, none offered from a set. An empty list is the answer to do nothing.
fn choose_one(a: &Value) -> Result<Effect, Refusal> {
    let who = player_ref(field(a, "decider")).map_err(|_| shape("choose one decider"))?;
    match (field(a, "offered"), field(a, "options").arr()) {
        (Value::Null, Some(options)) => choice(
            who,
            options.iter().map(effects).collect::<Result<_, _>>()?,
            false,
        ),
        _ => Err(shape("choose one options")),
    }
}

/// A `ChooseAction` operation's arguments `a`: the same choice (CR 608.2d), or a villainous one
/// (CR 701.55a), where an option is one program or several done in the order written.
pub(super) fn choose_action(a: &Value) -> Result<Effect, Refusal> {
    let PlayerSet::One(who) = super::filter::player_set(field(a, "actor"))? else {
        return Err(shape("choose action players"));
    };
    let mut lists = Vec::new();
    for option in field(a, "options").arr().unwrap_or(&[]) {
        let programs = match kind(option) {
            Some("Program") => std::slice::from_ref(option),
            Some("List") => args(option).arr().unwrap_or(&[]),
            _ => return Err(shape("choose action option")),
        };
        let mut steps = Vec::new();
        for p in programs {
            if kind(p) != Some("Program") {
                return Err(shape("choose action option"));
            }
            let ins = field(args(p), "instructions").arr().unwrap_or(&[]);
            steps.extend(super::ability::instructions_at(ins, steps.len())?);
        }
        lists.push(steps);
    }
    choice(
        who,
        lists,
        matches!(field(a, "villainous"), Value::Bool(true)),
    )
}

/// `who` does one of `lists` (CR 608.2d). A player can't choose an option that is impossible, and
/// nothing here tells which are, so all but the controller's choice of two is read only where each
/// option can always be done; a villainous choice has no such bar (CR 701.55b).
fn choice(
    who: PlayerRef,
    mut lists: Vec<Vec<Effect>>,
    villainous: bool,
) -> Result<Effect, Refusal> {
    if !(2..=8).contains(&lists.len()) {
        return Err(shape("choose one options"));
    }
    if who == PlayerRef::You && lists.len() == 2 {
        let (y, x) = (
            lists.pop().unwrap_or_default(),
            lists.pop().unwrap_or_default(),
        );
        return Ok(Effect::ChooseOne(Box::new([x, y])));
    }
    if !villainous && !lists.iter().flatten().all(always_possible) {
        return Err(shape("choice of an option that can be impossible"));
    }
    Ok(match who {
        PlayerRef::You => Effect::ChooseAmong(lists),
        who => Effect::ChooseAmongBy(who, lists),
    })
}

/// Whether doing `e` never depends on what a player has: a counter put, an object moved, a token
/// made, an effect begun, a card drawn (CR 608.2d names drawing from an empty library) or life
/// changed, a number counted.
fn always_possible(e: &Effect) -> bool {
    matches!(
        e,
        Effect::AddCounters { .. }
            | Effect::Move(..)
            | Effect::CreateTokens(_)
            | Effect::Continuous(_)
            | Effect::Draw(..)
            | Effect::GainLife(..)
            | Effect::LoseLife(..)
            | Effect::BindValue(..)
    )
}

/// An `If` instruction's arguments `a` (CR 608.2c).
fn if_effect(a: &Value) -> Result<Effect, Refusal> {
    let cond = condition(field(a, "condition"))?;
    // Wrong compile: the "instead" branch is dropped for the base effect (CR 616.1a).
    let then = effects(field(
        a,
        if toggle::on("instead-branch-dropped") {
            "otherwise"
        } else {
            "then"
        },
    ))?;
    let otherwise = effects(field(a, "otherwise"))?;
    super::lanes::pay_by_cast::told_apart(&then, &otherwise)?;
    Ok(Effect::If {
        cond,
        then,
        otherwise,
    })
}

/// The leading `Effect::Intervening` a triggered ability's non-null
/// `intervening_if` condition `c` lowers to (CR 603.4), or `None` for
/// today's `shape:intervening if` refusal (`super::ability::triggered`).
pub fn intervening(c: &Value) -> Option<Result<Effect, Refusal>> {
    Some(condition(c).map(|k| Effect::Intervening(super::mech::kw3::bargain::linked(k))))
}

/// A `Filtered` trigger event `ev` (`{"Filtered": {"condition", "event"}}`):
/// the inner event and the leading effect its condition lowers to (CR
/// 603.2), or `None` for any other event. So is an event that a spell or ability causes ([`caused`]).
pub fn filtered(ev: &Value) -> Option<Result<(Cow<'_, Value>, Effect), Refusal>> {
    if let Some(c) = ev.get("Caused") {
        return Some(caused(field(c, "cause"), Cow::Borrowed(field(c, "event"))));
    }
    if let Some((cause, event)) = super::discard::caused(ev) {
        return Some(caused(cause, Cow::Owned(event)));
    }
    if let Some((event, test)) = player_batch(ev) {
        return Some(Ok((
            Cow::Owned(event),
            Effect::Intervening(Cond::OnEvent(Box::new(test))),
        )));
    }
    if let Some(x) = ev.get("ExploresCard") {
        return Some(explores_card(x));
    }
    if let Some((a, first)) = group_attack(ev) {
        return Some(super::history::attacks_as_group(a, first));
    }
    if let Some(w) = ev.get("WhileActivating") {
        return Some(while_crafting(w));
    }
    let f = (ev.get("Filtered")).filter(|f| super::ability::event::own_step(f).is_none())?;
    if let Some(draw) = super::ability::event::first_of_own_step(f) {
        let first = Cond::OnEvent(Box::new(Cond::FirstStepDraw));
        return Some(Ok((Cow::Borrowed(draw), Effect::Intervening(first))));
    }
    if let Some(cast) = opponent_casts_on_own_turn(f) {
        let active = Cond::OnEvent(Box::new(Cond::ActivePlayerIs(PlayerRef::EventSubject)));
        return Some(Ok((Cow::Owned(cast), Effect::Intervening(active))));
    }
    let event = field(f, "event");
    let test = || condition(field(f, "condition"));
    // CR 603.2, 603.10a: of a move the test names what moves, and its controller, as the body does.
    let read = || match event.get("ZoneChange") {
        Some(_) => super::evsubj::body(&super::ability::event::trigger_event(event)?, test),
        None => test(),
    };
    Some(super::dmgtrig::event_condition(event, read).map(|c| {
        (
            Cow::Borrowed(event),
            Effect::Intervening(Cond::OnEvent(Box::new(c))),
        )
    }))
}

/// The attack as a group that `ev` is, and whether only the first such attack of a turn is heard (CR 603.2).
pub(super) fn group_attack(ev: &Value) -> Option<(&Value, bool)> {
    let first = ev.get("FirstEachTurn");
    Some((first.unwrap_or(ev).get("AttacksAsGroup")?, first.is_some()))
}

/// An opponent casting a spell on their own turn (CR 601.2, 603.2): the grammar spells it
/// as `Filtered { condition: ExistsPlayer(OpponentsOf(AbilityController), PlayerIsActive(Bound)),
/// event: Spell(Cast, players: One(Active)) }`. Lowers to an opponent's cast gated on
/// `ActivePlayerIs(EventSubject)`.
fn opponent_casts_on_own_turn(f: &Value) -> Option<Value> {
    let cond = field(f, "condition");
    let ex = (kind(cond) == Some("ExistsPlayer")).then(|| args(cond))?;
    let opp = field(ex, "players");
    let b = ex.get("binding")?.int()?;
    let inner = field(ex, "condition");
    let is_opp = kind(opp) == Some("OpponentsOf") && kind(args(opp)) == Some("AbilityController");
    let is_act = kind(inner) == Some("PlayerIsActive")
        && kind(args(inner)) == Some("Bound")
        && args(args(inner)).int() == Some(b);
    let spell = field(f, "event").get("Spell")?;
    let p = field(spell, "players");
    let active_cast = spell.get("event").and_then(Value::str) == Some("Cast")
        && kind(p) == Some("One")
        && kind(args(p)) == Some("Active");
    if !(is_opp && is_act && active_cast) {
        return None;
    }
    crate::fields::consume(
        cond,
        "CR 603.2: opponent casting during their turn is lowered to opponent cast + ActivePlayerIs(EventSubject)",
    );
    crate::fields::consume(
        p,
        "CR 603.2: active-player cast of an opponent is lowered to OpponentsOf(AbilityController)",
    );
    let spell = crate::lower::anyof::with(spell, "players", opp);
    Some(Value::Obj(vec![("Spell".into(), spell)]))
}

/// The event `w` of a trigger that hears it only "while you're activating a craft ability" (CR 602.2, 603.2).
/// Another player's activation, and an ability said to be anything else, refuse.
fn while_crafting(w: &Value) -> Result<(Cow<'_, Value>, Effect), Refusal> {
    let craft = Some(field(w, "abilities"))
        .filter(|a| kind(a) == Some("OnStack"))
        .and_then(|a| args(a).get("Keyword")?.str());
    let yours = super::filter::player_set(field(w, "players"))? == PlayerSet::One(PlayerRef::You);
    if craft != Some("Craft") || !yours {
        return Err(shape("event while activating"));
    }
    let asked = Effect::Intervening(Cond::OnEvent(Box::new(Cond::Crafting)));
    Ok((Cow::Borrowed(field(w, "event")), asked))
}

/// The event of a trigger on an explore that shows a land card, or another card (CR 701.44a, 701.44b): the explore, and
/// what its event says of the revealed card. An explore with an empty library shows no card.
fn explores_card(x: &Value) -> Result<(Cow<'_, Value>, Effect), Refusal> {
    use gx_ir::effect::{EXPLORED_LAND, EXPLORED_NONLAND};
    let cards = field(x, "cards");
    let is_land = |v: &Value| kind(v) == Some("CardType") && args(v).str() == Some("Land");
    let shown = if is_land(cards) {
        EXPLORED_LAND
    } else if kind(cards) == Some("Not") && is_land(args(cards)) {
        EXPLORED_NONLAND
    } else {
        return Err(shape("explored card"));
    };
    let objects = field(x, "objects").clone();
    let explores = vec![
        ("event".to_owned(), Value::Str("Explores".into())),
        ("objects".to_owned(), objects),
    ];
    let event = Value::Obj(vec![("Object".to_owned(), Value::Obj(explores))]);
    let amount = Num::Expr(Box::new(Expr::EventAmount));
    let test = Cond::Compare(amount, Cmp::Eq, Num::Fixed(shown));
    let asked = Effect::Intervening(Cond::OnEvent(Box::new(test)));
    Ok((Cow::Owned(event), asked))
}

/// The event of a trigger on what happens to a player's permanents as one event, and its test: the entry of such lands by
/// anything but a land play, whatever makes it (CR 305.4, 603.2c), or the untap of yours in your own untap step, where the
/// turn-based action alone untaps (CR 502.3, 502.4). `None` for any other event.
pub(super) fn player_batch(ev: &Value) -> Option<(Value, Cond)> {
    let p = ev.get("Player")?;
    let str = |s: &str| Value::Str(s.into());
    let obj =
        |v: Vec<(&str, Value)>| Value::Obj(v.into_iter().map(|(k, v)| (k.into(), v)).collect());
    let node = |k: &str, v: Value| obj(vec![("kind", str(k)), ("args", v)]);
    let theirs = node("ControlledBy", p.get("players")?.clone());
    let objects = node("AllOf", Value::Arr(vec![p.get("objects")?.clone(), theirs]));
    let (event, test) = match p.get("event")?.str()? {
        "EntersUnplayed" => {
            let enters = vec![
                ("from", Value::Null),
                ("objects", objects),
                ("to", str("Battlefield")),
            ];
            let test = Cond::Caused(CausedBy::AnythingButPlay, None);
            (obj(vec![("ZoneChange", obj(enters))]), test)
        }
        "UntapsDuringUntapStep"
            if super::filter::player_set(p.get("players")?)
                == Ok(PlayerSet::One(PlayerRef::You)) =>
        {
            let untaps = vec![("event", str("BecomesUntapped")), ("objects", objects)];
            let step = Cond::DuringStep(Step::Untap);
            // Wrong lowering (scenario mutant): another player's untap step is heard too.
            let test = match toggle::on("untap-step-of-any-player") {
                true => step,
                false => Cond::All(vec![step, Cond::ActivePlayerIs(PlayerRef::You)]),
            };
            (obj(vec![("Object", obj(untaps))]), test)
        }
        _ => return None,
    };
    let batch = vec![
        ("count", Value::Null),
        ("event", event),
        ("including", Value::Null),
        ("per", str("Whole")),
    ];
    Some((obj(vec![("Batch", obj(batch))]), test))
}

/// Who controls the spell or ability `cause`, and what else it must be (CR 603.2, 608.2).
pub(super) fn cause_of(cause: &Value) -> Result<(CausedBy, Vec<Filter>), Refusal> {
    let parts = match kind(cause) {
        Some("AllOf") => args(cause).arr().ok_or_else(|| shape("event cause"))?,
        _ => core::slice::from_ref(cause),
    };
    let (mut by, mut is) = (CausedBy::Anyone, Vec::new());
    for x in parts {
        match kind(x) {
            Some("Any") => {}
            Some("ControlledBy") if by == CausedBy::Anyone => {
                by = match super::filter::player_set(args(x))? {
                    PlayerSet::One(PlayerRef::You) => CausedBy::You,
                    PlayerSet::Opponents(PlayerRef::You) => CausedBy::Opponent,
                    _ => return Err(shape("event cause controller")),
                };
            }
            _ => is.push(filter(x)?),
        }
    }
    Ok((by, is))
}

/// An `event` that `cause` causes (CR 603.2, 608.2): the event, and who controls the spell
/// or ability that causes it and what that must be. "Causes its controller to shuffle" is the event of any
/// player with that player as the controller.
fn caused<'a>(cause: &Value, event: Cow<'a, Value>) -> Result<(Cow<'a, Value>, Effect), Refusal> {
    let (mut by, mut is) = cause_of(cause)?;
    // A mana ability is no object on the stack, so only a spell is described (CR 605.3b).
    if !is.is_empty() && !is.contains(&Filter::Spell) {
        return Err(shape("event cause"));
    }
    let its = |p: &Value| {
        kind(p) == Some("One")
            && kind(args(p)) == Some("ControllerOf")
            && kind(args(args(p))) == Some("EventStackObject")
    };
    let mut event = event;
    if let Some(p) = event.get("Player")
        && its(field(p, "players"))
    {
        if by != CausedBy::Anyone {
            return Err(shape("event cause controller"));
        }
        by = CausedBy::EventPlayer;
        let all = Value::Obj(vec![("kind".into(), Value::Str("All".into()))]);
        let p = super::anyof::with(p, "players", &all);
        event = Cow::Owned(Value::Obj(vec![("Player".into(), p)]));
    }
    let is = match is.len() {
        0 => None,
        1 => is.pop(),
        _ => Some(Filter::AllOf(is)),
    };
    let test = Cond::Caused(by, is.map(Box::new));
    Ok((event, Effect::Intervening(Cond::OnEvent(Box::new(test)))))
}

/// A `Cast` or `Not(Cast)` member of a cast trigger's spell filter: its `Cast`
/// arguments and whether it is negated.
fn cast_member(x: &Value) -> Option<(&Value, bool)> {
    match kind(x) {
        Some("Cast") => Some((args(x), false)),
        Some("Not") if kind(args(x)) == Some("Cast") => Some((args(args(x)), true)),
        _ => None,
    }
}

/// Lowers a `Cast` (or `Not(Cast)`) member's `from` field in a cast trigger
/// event into its event condition (CR 601.2a, 603.2, 108.3), optionally adding
/// an `OwnedBy` filter to `rest` for positive controller-owned zones.
fn event_cast_cond(
    from: &Value,
    caster: &Value,
    caster_is_you: bool,
    negated: bool,
    rest: &mut Vec<Value>,
) -> Result<Option<Cond>, Refusal> {
    let wrap = |c: Cond| if negated { Cond::Not(Box::new(c)) } else { c };
    if matches!(from, Value::Null) {
        return if negated {
            Err(shape("negated cast without a zone"))
        } else {
            Ok(None)
        };
    }
    if from.get("Shared").and_then(Value::str) == Some("Exile") {
        return Ok(Some(wrap(Cond::SpellCastFrom(Zone::Exile))));
    }
    let Some(pf) = from.get("Players") else {
        return Err(shape("cast from zone"));
    };
    let zone = match field(pf, "zone").str() {
        Some("Hand") => Zone::Hand,
        Some("Graveyard") => Zone::Graveyard,
        Some("Library") => Zone::Library,
        _ => return Err(shape("cast from zone")),
    };
    let who = field(pf, "players");
    if kind(who) == Some("All") {
        return Ok(Some(wrap(Cond::SpellCastFrom(zone))));
    }
    let you = super::cast_filter::is_you_players(who);
    let caster_of = super::cast_filter::is_caster_of_candidate(who);
    if !negated && (you || (caster_is_you && caster_of)) {
        let owner = if you { who } else { caster };
        rest.push(Value::Obj(vec![
            ("args".into(), owner.clone()),
            ("kind".into(), Value::Str("OwnedBy".into())),
        ]));
        return Ok(Some(Cond::SpellCastFrom(zone)));
    }
    if caster_of || (caster_is_you && you) {
        return Ok(Some(wrap(Cond::SpellCastFromCaster(zone))));
    }
    Err(shape("cast from one player's zone in a cast trigger"))
}

/// Cast trigger event `ev`'s payload and spell-filter members (`AllOf` unpacked).
fn cast_spell_members(ev: &Value) -> Option<(&Value, &[Value])> {
    let p = ev
        .get("Spell")
        .filter(|p| field(p, "event").str() == Some("Cast"))?;
    let s = field(p, "spells");
    let m = if kind(s) == Some("AllOf") {
        args(s).arr()?
    } else {
        core::slice::from_ref(s)
    };
    Some((p, m))
}

/// Whether member `x` of a cast trigger's spell filter is a test of the event's subject: of the mana spent on
/// it (CR 601.2h), or of the mana symbols in its mana cost (CR 202.1).
fn asks_cost(x: &Value) -> bool {
    kind(x) == Some("ManaSpentFrom")
        || (kind(x) == Some("Condition") && super::holds(x, "CountManaSymbols"))
}

/// Whether `ev` carries a test of the spell's mana or a cast-zone test (`cast_zone_of_event` returns `Some(Ok((_, Some(_))))` or `Some(Err(_))`).
pub fn has_cast_lead(ev: &Value) -> bool {
    cast_spell_members(ev).is_some_and(|(_, m)| {
        if m.iter().any(asks_cost) {
            return true;
        }
        let mut it = m.iter().filter_map(cast_member);
        it.next().is_some_and(|(a, neg)| {
            it.next().is_some() || neg || !field(a, "by").is_null() || !field(a, "from").is_null()
        })
    })
}

/// A cast trigger event `ev` (`{"Spell": {"event": "Cast", ..}}`) whose spell
/// filter holds `ObjectFilter::Cast` or `Not(ObjectFilter::Cast)` (CR 601.2a,
/// 603.2): the event with that member taken out, and the leading condition of
/// the event it left (`None` for "was cast" at all, which every cast event is).
/// The caster is the event's `players`, so `by` must be absent; a copy is not
/// cast (CR 707.10), so no cast event names one. `None` for any other event.
pub fn cast_zone_of_event(ev: &Value) -> Option<Result<(Value, Option<Effect>), Refusal>> {
    let (p, m) = cast_spell_members(ev)?;
    let casts: Vec<_> = m.iter().filter_map(cast_member).collect();
    // CR 106.3, 601.2h: "using mana produced by this" is said of the spell as it is cast, once it is paid for.
    let subject = Value::Obj(vec![("kind".into(), Value::Str("EventSubject".into()))]);
    let spent: Result<Vec<Cond>, Refusal> = (m.iter())
        .filter(|x| kind(x) == Some("ManaSpentFrom"))
        .filter_map(|x| super::arith::spent_test(&subject, x))
        .collect();
    let mut asked = match spent {
        Ok(asked) => asked,
        Err(r) => return Some(Err(r)),
    };
    // CR 202.1: no row kind counts mana symbols, so the row runs the ops the ability asks it with.
    let symbols: Result<Vec<Cond>, Refusal> = (m.iter())
        .filter(|x| asks_cost(x) && kind(x) == Some("Condition"))
        .map(|x| spent_on(&subject, x).unwrap_or_else(|| Err(shape("cast mana symbols"))))
        .collect();
    let symbols = match symbols {
        Ok(symbols) => symbols,
        Err(r) => return Some(Err(r)),
    };
    if casts.is_empty() && asked.is_empty() && symbols.is_empty() {
        return None;
    }
    let mut rest: Vec<_> = m
        .iter()
        .filter(|x| cast_member(x).is_none() && !asks_cost(x))
        .cloned()
        .collect();
    let zone = match casts.as_slice() {
        [] => Ok(None),
        [(a, _)] if !field(a, "by").is_null() => Err(shape("cast by in a cast trigger")),
        [(a, negated)] => {
            let caster = field(p, "players");
            let you = super::cast_filter::is_you_players(caster);
            event_cast_cond(field(a, "from"), caster, you, *negated, &mut rest)
        }
        _ => Err(shape("two cast tests")),
    };
    match zone {
        Ok(zone) => asked.extend(zone),
        Err(r) => return Some(Err(r)),
    }
    let cond = match asked.len() {
        0 | 1 => asked.pop(),
        _ => Some(Cond::All(asked)),
    };
    let left = match rest.len() {
        0 => Value::Obj(vec![("kind".into(), Value::Str("Any".into()))]),
        1 => rest[0].clone(),
        _ => Value::Obj(vec![
            ("args".into(), Value::Arr(rest)),
            ("kind".into(), Value::Str("AllOf".into())),
        ]),
    };
    let Value::Obj(members) = p else {
        return None;
    };
    let members = members
        .iter()
        .map(|(k, v)| {
            if k == "spells" {
                (k.clone(), left.clone())
            } else {
                (k.clone(), v.clone())
            }
        })
        .collect();
    let inner = Value::Obj(vec![("Spell".into(), Value::Obj(members))]);
    let on_event = cond.map(|c| Cond::OnEvent(Box::new(c)));
    let mut lead: Vec<Cond> = on_event.into_iter().chain(symbols).collect();
    let lead = match lead.len() {
        0 | 1 => lead.pop(),
        _ => Some(Cond::All(lead)),
    };
    Some(Ok((inner, lead.map(Effect::Intervening))))
}

/// Refuses a reflexive trigger that tests the source of a trigger that looks back (CR 603.10a, 603.12): it is
/// made once the source has left, and keeps no copy of it. The trigger's own "if" is asked before the event
/// is written, while the source is there, and again of the source as it last existed (CR 603.4, 608.2h).
pub fn check_event(event: &TriggerEvent, effects: &[Effect]) -> Result<(), Refusal> {
    let back = match event {
        TriggerEvent::ZoneChange { from, to, .. } => {
            *from == Some(Zone::Battlefield) || *to == Zone::Graveyard
        }
        TriggerEvent::Leaves(_) | TriggerEvent::LeavesAlive(_) => true,
        TriggerEvent::Batch(inner) => return check_event(inner, effects),
        _ => false,
    };
    if back && effects.iter().any(reflexive_source) {
        return Err(shape("source test on a look-back trigger"));
    }
    Ok(())
}

/// Whether `e`, or a step of its "if" or "may", is a reflexive trigger that tests the source.
fn reflexive_source(e: &Effect) -> bool {
    match e {
        Effect::Reflexive { body, .. } => body
            .effects
            .iter()
            .any(|e| matches!(e, Effect::If { cond, .. } if tests_source(cond))),
        Effect::If {
            then, otherwise, ..
        } => then.iter().chain(otherwise).any(reflexive_source),
        Effect::May(v) | Effect::MayBy(_, v) | Effect::MayOnceEachTurn(v) => {
            v.iter().any(reflexive_source)
        }
        Effect::ChooseOne(a) => a.iter().flatten().any(reflexive_source),
        Effect::ChooseAmong(a) | Effect::ChooseSubset(a) | Effect::ChooseAmongBy(_, a) => {
            a.iter().flatten().any(reflexive_source)
        }
        Effect::Modal(m) => m.modes.iter().any(|(_, v)| v.iter().any(reflexive_source)),
        Effect::ModalPick(p) => p
            .modal
            .modes
            .iter()
            .any(|(_, v)| v.iter().any(reflexive_source)),
        Effect::ModalWeighted(p) => p
            .pick
            .modal
            .modes
            .iter()
            .any(|(_, v)| v.iter().any(reflexive_source)),
        _ => false,
    }
}

/// Whether `c` tests the source.
fn tests_source(c: &Cond) -> bool {
    match c {
        Cond::Is(ObjRef::Source, _) | Cond::Kicked | Cond::KickedWith(_) => true,
        Cond::Is(..)
        | Cond::Compare(..)
        | Cond::Prime(_)
        | Cond::GiftPromised
        | Cond::AltCostPaid(_)
        | Cond::SourceCast(_)
        | Cond::SourceCastByYou(_)
        | Cond::SpellCastFrom(_)
        | Cond::SpellCastFromCaster(_)
        | Cond::Caused(..)
        | Cond::FirstStepDraw
        | Cond::Crafting
        | Cond::PlayerAttackedYou { .. } => false,
        // Tested only when the event occurs, while the source exists.
        Cond::OnEvent(_) => false,
        Cond::Paid(_) => false,
        // Seam M1-IR2 (M1L-17, M1L-22): none reads the source.
        Cond::OpponentHasMore(_)
        | Cond::Leads(..)
        | Cond::Holds(..)
        | Cond::LibrarySearched
        | Cond::Can(_)
        | Cond::Kept(_)
        | Cond::MaxSpeed(_)
        | Cond::DayNight(_)
        | Cond::FlipWon
        | Cond::FlipWonBy(_)
        | Cond::HighestAmong(..)
        | Cond::SubjectHadCounters
        | Cond::SubjectCounters(..)
        | Cond::EventSubjectIs(_) => false,
        // Seam M1-combat (M1Z-8): the turn's step, not the source.
        Cond::DuringStep(_)
        | Cond::DuringCombat
        | Cond::FirstTurns(_)
        | Cond::During(..)
        | Cond::ActivePlayerIs(_)
        | Cond::SamePlayer(..)
        | Cond::SorceryTime(_)
        | Cond::OpponentHistory(..)
        | Cond::OpponentCounters(..)
        | Cond::OpponentCount(..) => false,
        // CR 702.30a, 702.112b, 702.104b: the source's echo-due mark,
        // renowned designation or tribute mark.
        Cond::EchoDue | Cond::Renowned | Cond::TributeNotPaid => true,
        Cond::DeclaredAttacker => false,
        Cond::AttacksEnchanted(_) => true,
        Cond::DefenderHasMostLife | Cond::DefenderCount(..) => false,
        Cond::Not(x) => tests_source(x),
        Cond::All(v) | Cond::Any(v) => v.iter().any(tests_source),
        Cond::SomePlayer(x) => tests_source(&x.cond),
    }
}

/// "This player controls `minimum` or more permanents passing `filter`" (CR
/// 109.5), as [`controls`] reads it.
pub(crate) struct Controls<'a> {
    /// The `PlayerRef` whose permanents are counted.
    pub player: &'a Value,
    /// The `ObjectFilter` the counted permanents pass.
    pub filter: &'a Value,
    /// The least count that holds.
    pub minimum: i64,
}

/// The "controls" reading of the condition `c`. Schema 239 folded
/// `Condition::Controls` into `Compare`: the count of one player's permanents
/// on the battlefield, at least a constant. Exactly that shape answers here,
/// so each place that read `Controls` lowers it as before; every other
/// `Compare` is `None`, the number comparison it always was.
pub(crate) fn controls(c: &Value) -> Option<Controls<'_>> {
    let exact = |v: &Value, keys: &[&str]| {
        v.obj().is_some_and(|m| {
            m.len() == keys.len() && m.iter().all(|(k, _)| keys.contains(&k.as_str()))
        })
    };
    let (a, left, test) = (args(c), field(args(c), "left"), field(args(c), "test"));
    let (zone, value) = (args(left), field(args(test), "value"));
    let players = field(field(args(zone), "scope"), "Players");
    let one = field(players, "players");
    let shaped = kind(c) == Some("Compare")
        && exact(a, &["left", "test"])
        && kind(left) == Some("CountObjects")
        && kind(zone) == Some("Zone")
        // "One of those permanents": a set an earlier instruction left (CR 608.2c), counted as such.
        && !super::results::marked(zone)
        && exact(args(zone), &["scope", "kind", "filter"])
        && field(args(zone), "kind").str() == Some("Permanent")
        && exact(field(args(zone), "scope"), &["Players"])
        && exact(players, &["zone", "players"])
        && field(players, "zone").str() == Some("Battlefield")
        && kind(one) == Some("One")
        && kind(test) == Some("Compare")
        && exact(args(test), &["comparison", "value"])
        && field(args(test), "comparison").str() == Some("GreaterOrEqual")
        && kind(value) == Some("Constant");
    Some(Controls {
        player: shaped.then(|| args(one))?,
        filter: field(args(zone), "filter"),
        minimum: args(value).int()?,
    })
}

/// One `Condition` (CR 608.2c, 603.4): a comparison of two numbers, "you
/// control N or more X", an object matching a filter, or `Not`, `AllOf`,
/// `AnyOf` of those; any other refuses by its `Condition::` kind.
pub fn condition(c: &Value) -> Result<Cond, Refusal> {
    let a = args(c);
    let all = |v: &Value| -> Result<Vec<Cond>, Refusal> {
        v.arr().unwrap_or(&[]).iter().map(condition).collect()
    };
    // CR 601.2i: what was so as this spell was cast, asked of the cast or of its source.
    let source = kind(c) == Some("ObjectMatches") && kind(field(a, "object")) == Some("Source");
    if let Some(k) = super::casting::as_cast::cond(if source { field(a, "filter") } else { c }) {
        return Ok(k);
    }
    // "You control N or more X" (CR 109.5): the count of permanents you
    // control passing the filter, at least `minimum`.
    let held = super::keyword_act::bearer(c);
    if let Some(cond) = held.or_else(|| controls(c).map(|v| controls_cond(&v))) {
        return cond;
    }
    // CR 500.1, 102.1: a part of the turn, and whose.
    let period = super::period::cond(c).map(Ok);
    let first = || super::casting::when::first_turns(c).map(|n| n.map(Cond::FirstTurns));
    let found = || super::found_read::cond(c).or_else(|| super::players::secret::extreme(c));
    if let Some(cond) = period.or_else(first).or_else(found) {
        return cond;
    }
    Ok(match kind(c) {
        Some("Compare") => compare_cond(a)?,
        Some("ObjectMatches") => colours_of_result(field(a, "object"), field(a, "filter"))
            .unwrap_or_else(|| object_matches(a))?,
        Some("Not") => Cond::Not(Box::new(condition(a)?)),
        Some("AllOf") => Cond::All(all(a)?),
        Some("AnyOf") => Cond::Any(all(a)?),
        // CR 702.174k: whether the source's gift was promised.
        Some("GiftPromised") => match a {
            Value::Bool(true) => Cond::GiftPromised,
            Value::Bool(false) => Cond::Not(Box::new(Cond::GiftPromised)),
            _ => return Err(shape("gift promised")),
        },
        // CR 702.187b: "if this spell's mayhem cost was paid".
        Some("Outcome") if a.str() == Some("MayhemPaid") => Cond::AltCostPaid(AltCost::Mayhem),
        Some("Outcome") if a.str() == Some("ArtSticker") => super::sticker::art(),
        // CR 508.1f: the tap by which the declaration itself has a creature attack.
        Some("Outcome") if a.str() == Some("TappedForAttacking") => Cond::DeclaredAttacker,
        // CR 732.1: the game's designation.
        Some("ItsNeitherDayNorNight") => Cond::DayNight(DayNight::Neither),
        Some("ItsNight") => Cond::DayNight(DayNight::Night),
        // CR 603.4: an opponent has more life, or controls more, than you.
        Some("ExistsPlayer") if super::filter::your_team(field(a, "players")) => {
            let (whole, b) = (field(a, "condition"), field(a, "binding").int());
            let you = b.map(|b| super::players::who::unbound(whole, b));
            let you = you.ok_or_else(|| shape("your team"))?;
            let since = crate::fields::mark();
            let read = condition(&you)?;
            crate::fields::read_rewritten(since, whole, &you);
            read
        }
        Some("ExistsPlayer") => {
            return super::players::who::condition(c)
                .unwrap_or_else(|| Err("Condition::ExistsPlayer".to_owned()));
        }
        // CR 726.2: "if you're the monarch", else today's refusal.
        Some("PlayerState") => return player_state(a),
        // Written by `super::players::took` only: a player an earlier loop kept.
        Some("KeptPlayer") => Cond::Kept(super::filter::player_ref(a)?),
        // Written by `players::took` alone: whether the one operation can be done now (CR 121.3).
        Some("CanDo") => match &super::ability::effects_of(a)?[..] {
            [one] => Cond::Can(Box::new(one.clone())),
            _ => return Err(shape("can do")),
        },
        // CR 701.24a: "if you search your library this way".
        Some("Searched") => return super::library::zones::searched(c),
        // CR 102.1: "during your turn".
        Some("PlayerIsActive") => Cond::ActivePlayerIs(super::filter::player_ref(a)?),
        // CR 603.4, 508.1, 508.4: the total power of the creatures you attacked with this combat is at least N.
        Some("PlayerDid") => {
            return super::history::player_did(a)
                .unwrap_or_else(|| Err("Condition::PlayerDid".to_owned()));
        }
        // CR 107.1: "if you control a prime number of lands".
        Some("IsPrime") => Cond::Prime(number(a)?),
        Some("PlayerIn") => controlled_by_you(a)?,
        // CR 508.6: "if they aren't attacking you".
        Some("PlayerAttacks") => attacks(a)?,
        // CR 205.2a: whether two cards with the same card types are in the set.
        Some("SubsetMeets") => super::arith::subset(a)?,
        // A payment or what a player did: the pay family, else today's refusal.
        other => {
            return super::pay::cond(c)
                .unwrap_or_else(|| Err(format!("Condition::{}", other.unwrap_or("?"))));
        }
    })
}

/// `PlayerIn`: "if you controlled that creature", a player among some of whom the one asked about here is an object's
/// controller, now or as it last existed (CR 608.2h), and the others are you. Any other refuses by name.
fn controlled_by_you(a: &Value) -> Result<Cond, Refusal> {
    let you = super::filter::player_set(field(a, "players")) == Ok(PlayerSet::One(PlayerRef::You));
    match player_ref(field(a, "player")) {
        // Wrong lowering (scenario mutant): whoever controlled it, you did.
        Ok(PlayerRef::ControllerOf(o)) if you && toggle::on("you-controlled-it-unread") => {
            Ok(Cond::Is(o, Filter::Type(gx_ir::filter::CardType::Creature)))
        }
        Ok(PlayerRef::ControllerOf(o)) if you => Ok(Cond::Is(o, Filter::Controller(Relation::You))),
        _ => Err("Condition::PlayerIn".to_owned()),
    }
}

/// `PlayerAttacks`: a player is attacking another when a creature the first controls attacks the second
/// (CR 508.6), not a planeswalker or a battle of theirs (CR 508.1b).
fn attacks(a: &Value) -> Result<Cond, Refusal> {
    let who = |name| super::filter::relation_of_player(field(a, name));
    let deny = || "Condition::PlayerAttacks".to_owned();
    // CR 303.4: whom a Curse enchants, `players::attacking` reads.
    if super::evsubj::enchanted_attacked() {
        return Err(deny());
    }
    let on = who("defender").ok_or_else(deny)?;
    // Wrong lowering (scenario mutant): whoever is attacked, it is that player.
    let mut of = vec![if toggle::on("attacking-a-player-is-attacking-anyone") {
        Filter::Attacking
    } else {
        Filter::AttackingPlayer(on)
    }];
    // CR 506.2: every attacking creature is the active player's.
    if player_ref(field(a, "attacker")) != Ok(PlayerRef::ActivePlayer) {
        of.push(Filter::Controller(who("attacker").ok_or_else(deny)?));
    }
    let attackers = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(of),
    };
    Ok(Cond::Compare(
        Num::Count(Box::new(attackers)),
        Cmp::Ge,
        Num::Fixed(1),
    ))
}

/// The condition `PlayerState` of payload `a` (CR 726.2, 702.131c, 702.179e,
/// 700.13, 700.11, 309.7, 700.8c, 122.1f, 505.1); any other state or
/// non-controller `Monarch` refuses by shape.
fn player_state(a: &Value) -> Result<Cond, Refusal> {
    let p = player_ref(field(a, "player")).map_err(|_| shape("player state"))?;
    let hist = |h| {
        Cond::Compare(
            Num::Expr(Box::new(Expr::TurnHistory(PlayerSet::One(p), h))),
            Cmp::Ge,
            Num::Fixed(1),
        )
    };
    match (p, field(a, "state").str()) {
        (p, Some("Monarch")) => Ok(Cond::Holds(SeatDesignation::Monarch, p)),
        (p, Some("Initiative")) => Ok(Cond::Holds(SeatDesignation::Initiative, p)),
        (PlayerRef::You, Some("CitysBlessing")) => {
            // CR 702.131c, 702.131d: the designation, not a count of permanents.
            Ok(if toggle::on("blessing-read-as-monarch") {
                Cond::Holds(SeatDesignation::Monarch, PlayerRef::You)
            } else {
                Cond::Holds(SeatDesignation::CitysBlessing, PlayerRef::You)
            })
        }
        // CR 508.1b, 506.4c: a creature attacks that player, not a planeswalker or a battle of theirs. Only
        // of the players a loop goes over: "you've been attacked" asks who declared it (CR 508.6).
        (PlayerRef::Bound(b), Some("BeingAttacked")) => {
            let attackers = ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::AttackingPlayer(Relation::Bound(b)),
            };
            Ok(Cond::Compare(
                Num::Count(Box::new(attackers)),
                Cmp::Ge,
                Num::Fixed(1),
            ))
        }
        (p, Some("CitysBlessing")) => Ok(Cond::Holds(SeatDesignation::CitysBlessing, p)),
        // CR 702.195b: the designation, not a count of permanents.
        (p, Some("EnduringStory")) => Ok(Cond::Holds(SeatDesignation::EnduringStory, p)),
        (p, Some("MaxSpeed")) => Ok(Cond::MaxSpeed(p)),
        (_, Some("CommittedCrime")) => Ok(hist(History::Crimes)),
        (_, Some("Descended")) => Ok(hist(History::Descended)),
        // CR 309.7: at least one dungeon completed.
        (p, Some("CompletedDungeon")) => Ok(Cond::Compare(
            Num::Expr(Box::new(Expr::DungeonsCompleted(p))),
            Cmp::Ge,
            Num::Fixed(1),
        )),
        (p, Some("FullParty")) => Ok(Cond::Compare(
            Num::Expr(Box::new(Expr::PartySize(p))),
            Cmp::Ge,
            Num::Fixed(4),
        )),
        // CR 122.1f: a player is poisoned iff they have one or more poison counters.
        (p, Some("Poisoned")) => Ok(Cond::Compare(
            Num::Expr(Box::new(Expr::PlayerCounters(
                Counter::Poison,
                PlayerSet::One(p),
            ))),
            Cmp::Ge,
            Num::Fixed(1),
        )),
        // CR 503.1: it is the upkeep step of that player's turn.
        (p, Some("InTheirUpkeep")) => Ok(Cond::All(vec![
            Cond::ActivePlayerIs(p),
            Cond::DuringStep(Step::Upkeep),
        ])),
        // CR 505.1: it is your main phase, one window of the turn.
        (PlayerRef::You, Some("InTheirMainPhase")) => Ok(Cond::During(
            gx_ir::casting::Period::Main,
            gx_ir::casting::Turns::Yours,
        )),
        // The same of another player: that player's turn, and a main phase.
        (p, Some("InTheirMainPhase")) => Ok(Cond::All(vec![
            Cond::ActivePlayerIs(p),
            Cond::Any(vec![
                Cond::DuringStep(Step::PrecombatMain),
                Cond::DuringStep(Step::PostcombatMain),
            ]),
        ])),
        _ => Err(shape("player state")),
    }
}

/// Lowers the "you control N or more X" reading `v` (CR 109.5), or "a player who controls".
fn controls_cond(v: &Controls<'_>) -> Result<Cond, Refusal> {
    // CR 603.4, 202.3: the highest of a set, ties included.
    if let Some(r) = super::players::who::controls_extreme(v) {
        return r;
    }
    // CR 109.5, 608.2c, 506.2, 603.2: you, the player of the loop the condition is asked in, the
    // source's defending player, or the player the event names.
    let whose =
        super::filter::relation_of_player(v.player).ok_or_else(|| shape("controls player"))?;
    let n = i32::try_from(v.minimum).map_err(|_| shape("controls minimum"))?;
    let f = and(
        and(Filter::Permanent, filter(v.filter)?),
        Filter::Controller(whose),
    );
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: f,
    };
    Ok(Cond::Compare(
        Num::Count(Box::new(set)),
        Cmp::Ge,
        Num::Fixed(n),
    ))
}

/// Lowers a `Compare` condition `a` (number comparison, life-history or paid-cost check).
fn compare_cond(a: &Value) -> Result<Cond, Refusal> {
    let (left, t) = (field(a, "left"), field(a, "test"));
    if kind(t) != Some("Compare") {
        return Err(format!("NumberTest::{}", kind(t).unwrap_or("?")));
    }
    if let Some(r) = super::players::who::leads(left, t) {
        return r;
    }
    if let Some(r) = super::history::cond(left, t)
        .or_else(|| super::lanes::paid_cast::cond(left, t))
        .or_else(|| super::dice::cond(left, t))
    {
        return r;
    }
    let (cmp, right) = (
        comparison(field(args(t), "comparison"))?,
        number(field(args(t), "value"))?,
    );
    // CR 508.1a: the tally counts attackers, the text the times their player attacked: only "none"
    // and "some" are the same of both.
    if !none_or_some(cmp, &right) && super::lanes::m1p_raid::attack_history(left).is_some() {
        return Err(shape("attack count"));
    }
    Ok(super::mostlife::compared(number(left)?, cmp, right))
}

/// Whether the comparison with `right` asks no more than whether there is one.
const fn none_or_some(cmp: Cmp, right: &Num) -> bool {
    matches!(
        (cmp, right),
        (Cmp::Ge | Cmp::Lt, Num::Fixed(1)) | (Cmp::Gt | Cmp::Le | Cmp::Eq, Num::Fixed(0))
    )
}

/// CR 607.2a: whether there are cards exiled with the source, as the count of that set; `None` where
/// `f` is no such test of the source `o`. The node also stands for how many the source has exiled in
/// the whole game, cards that left exile included, which the set does not know: a test for more than
/// one is refused.
fn exiled_count(o: &Value, f: &Value) -> Option<Result<Cond, Refusal>> {
    let (p, t) = (field(args(f), "property"), field(args(f), "test"));
    let asks = kind(o) == Some("Source")
        && kind(f) == Some("Property")
        && p.str() == Some("ExiledCount")
        && kind(t) == Some("Compare");
    asks.then(|| {
        let set = super::filter::linked_all();
        let cmp = comparison(field(args(t), "comparison"))?;
        let n = number(field(args(t), "value"))?;
        if !none_or_some(cmp, &n) {
            return Err(shape("ExiledCount over the game"));
        }
        Ok(Cond::Compare(Num::Count(Box::new(set)), cmp, n))
    })
}

/// "If no mana was spent to cast it", of the one object `o` (CR 601.2h): the comparison the filter
/// `f` makes of the mana spent on its candidate, or of the mana symbols in the candidate's mana cost
/// (CR 202.1, 107.4), made of `o`; `None` for any other filter.
fn spent_on(o: &Value, f: &Value) -> Option<Result<Cond, Refusal>> {
    (kind(f) == Some("Condition")).then_some(())?;
    let turned = kind(args(f)) == Some("Not");
    let test = if turned { args(args(f)) } else { args(f) };
    let left = field(args(test), "left");
    let of_candidate = kind(test) == Some("Compare")
        && match kind(left) {
            Some("ManaSpent") => kind(field(args(left), "object")) == Some("Candidate"),
            Some("CountManaSymbols") => super::holds(field(args(left), "objects"), "Candidate"),
            _ => false,
        };
    of_candidate.then(|| {
        let spent = match kind(left) {
            Some("CountManaSymbols") => {
                let one = super::anyof::with(field(args(left), "objects"), "args", o);
                super::anyof::with(args(left), "objects", &one)
            }
            _ => super::anyof::with(args(left), "object", o),
        };
        let left = super::anyof::with(left, "args", &spent);
        let copy = super::anyof::with(args(test), "left", &left);
        let since = crate::fields::mark();
        let c = compare_cond(&copy)?;
        crate::fields::read_rewritten(since, args(test), &copy);
        Ok(if turned { Cond::Not(Box::new(c)) } else { c })
    })
}

/// Whether `v` is the `State` filter `name`.
fn is_state(v: &Value, name: &str) -> bool {
    kind(v) == Some("State") && args(v).str() == Some(name)
}

/// Lowers an `ObjectMatches` condition `a` (kicker and counter look-back
/// special cases, else `Cond::Is`).
fn object_matches(a: &Value) -> Result<Cond, Refusal> {
    let o = field(a, "object");
    let f = field(a, "filter");
    // CR 603.10a: "if it had counters on it", the subject as it left.
    if super::counter::had_any(a) {
        return Ok(Cond::SubjectHadCounters);
    }
    let own = || exiled_count(o, f).or_else(|| super::history::source_damaged(o, f));
    if let Some(c) = (spent_on(o, f).or_else(|| super::arith::spent_test(o, f))).or_else(own) {
        return c;
    }
    if kind(o) == Some("EventSubject") && is_state(f, "ManaSpentBelowManaValue") {
        return Ok(underpaid());
    }
    // CR 702.105a, 508.1: the creature attacks a player whose life is the greatest.
    if kind(o) == Some("Source") && super::mostlife::is_defender_filter(f) {
        return Ok(Cond::DefenderHasMostLife);
    }
    if kind(o) == Some("Source") {
        if kind(f) == Some("State") {
            if let Some(c) = paid_state(f) {
                return Ok(c);
            }
            if args(f).str() == Some("CastDuringOwnMainPhase") {
                return Ok(cast_in_own_main());
            }
        }
        // CR 702.33f: kicked with one named kicker cost.
        if kind(f) == Some("KickedWith") {
            return Ok(Cond::KickedWith(kicked_with(f)?));
        }
        // CR 601.2, 603.4: "if you cast it (from your hand)".
        if kind(f) == Some("Cast") {
            return cast_cond_with(f, true);
        }
        // "If you cast it during your main phase" with the cast spelled out:
        // an `AllOf` of the two source tests.
        if kind(f) == Some("AllOf")
            && let Some(c) = cast_and_main_cond(f)
        {
            return c;
        }
        if kind(f) == Some("Not") {
            let inner = args(f);
            if kind(inner) == Some("Cast") {
                return super::cast_filter::source_not_cast(inner);
            }
            if kind(inner) == Some("State") {
                if args(inner).str() == Some("CastDuringOwnMainPhase") {
                    return Ok(Cond::Not(Box::new(cast_in_own_main())));
                }
                if let Some(c) = paid_state(inner) {
                    return Ok(Cond::Not(Box::new(c)));
                }
            }
            if kind(inner) == Some("KickedWith") {
                return Ok(Cond::Not(Box::new(Cond::KickedWith(kicked_with(inner)?))));
            }
        }
    }
    let main = |f: &Value| args(f).str() == Some("CastDuringOwnMainPhase");
    let cast = |f: &Value| kind(f) == Some("Cast") || (kind(f) == Some("State") && main(f));
    if cast(f) || (kind(f) == Some("Not") && cast(args(f))) {
        return Err(shape("cast test of another object"));
    }
    Ok(match obj_ref(o)? {
        ObjRef::EventSubject => Cond::EventSubjectIs(filter(f)?),
        o => Cond::Is(o, super::evsubj::of_object(o, || filter(f))?),
    })
}

/// Whether less mana was spent on the spell cast than its mana value: both
/// numbers are the cast's own and never change, so it is tested then alone (CR 601.2h, 202.3e, 603.4).
fn underpaid() -> Cond {
    let of = |e| Num::Expr(Box::new(e));
    Cond::OnEvent(Box::new(Cond::Compare(
        of(Expr::ManaSpent(ObjRef::EventSubject, 0x3F)),
        Cmp::Lt,
        of(Expr::Of(Prop::ManaValue, ObjRef::EventSubject)),
    )))
}

/// CR 105.2, 608.2c: "if it had N colours" of the card an earlier move took,
/// as it was before the move: the number of colours of that object compared as
/// stated (no colour-count filter atom names every N). `None` for any other
/// object or test.
fn colours_of_result(o: &Value, f: &Value) -> Option<Result<Cond, Refusal>> {
    if kind(o) != Some("Result") || kind(f) != Some("Property") {
        return None;
    }
    let p = args(f);
    let t = field(p, "test");
    if p.get("property").and_then(Value::str) != Some("ColorCount") || kind(t) != Some("Compare") {
        return None;
    }
    Some((|| {
        let n = Num::Expr(Box::new(Expr::Of(Prop::ColorCount, obj_ref(o)?)));
        let ta = args(t);
        Ok(Cond::Compare(
            n,
            comparison(field(ta, "comparison"))?,
            number(field(ta, "value"))?,
        ))
    })())
}

/// The condition that the spell was cast in its controller's main phase: it was cast, the active
/// player is its controller, and the phase is a main phase. No cast-time
/// fact is kept, because a phase cannot end while the stack holds an object
/// (CR 500.2): a spell resolves in the step or phase it was cast in, and an
/// enter trigger of the permanent it becomes resolves there too. So the phase
/// now is the phase of the cast, and the controller is the caster while the
/// spell is on the stack (owner decision on #2733: no caster record). A copy
/// was not cast (CR 707.10), which `SourceCast` already refuses.
fn cast_in_own_main() -> Cond {
    // Test-only wrong lowerings (docs/hld/16-scenarios.md, "Oracle faces").
    let own = toggle::on("main-phase-test-any-turn");
    let step = toggle::on("main-phase-test-any-step");
    let mut all = vec![Cond::SourceCast(None)];
    if !own {
        all.push(Cond::ActivePlayerIs(PlayerRef::You));
    }
    if !step {
        all.push(Cond::Any(vec![
            Cond::DuringStep(Step::PrecombatMain),
            Cond::DuringStep(Step::PostcombatMain),
        ]));
    }
    Cond::All(all)
}

/// The zone a `Cast` object filter `f` names (CR 601.2a).
fn cast_and_main_cond(f: &Value) -> Option<Result<Cond, Refusal>> {
    let part = |x: &Value| match kind(x) {
        Some("Cast") => Some(cast_cond_with(x, true)),
        Some("State") if args(x).str() == Some("CastDuringOwnMainPhase") => {
            Some(Ok(cast_in_own_main()))
        }
        _ => None,
    };
    let parts: Option<Vec<_>> = args(f).arr().unwrap_or(&[]).iter().map(part).collect();
    let v = parts.filter(|v| !v.is_empty())?;
    let mut v = match v.into_iter().collect::<Result<Vec<_>, _>>() {
        Ok(v) => v,
        Err(e) => return Some(Err(e)),
    };
    let main = cast_in_own_main();
    if v.contains(&main) {
        v.retain(|c| !matches!(c, Cond::SourceCast(None) | Cond::SourceCastByYou(None)));
    }
    Some(Ok(if let [one] = v.as_slice() {
        one.clone()
    } else {
        Cond::All(v)
    }))
}

fn cast_cond_with(f: &Value, caster_is_you: bool) -> Result<Cond, Refusal> {
    let (z, by_you) = super::cast_filter::cast_from_of_with(args(f), caster_is_you)?;
    Ok(if by_you {
        Cond::SourceCastByYou(z)
    } else {
        Cond::SourceCast(z)
    })
}

/// A limit on the attackers of "that combat phase" is made only where the instruction before it adds one: it
/// joins the condition under which that one does (CR 500.8, 608.2c). Else it would hold in a combat phase that
/// another card added. A limit that follows anything else refuses.
pub(super) fn limit_of_added(effects: &mut Vec<Effect>) -> Result<(), Refusal> {
    fn adds(e: &Effect) -> bool {
        match e {
            Effect::AddCombat { .. } => true,
            Effect::AddPart { what, .. } => matches!(what, gx_ir::effect::AddedPart::Combat),
            Effect::Repeat(_, v) => v.last().is_some_and(adds),
            Effect::If {
                then, otherwise, ..
            } => otherwise.is_empty() && then.last().is_some_and(adds),
            _ => false,
        }
    }
    let limits = |e: &Effect| matches!(e, Effect::Continuous(c) if c.duration == gx_ir::continuous::Duration::DuringAddedCombat);
    let Some(i) = effects.iter().position(limits) else {
        return Ok(());
    };
    let before = i.checked_sub(1).and_then(|b| effects.get(b));
    if !before.is_some_and(adds) {
        return Err(shape("only attackers of a phase not added before"));
    }
    if matches!(before, Some(Effect::If { .. })) {
        let limit = effects.remove(i);
        if let Some(Effect::If { then, .. }) = effects.get_mut(i - 1) {
            then.push(limit);
        }
    }
    Ok(())
}
