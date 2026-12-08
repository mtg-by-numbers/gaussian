//! What a card does, coarsely, read from its release reading (the card IR
//! of `faces.jsonl.gz`, its op kinds and their object filters) and its type
//! line: never its rules text. One reader serves the blocked card and the
//! candidate alike, so both sides of a stand-in speak one role vocabulary
//! (the precedent is `tools/decks/subs.py`'s `classify_role`, which reads
//! the same op kinds).
//!
//! A [`Shape`] holds the card's role bits ([`role`]), its body size (a
//! creature's power plus toughness, bucketed), its subtypes, the token
//! subtypes it makes, the subtypes its filters name ("tribes"), and a
//! [`Hit`]: the colours, basic land types and card types its harmful mass
//! effects filter on (CR 608.2b: an effect with no target hits each object
//! its filter names). A filter that names only an opponent's objects is no
//! hit. The deck-relative harm rule reads the hit against a list.
//!
//! Design: [15-everything-in.md](../../../../../docs/hld/15-everything-in.md) ("Real lists with stand-ins").

use gx_front::json::Value;

/// The role bits of a [`Shape`].
pub mod role {
    /// A land that makes two colours or more, any colour, or fetches a land.
    pub const FIXING: u16 = 1 << 0;
    /// A nonland mana source: a mana rock or a mana creature.
    pub const MANA: u16 = 1 << 1;
    /// A nonland card that searches for a land or puts one onto the battlefield.
    pub const RAMP: u16 = 1 << 2;
    /// Removal of one battlefield object by target (destroy, damage, exile, bounce, fight).
    pub const REMOVAL: u16 = 1 << 3;
    /// Mass removal: the same with no target, over every object a filter names.
    pub const WIPE: u16 = 1 << 4;
    /// Card draw.
    pub const DRAW: u16 = 1 << 5;
    /// A counterspell.
    pub const COUNTER: u16 = 1 << 6;
    /// A library search for a nonland card.
    pub const TUTOR: u16 = 1 << 7;
    /// Grants hexproof, shroud, indestructible, protection or a regeneration shield.
    pub const PROTECT: u16 = 1 << 8;
    /// Makes tokens.
    pub const TOKEN: u16 = 1 << 9;
    /// Pumps, or grants a keyword to, a group of creatures.
    pub const ANTHEM: u16 = 1 << 10;
    /// Enchantment subtype Aura.
    pub const AURA: u16 = 1 << 11;
    /// Artifact subtype Equipment.
    pub const EQUIPMENT: u16 = 1 << 12;
    /// The functional roles a stand-in should keep.
    pub const FUNCTION: u16 =
        MANA | RAMP | REMOVAL | WIPE | DRAW | COUNTER | TUTOR | PROTECT | TOKEN | ANTHEM;
    /// The structural roles (a fixing land, an Aura, an Equipment).
    pub const FORM: u16 = FIXING | AURA | EQUIPMENT;
}

/// Card types a [`Hit`] can name, one bit each.
pub mod kind {
    /// Artifact.
    pub const ARTIFACT: u8 = 1 << 0;
    /// Enchantment.
    pub const ENCHANTMENT: u8 = 1 << 1;
    /// Land.
    pub const LAND: u8 = 1 << 2;
    /// Planeswalker.
    pub const PLANESWALKER: u8 = 1 << 3;
    /// Creature.
    pub const CREATURE: u8 = 1 << 4;
}

/// The basic land types in WUBRG order (bit `i` is colour `i`'s type).
pub const BASIC_TYPES: [&str; 5] = ["Plains", "Island", "Swamp", "Mountain", "Forest"];
const COLOURS: [&str; 5] = ["White", "Blue", "Black", "Red", "Green"];
const CARD_TYPES: [(&str, u8); 5] = [
    ("Artifact", kind::ARTIFACT),
    ("Enchantment", kind::ENCHANTMENT),
    ("Land", kind::LAND),
    ("Planeswalker", kind::PLANESWALKER),
    ("Creature", kind::CREATURE),
];
const PROTECT_KW: [&str; 5] = [
    "Hexproof",
    "HexproofFrom",
    "Indestructible",
    "Shroud",
    "Protection",
];

/// What a harmful mass effect's filters name (positively: a colour under a
/// `Not` is spared, not hit).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hit {
    /// Colours, WUBRG in bits 0 to 4.
    pub colours: u8,
    /// Basic land types, WUBRG order.
    pub lands: u8,
    /// Card types ([`kind`]).
    pub types: u8,
}

/// A card's coarse reading.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shape {
    /// [`role`] bits.
    pub roles: u16,
    /// A creature's power plus toughness, bucketed 0 to 3; 0 otherwise.
    pub size: u8,
    /// The colours its mana abilities make (and its basic land types).
    pub makes_colours: u8,
    /// Its front face's card types ([`kind`] bits).
    pub types: u8,
    /// Its type line's subtypes.
    pub subtypes: Vec<String>,
    /// Token subtypes it makes.
    pub makes: Vec<String>,
    /// Subtypes its filters name, basic land types aside.
    pub tribes: Vec<String>,
    /// Its harmful mass effects' filters.
    pub hit: Hit,
}

impl Shape {
    /// No reading: no roles, no hit.
    pub const EMPTY: Shape = Shape {
        roles: 0,
        size: 0,
        makes_colours: 0,
        types: 0,
        subtypes: Vec::new(),
        makes: Vec::new(),
        tribes: Vec::new(),
        hit: Hit {
            colours: 0,
            lands: 0,
            types: 0,
        },
    };
}

fn bit_of(names: &[&str], s: &str) -> Option<u8> {
    names.iter().position(|&n| n == s).map(|i| 1u8 << i)
}

fn push_unique(v: &mut Vec<String>, s: &str) {
    if !v.iter().any(|x| x == s) {
        v.push(s.to_owned());
    }
}

/// The subtree's `kind` string, if it has one.
fn kind_of(v: &Value) -> Option<&str> {
    v.get("kind").and_then(Value::str)
}

/// Whether some node under `v` has `kind` in `kinds`.
fn has_kind(v: &Value, kinds: &[&str]) -> bool {
    if kind_of(v).is_some_and(|k| kinds.contains(&k)) {
        return true;
    }
    children(v).any(|c| has_kind(c, kinds))
}

fn children(v: &Value) -> Box<dyn Iterator<Item = &Value> + '_> {
    match v {
        Value::Arr(a) => Box::new(a.iter()),
        Value::Obj(m) => Box::new(m.iter().map(|(_, x)| x)),
        _ => Box::new(core::iter::empty()),
    }
}

/// Whether some string under `v` equals `s`.
fn has_str(v: &Value, s: &str) -> bool {
    v.str() == Some(s) || children(v).any(|c| has_str(c, s))
}

/// Whether `v` names a land (a `CardType Land` or a basic land type).
fn mentions_land(v: &Value) -> bool {
    match kind_of(v) {
        Some("CardType") if v.get("args").and_then(Value::str) == Some("Land") => true,
        Some("Subtype")
            if v.get("args")
                .and_then(Value::str)
                .is_some_and(|s| BASIC_TYPES.contains(&s)) =>
        {
            true
        }
        _ => children(v).any(mentions_land),
    }
}

/// The first `Zone` object set under `v` (a filter over every object in a zone).
fn zone(v: &Value) -> Option<&Value> {
    if kind_of(v) == Some("Zone") && v.get("args").and_then(|a| a.get("filter")).is_some() {
        return Some(v);
    }
    children(v).find_map(zone)
}

/// A `ControlledBy` naming only the ability's controller.
fn ours(cb: &Value) -> bool {
    let a = cb.get("args");
    a.and_then(kind_of) == Some("One")
        && a.and_then(|x| x.get("args")).and_then(kind_of) == Some("AbilityController")
}

/// The first `ControlledBy` under `v`.
fn controlled_by(v: &Value) -> Option<&Value> {
    if kind_of(v) == Some("ControlledBy") {
        return Some(v);
    }
    children(v).find_map(controlled_by)
}

/// What a zone filter names, or `None` when it names only others' objects.
fn hit_of(z: &Value) -> Option<Hit> {
    let f = z.get("args").and_then(|a| a.get("filter"))?;
    if controlled_by(f).is_some_and(|c| !ours(c)) {
        return None;
    }
    let mut h = Hit::default();
    named(f, &mut h);
    Some(h)
}

/// Adds the colours, basic land types and card types `f` names outside a `Not`.
fn named(f: &Value, h: &mut Hit) {
    let s = f.get("args").and_then(Value::str).unwrap_or("");
    match kind_of(f) {
        Some("Not") => return,
        Some("Color") => h.colours |= bit_of(&COLOURS, s).unwrap_or(0),
        Some("Subtype") => h.lands |= bit_of(&BASIC_TYPES, s).unwrap_or(0),
        Some("CardType") => {
            h.types |= CARD_TYPES.iter().find(|(n, _)| *n == s).map_or(0, |t| t.1);
        }
        _ => {}
    }
    for c in children(f) {
        named(c, h);
    }
}

/// The colours an `AddMana`'s production names; any colour for a chosen
/// one, the commander's identity or what other lands could produce.
fn mana_colours(v: &Value) -> u8 {
    if v.str() == Some("CommanderIdentity") || v.get("CouldProduce").is_some() {
        return 0b11111;
    }
    let mut b = 0u8;
    if let Some(c) = v.get("color").and_then(Value::str) {
        b |= match c {
            "Colorless" => 0,
            _ => bit_of(&COLOURS, c).unwrap_or(0b11111),
        };
    }
    children(v).fold(b, |b, c| b | mana_colours(c))
}

fn add_hit(s: &mut Shape, z: Option<&Value>) {
    if let Some(h) = z.and_then(hit_of) {
        s.hit.colours |= h.colours;
        s.hit.lands |= h.lands;
        s.hit.types |= h.types;
    }
}

/// One operation (`kind` and `args`), with `bf` set when its ability
/// targets a battlefield object.
fn operation(s: &mut Shape, k: &str, a: &Value, bf: bool) {
    let objects = a.get("objects").or_else(|| a.get("recipients"));
    let mass = objects.and_then(zone);
    let targeted = bf && objects.is_some_and(|o| has_kind(o, &["Target", "Targets"]));
    match k {
        "Draw" | "DrawUpTo" | "DrawThenDiscard" => s.roles |= role::DRAW,
        "Counter" => s.roles |= role::COUNTER,
        "CreateRegenerationShields" => s.roles |= role::PROTECT,
        "AddMana" => {
            s.roles |= role::MANA;
            s.makes_colours |= mana_colours(a);
        }
        "CreateTokens" => {
            s.roles |= role::TOKEN;
            for t in a.get("tokens").and_then(Value::arr).unwrap_or(&[]) {
                let subs = t
                    .get("recipe")
                    .and_then(|r| r.get("Defined"))
                    .and_then(|d| d.get("subtypes"))
                    .and_then(Value::arr)
                    .unwrap_or(&[]);
                for x in subs.iter().filter_map(Value::str) {
                    push_unique(&mut s.makes, x);
                }
            }
        }
        "Search" => {
            s.roles |= if mentions_land(a) {
                role::RAMP
            } else {
                role::TUTOR
            };
        }
        "Move" => {
            let dest = a.get("destination");
            let onto = dest
                .is_some_and(|d| d.get("Battlefield").is_some() || d.str() == Some("Battlefield"));
            let created = objects.and_then(kind_of) == Some("Created");
            if onto && !created && mentions_land(a) {
                s.roles |= role::RAMP;
            }
            let away = ["Exile", "OwnersHand", "Library", "OwnersGraveyard"]
                .iter()
                .any(|d| dest.is_some_and(|x| x.get(d).is_some()));
            if away && mass.is_some() {
                s.roles |= role::WIPE;
                add_hit(s, mass);
            } else if away && targeted {
                s.roles |= role::REMOVAL;
            }
        }
        "Destroy" | "DealDamage" | "DealDamageFromEach" | "Sacrifice" => {
            if mass.is_some() {
                if k != "Sacrifice" {
                    s.roles |= role::WIPE;
                }
                add_hit(s, mass);
            } else if targeted && k != "Sacrifice" {
                s.roles |= role::REMOVAL;
            }
        }
        "FightEach" => s.roles |= role::REMOVAL,
        "SetTapped" if a.get("tapped") == Some(&Value::Bool(true)) => add_hit(s, mass),
        _ => {}
    }
}

/// A continuous effect (`affected` and `changes`): protection, an anthem,
/// or a harmful rule or shrink over a group.
fn continuous(s: &mut Shape, v: &Value) {
    let objects = v.get("affected").and_then(|a| a.get("Objects"));
    let group = objects.filter(|o| kind_of(o) == Some("Zone"));
    let others = group
        .and_then(|z| z.get("args"))
        .and_then(|a| a.get("filter"))
        .and_then(controlled_by)
        .is_some_and(|c| !ours(c));
    for c in v.get("changes").and_then(Value::arr).unwrap_or(&[]) {
        let a = c.get("args").unwrap_or(&Value::Null);
        match kind_of(c) {
            Some("GrantKeyword") if kind_of(a).is_some_and(|k| PROTECT_KW.contains(&k)) => {
                s.roles |= role::PROTECT;
            }
            Some("GrantKeyword") if group.is_some() && !others => s.roles |= role::ANTHEM,
            Some("Pump") if group.is_some() => {
                let neg = |f: &str| {
                    a.get(f)
                        .and_then(|x| x.get("args"))
                        .and_then(Value::int)
                        .is_some_and(|n| n < 0)
                };
                if neg("power") || neg("toughness") {
                    add_hit(s, group);
                } else if !others {
                    s.roles |= role::ANTHEM;
                }
            }
            Some("Rule") => add_hit(s, group),
            _ => {}
        }
    }
}

/// Walks a reading's IR, `bf` set inside an ability that targets a
/// battlefield object.
fn walk(s: &mut Shape, v: &Value, bf: bool) {
    let bf = match v.get("announcement") {
        Some(an) => an.get("targets").is_some_and(|t| has_str(t, "Battlefield")),
        None => bf,
    };
    if let Some(op) = v.get("operation")
        && let (Some(k), Some(a)) = (kind_of(op), op.get("args"))
    {
        operation(s, k, a, bf);
    }
    match (kind_of(v), v.get("args").and_then(Value::str)) {
        (Some("Not"), _) => return,
        (Some("Subtype"), Some(x)) if !BASIC_TYPES.contains(&x) => push_unique(&mut s.tribes, x),
        _ => {}
    }
    if v.get("affected").is_some() && v.get("changes").is_some() {
        continuous(s, v);
    }
    for c in children(v) {
        walk(s, c, bf);
    }
}

/// A printed power or toughness as a number (`*` and the like count 0).
fn stat(v: Option<&Value>) -> u32 {
    v.and_then(Value::str)
        .map(|s| {
            s.chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
        })
        .and_then(|d| d.parse().ok())
        .unwrap_or(0)
}

/// Reads one face: `src` is its release `source` record (type line, power,
/// toughness), `card` its reading's card IR (`Null` with no reading), and
/// `land` whether the card's primary type is land.
pub fn shape_of(src: &Value, card: &Value, land: bool) -> Shape {
    let mut s = Shape::default();
    let tl = src.get("type_line").and_then(Value::str).unwrap_or("");
    let front = tl.split("//").next().unwrap_or("");
    let subs = front.split('\u{2014}').nth(1).unwrap_or("");
    for w in subs.split_whitespace() {
        push_unique(&mut s.subtypes, w);
        s.makes_colours |= bit_of(&BASIC_TYPES, w).unwrap_or(0);
        s.roles |= match w {
            "Aura" => role::AURA,
            "Equipment" => role::EQUIPMENT,
            _ => 0,
        };
    }
    let main = front.split('\u{2014}').next().unwrap_or("");
    for w in main.split_whitespace() {
        s.types |= CARD_TYPES.iter().find(|(n, _)| *n == w).map_or(0, |t| t.1);
    }
    if s.types & kind::CREATURE != 0 {
        let pt = stat(src.get("power")) + stat(src.get("toughness"));
        s.size = match pt {
            0..=2 => 0,
            3..=5 => 1,
            6..=8 => 2,
            _ => 3,
        };
    }
    walk(&mut s, card, false);
    if land {
        // A land's mana is structure, not a role: a fixer makes two colours
        // or more, or fetches.
        let fetch = s.roles & role::RAMP != 0;
        s.roles &= role::FORM;
        if fetch || s.makes_colours.count_ones() >= 2 {
            s.roles |= role::FIXING;
        }
    }
    s
}

/// Merges a later face's reading into the card's (roles and lists; the
/// first face keeps its size and subtypes).
pub fn merge(into: &mut Shape, other: Shape) {
    into.roles |= other.roles & role::FUNCTION;
    into.makes_colours |= other.makes_colours;
    for x in &other.makes {
        push_unique(&mut into.makes, x);
    }
    for x in &other.tribes {
        push_unique(&mut into.tribes, x);
    }
    into.hit.colours |= other.hit.colours;
    into.hit.lands |= other.hit.lands;
    into.hit.types |= other.hit.types;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Value {
        gx_front::json::parse(s.as_bytes()).expect("test JSON")
    }

    fn src(tl: &str) -> Value {
        v(&format!(
            r#"{{"type_line":"{tl}","power":"2","toughness":"3"}}"#
        ))
    }

    /// An invented spell: one ability whose body runs `op`, targeting a
    /// battlefield object when `bf`.
    fn spell(op: &str, bf: bool) -> Value {
        let zones = if bf {
            r#"["Battlefield"]"#
        } else {
            r#"["Graveyard"]"#
        };
        v(&format!(
            r#"{{"abilities":[{{"kind":"Spell","args":{{"announcement":{{"targets":[{{"kind":{{"Object":{{"zones":{zones}}}}}}}]}},
            "body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{op}}}}}]}}}}}}]}}"#
        ))
    }

    const TARGET: &str = r#"{"kind":"One","args":{"kind":"Target","args":{"slot":0,"index":0}}}"#;

    fn zone_of(filter: &str) -> String {
        format!(r#"{{"kind":"Zone","args":{{"kind":"Permanent","filter":{filter}}}}}"#)
    }

    fn roles(op: &str, bf: bool) -> u16 {
        shape_of(&src("Instant"), &spell(op, bf), false).roles
    }

    #[test]
    fn op_kinds_give_roles() {
        let destroy_t = format!(r#"{{"kind":"Destroy","args":{{"objects":{TARGET}}}}}"#);
        assert_eq!(roles(&destroy_t, true), role::REMOVAL);
        let any = r#"{"kind":"Any"}"#;
        let destroy_all = format!(
            r#"{{"kind":"Destroy","args":{{"objects":{}}}}}"#,
            zone_of(any)
        );
        assert_eq!(roles(&destroy_all, false), role::WIPE);
        let bounce = format!(
            r#"{{"kind":"Move","args":{{"destination":{{"OwnersHand":{{}}}},"objects":{TARGET}}}}}"#
        );
        assert_eq!(roles(&bounce, true), role::REMOVAL);
        // The same move from a graveyard target is recursion, not removal.
        assert_eq!(roles(&bounce, false), 0);
        assert_eq!(roles(r#"{"kind":"Draw","args":{}}"#, false), role::DRAW);
        assert_eq!(
            roles(
                &format!(r#"{{"kind":"Counter","args":{{"objects":{TARGET}}}}}"#),
                false
            ),
            role::COUNTER
        );
        let land = r#"{"kind":"CardType","args":"Land"}"#;
        assert_eq!(
            roles(
                &format!(r#"{{"kind":"Search","args":{{"filter":{land}}}}}"#),
                false
            ),
            role::RAMP
        );
        assert_eq!(
            roles(
                r#"{"kind":"Search","args":{"filter":{"kind":"Any"}}}"#,
                false
            ),
            role::TUTOR
        );
        let mana = r#"{"kind":"AddMana","args":{"mana":{"Amount":{"color":"Green"}}}}"#;
        assert_eq!(roles(mana, false), role::MANA);
        let token = r#"{"kind":"CreateTokens","args":{"tokens":[{"recipe":{"Defined":{"subtypes":["Beast"]}}}]}}"#;
        let s = shape_of(&src("Sorcery"), &spell(token, false), false);
        assert_eq!((s.roles, s.makes), (role::TOKEN, vec!["Beast".to_owned()]));
    }

    fn effect(affected: &str, change: &str) -> Value {
        v(&format!(
            r#"{{"abilities":[{{"kind":"Static","args":{{"affected":{{"Objects":{affected}}},"changes":[{change}]}}}}]}}"#
        ))
    }

    #[test]
    fn continuous_effects_give_anthem_protection_and_hits() {
        let mine = zone_of(
            r#"{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}"#,
        );
        let pump = r#"{"kind":"Pump","args":{"power":{"kind":"Constant","args":1},"toughness":{"kind":"Constant","args":1}}}"#;
        let ench = src("Enchantment");
        assert_eq!(
            shape_of(&ench, &effect(&mine, pump), false).roles,
            role::ANTHEM
        );
        let hexproof = r#"{"kind":"GrantKeyword","args":{"kind":"Hexproof"}}"#;
        assert_eq!(
            shape_of(&ench, &effect(TARGET, hexproof), false).roles,
            role::PROTECT
        );
        // An untap lock on one basic land type is a hit on that type.
        let typed = zone_of(r#"{"kind":"Subtype","args":"Island"}"#);
        let lock = r#"{"kind":"Rule","args":{"UntapStep":{"behavior":"Skip"}}}"#;
        let s = shape_of(&ench, &effect(&typed, lock), false);
        assert_eq!((s.roles, s.hit.lands), (0, 0b00010));
        // A colour named under `Not` is spared: no hit.
        let spared = zone_of(r#"{"kind":"Not","args":{"kind":"Color","args":"Black"}}"#);
        let destroy = format!(r#"{{"kind":"Destroy","args":{{"objects":{spared}}}}}"#);
        assert_eq!(
            shape_of(&src("Sorcery"), &spell(&destroy, false), false).hit,
            Hit::default()
        );
        // A filter on others' objects only is no hit.
        let theirs = zone_of(
            r#"{"kind":"AllOf","args":[{"kind":"Color","args":"Red"},{"kind":"ControlledBy","args":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}}]}"#,
        );
        let destroy = format!(r#"{{"kind":"Destroy","args":{{"objects":{theirs}}}}}"#);
        assert_eq!(
            shape_of(&src("Sorcery"), &spell(&destroy, false), false).hit,
            Hit::default()
        );
        let red = zone_of(r#"{"kind":"Color","args":"Red"}"#);
        let destroy = format!(r#"{{"kind":"Destroy","args":{{"objects":{red}}}}}"#);
        assert_eq!(
            shape_of(&src("Sorcery"), &spell(&destroy, false), false)
                .hit
                .colours,
            0b01000
        );
    }

    #[test]
    fn lands_read_fixing_and_forms_read_subtypes() {
        let two = r#"{"abilities":[{"args":{"operation":{"kind":"AddMana","args":{"mana":{"ChooseOne":[{"color":"White"},{"color":"Blue"}]}}}}}]}"#;
        let fixer = shape_of(&src("Land"), &v(two), true);
        assert_eq!(fixer.roles, role::FIXING);
        let one = r#"{"abilities":[{"args":{"operation":{"kind":"AddMana","args":{"mana":{"Amount":{"color":"Colorless"}}}}}}]}"#;
        assert_eq!(shape_of(&src("Land"), &v(one), true).roles, 0);
        let dual = src("Land \u{2014} Swamp Forest");
        assert_eq!(shape_of(&dual, &Value::Null, true).roles, role::FIXING);
        let aura = shape_of(&src("Enchantment \u{2014} Aura"), &Value::Null, false);
        assert_eq!(aura.roles, role::AURA);
        let body = shape_of(&src("Creature \u{2014} Beast"), &Value::Null, false);
        assert_eq!((body.size, body.subtypes), (1, vec!["Beast".to_owned()]));
        let tribal = v(
            r#"{"abilities":[{"kind":"Subtype","args":"Beast"},{"kind":"Subtype","args":"Forest"}]}"#,
        );
        assert_eq!(
            shape_of(&src("Sorcery"), &tribal, false).tribes,
            vec!["Beast".to_owned()]
        );
    }
}
