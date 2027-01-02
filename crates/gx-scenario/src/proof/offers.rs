//! One ability shown by what a player is offered: each case looks at one fact the rules give
//! only with that ability, beside a card without it for which the fact is the other way. Nothing
//! else the card does is played, so its other abilities need only leave that fact alone.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::Made;
use super::board::Stock;
use super::cases::{Opener, Shown, written};
use super::shape::bit;
use super::trigger::{self, Event};
use crate::template::expand;
use crate::template::face::{Ab, Face, Sym, arr_at, at, str_at};
use gx_front::json::Value;
use std::collections::BTreeMap;

pub(super) fn offers(stock: &Stock<'_>, i: usize, f: &Face) -> Made {
    let mut made = Made::default();
    if f.abilities.iter().any(|a| a.kind == "Casting") {
        return made;
    }
    let mut activations = 0;
    let mut counted = true;
    for (k, a) in f.abilities.iter().enumerate() {
        let case = match a.kind.as_str() {
            "Keyword" => a.keyword().and_then(|w| keyword(stock, i, f, k, w)),
            "Enchant" => enchant(stock, i, f, k, a),
            "Activated" => {
                let n = activations;
                activations += 1;
                // A mana ability may stand for several in the engine's list.
                counted &= super::cost::makes(&a.value).is_none() && !super::cost::adds(&a.value);
                counted.then(|| equip(stock, i, f, (k, n), a)).flatten()
            }
            // These may add to the engine's list of activated abilities.
            "Scoped" | "Mechanic" => {
                counted = false;
                None
            }
            _ => None,
        };
        made.cases.extend(case);
    }
    made
}

/// A board of this module: the cards by handle, and the two seats it uses.
struct Table<'a> {
    stock: &'a Stock<'a>,
    c: usize,
    o: usize,
    ids: BTreeMap<String, String>,
    cards: Vec<String>,
}

/// Who is active, who holds priority, and the mana the card's controller has.
struct Start<'a> {
    active: usize,
    holder: usize,
    pool: &'a str,
}

impl<'a> Table<'a> {
    fn new(stock: &'a Stock<'a>, i: usize) -> Table<'a> {
        let (c, o) = expand::seats(i);
        Table {
            stock,
            c,
            o,
            ids: BTreeMap::new(),
            cards: Vec::new(),
        }
    }

    fn put(&mut self, seat: usize, zone: &str, tag: &str, f: &Face, flags: &str) {
        self.ids.insert(tag.into(), f.oracle_id.clone());
        self.cards
            .push(format!("card p{seat} {zone} \"@{tag}\" as @{tag}{flags}"));
    }

    /// A creature with no abilities, of the colour and size given.
    fn body(&self, size: (i64, i64), colour: char) -> Option<&'a Face> {
        self.stock.corpus().first(|f| {
            f.types == ["Creature"]
                && f.vanilla()
                && f.supertypes.is_empty()
                && f.size == Some(size)
                && f.colours == [colour]
        })
    }

    fn big(&self) -> Option<&'a Face> {
        self.body((6, 6), 'G').or_else(|| self.body((5, 5), 'G'))
    }

    fn case(
        self,
        f: &Face,
        (label, k): (&str, usize),
        start: Start<'_>,
        body: String,
        facts: String,
    ) -> Option<Shown> {
        let mut setup = self.cards.join("\n");
        for s in 1..=4 {
            setup.push_str(&format!("\ncard p{s} library \"Filler Card\" x 8"));
        }
        if !start.pool.is_empty() {
            setup.push_str(&format!("\nmana p{} {}", self.c, start.pool));
        }
        let turn = format!("turn p{} main1\npriority p{}", start.active, start.holder);
        let case = written(
            f,
            Opener::Keyword,
            &format!("offer-{label}-{k}"),
            &self.ids,
            (setup, turn),
            body,
            facts,
        )?;
        Some(Shown::of(case, ([false; 4], [false; 4]), bit(k)))
    }
}

/// Every seat passes once, from `first` round.
fn passes(first: usize) -> String {
    (0..4)
        .map(|k| format!("\np{} pass", (first - 1 + k) % 4 + 1))
        .collect()
}

/// Whether the card's abilities other than `k` leave a board alone: nothing that answers the
/// `events` it reaches, stops an attack or a block, or gives or takes a keyword.
fn quiet(f: &Face, k: usize, events: &[Event]) -> bool {
    fn meddles(v: &Value) -> bool {
        const WORDS: [&str; 6] = [
            "Prohibit",
            "RequireCombat",
            "CombatCost",
            "GrantKeyword",
            "Sacrifice",
            "AttackException",
        ];
        match v {
            Value::Obj(kv) => kv.iter().any(|(k, x)| match k.as_str() {
                // No board here has a second creature with defender, so "as though it didn't
                // have defender" changes nothing on one.
                "AttackException" => x.get("ignore").and_then(Value::str) != Some("Defender"),
                k => WORDS.contains(&k) || meddles(x),
            }),
            Value::Arr(xs) => xs.iter().any(meddles),
            Value::Str(x) => WORDS.contains(&x.as_str()),
            _ => false,
        }
    }
    let stops = ["Defender", "Shadow"];
    f.abilities.iter().enumerate().all(|(i, a)| {
        i == k
            || match a.kind.as_str() {
                "Static" | "Conditional" | "Replacement" => !meddles(&a.value),
                _ => {
                    !a.keyword().is_some_and(|w| stops.contains(&w))
                        && events.iter().all(|e| trigger::calm(a, *e, &Value::Null))
                }
            }
    })
}

fn lives(f: &Face) -> bool {
    f.is("Creature") && f.size.is_some_and(|(_, t)| t > 0)
}

fn pool(f: &Face) -> Option<String> {
    (!f.cost.contains(&Sym::X)).then_some(())?;
    expand::mana(&f.cost, 0)
}

fn keyword(stock: &Stock<'_>, i: usize, f: &Face, k: usize, word: &str) -> Option<Shown> {
    match word {
        "Haste" => haste(stock, i, f, k),
        "Flying" | "Reach" => guards(stock, i, f, k),
        "Flash" => flash(stock, i, f, k),
        "Trample" => tramples(stock, i, f, k),
        _ => None,
    }
}

/// A creature just arrived attacks only with haste; one without it, arrived as well, does not.
fn haste(stock: &Stock<'_>, i: usize, f: &Face, k: usize) -> Option<Shown> {
    (lives(f) && quiet(f, k, &[Event::Combat])).then_some(())?;
    let mut t = Table::new(stock, i);
    let (c, o) = (t.c, t.o);
    let ground = t.body((2, 2), 'G')?;
    t.put(c, "battlefield", "s", f, " sick");
    t.put(c, "battlefield", "new", ground, " sick");
    t.put(c, "battlefield", "old", ground, "");
    let body = format!("[actions]\np{c} pass-to p{c} begin-combat{}", passes(c));
    let facts = format!(
        "decision p{c} attackers\noffered attack @s p{o}\noffered attack @old p{o}\n\
         not-offered attack @new p{o}"
    );
    let start = Start {
        active: c,
        holder: c,
        pool: "",
    };
    t.case(f, ("haste", k), start, body, facts)
}

/// Flying and reach: it blocks a flyer, which a creature without either does not.
fn guards(stock: &Stock<'_>, i: usize, f: &Face, k: usize) -> Option<Shown> {
    (lives(f) && quiet(f, k, &[Event::Combat, Event::Attacks])).then_some(())?;
    let flyer = stock.corpus().first(|x| {
        x.types == ["Creature"]
            && x.supertypes.is_empty()
            && x.abilities.len() == 1
            && x.abilities[0].keyword() == Some("Flying")
            && x.size.is_some_and(|(_, t)| t > 0)
    })?;
    let mut t = Table::new(stock, i);
    let (c, o) = (t.c, t.o);
    let ground = t.body((2, 2), 'G')?;
    t.put(c, "battlefield", "s", f, "");
    t.put(c, "battlefield", "low", ground, "");
    t.put(o, "battlefield", "air", flyer, "");
    t.put(o, "battlefield", "walk", ground, "");
    let body = format!(
        "[actions]\np{o} pass-to p{o} begin-combat{}\np{o} attack @air p{c}\n\
         p{o} attack @walk p{c}{}",
        passes(o),
        passes(o)
    );
    let facts = format!(
        "decision p{c} blockers\noffered block @s @air\nnot-offered block @low @air\n\
         offered block @low @walk"
    );
    let start = Start {
        active: o,
        holder: o,
        pool: "",
    };
    t.case(f, ("guards", k), start, body, facts)
}

/// Flash: offered in another player's turn, where a creature without it is not. Read for the
/// seat that holds priority after the active one passes.
fn flash(stock: &Stock<'_>, i: usize, f: &Face, k: usize) -> Option<Shown> {
    let cost = pool(f)?;
    (!f.cost.is_empty() && !f.is("Land") && quiet(f, k, &[])).then_some(())?;
    let mut t = Table::new(stock, i);
    let c = t.c;
    let o = (c + 2) % 4 + 1;
    let ground = t.body((2, 2), 'G')?;
    t.put(c, "hand", "s", f, "");
    t.put(c, "hand", "slow", ground, "");
    // What an Aura, or a flash permanent with a target, could be put on.
    t.put(c, "battlefield", "mine", ground, "");
    t.put(o, "battlefield", "theirs", ground, "");
    let pool = format!("{cost}{{G}}{{G}}{{G}}");
    let body = format!("[actions]\np{o} pass");
    let facts = format!("decision p{c} priority main1\noffered cast @s\nnot-offered cast @slow");
    let start = Start {
        active: o,
        holder: o,
        pool: &pool,
    };
    t.case(f, ("flash", k), start, body, facts)
}

/// Trample: blocked by one smaller creature, its controller is asked how to divide the damage,
/// and all of it beyond the lethal share reaches the player; a creature without it, blocked
/// beside it, sends none.
fn tramples(stock: &Stock<'_>, i: usize, f: &Face, k: usize) -> Option<Shown> {
    let (p, _) = f.size?;
    (lives(f) && (2..=20).contains(&p)).then_some(())?;
    // Nothing else on the card may change the damage dealt or keep the small creature from
    // blocking it.
    let events = [Event::Combat, Event::Attacks, Event::Taps, Event::Hits];
    let evasive = "Flying Menace Fear Intimidate Shadow Skulk Horsemanship Protection DoubleStrike";
    let plain = f.abilities.iter().enumerate().all(|(i, a)| {
        i == k
            || !matches!(a.kind.as_str(), "Static" | "Conditional" | "Replacement")
                && !a
                    .keyword()
                    .is_some_and(|w| evasive.split(' ').any(|e| e == w))
    });
    // The small creature dies in it, so nothing may answer another's death. The card's own
    // death trigger stays silent while the card lives through the one damage.
    let lasts = f.size.is_some_and(|(_, t)| t > 1);
    let deaf = f.abilities.iter().enumerate().all(|(i, a)| {
        i == k || lasts && trigger::own_death(a) || trigger::calm(a, Event::OtherDies, &Value::Null)
    });
    (plain && deaf && quiet(f, k, &events)).then_some(())?;
    let mut t = Table::new(stock, i);
    let (c, o) = (t.c, t.o);
    let ground = t.body((2, 2), 'G')?;
    let small = t.body((1, 1), 'W')?;
    t.put(c, "battlefield", "s", f, "");
    t.put(c, "battlefield", "plain", ground, "");
    t.put(o, "battlefield", "one", small, "");
    t.put(o, "battlefield", "two", small, "");
    let body = format!(
        "[actions]\np{c} pass-to p{c} begin-combat{}\np{c} attack @s p{o}\n\
         p{c} attack @plain p{o}{}\np{o} block @one @s\np{o} block @two @plain{}\n\n\
         [expect]\ndecision p{c} choose\noffered amount 1\n\n\
         [actions]\np{c} choose 1\np{c} pass-to p{c} main2",
        passes(c),
        passes(c),
        passes(c)
    );
    let facts = format!("life p{o} {}\nzone @one graveyard", 20 - (p - 1));
    let start = Start {
        active: c,
        holder: c,
        pool: "",
    };
    t.case(f, ("tramples", k), start, body, facts)
}

/// `Enchant creature`: the Aura targets a creature, not an artifact, and ends up on it.
fn enchant(stock: &Stock<'_>, i: usize, f: &Face, k: usize, a: &Ab) -> Option<Shown> {
    let host = at(&a.value, &["hosts", "Permanents"])?;
    (str_at(host, &["kind"]) == Some("CardType") && str_at(host, &["args"]) == Some("Creature"))
        .then_some(())?;
    let cost = pool(f)?;
    let relic = stock
        .corpus()
        .first(|x| x.types == ["Artifact"] && x.vanilla() && x.supertypes.is_empty())?;
    let mut t = Table::new(stock, i);
    let (c, o) = (t.c, t.o);
    let big = t.big()?;
    t.put(c, "hand", "s", f, "");
    t.put(c, "battlefield", "a", big, "");
    t.put(c, "battlefield", "b", big, "");
    t.put(o, "battlefield", "x", relic, "");
    let body = format!(
        "[actions]\np{c} cast @s\n\n[expect]\ndecision p{c} choose\noffered target @a\n\
         not-offered target @x\n\n[actions]\np{c} choose target @a{}",
        passes(c)
    );
    let facts = "zone @s battlefield\nattached @s @a".to_string();
    let start = Start {
        active: c,
        holder: c,
        pool: &cost,
    };
    t.case(f, ("enchants", k), start, body, facts)
}

/// Equip: offered, it targets a creature its controller controls only, and attaches to it.
fn equip(stock: &Stock<'_>, i: usize, f: &Face, (k, n): (usize, usize), a: &Ab) -> Option<Shown> {
    (str_at(&a.value, &["origin"]) == Some("Equip")).then_some(())?;
    let [target] = arr_at(&a.value, &["announcement", "targets"])? else {
        return None;
    };
    let [ty, who] = arr_at(target, &["filter", "args"])? else {
        return None;
    };
    (str_at(target, &["filter", "kind"]) == Some("AllOf")
        && str_at(ty, &["args"]) == Some("Creature")
        && str_at(who, &["kind"]) == Some("ControlledBy")
        && str_at(who, &["args", "kind"]) == Some("AbilityController"))
    .then_some(())?;
    let cost = super::cost::cost(a.value.get("cost")?)?;
    (cost.parts.is_empty()
        && !cost.tap
        && !cost.sacrifice
        && cost.life == 0
        && cost.loyalty == 0
        && !cost.mana.contains(&Sym::X))
    .then_some(())?;
    let pool = expand::mana(&cost.mana, 0)?;
    let mut t = Table::new(stock, i);
    let (c, o) = (t.c, t.o);
    let big = t.big()?;
    t.put(c, "battlefield", "s", f, "");
    t.put(c, "battlefield", "a", big, "");
    t.put(c, "battlefield", "b", big, "");
    t.put(o, "battlefield", "x", big, "");
    let body = format!(
        "[expect]\noffered activate @s {n}\nunattached @s\n\n[actions]\np{c} activate @s ability {n}\
         \n\n[expect]\ndecision p{c} choose\noffered target @a\nnot-offered target @x\n\n\
         [actions]\np{c} choose target @a{}",
        passes(c)
    );
    let facts = "attached @s @a".to_string();
    let start = Start {
        active: c,
        holder: c,
        pool: &pool,
    };
    t.case(f, ("equips", k), start, body, facts)
}
