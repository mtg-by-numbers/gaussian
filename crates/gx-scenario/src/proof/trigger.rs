//! What makes an ability of a permanent trigger: a step that begins, an attack, combat damage, a
//! creature that dies, a permanent that enters.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::Made;
use super::board::{Board, QUIET, Stock, setup};
use super::cases::{Opener, asked, every};
use super::cost::Cost;
use super::shape::{BESIDE, UNREAD, own_entry};
use super::text::{self, Filt, Sel, Who};
use super::world::{Facts, Thing, World, Zone};
use crate::template::expand;
use crate::template::face::{Ab, Face, Sym, str_at};
use crate::template::pass_round;
use gx_front::json::Value;

/// Why a card has no case: the event is not one the template makes happen.
const EVENT: &str = "its event is not one of the template's";

/// What happens.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Event {
    /// A step of the controller's turn begins.
    Upkeep,
    Combat,
    End,
    /// The source attacks an opponent.
    Attacks,
    /// The source becomes tapped, as it attacks.
    Taps,
    /// The source deals combat damage to that opponent.
    Hits,
    /// The source is destroyed, or the controller's other creature.
    Dies,
    OtherDies,
    /// A permanent the ability asks for enters under the controller's control: a land they play,
    /// or a card they cast.
    Enters,
    /// The controller casts a spell the ability asks for; it is still on the stack in the end.
    Cast,
    /// The controller gains life from an instant.
    Life,
}

impl Event {
    /// The turn and step a case begins in.
    pub(super) fn turn(self, c: usize) -> String {
        let (s, step) = match self {
            Event::Upkeep => ((c + 2) % 4 + 1, "end"),
            Event::End => (c, "main2"),
            Event::Attacks | Event::Taps | Event::Hits => (c, "begin-combat"),
            _ => (c, "main1"),
        };
        format!("turn p{s} {step}\npriority p{s}")
    }
}

/// An event that happened on a board.
pub(super) struct Happened {
    before: World,
    costs: Vec<Sym>,
    actions: String,
}

impl Happened {
    /// The setup lines: the board before the event, with what the ability's targets needed since.
    pub(super) fn setup(&self, b: &Board) -> Option<String> {
        let mut world = self.before.clone();
        for t in &b.world.things[world.things.len()..] {
            // It would have untapped, or could have blocked.
            let mine = t.ctl == b.c;
            let same = match self.costs.is_empty() {
                true => !(mine && t.tapped) && (mine || t.zone != Zone::Field || !t.creature()),
                false => true,
            };
            same.then_some(())?;
            world.things.push(t.clone());
        }
        let start = Board {
            world,
            ids: b.ids.clone(),
            c: b.c,
            first: Vec::new(),
            gone: Vec::new(),
        };
        setup(&start, &self.costs)
    }

    /// The actions: the event, the choices of targets as the ability is put on the stack, and the
    /// answers it asks for as it resolves.
    pub(super) fn actions(&self, b: &Board, choices: &str) -> String {
        let c = b.c;
        let mut out = format!("[actions]\n{}{choices}", self.actions);
        let waits = b.world.things.iter().any(|t| t.zone == Zone::Stack);
        if b.world.asks.is_empty() && waits {
            out.push_str(&format!("\n{}", pass_round(c)));
        } else if b.world.asks.is_empty() {
            out.push_str(&format!("\np{c} pass-to p{c} empty"));
        } else {
            out.push_str(&format!("\n{}{}", pass_round(c), asked(&b.world.asks)));
        }
        out
    }
}

/// Makes `e` happen on the model's board. `None`: something else would happen too.
pub(super) fn happen(b: &mut Board, stock: &Stock<'_>, f: &Face, e: Event) -> Option<Happened> {
    let c = b.c;
    let s = expand::seats(c - 1).1;
    let hand = match e {
        Event::Dies | Event::OtherDies => Some(("k", &stock.kill)),
        Event::Life => Some(("n", &stock.balm.0)),
        Event::Enters | Event::Cast => Some(("n", asked_for(b, stock, e, f)?)),
        _ => None,
    };
    if let Some((h, f)) = hand {
        b.ids.insert(h.into(), f.oracle_id.clone());
        b.world
            .things
            .push(Thing::new(h, Facts::of(f), c, Zone::Hand));
    }
    if e == Event::Hits {
        // Nobody can block.
        let theirs = |t: &&mut Thing| t.ctl == s && t.zone == Zone::Field && t.creature();
        (b.world.things.iter_mut().filter(theirs)).for_each(|t| t.tapped = true);
    }
    let before = b.world.clone();
    let costs = hand.map_or_else(Vec::new, |(_, f)| f.cost.clone());
    let actions = follow(&mut b.world, e, (c, s), stock.balm.1)?;
    b.world.settle()?;
    let yard = |k: &usize| b.world.things[*k].moved && b.world.things[*k].zone == Zone::Yard;
    b.gone = (0..b.world.things.len()).filter(yard).collect();
    // An ability that triggers on a card's death still finds the card (CR 400.7e).
    b.world.things.iter_mut().for_each(|t| t.moved = false);
    Some(Happened {
        before,
        costs,
        actions,
    })
}

/// A card that makes the ability of `f` trigger as it enters or is cast: a land, a creature for one
/// mana, any card that does nothing, or an instant.
fn asked_for<'a>(b: &mut Board, stock: &'a Stock<'_>, e: Event, f: &Face) -> Option<&'a Face> {
    let (_, want) = (f.abilities.iter())
        .filter_map(|a| event(a.value.get("event")?))
        .find(|x| x.0 == e)?;
    let want = want?;
    let zone = if e == Event::Cast {
        Zone::Stack
    } else {
        Zone::Field
    };
    let land = std::iter::once(&stock.land);
    let more = stock.quiet().chain(std::iter::once(&stock.boon));
    let mut all = land.chain(stock.probes.iter().map(|p| &p.1)).chain(more);
    all.find(|x| {
        let cast = !x.cost.is_empty() && !x.is("Land");
        let plain = |s: &Sym| matches!(s, Sym::Color(_) | Sym::Generic(_));
        if !(cast && x.cost.iter().all(plain)
            || e == Event::Enters && x.oracle_id == stock.land.oracle_id)
        {
            return false;
        }
        b.world
            .things
            .push(Thing::new("n", Facts::of(x), b.c, zone));
        let is = b.world.is(b.world.things.len() - 1, &want);
        b.world.things.pop();
        is == Some(true) && stock.usable(x)
    })
}

/// The event on the model, and the actions that bring it about.
fn follow(w: &mut World, e: Event, (c, s): (usize, usize), gain: i64) -> Option<String> {
    let last = w.things.len() - 1;
    let attack = format!("{}\np{c} attack @s p{s}\np{c} attack done", pass_round(c));
    Some(match e {
        Event::Upkeep => {
            w.step = "upkeep";
            // The untap step came first (CR 502.3).
            let mine = |t: &&mut Thing| t.ctl == c && t.zone == Zone::Field;
            (w.things.iter_mut().filter(mine)).for_each(|t| t.tapped = false);
            pass_round((c + 2) % 4 + 1)
        }
        Event::Combat | Event::End => {
            w.step = if e == Event::End {
                "end"
            } else {
                "begin-combat"
            };
            pass_round(c)
        }
        Event::Attacks | Event::Taps | Event::Hits => {
            // Attacking taps it (CR 508.1f).
            w.things[0].tapped = !w.things[0].has("Vigilance");
            w.step = "attackers";
            if e == Event::Taps {
                w.things[0].tapped.then_some(())?;
            }
            if e != Event::Hits {
                return Some(attack);
            }
            w.step = "damage";
            let (n, _) = w.things[0].size()?;
            (n > 0).then_some(())?;
            w.life[s] -= n;
            if w.things[0].has("Lifelink") {
                w.life[c] += n;
            }
            format!("{attack}\n{0}\n{0}", pass_round(c))
        }
        Event::Dies | Event::OtherDies => {
            let i = if e == Event::Dies {
                0
            } else {
                w.things.iter().position(|t| t.tag == "mc")?
            };
            w.put(i, Zone::Yard)?;
            w.put(last, Zone::Yard)?;
            format!(
                "p{c} cast @k target @{}\n{}",
                w.things[i].tag,
                pass_round(c)
            )
        }
        Event::Enters => {
            w.put(last, Zone::Field)?;
            if w.things[last].card.types.iter().any(|t| t == "Land") {
                format!("p{c} play @n")
            } else {
                format!("p{c} cast @n\n{}", pass_round(c))
            }
        }
        Event::Life => {
            w.life[c] += gain;
            w.put(last, Zone::Yard)?;
            format!("p{c} cast @n\n{}", pass_round(c))
        }
        Event::Cast => {
            w.things[last].zone = Zone::Stack;
            format!("p{c} cast @n")
        }
    })
}

/// Which event of the template makes an ability trigger, and what it asks of the object; `None`
/// for one it does not know.
fn event(v: &Value) -> Option<(Event, Option<Filt>)> {
    let this = Filt::Same(Box::new(Sel::This));
    if let Some(any) = v.get("AnyOf") {
        // One of them happens: the first that is no entering of the source.
        return any.arr()?.iter().filter(|e| !own_entry(e)).find_map(event);
    }
    if let Some(t) = v.get("Turn") {
        let t = text::only(t, &["players", "point"])?;
        let w = text::who(t.get("players")?)?;
        matches!(w, Who::You | Who::All).then_some(())?;
        let e = match str_at(t, &["point"])? {
            "UpkeepBegins" => Event::Upkeep,
            "CombatBegins" => Event::Combat,
            "EndStepBegins" => Event::End,
            _ => return None,
        };
        return Some((e, None));
    }
    if let Some(o) = v.get("Object") {
        let o = text::only(o, &["event", "objects"])?;
        (text::filt(o.get("objects")?)? == this).then_some(())?;
        return match str_at(o, &["event"])? {
            "Attacks" => Some((Event::Attacks, None)),
            "BecomesTapped" => Some((Event::Taps, None)),
            "LeavesBattlefield" => Some((Event::Dies, None)),
            _ => None,
        };
    }
    if let Some(d) = v.get("Damage") {
        let known = "grouping kind recipients source_kind sources subject";
        let d = text::only(d, &known.split(' ').collect::<Vec<_>>())?;
        let r = text::only(d.get("recipients")?, &["Players"])?;
        let own = text::filt(d.get("sources")?)? == this
            && text::who(r.get("Players")?)? == Who::All
            && str_at(d, &["kind"])? == "Combat"
            && str_at(d, &["subject"])? == "Source";
        return own.then_some((Event::Hits, None));
    }
    if let Some(z) = v.get("ZoneChange") {
        let z = text::only(z, &["from", "objects", "to"])?;
        let dies = str_at(z, &["from"])? == "Battlefield" && str_at(z, &["to"])? == "Graveyard";
        dies.then_some(())?;
        return match text::filt(z.get("objects")?)? {
            f if f == this => Some((Event::Dies, None)),
            f if creatures(&f) => Some((Event::OtherDies, None)),
            _ => None,
        };
    }
    if let Some(s) = v.get("Spell") {
        let s = text::only(s, &["event", "players", "spells"])?;
        let you = str_at(s, &["event"])? == "Cast" && text::who(s.get("players")?)? == Who::You;
        you.then_some(())?;
        return Some((Event::Cast, Some(text::filt(s.get("spells")?)?)));
    }
    let p = text::only(v.get("Player")?, &["event", "objects", "players"])?;
    let w = text::who(p.get("players")?)?;
    match str_at(p, &["event"])? {
        "EntersUnderControl" if w == Who::All => {
            Some((Event::Enters, Some(text::filt(p.get("objects")?)?)))
        }
        "GainsLife" if w == Who::You && p.get("objects").is_none() => Some((Event::Life, None)),
        "Attacks" if w == Who::You && p.get("objects").is_none() => Some((Event::Attacks, None)),
        _ => None,
    }
}

/// Whether a filter is "a creature you control", with or without "another".
fn creatures(f: &Filt) -> bool {
    let Filt::All(fs) = f else { return false };
    let other = Filt::Not(Box::new(Filt::Same(Box::new(Sel::This))));
    let (kind, mine) = (Filt::Type("Creature".into()), Filt::Controlled(Who::You));
    fs.contains(&kind)
        && fs.contains(&mine)
        && fs.iter().all(|f| [&kind, &mine, &other].contains(&f))
}

/// Whether a text has one of these words.
fn says(v: &Value, words: &[&str]) -> bool {
    match v {
        Value::Str(s) => words.contains(&s.as_str()),
        Value::Arr(xs) => xs.iter().any(|x| says(x, words)),
        Value::Obj(kv) => kv.iter().any(|(_, x)| says(x, words)),
        _ => false,
    }
}

/// Whether another triggered ability stays quiet while `e` happens and `text` is followed.
fn silent(e: Event, text: &Value, other: &Value) -> bool {
    let all = match other.get("AnyOf") {
        Some(any) => any.arr().unwrap_or_default(),
        None => std::slice::from_ref(other),
    };
    all.iter().all(|v| {
        own_entry(v)
            || event(v).is_some_and(|(o, _)| match o {
                Event::Upkeep | Event::Combat | Event::End => {
                    // An attack begins after the beginning of combat.
                    o != e
                }
                Event::Attacks | Event::Taps => {
                    !matches!(e, Event::Attacks | Event::Taps | Event::Hits)
                        && !says(text, &["SetTapped"])
                }
                Event::Hits => e != Event::Hits,
                Event::Dies | Event::OtherDies => {
                    let ends = "Destroy DealDamage Sacrifice Move Pump PutCounters";
                    !matches!(e, Event::Dies | Event::OtherDies)
                        && !says(text, &ends.split(' ').collect::<Vec<_>>())
                }
                Event::Enters | Event::Cast | Event::Life => {
                    let cast = matches!(
                        e,
                        Event::Dies | Event::OtherDies | Event::Enters | Event::Cast | Event::Life
                    );
                    let own = "CreateTokens Move GainLife Lifelink";
                    !cast && e != Event::Hits && !says(text, &own.split(' ').collect::<Vec<_>>())
                }
            })
    })
}

/// Mechanics that act in combat, or as their source or another creature dies.
const LOUD: &[&str] = &[
    "Annihilator",
    "BattleCry",
    "Bushido",
    "Exalted",
    "Flanking",
    "Mentor",
    "Myriad",
    "Persist",
    "Recover",
    "Soulshift",
    "Toxic",
    "Undying",
];

/// Whether an ability beside the triggered one does nothing while the event happens.
pub(super) fn calm(a: &Ab, e: Event, text: &Value) -> bool {
    match a.kind.as_str() {
        "Keyword" => a.keyword().is_some_and(|k| match k {
            "Prowess" => false,
            "Defender" => !matches!(e, Event::Attacks | Event::Taps | Event::Hits),
            "Indestructible" | "Protection" | "Shroud" => e != Event::Dies,
            // Damage is dealt twice.
            "DoubleStrike" => e != Event::Hits,
            k => QUIET.contains(&k),
        }),
        "Activated" => true,
        "Scoped" => e != Event::Dies && super::shape::idle(a),
        "Triggered" => a.value.get("event").is_some_and(|v| silent(e, text, v)),
        "Mechanic" => {
            let m = str_at(&a.value, &["mechanic"]).unwrap_or_default();
            // Equipping and crewing are activated.
            matches!(m, "Equip" | "Crew") || !LOUD.contains(&m) && super::shape::idle(a)
        }
        _ => false,
    }
}

/// A permanent with abilities that trigger on something other than its own entering, each in turn:
/// it is on the battlefield, the event happens, and the ability does what it says.
pub(super) fn triggers(stock: &Stock<'_>, i: usize, f: &Face) -> Made {
    let mut made = Made::default();
    let any = |s: &str| s.split(' ').any(|t| f.is(t));
    if any("Instant Sorcery") {
        return made;
    }
    for a in f.abilities.iter().filter(|a| a.kind == "Triggered") {
        let Some(on) = a.value.get("event").filter(|v| !own_entry(v)) else {
            continue;
        };
        let read = || {
            let (e, _) = event(on).ok_or(EVENT)?;
            let fights = matches!(e, Event::Attacks | Event::Taps | Event::Hits | Event::Dies);
            let steps = matches!(e, Event::Upkeep | Event::Combat | Event::End);
            let kind = any("Creature Artifact Enchantment Land")
                && !any("Planeswalker Battle")
                && (!f.is("Land") || steps)
                && (f.is("Creature") || !fights)
                && !f.subtypes.iter().any(|s| s == "Aura")
                && (!f.is("Creature") || f.size.is_some_and(|(_, t)| t > 0));
            kind.then_some(()).ok_or("another type or size")?;
            let rest = f.abilities.iter().filter(|b| !std::ptr::eq(*b, a));
            rest.clone()
                .all(|b| calm(b, e, &a.value))
                .then_some(())
                .ok_or(BESIDE)?;
            let v = text::only(&a.value, &["announcement", "body", "event", "limits"]);
            let v = v.filter(|v| v.get("limits").and_then(|l| text::only(l, &[])).is_some());
            let how = Opener::Trigger(e);
            every(stock, i, f, how, &Cost::default(), v.ok_or(UNREAD)?)
        };
        made.add(read());
    }
    made
}
