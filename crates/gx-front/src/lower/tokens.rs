//! `gx-front::lower::tokens`: oracle-grammar `CreateTokens` lowered to
//! `gx-ir::tokens` (CR 111, 701.7), and the token census that ranks what
//! the next step would unlock.
//!
//! Lowered: one `Defined` recipe named by its subtypes or by the name the
//! effect gives it (CR 111.4), with
//! types, supertypes, subtypes, colours, fixed power and toughness and
//! abilities that lower as a card's do ([`super::push_ability`]: no
//! second lowering), a count the engine reads (a constant, X or a count of
//! objects, [`super::filter::number`]), created by one player and put onto
//! the battlefield, tapped (`TokenFace::tapped`, CR 111.1, 614.1d)
//! or untapped, optionally attached, attacking or blocking as they enter
//! ([`super::token_entry`], `Effect::TokensEnter`). Everything else refuses
//! with a named kind, `engine:token <feature>`, so the census counts it: `controller` (a set
//! of players), `entry` (counters or another controller), `several`
//! (two recipes in one instruction), `pt` (a size [`size`] does not lower), `abilities of` and `chosen`
//! (characteristics read from another object or a choice). Other recipes and names
//! refuse by their kind names.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

mod size;
use super::filter::{card_type, colour, number, player_set, subtype, supertype};
use super::{Refusal, args, kind, null, shape};
use crate::json::Value;
use gx_ir::ability::{Ability, Limits, PlayerDeed};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect, KeywordAct};
use gx_ir::filter::{CardType, ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::keyword::Keyword;
use gx_ir::players::{ForEach, Seats};
use gx_ir::tokens::{CreateTokens, TokenFace};
use gx_ir::value::Value as Num;
use std::collections::BTreeMap;

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

fn pt(v: &Value) -> Result<Option<(i16, i16)>, Refusal> {
    let n = |x: &Value| {
        (kind(x) == Some("Constant"))
            .then(|| args(x).int().and_then(|n| i16::try_from(n).ok()))
            .flatten()
    };
    match v {
        Value::Null => Ok(None),
        _ => match v.arr() {
            Some([p, t]) => match (n(p), n(t)) {
                (Some(p), Some(t)) => Ok(Some((p, t))),
                _ => Err("engine:token pt".into()),
            },
            _ => Err("engine:token pt".into()),
        },
    }
}

/// One `Defined` recipe as a face.
pub fn face(d: &Value) -> Result<TokenFace, Refusal> {
    // CR 111.4: a token the effect names keeps that name.
    let name = match d.get("name") {
        Some(Value::Str(s)) if s == "FromSubtypes" => None,
        Some(Value::Obj(m)) => match m.first() {
            Some((k, Value::Str(n))) if k == "Explicit" && !n.is_empty() => {
                // Read where the face keeps it, by `get` so a lane's copy of the recipe reads the
                // release's too (#3536): the wrong lowering that drops it leaves it unread.
                let off = crate::toggle::on("token-name-from-subtypes");
                let name = field(d, "name");
                (!off).then(|| field(name, "Explicit").str().unwrap_or(n).to_owned())
            }
            x => return Err(format!("TokenName::{}", x.map_or("?", |(k, _)| k.as_str()))),
        },
        _ => return Err("TokenName::?".into()),
    };
    if !null(d.get("abilities_of")) {
        return Err("engine:token abilities of".into());
    }
    let yes = |k: &str| matches!(d.get(k), Some(Value::Bool(true)));
    if yes("chosen_color") || yes("chosen_creature_type") {
        return Err("engine:token chosen".into());
    }
    let strs = |k: &str| {
        field(d, k)
            .arr()
            .unwrap_or(&[])
            .iter()
            .map(|v| v.str().unwrap_or("?"))
            .collect::<Vec<_>>()
    };
    let mut f = TokenFace {
        pt: pt(field(d, "power_toughness"))?,
        name,
        ..TokenFace::default()
    };
    for t in strs("card_types") {
        f.types.push(card_type(t)?);
    }
    for s in strs("supertypes") {
        f.supertypes.push(supertype(s)?);
    }
    f.subtypes = strs("subtypes")
        .into_iter()
        .map(|s| subtype(s).to_owned())
        .collect();
    for c in strs("colors") {
        f.colours
            .push(colour(c).ok_or_else(|| format!("Color::{c}"))?);
    }
    // CR 111.3: what the effect defines works as what is printed on a card, so a card's own reader
    // takes each ability: its keyword beside what it means, one keyword that means several, the
    // instances that count (CR 702.108b), and the token's types for what asks of its source.
    let mut card = Card {
        types: f.types.clone(),
        ..Card::default()
    };
    super::statics::with_self_types(f.types.clone(), || {
        let abs = field(d, "abilities").arr().unwrap_or(&[]);
        abs.iter()
            .try_for_each(|a| super::push_ability(&mut card, false, a))
    })?;
    f.abilities = card.abilities;
    // Wrong lowering: a keyword that means a triggered ability is that ability alone.
    if crate::toggle::on("token-keyword-word-dropped") {
        f.abilities.retain(|a| {
            !matches!(
                a,
                Ability::Keyword(Keyword::Prowess | Keyword::Cascade | Keyword::CumulativeUpkeep)
            )
        });
    }
    // CR 305.6: a land token's basic land types give it their mana abilities,
    // as they do a card.
    if !crate::toggle::on("token-basic-land-mana-dropped") {
        f.abilities.extend(super::basic_land_abilities(
            f.types.contains(&CardType::Land),
            &f.subtypes,
        ));
    }
    Ok(f)
}

/// Binding id reserved for synthetic `ForEachPlayer` loops around multi-player
/// `CreateTokens` operations so it never shadows parser-emitted bindings (0..).
pub(super) const SYNTHETIC_BINDING: u8 = u8::MAX;

/// The one player `players` names, or the player of a loop over the seats it does (CR 101.4, 111.2).
pub(super) fn makers(players: &Value) -> Result<(PlayerRef, Option<Seats>), Refusal> {
    let each = PlayerRef::Bound(SYNTHETIC_BINDING);
    Ok(match player_set(players)? {
        PlayerSet::One(p) => (p, None),
        PlayerSet::All => (each, Some(Seats::All)),
        PlayerSet::Opponents(PlayerRef::You) => (each, Some(Seats::Opponents)),
        _ => return Err("engine:token controller".into()),
    })
}

/// `body` once for each of the `seats` that [`makers`] gave, or as it is for one player.
pub(super) fn by_makers(seats: Option<Seats>, body: Vec<Effect>) -> Vec<Effect> {
    match seats {
        None => body,
        Some(seats) => vec![Effect::ForEachPlayer(Box::new(ForEach {
            binding: SYNTHETIC_BINDING,
            seats,
            body,
        }))],
    }
}

/// The arguments of one `CreateTokens` operation as one or more effects:
/// multiple recipes emit sequential `CreateTokens` effects (CR 111.1, 701.7a),
/// and multi-player sets (`All`, `Opponents(You)`) wrap them in a
/// `ForEachPlayer` loop (CR 101.4, 111.2, 608.2c).
pub fn effects(a: &Value) -> Result<Vec<Effect>, Refusal> {
    // A lane's recipe (M1P-6: a token copy) answers before the shared one.
    if let Some(r) = super::lanes::effect("CreateTokens", a) {
        return r.map(|e| vec![e]);
    }
    if let Some(r) = super::lanes::m1p_copytok::copy_one(a) {
        return r;
    }
    let entry = super::token_entry::read(a)?;
    let tapped = entry.tapped;
    let (who, seats) = makers(field(a, "players"))?;
    // One set of tokens that enter so is one player's.
    if entry.state.is_some() && seats.is_some() {
        return Err("engine:token controller".into());
    }
    let list = field(a, "tokens").arr().unwrap_or(&[]);
    if list.is_empty() || entry.fights() && list.len() > 1 {
        return Err("engine:token several".into());
    }
    let mut out = Vec::with_capacity(list.len());
    for t in list {
        let (mut made_face, size) = match field(t, "recipe").get("Named") {
            Some(n) => (named(n, field(t, "words"))?, None),
            None => {
                let Some(d) = field(t, "recipe").get("Defined") else {
                    let k = field(t, "recipe")
                        .obj()
                        .and_then(|m| m.first())
                        .map_or("?", |(k, _)| k.as_str());
                    return Err(format!("TokenRecipe::{k}"));
                };
                let (mut f, size) = size::face(d, seats.is_none())?;
                super::predefined::complete(&mut f, t)?;
                (f, size)
            }
        };
        made_face.tapped = tapped;
        let made = Box::new(CreateTokens {
            count: number(field(t, "amount"))?,
            who,
            face: made_face,
        });
        out.push(entry.of(if let Some((p, n)) = size {
            Effect::CreateTokensSized(made, (p, n))
        } else {
            Effect::CreateTokens(made)
        }));
    }
    Ok(by_makers(seats, out))
}

/// A recipe that is a card's name alone (CR 111.11). `words` says where the
/// data took the face from: only the rules give one by name.
fn named(n: &Value, words: &Value) -> Result<TokenFace, Refusal> {
    let name = n.str().filter(|n| !n.is_empty());
    let Some(name) = name.filter(|_| words.str() == Some("Rules")) else {
        return Err("TokenRecipe::Named".into());
    };
    Ok(TokenFace::of_card(name))
}

/// The arguments of one single-effect `CreateTokens` operation.
pub fn effect(a: &Value) -> Result<Effect, Refusal> {
    let mut list = effects(a)?;
    if list.len() == 1 {
        Ok(list.remove(0))
    } else {
        Err("engine:token several".into())
    }
}

/// Maximum fixed count unrolled into sequential Clue creations for
/// `KeywordAction::Investigate` (CR 701.16a), or sequential proliferates for
/// `KeywordAction::Proliferate` (CR 701.34a).
const MAX_INVESTIGATE_TIMES: i32 = 8;
const MAX_PROLIFERATE_TIMES: i32 = 8;

/// The Clue artifact token face created by `KeywordAction::Investigate`
/// (CR 111.10f, 701.16a).
fn clue_face() -> TokenFace {
    TokenFace {
        name: None,
        types: vec![CardType::Artifact],
        supertypes: Vec::new(),
        subtypes: vec!["Clue".to_owned()],
        colours: Vec::new(),
        pt: None,
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![
                    CostPart::Mana(ManaCost {
                        generic: 2,
                        ..ManaCost::default()
                    }),
                    CostPart::Sacrifice {
                        set: ObjSet::One(ObjRef::Source),
                        count: 1,
                    },
                ],
            },
            limits: Limits::default(),
            body: Body {
                targets: Vec::new(),
                effects: vec![Effect::Draw(PlayerSet::One(PlayerRef::You), Num::Fixed(1))],
                ..Default::default()
            },
        }],
        back: None,
        tapped: false,
    }
}

/// The Incubator token of `KeywordAction::Incubate` (CR 111.10i): "{2}:
/// Transform this token" on the front face only, a 0/0 Phyrexian artifact
/// creature on the back.
fn incubator_face() -> TokenFace {
    TokenFace {
        types: vec![CardType::Artifact],
        subtypes: vec!["Incubator".to_owned()],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Mana(ManaCost {
                    generic: 2,
                    ..ManaCost::default()
                })],
            },
            limits: Limits::default(),
            body: Body {
                targets: Vec::new(),
                effects: vec![Effect::Transform(ObjSet::One(ObjRef::Source))],
                ..Default::default()
            },
        }],
        // Scoped wrong lowering (CR 111.10i): one face, which cannot turn.
        back: (!crate::toggle::on("incubate-token-one-face")).then(|| {
            Box::new(TokenFace {
                types: vec![CardType::Artifact, CardType::Creature],
                subtypes: vec!["Phyrexian".to_owned()],
                pt: Some((0, 0)),
                ..TokenFace::default()
            })
        }),
        ..TokenFace::default()
    }
}

/// Lowers `KeywordAction::Incubate` (CR 701.53a): the one actor creates an
/// Incubator token ([`incubator_face`]), then N +1/+1 counters go on it, N
/// read once. A set of players, an unknown amount or an extra field refuses.
fn incubate(a: &Value, x: &Value) -> Result<Vec<Effect>, Refusal> {
    if super::statics::check_keys(x, &["amount"]).is_err() {
        return Err(super::shape("incubate"));
    }
    let who = match player_set(field(a, "actor"))? {
        PlayerSet::One(p) => p,
        _ => return Err(super::shape("incubate actor")),
    };
    let amount = number(field(x, "amount"))?;
    // Scoped wrong lowering (CR 701.53a): the caster gets the token.
    let who = if crate::toggle::on("incubate-for-the-caster") {
        PlayerRef::You
    } else {
        who
    };
    let mut out = vec![Effect::CreateTokens(Box::new(CreateTokens {
        count: Num::Fixed(1),
        who,
        face: incubator_face(),
    }))];
    // No counters to put (CR 701.53a); scoped wrong lowering: none ever put.
    if amount != Num::Fixed(0) && !crate::toggle::on("incubate-counters-lost") {
        out.push(Effect::AddCounters {
            on: ObjSet::Created(0),
            counter: gx_ir::effect::Counter::PlusOne,
            count: amount,
        });
    }
    Ok(out)
}

/// Lowers `KeywordAction::Explore` (CR 701.44a): the one permanent named
/// explores once when the ability's controller performs the instruction (the
/// permanent's controller makes the explore's choice, in the effect). A count
/// of explores (`times`) or another actor refuses by its shape.
fn explore(a: &Value, x: &Value) -> Result<Effect, Refusal> {
    if super::statics::check_keys(x, &["object", "times"]).is_err()
        || !matches!(x.get("times"), None | Some(Value::Null))
    {
        return Err(super::shape("explore times"));
    }
    if player_set(field(a, "actor"))? != PlayerSet::One(PlayerRef::You) {
        return Err(super::shape("explore actor"));
    }
    Ok(Effect::Explore(super::filter::obj_ref(field(x, "object"))?))
}

/// Lowers `KeywordAction::Amass` (CR 701.47a) into its two halves: a 0/0 black
/// Army token of the subtype when you control no Army, then [`Effect::Amass`]
/// (choose an Army, counters, the subtype). Both halves are the ability's
/// controller's, so another actor refuses by shape.
fn amass(a: &Value, x: &Value) -> Result<Vec<Effect>, Refusal> {
    use gx_ir::filter::{Colour, Filter, Relation, Zone};
    if player_set(field(a, "actor"))? != PlayerSet::One(PlayerRef::You) {
        return Err(super::shape("amass actor"));
    }
    let sub = match field(x, "creature_type").str() {
        Some(s) if super::statics::check_keys(x, &["amount", "creature_type"]).is_ok() => {
            subtype(s)
        }
        _ => return Err(super::shape("amass")),
    };
    let n = number(field(x, "amount"))?;
    let face = TokenFace {
        name: None,
        types: vec![CardType::Creature],
        supertypes: Vec::new(),
        subtypes: vec![sub.to_owned(), "Army".to_owned()],
        colours: vec![Colour::B],
        pt: Some((0, 0)),
        abilities: Vec::new(),
        back: None,
        tapped: false,
    };
    let make = Effect::CreateTokens(Box::new(CreateTokens {
        count: Num::Fixed(1),
        who: PlayerRef::You,
        face,
    }));
    let army = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Subtype("Army".to_owned()),
        Filter::Controller(Relation::You),
    ]);
    let mine = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: army,
    };
    let none = gx_ir::flow::Cond::Compare(
        Num::Count(Box::new(mine)),
        gx_ir::value::Cmp::Eq,
        Num::Fixed(0),
    );
    // Scoped wrong lowering (CR 701.47a): the token is made even when an
    // Army is already there.
    let first = if crate::toggle::on("amass-token-always") {
        make
    } else {
        Effect::If {
            cond: none,
            then: vec![make],
            otherwise: Vec::new(),
        }
    };
    let grow = Effect::Amass {
        subtype: sub.to_owned(),
        n,
    };
    Ok(vec![first, grow])
}

/// Lowers `KeywordAction::TapOrUntap` (CR 701.26a, 701.26b, 608.2d): the
/// ability's controller chooses between tapping and untapping the named
/// permanent (`Effect::ChooseOne([Tap, Untap])`; wrapped in `Effect::May` by
/// `Instruction::Optional`, `gx-compile` poses a single 3-option decision
/// offering tap, untap, or neither). Another actor or unknown key refuses by
/// shape.
fn tap_or_untap(a: &Value, x: &Value) -> Result<Effect, Refusal> {
    if super::statics::check_keys(x, &["object"]).is_err() {
        return Err(super::shape("tap or untap"));
    }
    if player_set(field(a, "actor"))? != PlayerSet::One(PlayerRef::You) {
        return Err(super::shape("tap or untap actor"));
    }
    let obj = super::filter::obj_ref(field(x, "object"))?;
    Ok(Effect::ChooseOne(Box::new([
        vec![Effect::Tap(ObjSet::One(obj))],
        vec![Effect::Untap(ObjSet::One(obj))],
    ])))
}

/// Lowers `Operation::Keyword` (`KeywordAction::Proliferate`, CR 701.34a;
/// `KeywordAction::Investigate`, CR 701.16a;
/// `KeywordAction::BecomeMonarch`, CR 726.2) into one or more sequential
/// effects. Under CR 701.16a, investigating `N` times performs `N` separate
/// sequential "Create a Clue token" actions rather than one simultaneous batch.
pub fn keyword_actions(a: &Value) -> Result<Vec<Effect>, Refusal> {
    let act = field(a, "action");
    if let Some(r) = super::keyword_act::player_action(a, act) {
        return r;
    }
    // CR 701.34a: "the player proliferates". `times` is null (1), a constant
    // 0..=MAX_PROLIFERATE_TIMES unrolled into sequential proliferate actions, or a
    // number read once before the first of them; any other actor refuses by its shape.
    if let Some(p) = act.get("Proliferate") {
        let once = match player_set(field(a, "actor"))? {
            PlayerSet::One(p) => Effect::Proliferate(p),
            _ => return Err(super::shape("proliferate actor")),
        };
        return Ok(match p.get("times") {
            None | Some(Value::Null) => vec![once],
            Some(t) => match number(t)? {
                Num::Fixed(n) if (0..=MAX_PROLIFERATE_TIMES).contains(&n) => {
                    vec![once; n as usize]
                }
                Num::Fixed(_) => return Err(super::shape("proliferate times")),
                n => vec![Effect::Repeat(n, vec![once])],
            },
        });
    }
    if let Some(r) = super::keyword_act::each::lower(a) {
        return r;
    }
    if let Some(x) = act.get("Explore") {
        return explore(a, x).map(|e| vec![e]);
    }
    if let Some(x) = act.get("Connive") {
        return super::keyword_act::connive(a, x).map(|e| vec![e]);
    }
    if let Some(r) = super::keyword_act::turn_phase(a, act) {
        return r;
    }
    if let Some(r) = super::keyword_act::dread_or_ring(a, act) {
        return r;
    }
    if let Some(x) = act.get("Amass") {
        return amass(a, x);
    }
    if let Some(x) = act.get("Incubate") {
        return incubate(a, x);
    }
    if let Some(x) = act.get("TapOrUntap") {
        return tap_or_untap(a, x).map(|e| vec![e]);
    }
    // A lane's keyword action (`lanes::Hooks::effect` asked with `Keyword`).
    if let Some(r) = super::lanes::effect("Keyword", a) {
        return r.map(|e| vec![e]);
    }
    let Some(inv) = act.get("Investigate") else {
        let name = act
            .str()
            .or_else(|| act.obj().and_then(|m| m.first().map(|(k, _)| k.as_str())))
            .unwrap_or("?");
        return Err(format!("KeywordAction::{name}"));
    };
    let count = match inv.get("times") {
        None | Some(Value::Null) => Num::Fixed(1),
        Some(t) => number(t)?,
    };
    let (who, seats) = makers(field(a, "actor"))?;
    // Each time is one act of the player (CR 701.16a).
    let once = || {
        let did = KeywordAct::Did(who, PlayerDeed::Investigates);
        let clue = Effect::CreateTokens(Box::new(CreateTokens {
            count: Num::Fixed(1),
            who,
            face: clue_face(),
        }));
        [clue, Effect::KeywordAct(Box::new(did))]
    };
    let n = match count {
        Num::Fixed(0) => return Ok(Vec::new()),
        Num::Fixed(n) if (1..=MAX_INVESTIGATE_TIMES).contains(&n) => n,
        Num::Fixed(_) => return Err("engine:investigate count".into()),
        n if seats.is_none() => return Ok(vec![Effect::Repeat(n, once().into())]),
        _ => return Err("engine:investigate count".into()),
    };
    let makes: Vec<Effect> = (0..n).flat_map(|_| once()).collect();
    Ok(match seats {
        // CR 101.4: the players choose in APNAP order, then each step's
        // actions happen simultaneously, so a seat set gets one batched
        // seat loop per step (CR 701.16a makes the steps sequential).
        Some(seats) => (0..n)
            .map(|_| {
                Effect::ForEachPlayer(Box::new(ForEach {
                    binding: SYNTHETIC_BINDING,
                    seats,
                    body: once().into(),
                }))
            })
            .collect(),
        None => makes,
    })
}

/// One single-effect `Operation::Keyword`.
pub fn keyword_action(a: &Value) -> Result<Effect, Refusal> {
    let mut list = keyword_actions(a)?;
    if list.len() == 1 {
        Ok(list.remove(0))
    } else {
        Err("engine:keyword several".into())
    }
}

/// Every `CreateTokens` operation under a value.
fn ops<'a>(v: &'a Value, out: &mut Vec<&'a Value>) {
    if kind(v) == Some("CreateTokens") {
        out.push(args(v));
    }
    if let Some(a) = v.arr() {
        for x in a {
            ops(x, out);
        }
    } else if let Some(m) = v.obj() {
        for (_, x) in m {
            ops(x, out);
        }
    }
}

/// One operation's census row: recipe, count kind, who, entry, and the
/// characteristics a `Defined` recipe names (types, subtype and colour
/// counts, power and toughness, keyword count, other ability kinds).
fn profile(a: &Value) -> String {
    let entry = match super::token_entry::read(a) {
        Ok(e) if e.fights() => "in combat",
        Ok(e) if e.state.is_some() => "attached",
        Ok(e) if e.tapped => "tapped",
        Ok(_) => "plain",
        Err(_) => "entry other",
    };
    let p = field(a, "players");
    let who = match kind(p) {
        Some("One") => format!("one {}", kind(args(p)).unwrap_or("?")),
        k => k.unwrap_or("?").to_owned(),
    };
    let mut rows = Vec::new();
    for t in field(a, "tokens").arr().unwrap_or(&[]) {
        let r = field(t, "recipe");
        let count = kind(field(t, "amount")).unwrap_or("?");
        let Some(d) = r.get("Defined") else {
            let k = r
                .obj()
                .and_then(|m| m.first())
                .map_or("?", |(k, _)| k.as_str());
            rows.push(format!("{k} | count {count} | {who} | {entry}"));
            continue;
        };
        let n = |k: &str| field(d, k).arr().map_or(0, <[_]>::len);
        let types: Vec<&str> = field(d, "card_types")
            .arr()
            .unwrap_or(&[])
            .iter()
            .filter_map(Value::str)
            .collect();
        let pt = match pt(field(d, "power_toughness")) {
            Ok(None) => "no pt",
            Ok(Some(_)) => "fixed pt",
            Err(_) => "pt other",
        };
        let (mut kw, mut other) = (0, Vec::new());
        for x in field(d, "abilities").arr().unwrap_or(&[]) {
            let mut x = x;
            while kind(x) == Some("WithPresentation") {
                x = field(args(x), "ability");
            }
            match kind(x) {
                Some("Keyword") => kw += 1,
                k => other.push(k.unwrap_or("?")),
            }
        }
        other.sort_unstable();
        other.dedup();
        let name = if field(d, "name").str() == Some("FromSubtypes") {
            ""
        } else {
            " | named"
        };
        rows.push(format!(
            "Defined | count {count} | {who} | {entry} | {} | {pt} | subtypes {} | colours {} | keywords {kw} | abilities {}{name}",
            types.join("+"),
            n("subtypes"),
            n("colors"),
            if other.is_empty() {
                "-".to_owned()
            } else {
                other.join("+")
            },
        ));
    }
    rows.join(" ; ")
}

/// Distinct token-making [`profile`] rows for one face's card IR, sorted.
pub fn face_profiles(card: &Value) -> Vec<String> {
    let mut found = Vec::new();
    ops(field(card, "abilities"), &mut found);
    let mut seen: Vec<String> = found.into_iter().map(profile).collect();
    seen.sort_unstable();
    seen.dedup();
    seen
}

/// The token census: for every pool card with a token-making operation
/// that `refused` names (by Oracle id), one row per distinct [`profile`]
/// of its operations, with the number of cards. Kind names and counts
/// only, never card text.
pub fn census(
    rel: &crate::ogram::Release,
    refused: impl Fn(&str) -> bool,
) -> Result<BTreeMap<String, usize>, crate::ogram::Error> {
    let mut rows: BTreeMap<String, usize> = BTreeMap::new();
    rel.faces(|f, _| {
        if !f.pool || !refused(&f.oracle_id) {
            return;
        }
        for s in face_profiles(&f.card) {
            *rows.entry(s).or_default() += 1;
        }
    })?;
    Ok(rows)
}

/// A `FightEach` operation `a` (CR 701.14a): each of those tokens fights a
/// different one of those creatures. The fighters are the tokens of the
/// instruction `prev` just before it, one `CreateTokens` of one recipe made
/// for one player, whose `result` the fighters name. Identical tokens fight
/// in any pairing to the same game, so the fixed pairing is exact; any other
/// fighters refuse `shape:fight pairing` (a chosen pairing, CR 608.2d, is not
/// built).
pub fn fight_each(a: &Value, prev: Option<&Value>) -> Result<Effect, Refusal> {
    let pairing = || shape("fight pairing");
    let fighters = super::filter::set(field(a, "fighters"))?;
    let others = super::filter::set(field(a, "others"))?;
    let ObjSet::Created(n) = fighters else {
        return Err(pairing());
    };
    let made = prev
        .filter(|p| kind(p) == Some("Effect"))
        .map(args)
        .filter(|p| p.get("result").and_then(Value::int) == Some(i64::from(n)))
        .map(|p| field(p, "operation"))
        .filter(|op| kind(op) == Some("CreateTokens"))
        .map(args)
        .ok_or_else(pairing)?;
    let one_recipe = field(made, "tokens").arr().is_some_and(|t| t.len() == 1);
    let one_player = kind(field(made, "players")) == Some("One");
    if !one_recipe || !one_player || !matches!(others, ObjSet::Zone { .. }) {
        return Err(pairing());
    }
    Ok(Effect::FightEach { fighters, others })
}
