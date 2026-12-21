//! `gx-server::sbagent::msg`: SpellBench v2 Agent Role wire types and canonical JSON.
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md).

use core::fmt::Write as _;
use std::collections::BTreeMap;

use crate::json::Out;
use gx_front::json::Value;

pub const PROTOCOL: &str = "spellbench/v2";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReqType {
    Hello,
    GameStart,
    Choose,
    GameOver,
    Other(String),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Envelope {
    pub protocol: String,
    pub request_id: String,
    pub request_type: ReqType,
    pub protocol_minor: Option<u32>,
}

trait FromVal: Sized {
    fn try_val(v: &Value) -> Option<Self>;
}
fn fv<T: FromVal + Default>(v: &Value, k: &str) -> T {
    v.get(k).and_then(T::try_val).unwrap_or_default()
}
fn fv2<T: FromVal + Default>(v: &Value, s: &str, k: &str) -> T {
    let sub = v.get(s).and_then(|x| fv::<Option<T>>(x, k));
    sub.or_else(|| fv(v, k)).unwrap_or_default()
}
fn oid(v: Option<&Value>) -> Option<String> {
    let x = v?;
    x.str().map(str::to_owned).or_else(|| fv(x, "object_id"))
}

macro_rules! impl_prim {
    ($($t:ty => |$v:ident| $e:expr;)*) => { $(impl FromVal for $t { fn try_val($v: &Value) -> Option<Self> { $e } })* };
}
impl_prim! {
    String => |v| v.str().map(str::to_owned);
    bool => |v| match v { Value::Bool(b) => Some(*b), _ => None };
    u64 => |v| v.uint();
    u32 => |v| v.uint().and_then(|u| u32::try_from(u).ok());
    i32 => |v| v.int().and_then(|i| i32::try_from(i).ok());
    BTreeMap<String, u32> => |v| v.obj().map(|m| m.iter().filter_map(|(k, x)| u32::try_val(x).map(|n| (k.clone(), n))).collect());
}
impl<T: FromVal> FromVal for Option<T> {
    fn try_val(v: &Value) -> Option<Self> {
        Some((!v.is_null()).then(|| T::try_val(v)).flatten())
    }
}
impl<T: FromVal> FromVal for Vec<T> {
    fn try_val(v: &Value) -> Option<Self> {
        v.arr().map(|a| a.iter().filter_map(T::try_val).collect())
    }
}

macro_rules! fval {
    ($v:ident, $f:ident) => {
        fv($v, stringify!($f))
    };
    ($v:ident, $f:ident, $e:expr) => {
        $e
    };
}
macro_rules! wire_recs {
    ($($name:ident [$($d:ident),*] |$v:ident| { $($f:ident : $t:ty $(= $e:expr)?),* $(,)? };)*) => {
        $(#[derive($($d),*)] pub struct $name { $(pub $f: $t,)* }
        impl FromVal for $name { fn try_val($v: &Value) -> Option<Self> { $v.obj().map(|_| Self { $($f: fval!($v, $f $(, $e)?),)* }) } })*
    };
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WireTarget {
    Player(String),
    Object(String),
    Missing,
}

impl FromVal for WireTarget {
    fn try_val(v: &Value) -> Option<Self> {
        if v.is_null() {
            return Some(Self::Missing);
        }
        if let Some(p) = fv::<Option<String>>(v, "player") {
            return Some(Self::Player(p));
        }
        if let Some(id) = oid(v.get("object")).or_else(|| oid(Some(v))) {
            return Some(Self::Object(id));
        }
        None
    }
}

fn seat_counter(v: &Value, key: &str) -> u32 {
    fv::<Option<u32>>(v, key)
        .or_else(|| v.get("counters").and_then(|c| fv::<Option<u32>>(c, key)))
        .unwrap_or(0)
}

fn sem_refs(v: &Value) -> (Option<String>, Option<String>, Option<String>) {
    let src = oid(v.get("source"))
        .or_else(|| oid(v.get("card")))
        .or_else(|| oid(v.get("blocker")))
        .or_else(|| oid(v.get("attacker")));
    let t = ["target", "defender", "choice", "recipient"]
        .into_iter()
        .find_map(|x| v.get(x));
    let blk = (v.get("kind").and_then(Value::str) == Some("declare_block"))
        .then(|| oid(v.get("attacker")))
        .flatten();
    let to = t
        .and_then(|x| oid(x.get("object")))
        .or(blk)
        .or_else(|| oid(v.get("candidate")));
    (src, t.and_then(|x| fv(x, "player")), to)
}

wire_recs! {
    DeckEntry [Clone, Debug, Default, PartialEq, Eq] |v| { name: String, count: u32 };
    Deck [Clone, Debug, Default, PartialEq, Eq] |v| { deck_id: String, name: String, decklist: Vec<DeckEntry> };
    Rules [Clone, Debug, Default, PartialEq, Eq] |v| { opponent_decklist: String, starting_seat: Option<String> };
    EngineProfile [Clone, Debug, Default, PartialEq, Eq] |v| { mana_payment: Option<String> = fv2(v, "engine_defaults", "mana_payment"), known_cards: bool = fv2(v, "observation", "known_cards") };
    TimeControl [Clone, Debug, Default, PartialEq, Eq] |v| { bank_ms: u64, increment_ms: u64, max_decision_ms: u64 };
    GameStart [Clone, Debug, Default, PartialEq, Eq] |v| { game_id: String, seat: String, format: String, agent_seed: u64, own_deck: Deck, opponent_deck: Option<Deck>, rules: Rules, engine_profile: EngineProfile, time_control: TimeControl };
    Clock [Clone, Debug, Default, PartialEq, Eq] |v| { remaining_ms: u64, max_decision_ms: u64 };
    Group [Clone, Debug, Default, PartialEq, Eq] |v| { group_id: u64, substep_index: u32, substep_count: u32 };
    Context [Clone, Debug, Default, PartialEq, Eq] |v| { kind: String, purpose: Option<String>, text: Option<String>, source_id: Option<String> = oid(v.get("source")), source_name: Option<String> = v.get("source").and_then(|s| fv(s, "card_name")) };
    ChosenRec [Clone, Debug, Default, PartialEq, Eq] |v| { kind: String, value: String };
    ObjRec [Clone, Debug, Default, PartialEq, Eq] |v| { object_id: String, card_name: Option<String>, full_name: Option<String>, owner_seat: String, controller_seat: String, zone: String, types: Vec<String> = fv2(v, "characteristics", "types"), subtypes: Vec<String> = fv2(v, "characteristics", "subtypes"), supertypes: Vec<String> = fv2(v, "characteristics", "supertypes"), colors: Vec<String> = fv2(v, "characteristics", "colors"), keywords: Vec<String> = fv2(v, "characteristics", "keywords"), mana_cost: Option<String> = fv2(v, "characteristics", "mana_cost"), mana_value: u32 = fv2(v, "characteristics", "mana_value"), power: Option<i32> = fv2(v, "characteristics", "power"), toughness: Option<i32> = fv2(v, "characteristics", "toughness"), face_down: bool = fv::<bool>(v, "face_down") || fv2::<bool>(v, "permanent", "face_down"), is_token: bool = fv2::<bool>(v, "permanent", "is_token") || fv2::<bool>(v, "characteristics", "is_token") || fv::<bool>(v, "token"), copy: bool = fv::<bool>(v, "copy") || fv2::<bool>(v, "permanent", "is_copy") || fv2::<bool>(v, "permanent", "copy") };
    PermanentRec [Clone, Debug, Default, PartialEq, Eq] |v| { obj: ObjRec = ObjRec::try_val(v).unwrap_or_default(), tapped: bool = fv2(v, "permanent", "tapped"), summoning_sick: bool = fv2(v, "permanent", "summoning_sick"), damage: u32 = fv2(v, "permanent", "damage"), attacking: bool = fv2(v, "permanent", "attacking"), blocking: bool = fv2(v, "permanent", "blocking"), blocked_attackers: Vec<String> = v.get("permanent").and_then(|p| p.get("blocked_attackers")).and_then(Value::arr).map(|a| a.iter().filter_map(|x| oid(Some(x))).collect()).unwrap_or_default(), phased_out: bool = fv2(v, "permanent", "phased_out"), statuses: Vec<String> = fv2(v, "permanent", "statuses"), class_level: Option<u32> = fv2(v, "permanent", "class_level"), chosen: Vec<ChosenRec> = fv2(v, "permanent", "chosen"), counters: BTreeMap<String, u32> = fv2(v, "permanent", "counters"), attached_to: Option<String> = v.get("permanent").and_then(|p| p.get("attached_to")).and_then(|x| oid(x.get("object")).or_else(|| oid(Some(x)))) };
    StackRec [Clone, Debug, Default, PartialEq, Eq] |v| { object_id: String, card_name: Option<String>, owner_seat: String, controller_seat: String, stack_kind: String, face_down: bool, copy: bool, types: Vec<String> = fv2(v, "characteristics", "types"), mana_value: u32 = fv2(v, "characteristics", "mana_value"), source_id: Option<String> = oid(v.get("source")), targets: Vec<WireTarget>, divided: Vec<u32>, modes: Vec<u32>, x_value: Option<u32> = fv::<Option<u32>>(v, "x_value").or_else(|| fv(v, "x")).or_else(|| fv(v, "cast_x")), text: Option<String>, ability_index: Option<u32> };
    KnownRec [Clone, Debug, Default, PartialEq, Eq] |v| { owner_seat: String, zone: String, card_name: String, object_id: Option<String>, position_from_top: Option<u32>, position_from_bottom: Option<u32>, how: String };
    HistCard [Clone, Debug, Default, PartialEq, Eq] |v| { object_id: Option<String>, card_name: String, owner_seat: String };
    HistZonePos [Clone, Debug, Default, PartialEq, Eq] |v| { zone: String, position_from_top: Option<u32>, position_from_bottom: Option<u32> };
    HistLookedEntry [Clone, Debug, Default, PartialEq, Eq] |v| { card: Option<HistCard>, position_from_top: Option<u32>, position_from_bottom: Option<u32> };
    HistEvent [Clone, Debug, Default, PartialEq, Eq] |v| { kind: String, seat: Option<String>, owner_seat: Option<String>, controller_seat: Option<String>, active_seat: Option<String>, zone: Option<String>, turn: Option<u32>, top_count: Option<u32>, bottom_count: Option<u32>, card: Option<HistCard>, from: Option<HistZonePos>, to: Option<HistZonePos>, cards: Vec<HistLookedEntry> };
    Player [Clone, Debug, Default, PartialEq, Eq] |v| { seat: String, life: i32, poison: u32 = seat_counter(v, "poison"), energy: u32 = seat_counter(v, "energy"), rad: u32 = seat_counter(v, "rad"), experience: u32 = seat_counter(v, "experience"), counters: BTreeMap<String, u32>, designations: Vec<String>, speed: Option<u32> = v.get("progress").and_then(|p| fv(p, "speed")), lands_played: u32 = fv::<Option<u32>>(v, "lands_played_this_turn").or_else(|| fv(v, "lands_played")).unwrap_or(0), mana_pool: BTreeMap<String, u32>, hand_count: u32, library_count: u32, hand: Vec<ObjRec>, battlefield: Vec<PermanentRec>, graveyard: Vec<ObjRec>, exile: Vec<ObjRec> };
    Observation [Clone, Debug, Default, PartialEq, Eq] |v| { viewer: String, turn: u32, phase_step: String, active_seat: String, priority_seat: Option<String>, passed_seats: Vec<String>, players: Vec<Player>, stack: Vec<StackRec>, known: Vec<KnownRec> };
    Semantic [Clone, Debug, PartialEq] |v| { kind: String, keep: Option<bool>, source_id: Option<String> = sem_refs(v).0, defender_present: bool = v.get("defender").is_some_and(|x| !x.is_null()), attacker_present: bool = v.get("attacker").is_some_and(|x| !x.is_null()), starting_seat: Option<String> = fv::<Option<String>>(v, "player").or_else(|| fv(v, "starting_seat")), value: Option<bool>, pay: Option<bool>, cast_it: Option<bool>, target_player: Option<String> = sem_refs(v).1, target_object: Option<String> = sem_refs(v).2, raw_semantic: Value = v.clone() };
    Candidate [Clone, Debug, PartialEq] |v| { candidate_id: u64, semantic: Semantic = fv(v, "semantic"), display_text: String };
    Decision [Clone, Debug, Default, PartialEq] |v| { acting_seat: String, seat_step: u64, group: Option<Group>, context: Context, observation: Observation, candidates: Vec<Candidate>, public_history: Vec<HistEvent> = v.get("extensions").and_then(|e| e.get("x_public_history_v1")).map_or_else(Vec::new, |h| fv(h, "events")) };
    Choose [Clone, Debug, Default, PartialEq] |v| { game_id: String, clock: Clock, decision: Decision = Decision::try_val(v.get("decision").unwrap_or(v)).unwrap_or_default() };
    GameOver [Clone, Debug, Default, PartialEq, Eq] |v| { game_id: String, outcome: String = fv2(v, "terminal", "outcome"), classification: String = fv2(v, "terminal", "classification"), winner: Option<String> = fv2(v, "terminal", "winner"), reason: String = fv2(v, "terminal", "reason") };
}
impl Default for Semantic {
    fn default() -> Self {
        Semantic::try_val(&Value::Obj(Vec::new())).unwrap()
    }
}

pub fn parse_envelope(v: &Value) -> Result<Envelope, (&'static str, String, String)> {
    let rid: String = fv(v, "request_id");
    let (Some(_), Some(p)) = (v.obj(), v.get("protocol").and_then(Value::str)) else {
        return Err((
            "malformed_request",
            rid,
            "missing object or protocol".into(),
        ));
    };
    if p != PROTOCOL {
        return Err(("protocol_mismatch", rid, format!("bad protocol: {p}")));
    }
    let request_type = match v.get("request_type").and_then(Value::str) {
        Some("hello") => ReqType::Hello,
        Some("game_start") => ReqType::GameStart,
        Some("choose") => ReqType::Choose,
        Some("game_over") => ReqType::GameOver,
        Some(o) => ReqType::Other(o.to_owned()),
        None => return Err(("malformed_request", rid, "missing request_type".into())),
    };
    let pm = v.get("protocol_minor");
    let protocol_minor = pm.and_then(u32::try_val);
    if request_type == ReqType::Hello
        && (rid.is_empty() || pm.is_some() && protocol_minor.is_none())
    {
        return Err(("malformed_request", rid, "invalid hello".into()));
    }
    Ok(Envelope {
        protocol: p.into(),
        request_id: rid,
        request_type,
        protocol_minor,
    })
}

pub fn parse_game_start(v: &Value) -> GameStart {
    GameStart::try_val(v).unwrap_or_default()
}
pub fn parse_choose(v: &Value) -> Choose {
    Choose::try_val(v).unwrap_or_default()
}
pub fn parse_game_over(v: &Value) -> GameOver {
    GameOver::try_val(v).unwrap_or_default()
}
pub fn canonical_json(v: &Value) -> String {
    let mut s = String::new();
    push_canonical(&mut s, v);
    s
}
pub fn write_canonical_value(out: &mut Out, v: &Value) {
    out.raw_value(&canonical_json(v));
}

pub(crate) fn push_canonical_str(s: &mut String, v: &str) {
    s.push('"');
    for c in v.chars() {
        match "\"\\\x08\x0c\n\r\t".find(c) {
            Some(i) => s.push_str(["\\\"", "\\\\", "\\b", "\\f", "\\n", "\\r", "\\t"][i]),
            None if (c as u32) < 0x20 => _ = write!(s, "\\u{:04x}", c as u32),
            None => s.push(c),
        }
    }
    s.push('"');
}

fn push_canonical(s: &mut String, v: &Value) {
    match v {
        Value::Null => s.push_str("null"),
        Value::Bool(b) => s.push_str(if *b { "true" } else { "false" }),
        Value::Int(i) => _ = write!(s, "{i}"),
        Value::Uint(u) => _ = write!(s, "{u}"),
        Value::Num(f) if f.is_finite() => _ = write!(s, "{f}"),
        Value::Num(_) => s.push_str("null"),
        Value::Str(t) => push_canonical_str(s, t),
        Value::Arr(a) => {
            let ps: Vec<_> = a.iter().map(canonical_json).collect();
            let _ = write!(s, "[{}]", ps.join(","));
        }
        Value::Obj(m) => {
            let mut es: Vec<_> = m.iter().collect();
            es.sort_by(|a, b| a.0.encode_utf16().cmp(b.0.encode_utf16()));
            s.push('{');
            for (i, (k, val)) in es.into_iter().enumerate() {
                (i > 0).then(|| s.push(','));
                push_canonical_str(s, k);
                s.push(':');
                push_canonical(s, val);
            }
            s.push('}');
        }
    }
}
