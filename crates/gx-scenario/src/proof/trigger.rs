//! Proof templates for non-ETB triggered abilities of permanents.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::Made;
use super::board::{Board, Stock, quiet_kw, setup};
use super::cases::{Opener, asked, every_beside};
use super::cost::Cost;
use super::shape::{BESIDE, UNREAD, bit, own_entry};
use super::text::{self, Filt, Sel, Who};
use super::world::{Ask, Facts, Thing, World, Zone};
use crate::template::expand;
use crate::template::face::{Ab, Face, Sym, str_at};
use crate::template::pass_round;
use gx_front::json::Value;

const EVENT: &str = "its event is not one of the template's";
const LOUD: &str = "Annihilator BattleCry Bushido Exalted Flanking Mentor Myriad Persist Recover Soulshift Toxic Undying";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Event {
    Upkeep,
    Combat,
    End,
    Attacks,
    Taps,
    Hits,
    Dies,
    OtherDies,
    Enters,
    Cast,
}

impl Event {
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

pub(super) struct Happened {
    before: World,
    costs: Vec<Sym>,
    actions: String,
}

impl Happened {
    pub(super) fn setup(&self, b: &Board) -> Option<String> {
        let mut world = self.before.clone();
        for t in &b.world.things[world.things.len()..] {
            let mine = t.ctl == b.c;
            let same = !self.costs.is_empty()
                || !(mine && t.tapped) && (mine || t.zone != Zone::Field || !t.creature());
            same.then_some(())?;
            world.things.push(t.clone());
        }
        setup(&world, &self.costs)
    }

    pub(super) fn actions(
        &self,
        b: &Board,
        form: (&[usize], bool),
        choices: &str,
        asks: &[Ask],
    ) -> String {
        let c = b.c;
        let mut out = format!("[actions]\n{}", self.actions);
        form.0
            .iter()
            .for_each(|m| out.push_str(&format!("\np{c} choose {m}")));
        if form.1 {
            out.push_str(&format!("\np{c} choose done"));
        }
        out.push_str(choices);
        let waits = b.world.things.iter().any(|t| t.zone == Zone::Stack);
        if asks.is_empty() && waits {
            out.push_str(&format!("\n{}", pass_round(c)));
        } else if asks.is_empty() {
            out.push_str(&format!("\np{c} pass-to p{c} empty"));
        } else {
            out.push_str(&format!("\n{}{}", pass_round(c), asked(asks)));
        }
        out
    }
}

pub(super) fn happen(b: &mut Board, stock: &Stock<'_>, f: &Face, e: Event) -> Option<Happened> {
    let (c, s) = (b.c, expand::seats(b.c - 1).1);
    let hand = match e {
        Event::Dies | Event::OtherDies => Some(("k", &stock.kill)),
        Event::Enters | Event::Cast => Some(("n", asked_for(b, stock, e, f)?)),
        _ => None,
    };
    if let Some((h, f)) = hand {
        b.add(c, Zone::Hand, h, f);
    }
    if e == Event::Hits {
        b.world
            .things
            .iter_mut()
            .filter(|t| t.ctl == s && t.zone == Zone::Field && t.creature())
            .for_each(|t| t.tapped = true);
    }
    let before = b.world.clone();
    let costs = hand.map_or_else(Vec::new, |(_, f)| f.cost.clone());
    let actions = follow(&mut b.world, e, (c, s))?;
    b.world.settle()?;
    b.gone = (0..b.world.things.len())
        .filter(|&k| b.world.things[k].moved && b.world.things[k].zone == Zone::Yard)
        .collect();
    // CR 400.7e: a death trigger still finds the card that triggered it.
    b.world.things.iter_mut().for_each(|t| t.moved = false);
    Some(Happened {
        before,
        costs,
        actions,
    })
}

fn asked_for<'a>(b: &mut Board, stock: &'a Stock<'_>, e: Event, f: &Face) -> Option<&'a Face> {
    let want = f
        .abilities
        .iter()
        .filter_map(|a| event(a.value.get("event")?))
        .find(|x| x.0 == e)?
        .1?;
    let zone = if e == Event::Cast {
        Zone::Stack
    } else {
        Zone::Field
    };
    let mut all = std::iter::once(&stock.land)
        .chain(stock.probes.iter().map(|p| &p.1))
        .chain(stock.quiet())
        .chain(std::iter::once(&stock.boon));
    all.find(|x| {
        let plain = |s: &Sym| matches!(s, Sym::Color(_) | Sym::Generic(_));
        let ok = !x.cost.is_empty() && !x.is("Land") && x.cost.iter().all(plain)
            || e == Event::Enters && x.oracle_id == stock.land.oracle_id;
        if !ok {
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

fn follow(w: &mut World, e: Event, (c, s): (usize, usize)) -> Option<String> {
    let last = w.things.len() - 1;
    let attack = format!("{}\np{c} attack @s p{s}\np{c} attack done", pass_round(c));
    Some(match e {
        Event::Upkeep => {
            w.step = "upkeep";
            // CR 502.3: untap step precedes upkeep.
            w.things
                .iter_mut()
                .filter(|t| t.ctl == c && t.zone == Zone::Field)
                .for_each(|t| t.tapped = false);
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
            w.life[c] += if w.things[0].has("Lifelink") { n } else { 0 };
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
        Event::Cast => {
            w.things[last].zone = Zone::Stack;
            format!("p{c} cast @n")
        }
    })
}

fn event(v: &Value) -> Option<(Event, Option<Filt>)> {
    if let Some(any) = v.get("AnyOf") {
        return any.arr()?.iter().filter(|e| !own_entry(e)).find_map(event);
    }
    if let Some(d) = v.get("Damage") {
        let d = text::only(
            d,
            &[
                "grouping",
                "kind",
                "recipients",
                "source_kind",
                "sources",
                "subject",
            ],
        )?;
        let r = text::only(d.get("recipients")?, &["Players"])?;
        let own = text::filt(d.get("sources")?)? == Filt::Same(Box::new(Sel::This))
            && text::who(r.get("Players")?)? == Who::All
            && str_at(d, &["kind"])? == "Combat"
            && str_at(d, &["subject"])? == "Source";
        return own.then_some((Event::Hits, None));
    }
    if let Some(z) = v.get("ZoneChange") {
        let z = text::only(z, &["from", "objects", "to"])?;
        (str_at(z, &["from"])? == "Battlefield" && str_at(z, &["to"])? == "Graveyard")
            .then_some(())?;
        let this = Filt::Same(Box::new(Sel::This));
        let all_owned = Filt::Owned(Who::All);
        let other = Filt::Not(Box::new(this.clone()));
        let (kind, mine) = (Filt::Type("Creature".into()), Filt::Controlled(Who::You));
        return match text::filt(z.get("objects")?)? {
            f if f == this || f == Filt::All(vec![all_owned, this.clone()]) => {
                Some((Event::Dies, None))
            }
            f if f == kind => Some((Event::OtherDies, None)),
            Filt::All(fs)
                if fs.contains(&kind) && fs.iter().all(|f| [&kind, &mine, &other].contains(&f)) =>
            {
                Some((Event::OtherDies, None))
            }
            _ => None,
        };
    }
    simple_event(v)
}

fn simple_event(v: &Value) -> Option<(Event, Option<Filt>)> {
    if let Some(t) = v.get("Turn") {
        let t = text::only(t, &["players", "point"])?;
        matches!(text::who(t.get("players")?)?, Who::You | Who::All).then_some(())?;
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
        (text::filt(o.get("objects")?)? == Filt::Same(Box::new(Sel::This))).then_some(())?;
        let e = match str_at(o, &["event"])? {
            "Attacks" => Event::Attacks,
            "BecomesTapped" => Event::Taps,
            "LeavesBattlefield" => Event::Dies,
            _ => return None,
        };
        return Some((e, None));
    }
    if let Some(s) = v.get("Spell") {
        let s = text::only(s, &["event", "players", "spells"])?;
        let ok = str_at(s, &["event"])? == "Cast" && text::who(s.get("players")?)? == Who::You;
        return ok.then(|| Some((Event::Cast, Some(text::filt(s.get("spells")?)?))))?;
    }
    let p = text::only(v.get("Player")?, &["event", "objects", "players"])?;
    let ok =
        str_at(p, &["event"])? == "EntersUnderControl" && text::who(p.get("players")?)? == Who::All;
    ok.then(|| Some((Event::Enters, Some(text::filt(p.get("objects")?)?))))?
}

/// A trigger on nothing but the card's own entering or death.
pub(super) fn own_death(a: &Ab) -> bool {
    a.kind == "Triggered"
        && a.value.get("event").is_some_and(|v| {
            let all = v.get("AnyOf").and_then(Value::arr);
            let all = all.unwrap_or(std::slice::from_ref(v));
            all.iter()
                .all(|v| own_entry(v) || matches!(event(v), Some((Event::Dies, _))))
        })
}

fn silent(e: Event, text: &Value, other: &Value) -> bool {
    let all = other
        .get("AnyOf")
        .and_then(Value::arr)
        .unwrap_or(std::slice::from_ref(other));
    all.iter().all(|v| {
        own_entry(v)
            || event(v).is_some_and(|(o, _)| match o {
                Event::Upkeep | Event::Combat | Event::End => o != e,
                Event::Attacks | Event::Taps => {
                    !matches!(e, Event::Attacks | Event::Taps | Event::Hits)
                        && !text::has_word(text, false, "SetTapped")
                }
                Event::Hits => e != Event::Hits,
                Event::Dies | Event::OtherDies => {
                    !matches!(e, Event::Dies | Event::OtherDies)
                        && !text::has_word(
                            text,
                            false,
                            "Destroy DealDamage Sacrifice Move Pump PutCounters",
                        )
                }
                Event::Enters | Event::Cast => {
                    !matches!(
                        e,
                        Event::Dies | Event::OtherDies | Event::Enters | Event::Cast | Event::Hits
                    ) && !text::has_word(text, false, "CreateTokens Move GainLife Lifelink")
                }
            })
    })
}

pub(super) fn calm(a: &Ab, e: Event, text: &Value) -> bool {
    match a.kind.as_str() {
        "Keyword" => a.keyword().is_some_and(|k| match k {
            "Prowess" => false,
            "Defender" => !matches!(e, Event::Attacks | Event::Taps | Event::Hits),
            "Indestructible" | "Protection" | "Shroud" => e != Event::Dies,
            "DoubleStrike" => e != Event::Hits,
            k => quiet_kw(k, true),
        }),
        "Activated" => true,
        "Scoped" => e != Event::Dies && super::shape::idle(a),
        "Triggered" => a.value.get("event").is_some_and(|v| silent(e, text, v)),
        "Mechanic" => {
            let m = str_at(&a.value, &["mechanic"]).unwrap_or_default();
            matches!(m, "Equip" | "Crew")
                || !LOUD.split(' ').any(|x| x == m) && super::shape::idle(a)
        }
        _ => false,
    }
}

pub(super) fn triggers(stock: &Stock<'_>, i: usize, f: &Face) -> Made {
    let mut made = Made::default();
    let any = |s: &str| s.split(' ').any(|t| f.is(t));
    if any("Instant Sorcery") {
        return made;
    }
    for (ab_i, a) in f
        .abilities
        .iter()
        .enumerate()
        .filter(|(_, a)| a.kind == "Triggered")
    {
        let Some(on) = a.value.get("event").filter(|v| !own_entry(v)) else {
            continue;
        };
        let any_of = on.get("AnyOf").is_some();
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
            f.abilities
                .iter()
                .filter(|b| !std::ptr::eq(*b, a))
                .all(|b| calm(b, e, &a.value))
                .then_some(())
                .ok_or(BESIDE)?;
            let v = text::only(&a.value, &["announcement", "body", "event", "limits"])
                .filter(|v| v.get("limits").and_then(|l| text::only(l, &[])).is_some())
                .ok_or(UNREAD)?;
            let args = (&Cost::default(), &[][..], None);
            every_beside(
                stock,
                i,
                f,
                Opener::Trigger(e),
                args,
                (bit(ab_i), any_of),
                v,
            )
        };
        made.add(read());
    }
    made
}
