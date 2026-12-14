//! `gx-front::lower::keyword_act`: `KeywordAction`s that lower to
//! [`Effect::KeywordAct`] (CR 701). Design: `docs/hld/02-ir-program-filters.md`.

use super::filter::{number, obj_ref, player_ref, player_set, set, set_list};
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::ability::{DelayedTrigger, TriggerEvent};
use gx_ir::effect::{Effect, KeywordAct, ManifestKind};
use gx_ir::filter::PlayerSet;
use gx_ir::flow::DayNight;

/// The member `k` of an object, or null.
fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Lowers `KeywordAction::Connive` (CR 701.50a): the one permanent named
/// connives, and the actor is that object's controller. A count is a number
/// ("connives 2", CR 701.50e); an actor other than the object's controller
/// refuses by its shape.
pub(super) fn connive(a: &Value, x: &Value) -> Result<Effect, Refusal> {
    if super::statics::check_keys(x, &["amount", "object"]).is_err() {
        return Err(shape("connive"));
    }
    let actor = field(a, "actor");
    let by_controller = kind(actor) == Some("One")
        && kind(args(actor)) == Some("ControllerOf")
        && args(args(actor)) == field(x, "object");
    if !by_controller {
        return Err(shape("connive actor"));
    }
    let n = match x.get("amount") {
        None | Some(Value::Null) => gx_ir::value::Value::Fixed(1),
        Some(v) => number(v)?,
    };
    Ok(Effect::KeywordAct(Box::new(KeywordAct::Connive(
        obj_ref(field(x, "object"))?,
        n,
    ))))
}

/// The most extra turns one instruction unrolls ("two extra turns", CR 500.7).
const MAX_EXTRA_TURNS: i64 = 4;

/// Whether `actor` is "you", the controller of the ability.
fn is_you(actor: &Value) -> bool {
    kind(actor) == Some("One") && kind(args(actor)) == Some("AbilityController")
}

/// `KeywordAction::TakeExtraTurn`, `Monstrosity` and a single object's
/// `PhaseOut` (CR 500.7, 701.37a, 702.26a): `None` for any other action.
pub(super) fn turn_phase(a: &Value, act: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    let actor = field(a, "actor");
    if let Some(x) = act.get("TakeExtraTurn") {
        return Some(extra_turn(actor, x));
    }
    if let Some(x) = act.get("Monstrosity") {
        return Some(monstrosity(actor, x));
    }
    let x = act.get("PhaseOut").filter(|x| x.get("object").is_some())?;
    Some(phase_out(actor, x))
}

/// "Take an extra turn": the actor is one player ("you" or a target); a count
/// is a constant of 1 to 4, unrolled into one turn each (CR 500.7).
fn extra_turn(actor: &Value, x: &Value) -> Result<Vec<Effect>, Refusal> {
    super::statics::check_keys(x, &["times"]).map_err(|_| shape("extra turn"))?;
    let n = match x.get("times") {
        None | Some(Value::Null) => 1,
        Some(t) if kind(t) == Some("Constant") => match args(t).int() {
            Some(n) if (1..=MAX_EXTRA_TURNS).contains(&n) => n as usize,
            _ => return Err(shape("extra turn times")),
        },
        Some(_) => return Err(shape("extra turn times")),
    };
    let PlayerSet::One(p) = player_set(actor)? else {
        return Err(shape("extra turn actor"));
    };
    let turn = Effect::KeywordAct(Box::new(KeywordAct::ExtraTurn(p)));
    Ok(vec![turn; n])
}

/// "Monstrosity N": the source permanent's controller is the actor and the
/// subject is the source (CR 701.37a).
fn monstrosity(actor: &Value, x: &Value) -> Result<Vec<Effect>, Refusal> {
    super::statics::check_keys(x, &["amount", "subject"]).map_err(|_| shape("monstrosity"))?;
    if !is_you(actor) || !matches!(x.get("subject"), None | Some(Value::Null)) {
        return Err(shape("monstrosity actor"));
    }
    let n = number(field(x, "amount"))?;
    Ok(vec![Effect::KeywordAct(Box::new(KeywordAct::Monstrosity(
        n,
    )))])
}

/// "Become the monarch" (CR 726.2) and "venture into the dungeon" (CR 701.49a; naming a
/// dungeon, CR 701.49d, is not in the data): one effect of the actor; `None` for any other action.
pub(super) fn player_action(a: &Value, act: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    // CR 701.66a, 701.63a, 701.70a: earthbend, endure and recruit.
    if let Some(x) = act.get("Earthbend") {
        return Some(earthbend(a, x));
    }
    if let Some(x) = act.get("Endure") {
        return Some(endure(a, x));
    }
    if act.str() == Some("Recruit") {
        return Some(recruit(a));
    }
    if let Some(x) = act.get("GainEnergy") {
        return Some(gain_energy(a, x));
    }
    // CR 732.1: "it becomes day" and "it becomes night".
    if let Some(d @ ("BecomeDay" | "BecomeNight")) = act.str() {
        let d = if d == "BecomeDay" {
            DayNight::Day
        } else {
            DayNight::Night
        };
        return Some(if is_you(field(a, "actor")) {
            Ok(vec![Effect::KeywordAct(Box::new(
                KeywordAct::BecomeDayNight(d),
            ))])
        } else {
            Err(shape("day or night actor"))
        });
    }
    let k @ ("BecomeMonarch" | "Venture" | "Learn") = act.str()? else {
        return None;
    };
    Some(match (player_set(field(a, "actor")), k) {
        (Ok(PlayerSet::One(p)), "Learn") => Ok(learn(p)),
        (Ok(_), "Learn") => Err(super::shape("learn actor")),
        (Err(e), _) => Err(e),
        (Ok(PlayerSet::One(p)), "Venture") => Ok(vec![Effect::Venture(p)]),
        (Ok(PlayerSet::One(p)), _) => Ok(vec![Effect::BecomeMonarch(p)]),
        (Ok(_), "Venture") => Err(super::shape("venture actor")),
        (Ok(_), _) => Err(super::shape("monarch actor")),
    })
}

/// "Get {E}..." (CR 107.14): the actors each put that many energy counters on
/// themselves, as one player-counter placement (CR 122.1, 122.6).
fn gain_energy(a: &Value, x: &Value) -> Result<Vec<Effect>, Refusal> {
    super::statics::check_keys(x, &["amount"]).map_err(|_| shape("gain energy"))?;
    let count = number(field(x, "amount"))?;
    // Mutant: one energy whatever the amount.
    let count = if crate::toggle::on("energy-gain-is-one") {
        gx_ir::value::Value::Fixed(1)
    } else {
        count
    };
    Ok(vec![Effect::PutPlayerCounters {
        players: player_set(field(a, "actor"))?,
        counter: gx_ir::effect::Counter::Energy,
        count,
    }])
}

/// "[Object] phases out": one object by reference, for its controller.
fn phase_out(actor: &Value, x: &Value) -> Result<Vec<Effect>, Refusal> {
    super::statics::check_keys(x, &["object"]).map_err(|_| shape("phase out"))?;
    if !is_you(actor) {
        return Err(shape("phase out actor"));
    }
    let o = obj_ref(field(x, "object"))?;
    let s = gx_ir::filter::ObjSet::One(o);
    Ok(vec![Effect::KeywordAct(Box::new(KeywordAct::PhaseOut(s)))])
}

/// `Operation::KeywordEach` of `PhaseOut` (CR 702.26a) or of `Goad`: one `PhaseOut` per set
/// of the objects (a union of targets is several sets), for the caller to
/// join in one batch (CR 608.2f). A phase-out "until" an event refuses by its
/// shape.
pub(super) fn keyword_each(a: &Value) -> Result<Vec<Effect>, Refusal> {
    // A goad of a set (CR 701.15a) is one effect (`lanes::goad`).
    if field(field(a, "action"), "Goad").obj().is_some() {
        return super::lanes::goad::each(a).map(|e| vec![e]);
    }
    let phase = field(field(a, "action"), "PhaseOut");
    if !matches!(phase.get("until"), None | Some(Value::Null)) || !is_you(field(a, "actor")) {
        return Err(shape("phase out each"));
    }
    if super::statics::check_keys(a, &["action", "actor", "objects"]).is_err() {
        return Err(shape("keyword each"));
    }
    // A word of five or more targets stays one set (`lanes::m1_t4::big_word`).
    let objects = field(a, "objects");
    let mut sets = Vec::new();
    if super::lanes::m1_t4::big_word(objects) {
        sets.push(set(objects)?);
    } else {
        set_list(objects, &mut sets)?;
    }
    let phase = |s| Effect::KeywordAct(Box::new(KeywordAct::PhaseOut(s)));
    Ok(sets.into_iter().map(phase).collect())
}

/// `Operation::Manifest` from the top of the actor's own library, and
/// `KeywordAction::ManifestDread` (CR 701.40a, 701.58a, 701.62a): one
/// `KeywordAct::Manifest`. The actor is one player, who is also the library's
/// player; a new permanent that enters with anything but the default, a
/// library of another player, a pile or hand of cards and a dread with a
/// count refuse by their shapes.
pub(super) fn manifest(a: &Value) -> Result<Effect, Refusal> {
    super::statics::check_keys(a, &["actor", "cloak", "entry", "source"])
        .map_err(|_| shape("manifest"))?;
    let entry = field(a, "entry");
    let inert = matches!(field(entry, "controller"), Value::Null)
        && field(entry, "counters")
            .arr()
            .is_some_and(<[Value]>::is_empty)
        && field(entry, "states")
            .arr()
            .is_some_and(<[Value]>::is_empty)
        && matches!(field(entry, "tapped"), Value::Bool(false));
    if !inert {
        return Err(shape("manifest entry"));
    }
    let Some(top) = field(a, "source").get("TopOfLibrary") else {
        return Err(shape("manifest source"));
    };
    let PlayerSet::One(who) = player_set(field(a, "actor"))? else {
        return Err(shape("manifest actor"));
    };
    if player_ref(field(top, "player"))? != who {
        return Err(shape("manifest library"));
    }
    let kind = match field(a, "cloak") {
        Value::Bool(true) => ManifestKind::Cloak,
        _ => ManifestKind::Manifest,
    };
    let count = number(field(top, "count"))?;
    Ok(Effect::KeywordAct(Box::new(KeywordAct::Manifest {
        who,
        kind,
        count,
    })))
}

/// `KeywordAction::ManifestDread` and `KeywordAction::RingTempts` (CR 701.62a,
/// 701.54a); `None` for any other action.
pub(super) fn dread_or_ring(a: &Value, act: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    manifest_dread(a, act).or_else(|| ring_tempts(a, act))
}

/// "Manifest dread": once, by the actor (CR 701.62a); `None` for any other action.
pub(super) fn manifest_dread(a: &Value, act: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    let x = act.get("ManifestDread")?;
    if !matches!(x.get("times"), None | Some(Value::Null)) {
        return Some(Err(shape("manifest dread times")));
    }
    Some(match player_set(field(a, "actor")) {
        Ok(PlayerSet::One(who)) => Ok(vec![Effect::KeywordAct(Box::new(KeywordAct::Manifest {
            who,
            kind: ManifestKind::Dread,
            count: gx_ir::value::Value::Fixed(1),
        }))]),
        Ok(_) => Err(shape("manifest dread actor")),
        Err(e) => Err(e),
    })
}

/// `KeywordAction::RingTempts` (CR 701.54a): the Ring tempts the ability's
/// controller; `None` for any other action. Any other actor refuses by its
/// shape.
pub(super) fn ring_tempts(a: &Value, act: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    act.str().filter(|s| *s == "RingTempts")?;
    Some(if is_you(field(a, "actor")) {
        Ok(vec![Effect::KeywordAct(Box::new(KeywordAct::RingTempts(
            gx_ir::filter::PlayerRef::You,
        )))])
    } else {
        Err(shape("ring tempts actor"))
    })
}

/// "Learn" (CR 701.48a): the player may discard a card, and draws one if they
/// did. The format has no cards from outside the game, so the first choice the
/// rule gives (a Lesson fetched into hand) is never on offer. With an empty
/// hand there is nothing to discard, so the optional pair is not asked.
fn learn(who: gx_ir::filter::PlayerRef) -> Vec<Effect> {
    use gx_ir::discard::Discard;
    use gx_ir::value::Value as Num;
    let mut rummage = vec![Effect::Discard(Box::new(Discard::Cards {
        players: PlayerSet::One(who),
        count: Num::Fixed(1),
        random: false,
    }))];
    // Mutant: the discard is made and nothing is drawn for it.
    if !crate::toggle::on("learn-no-draw") {
        rummage.push(Effect::Draw(PlayerSet::One(who), Num::Fixed(1)));
    }
    // Mutant: the rummage is not optional.
    if crate::toggle::on("learn-forced") {
        return rummage;
    }
    vec![Effect::May(rummage)]
}

/// "Earthbend N" (CR 701.66a): the target land becomes a 0/0 land creature with
/// haste in addition to its other types, with no end; N +1/+1 counters go on
/// it; and when that land dies or is put into exile, it returns to the
/// battlefield tapped under its controller's control. The two returns are two
/// delayed triggers naming the target, each firing once (CR 603.7c); a land
/// that went elsewhere (hand, library) is not returned. Only "you" earthbends a
/// target of the ability (CR 701.66a: "target land you control").
pub(super) fn earthbend(a: &Value, x: &Value) -> Result<Vec<Effect>, Refusal> {
    use gx_ir::cda::{Cda, CdaChange};
    use gx_ir::change::Change;
    use gx_ir::continuous::{Continuous, Duration};
    use gx_ir::effect::{Body, Recipient};
    use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, Zone};
    use gx_ir::keyword::Keyword;
    use gx_ir::value::Value as Num;
    super::statics::check_keys(x, &["amount", "object"]).map_err(|_| shape("earthbend"))?;
    if !is_you(field(a, "actor")) {
        return Err(shape("earthbend actor"));
    }
    let ObjRef::Target(i) = obj_ref(field(x, "object"))? else {
        return Err(shape("earthbend object"));
    };
    let n = number(field(x, "amount"))?;
    let cda = |change| Change::Cda(Box::new(Cda { change, cda: false }));
    let mut changes = vec![
        cda(CdaChange::AddTypes(vec![CardType::Creature])),
        cda(CdaChange::SetBasePt(0, 0)),
    ];
    // Mutant: the land is not given haste.
    if !crate::toggle::on("earthbend-no-haste") {
        changes.push(Change::GrantKeyword(Keyword::Haste));
    }
    let target = ObjSet::One(ObjRef::Target(i));
    let mut out = vec![
        Effect::Continuous(Continuous {
            duration: Duration::Indefinite,
            changes,
            on: Recipient::Target(i),
        }),
        Effect::AddCounters {
            on: target,
            counter: gx_ir::effect::Counter::PlusOne,
            count: n,
        },
    ];
    // Mutant: the land is never returned.
    if crate::toggle::on("earthbend-no-return") {
        return Ok(out);
    }
    let tapped = !crate::toggle::on("earthbend-returns-untapped");
    for to in [Zone::Graveyard, Zone::Exile] {
        out.push(Effect::DelayedTrigger(Box::new(DelayedTrigger {
            event: TriggerEvent::ZoneChange {
                from: Some(Zone::Battlefield),
                to,
                objects: Filter::Any,
            },
            body: Body {
                effects: vec![Effect::PutOntoBattlefieldWithCounters {
                    set: ObjSet::One(ObjRef::EventDestination),
                    controller: PlayerRef::You,
                    tapped,
                    counter: gx_ir::effect::Counter::PlusOne,
                    count: Num::Fixed(0),
                }],
                ..Default::default()
            },
            subject: Some(i),
            once: true,
            next: true,
            hold: None,
            player: None,
        })));
    }
    Ok(out)
}

/// "Recruit" (CR 701.70a): draw a card, then discard a card; if the card
/// discarded is not a land, create a 1/1 white Human Soldier creature token.
/// The discard reads what this instruction discarded (`ObjSet::MovedWhere` of
/// its index, CR 608.2c): with an empty hand nothing is discarded and no token
/// is made. Only "you" recruits.
pub(super) fn recruit(a: &Value) -> Result<Vec<Effect>, Refusal> {
    use gx_ir::discard::Discard;
    use gx_ir::filter::{CardType, Colour, Filter, ObjSet, PlayerRef};
    use gx_ir::flow::Cond;
    use gx_ir::tokens::{CreateTokens, TokenFace};
    use gx_ir::value::{Cmp, Value as Num};
    if !is_you(field(a, "actor")) {
        return Err(shape("recruit actor"));
    }
    let who = PlayerRef::You;
    let face = TokenFace {
        types: vec![CardType::Creature],
        supertypes: Vec::new(),
        subtypes: vec!["Human".to_owned(), "Soldier".to_owned()],
        colours: vec![Colour::W],
        pt: Some((1, 1)),
        abilities: Vec::new(),
        name: None,
        back: None,
    };
    let token = Effect::CreateTokens(Box::new(CreateTokens {
        count: Num::Fixed(1),
        who,
        face,
    }));
    // Mutant: the token is made whatever was discarded.
    let nonland = if crate::toggle::on("recruit-any-discard") {
        Filter::Any
    } else {
        Filter::Not(Box::new(Filter::Type(CardType::Land)))
    };
    Ok(vec![
        Effect::Draw(PlayerSet::One(who), Num::Fixed(1)),
        Effect::Discard(Box::new(Discard::Cards {
            players: PlayerSet::One(who),
            count: Num::Fixed(1),
            random: false,
        })),
        Effect::If {
            cond: Cond::Compare(
                Num::Count(Box::new(ObjSet::MovedWhere(1, Box::new(nonland)))),
                Cmp::Ge,
                Num::Fixed(1),
            ),
            // Mutant: the token is never made.
            then: if crate::toggle::on("recruit-no-token") {
                Vec::new()
            } else {
                vec![token]
            },
            otherwise: Vec::new(),
        },
    ])
}

/// "Endure N" (CR 701.63a): the permanent's controller puts N +1/+1 counters on
/// it or creates an N/N white Spirit creature token, their choice. Endure 0
/// does nothing (CR 701.63b). The token's size is a printed number, so an
/// amount that is not a constant (an X, a count) refuses `shape:endure amount`;
/// only "you" endures.
pub(super) fn endure(a: &Value, x: &Value) -> Result<Vec<Effect>, Refusal> {
    use gx_ir::filter::{CardType, Colour, ObjSet, PlayerRef};
    use gx_ir::tokens::{CreateTokens, TokenFace};
    use gx_ir::value::Value as Num;
    super::statics::check_keys(x, &["amount", "object"]).map_err(|_| shape("endure"))?;
    if !is_you(field(a, "actor")) {
        return Err(shape("endure actor"));
    }
    let obj = obj_ref(field(x, "object"))?;
    let Num::Fixed(n) = number(field(x, "amount"))? else {
        return Err(shape("endure amount"));
    };
    if n == 0 {
        return Ok(Vec::new());
    }
    let size = i16::try_from(n).map_err(|_| shape("endure amount"))?;
    // Mutant: the counter branch puts no counter on the permanent.
    let put = if crate::toggle::on("endure-no-counters") {
        0
    } else {
        n
    };
    let counters = vec![Effect::AddCounters {
        on: ObjSet::One(obj),
        counter: gx_ir::effect::Counter::PlusOne,
        count: Num::Fixed(put),
    }];
    // Mutant: the controller gets no choice, only the counters.
    if crate::toggle::on("endure-counters-only") {
        return Ok(counters);
    }
    let face = TokenFace {
        types: vec![CardType::Creature],
        supertypes: Vec::new(),
        subtypes: vec!["Spirit".to_owned()],
        colours: vec![Colour::W],
        pt: Some((size, size)),
        abilities: Vec::new(),
        name: None,
        back: None,
    };
    let token = vec![Effect::CreateTokens(Box::new(CreateTokens {
        count: Num::Fixed(1),
        who: PlayerRef::You,
        face,
    }))];
    Ok(vec![Effect::ChooseOne(Box::new([counters, token]))])
}
