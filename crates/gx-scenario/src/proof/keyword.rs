//! Keywords that do something: each of a card's keywords is played on a board where the rules
//! give another result without it.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Proof templates".

mod combat;
mod scene;

use super::Made;
use super::board::{Stock, board};
use super::cases::{Opener, Shown};
use super::cost::cost;
use super::shape::BESIDE;
use super::standing;
use super::text::{Filt, Num, Op, Sel, filt, num, only, sel, tag, variant};
use super::trigger::{self, Event};
use super::world::{Facts, Thing, World, Zone};
use crate::template::face::{Ab, Face, Sym, arr_at, str_at};
use gx_front::json::Value;
use scene::Script;

/// Why a card has no case: a keyword or a rule this template has no board for.
const OTHER: &str = "a keyword or a rule the template does not know";
/// Why a card has no case: on no board of the template would the card do less without a keyword.
const SAME: &str = "no board shows one of its keywords";

/// A keyword, with the quality or the land it names and the price it asks.
#[derive(Clone, Debug, PartialEq)]
struct Kw {
    name: String,
    of: Vec<Filt>,
    price: i64,
}

/// The keywords without a parameter whose rules are written here.
const PLAIN: &str = "Flying Reach Fear Intimidate Shadow Horsemanship Skulk Menace Vigilance Haste \
    Defender Trample Lifelink Deathtouch FirstStrike DoubleStrike Infect Wither Flanking \
    Indestructible Hexproof Shroud Flash Prowess";

impl Kw {
    fn new(name: &str) -> Kw {
        Kw {
            name: name.into(),
            of: Vec::new(),
            price: 0,
        }
    }

    /// The keywords of an ability: the one it is, or those its rules amount to.
    fn read(a: &Ab) -> Option<Vec<Kw>> {
        if a.kind == "Static" {
            return arr_at(&a.value, &["changes"])?
                .iter()
                .map(Kw::rule)
                .collect();
        }
        Kw::keyword(a).map(|k| vec![k])
    }

    /// A rule for the source alone (CR 508.1c, 508.1d, 509.1b, 502.3), under a name like a
    /// keyword's.
    fn rule(change: &Value) -> Option<Kw> {
        let ("Rule", r) = tag(change)? else {
            return None;
        };
        let filter = |v: &Value| match v.str() {
            Some("Any") => Some(Filt::Any),
            _ => filt(v),
        };
        let (k, x) = variant(r)?;
        Some(match (k, x) {
            ("Prohibit", p) => match variant(p)? {
                ("Block", f) => Kw {
                    of: vec![filter(f)?],
                    ..Kw::new("CantBlock")
                },
                ("BeBlocked", f) => Kw {
                    of: vec![filter(f)?],
                    ..Kw::new("CantBeBlocked")
                },
                ("Attack", f) if f.str() == Some("Any") => Kw::new("CantAttack"),
                _ => return None,
            },
            ("RequireCombat", c) => {
                only(c, &["action", "amount"])?;
                let any = c.get("action")?.get("Attack")?.str() == Some("Any");
                let one = num(c.get("amount")?.get("AtLeast")?)? == Num::Is(1);
                (any && one).then(|| Kw::new("MustAttack"))?
            }
            ("CombatGroup", c) => {
                only(c, &["amount", "comparison", "participants", "role"])?;
                let is = |k: &str, w: &str| str_at(c, &[k]) == Some(w);
                let role = is("role", "BlockedAttacker") && is("comparison", "LessOrEqual");
                let any = is("participants", "Any") && num(c.get("amount")?)? == Num::Is(1);
                (role && any).then(|| Kw::new("OneBlocker"))?
            }
            ("UntapStep", u) => {
                only(u, &["behavior", "players"])?;
                (str_at(u, &["behavior"])? == "Skip").then(|| Kw::new("StaysTapped"))?
            }
            _ => return None,
        })
    }

    fn keyword(a: &Ab) -> Option<Kw> {
        let (name, x) = tag(&a.value)?;
        let mut k = Kw::new(name);
        match name {
            "Landwalk" => k.of.push(filt(x)?),
            "Protection" => k.of = qualities(x)?,
            "Ward" => match &cost(x)?.mana[..] {
                [Sym::Generic(n)] => k.price = i64::from(*n),
                _ => return None,
            },
            _ => (*x == Value::Null && PLAIN.split(' ').any(|p| p == name)).then_some(())?,
        }
        Some(k)
    }
}

/// The qualities protection is from (CR 702.16a).
fn qualities(v: &Value) -> Option<Vec<Filt>> {
    match variant(v)? {
        ("Each", l) => {
            let all: Option<Vec<_>> = l.arr()?.iter().map(qualities).collect();
            Some(all?.concat())
        }
        ("Objects", o) => (o.get("kind")?.str()? == "Any").then_some(vec![filt(o.get("filter")?)?]),
        _ => None,
    }
}

fn has(ks: &[Kw], name: &str) -> bool {
    ks.iter().any(|k| k.name == name)
}

/// The card and the seats of its cases.
struct Quest<'a> {
    stock: &'a Stock<'a>,
    f: &'a Face,
    all: Vec<Kw>,
    /// Its controller and the opponent.
    c: usize,
    o: usize,
    world: World,
    /// Its power and toughness with what its other abilities add, when both are known.
    size: Option<(i64, i64)>,
}

impl Quest<'_> {
    /// Whether a card of the opponent's on the battlefield matches `of`.
    fn is(&self, f: &Face, of: &Filt) -> Option<bool> {
        let mut w = self.world.clone();
        w.things
            .push(Thing::new("q", Facts::of(f), self.o, Zone::Field));
        w.is(w.things.len() - 1, of)
    }

    /// Whether `ks` protect from the card (CR 702.16b, 702.16e, 702.16f).
    fn shielded(&self, ks: &[Kw], f: &Face) -> Option<bool> {
        for k in ks.iter().filter(|k| k.name == "Protection") {
            for q in &k.of {
                if self.is(f, q)? {
                    return Some(true);
                }
            }
        }
        Some(false)
    }
}

/// A board and what happens on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scene {
    /// It attacks, and the opponent may block with one creature of each kind; for a landwalker,
    /// with or without the land.
    Attack(bool),
    /// It may block a creature with flying, and one without.
    Guard,
    /// Nobody blocks it.
    Through,
    /// It fights one creature in combat, as the attacker or the blocker; both with that many
    /// +1/+1 counters.
    Clash(bool, i64, i64),
    /// It may attack: with or without summoning sickness.
    Ready(bool),
    /// A spell that destroys it looks for a target: its controller's or the opponent's.
    Aim(bool),
    /// The opponent targets it, and can pay for ward or has one mana too few.
    Ward(bool),
    Destroy,
    /// It may be cast in the opponent's turn.
    Surprise,
    /// Its controller casts an instant.
    Spell,
    /// Its controller's untap step comes, and it is tapped.
    Untap,
}

impl Scene {
    /// Every scene that may show a keyword, the simplest first.
    fn of(k: &Kw) -> Vec<Scene> {
        let clash = |attack: bool| {
            let n = [0, 1, 2, 3, 6];
            n.into_iter()
                .flat_map(move |n| [0, 2, 5, 9, 14].map(move |k| Scene::Clash(attack, n, k)))
        };
        match k.name.as_str() {
            "Reach" => vec![Scene::Guard],
            "Flying" => vec![Scene::Attack(true), Scene::Guard],
            "Haste" => vec![Scene::Ready(true)],
            "CantBlock" => vec![Scene::Guard],
            "StaysTapped" => vec![Scene::Untap],
            "Defender" | "CantAttack" | "MustAttack" => vec![Scene::Ready(false)],
            "Lifelink" | "Infect" => {
                let first = [Scene::Through];
                first.into_iter().chain(clash(false)).collect()
            }
            "FirstStrike" | "DoubleStrike" => {
                let first = [Scene::Through];
                first.into_iter().chain(clash(false)).collect()
            }
            "Trample" | "Flanking" => clash(true).collect(),
            "Deathtouch" | "Wither" => clash(true).chain(clash(false)).collect(),
            "Indestructible" => vec![Scene::Destroy],
            "Hexproof" => vec![Scene::Aim(false)],
            "Shroud" => vec![Scene::Aim(true)],
            "Ward" => vec![Scene::Ward(false)],
            "Flash" => vec![Scene::Surprise],
            "Prowess" => vec![Scene::Spell],
            "Protection" => vec![Scene::Attack(true), Scene::Aim(true)],
            _ => vec![Scene::Attack(true)],
        }
    }

    /// A scene that goes with it, where the keyword must make no difference.
    fn beside(self, k: &Kw) -> Option<Scene> {
        match (k.name.as_str(), self) {
            ("Landwalk", _) => Some(Scene::Attack(false)),
            ("Hexproof", _) => Some(Scene::Aim(true)),
            ("Ward", _) => Some(Scene::Ward(true)),
            _ => None,
        }
    }

    /// What happens in it that another ability of the card may watch.
    fn events(self) -> &'static [Event] {
        use Event::{Attacks, Cast, Dies, Hits, Life, OtherDies, Taps};
        match self {
            Scene::Attack(_) => &[Attacks, Taps],
            Scene::Through => &[Attacks, Taps, Hits],
            Scene::Clash(true, ..) => &[Attacks, Taps, Hits, Dies, OtherDies],
            Scene::Clash(false, ..) => &[Dies, OtherDies],
            Scene::Aim(_) => &[Cast],
            Scene::Ward(_) => &[Cast, Dies],
            Scene::Destroy => &[Dies],
            Scene::Spell => &[Cast, Life],
            Scene::Untap => &[Event::End, Event::Upkeep],
            Scene::Guard | Scene::Ready(_) | Scene::Surprise => &[],
        }
    }

    /// Whether the size of the creatures, or a keyword of another one, may matter in it.
    fn sizes(self) -> bool {
        matches!(self, Scene::Through | Scene::Clash(..) | Scene::Spell)
    }

    fn label(self) -> String {
        match self {
            Scene::Attack(true) => "attacks".into(),
            Scene::Attack(false) => "attacks-elsewhere".into(),
            Scene::Guard => "guards".into(),
            Scene::Through => "unblocked".into(),
            Scene::Clash(true, n, k) => format!("blocked-{n}-{k}"),
            Scene::Clash(false, n, k) => format!("blocks-{n}-{k}"),
            Scene::Ready(sick) => if sick { "new" } else { "ready" }.into(),
            Scene::Aim(own) => if own { "own-target" } else { "target" }.into(),
            Scene::Ward(pays) => if pays { "ward-paid" } else { "ward" }.into(),
            Scene::Destroy => "destroyed".into(),
            Scene::Surprise => "other-turn".into(),
            Scene::Spell => "spell".into(),
            Scene::Untap => "untap-step".into(),
        }
    }

    /// The scene as the rules have it for a card with the keywords `ks`: the board itself is
    /// chosen for the card as it is printed.
    fn play(self, q: &Quest<'_>, ks: &[Kw]) -> Option<Script> {
        match self {
            Scene::Attack(land) => combat::attack(q, ks, land),
            Scene::Guard => combat::guard(q, ks),
            Scene::Through => combat::through(q, ks),
            Scene::Clash(attack, n, k) => combat::clash(q, ks, attack, (n, k)),
            Scene::Ready(sick) => scene::ready(q, ks, sick),
            Scene::Aim(own) => scene::aim(q, ks, own),
            Scene::Ward(pays) => scene::ward(q, ks, pays),
            Scene::Destroy => scene::destroy(q, ks),
            Scene::Surprise => scene::surprise(q, ks),
            Scene::Spell => scene::spell(q, ks),
            Scene::Untap => scene::untap(q, ks),
        }
    }
}

/// Whether an ability is a keyword, or a static ability that only gives its source a rule.
fn shows(a: &Ab) -> bool {
    let own = || {
        let ("Objects", o) = variant(a.value.get("affected")?)? else {
            return None;
        };
        let all = arr_at(&a.value, &["changes"])?;
        let rules = all.iter().all(|c| tag(c).is_some_and(|c| c.0 == "Rule"));
        (sel(o)? == Sel::This && rules && !all.is_empty()).then_some(())
    };
    a.kind == "Keyword" || a.kind == "Static" && own().is_some()
}

/// What the static abilities beside the keywords add to the size of the card. `None` for one that
/// does something else.
fn grown(f: &Face) -> Option<(i64, i64)> {
    let mut sum = (0, 0);
    for a in f
        .abilities
        .iter()
        .filter(|a| a.kind == "Static" && !shows(a))
    {
        for o in standing::beside(a, false)? {
            match o {
                Op::Pump(_, Num::Is(p), Num::Is(t)) => sum = (sum.0 + p, sum.1 + t),
                _ => return None,
            }
        }
    }
    Some(sum)
}

/// Whether a static ability only changes sizes.
fn sizes_only(a: &Ab) -> bool {
    let ops = standing::standing(&a.kind, &a.value);
    ops.is_some_and(|ops| ops.iter().all(|o| matches!(o, Op::Pump(..))))
}

/// Every keyword of a card, each on a board that shows it.
pub(super) fn keywords(stock: &Stock<'_>, i: usize, f: &Face) -> Made {
    let any = |s: &str| s.split(' ').any(|t| f.is(t));
    let printed: Vec<&Ab> = f.abilities.iter().filter(|a| shows(a)).collect();
    if printed.is_empty() || any("Instant Sorcery") {
        return Made::default();
    }
    made(stock, i, f, &printed).into()
}

fn made(
    stock: &Stock<'_>,
    i: usize,
    f: &Face,
    printed: &[&Ab],
) -> Result<Vec<Shown>, &'static str> {
    let all: Option<Vec<Vec<Kw>>> = printed.iter().map(|a| Kw::read(a)).collect();
    let more = grown(f);
    let b = board(stock, i, f);
    let q = Quest {
        stock,
        f,
        all: all.ok_or(OTHER)?.concat(),
        c: b.c,
        o: crate::template::expand::seats(i).1,
        world: b.world,
        size: f.size.map(|(p, t)| match more {
            Some((x, y)) => (p + x, t + y),
            None => (p, t),
        }),
    };
    let quiet = |s: Scene| {
        let on = std::iter::once(&Event::Combat).chain(s.events());
        let calm = |a: &Ab| match a.kind.as_str() {
            // It is put on the battlefield, or never enters.
            "Replacement" => standing::beside(a, false).is_some(),
            "Static" => more.is_some() || !s.sizes() && sizes_only(a),
            _ => on.clone().all(|e| trigger::calm(a, *e, &Value::Null)),
        };
        f.abilities.iter().filter(|a| !shows(a)).all(calm)
    };
    let mut scenes: Vec<Scene> = Vec::new();
    for (n, k) in q.all.iter().enumerate() {
        let mut less = q.all.clone();
        less.remove(n);
        let tells = |s: &Scene| {
            let (with, without) = (s.play(&q, &q.all), s.play(&q, &less));
            with.is_some() && without.is_some() && with != without
        };
        let mut seen = false;
        let found = Scene::of(k).into_iter().find(|s| {
            let t = tells(s);
            seen |= t;
            t && quiet(*s)
        });
        let s = found.ok_or(if seen { BESIDE } else { SAME })?;
        scenes.push(s);
        if let Some(b) = s.beside(k) {
            // The other half of what the keyword says: it is shown too, or the card is left out.
            (quiet(b) && b.play(&q, &q.all).is_some())
                .then_some(())
                .ok_or(SAME)?;
            scenes.push(b);
        }
    }
    let mut done: Vec<Scene> = Vec::new();
    let mut out = Vec::new();
    for s in scenes {
        if !done.contains(&s) {
            done.push(s);
            let script = s.play(&q, &q.all).ok_or(SAME)?;
            out.push(script.shown(f, &s.label(), Opener::Keyword).ok_or(SAME)?);
        }
    }
    Ok(out)
}
