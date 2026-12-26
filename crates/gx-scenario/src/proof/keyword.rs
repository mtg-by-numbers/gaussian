//! Keywords that do something: each of a card's keywords is played on a board where the rules
//! give another result without it, built on [`Board`](super::board::Board) and
//! [`World`](super::world::World).
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Proof templates".

mod scenes;

use super::Made;
use super::board::{Stock, board};
use super::cases::{Opener, Shown, together};
use super::cost::cost;
use super::shape::{BESIDE, bit};
use super::standing;
use super::text::{Filt, Num, Op, Sel, filt, num, only, sel, tag, variant};
use super::trigger::{self, Event};
use super::world::{Facts, Thing, World, Zone};
use crate::template::face::{Ab, Face, Sym, arr_at, str_at};
use gx_front::json::Value;
use gx_front::lower::misread;

const OTHER: &str = "a keyword or a rule the template does not know";
const SAME: &str = "no board shows one of its keywords";

const PLAIN: &str = "Flying Reach Fear Intimidate Shadow Horsemanship Menace Vigilance Haste \
    Defender Trample Lifelink Deathtouch FirstStrike DoubleStrike Infect Wither Flanking \
    Indestructible Hexproof Shroud Flash Prowess";

#[derive(Clone, Debug, PartialEq)]
struct Kw {
    name: String,
    of: Vec<Filt>,
    price: i64,
}

impl Kw {
    fn new(name: &str, of: Vec<Filt>) -> Kw {
        Kw {
            name: name.into(),
            of,
            price: 0,
        }
    }
}

fn kw_rule(change: &Value) -> Option<Kw> {
    let ("Rule", r) = tag(change)? else {
        return None;
    };
    let flt = |v: &Value| {
        if v.str() == Some("Any") {
            Some(Filt::Any)
        } else {
            filt(v)
        }
    };
    Some(match variant(r)? {
        ("Prohibit", p) => match variant(p)? {
            ("Block", f) => Kw::new("CantBlock", vec![flt(f)?]),
            ("BeBlocked", f) => Kw::new("CantBeBlocked", vec![flt(f)?]),
            _ => return None,
        },
        ("RequireCombat", c) => {
            only(c, &["action", "amount"])?;
            let ok = c.get("action")?.get("Attack")?.str() == Some("Any")
                && num(c.get("amount")?.get("AtLeast")?)? == Num::Is(1);
            ok.then(|| Kw::new("MustAttack", Vec::new()))?
        }
        ("UntapStep", u) => {
            only(u, &["behavior", "players"])?;
            (str_at(u, &["behavior"])? == "Skip").then(|| Kw::new("StaysTapped", Vec::new()))?
        }
        _ => return None,
    })
}

fn static_rules(a: &Ab) -> Option<&[Value]> {
    if a.kind != "Static" {
        return None;
    }
    only(&a.value, &["affected", "changes", "kind"])?;
    let ("Objects", o) = variant(a.value.get("affected")?)? else {
        return None;
    };
    (sel(o) == Some(Sel::This)).then_some(())?;
    let all = arr_at(&a.value, &["changes"])?;
    (!all.is_empty() && all.iter().all(|c| tag(c).is_some_and(|c| c.0 == "Rule"))).then_some(all)
}

fn read_kw(a: &Ab) -> Option<Vec<Kw>> {
    if let Some(rules) = static_rules(a) {
        return rules.iter().map(kw_rule).collect();
    }
    let (name, x) = tag(&a.value)?;
    let mut k = Kw::new(name, Vec::new());
    match name {
        "Landwalk" => k.of.push(filt(x)?),
        "Protection" => k.of = qualities(x)?,
        "Ward" => match &cost(x)?.mana[..] {
            [Sym::Generic(n)] => k.price = i64::from(*n),
            _ => return None,
        },
        _ => (*x == Value::Null && PLAIN.split(' ').any(|p| p == name)).then_some(())?,
    }
    Some(vec![k])
}

fn qualities(v: &Value) -> Option<Vec<Filt>> {
    match variant(v)? {
        ("Each", l) => Some(
            l.arr()?
                .iter()
                .map(qualities)
                .collect::<Option<Vec<_>>>()?
                .concat(),
        ),
        ("Objects", o) => (o.get("kind")?.str()? == "Any").then_some(vec![filt(o.get("filter")?)?]),
        _ => None,
    }
}

fn has(ks: &[Kw], name: &str) -> bool {
    ks.iter().any(|k| k.name == name)
}

struct Quest<'a> {
    stock: &'a Stock<'a>,
    f: &'a Face,
    all: Vec<Kw>,
    c: usize,
    o: usize,
    world: World,
    size: Option<(i64, i64)>,
}

impl Quest<'_> {
    fn is(&self, f: &Face, of: &Filt) -> Option<bool> {
        let mut w = self.world.clone();
        w.things
            .push(Thing::new("q", Facts::of(f), self.o, Zone::Field));
        w.is(w.things.len() - 1, of)
    }

    fn shielded(&self, ks: &[Kw], f: &Face) -> Option<bool> {
        ks.iter()
            .filter(|k| k.name == "Protection")
            .flat_map(|k| &k.of)
            .try_fold(false, |a, q| Some(a || self.is(f, q)?))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scene {
    Attack(bool),
    Guard,
    Through,
    Clash(bool, i64, i64),
    Ready(bool),
    Aim(bool, Option<usize>),
    Ward(bool),
    Destroy,
    Surprise,
    Spell,
    Untap,
}

impl Scene {
    fn of(k: &Kw, idx: usize) -> Vec<Scene> {
        let clash = |a| {
            [0, 1, 2, 3, 6]
                .into_iter()
                .flat_map(move |n| [0, 2, 5, 9, 14].map(move |k| Scene::Clash(a, n, k)))
        };
        match k.name.as_str() {
            "Reach" | "CantBlock" => vec![Scene::Guard],
            "Flying" => vec![Scene::Attack(true), Scene::Guard],
            "Haste" => vec![Scene::Ready(true)],
            "StaysTapped" => vec![Scene::Untap],
            "Defender" | "MustAttack" => vec![Scene::Ready(false)],
            "Lifelink" | "Infect" | "FirstStrike" | "DoubleStrike" => {
                [Scene::Through].into_iter().chain(clash(false)).collect()
            }
            "Trample" | "Flanking" => clash(true).collect(),
            "Deathtouch" | "Wither" => clash(true).chain(clash(false)).collect(),
            "Indestructible" => vec![Scene::Destroy],
            "Hexproof" => vec![Scene::Aim(false, None)],
            "Shroud" => vec![Scene::Aim(true, None)],
            "Ward" => vec![Scene::Ward(false)],
            "Flash" => vec![Scene::Surprise],
            "Prowess" => vec![Scene::Spell],
            "Protection" => vec![
                Scene::Attack(true),
                Scene::Aim(false, Some(idx)),
                Scene::Aim(true, Some(idx)),
            ],
            _ => vec![Scene::Attack(true)],
        }
    }

    fn events(self) -> &'static [Event] {
        use Event::{Attacks, Cast, Dies, End, Hits, OtherDies, Taps, Upkeep};
        match self {
            Scene::Attack(_) => &[Attacks, Taps],
            Scene::Through => &[Attacks, Taps, Hits],
            Scene::Clash(true, ..) => &[Attacks, Taps, Hits, Dies, OtherDies],
            Scene::Clash(false, ..) => &[Dies, OtherDies],
            Scene::Aim(..) => &[Cast],
            Scene::Spell => &[Cast, End, Upkeep],
            Scene::Ward(_) => &[Cast, Dies],
            Scene::Destroy => &[Dies],
            Scene::Untap => &[End, Upkeep],
            _ => &[],
        }
    }

    fn label(self) -> String {
        let pick = |b: bool, t: &'static str, f: &'static str| if b { t } else { f };
        match self {
            Scene::Clash(true, n, k) => return format!("blocked-{n}-{k}"),
            Scene::Clash(false, n, k) => return format!("blocks-{n}-{k}"),
            Scene::Attack(l) => pick(l, "attacks", "attacks-elsewhere"),
            Scene::Guard => "guards",
            Scene::Through => "unblocked",
            Scene::Ready(s) => pick(s, "new", "ready"),
            Scene::Aim(own, None) => pick(own, "own-target", "target"),
            Scene::Aim(_, Some(0)) => "protect-target",
            Scene::Aim(_, Some(n)) => return format!("protect-target-{n}"),
            Scene::Ward(p) => pick(p, "ward-paid", "ward"),
            Scene::Destroy => "destroyed",
            Scene::Surprise => "other-turn",
            Scene::Spell => "spell",
            Scene::Untap => "untap-step",
        }
        .into()
    }
}

fn shows(a: &Ab) -> bool {
    a.kind == "Keyword" || static_rules(a).is_some()
}

fn grown(f: &Face) -> Option<(i64, i64)> {
    let mut sum = (0, 0);
    for a in f
        .abilities
        .iter()
        .filter(|a| a.kind == "Static" && !shows(a))
    {
        for o in standing::beside(a, false)? {
            let Op::Pump(_, Num::Is(p), Num::Is(t)) = o else {
                return None;
            };
            sum = (sum.0 + p, sum.1 + t);
        }
    }
    Some(sum)
}

pub(super) fn keywords(stock: &Stock<'_>, i: usize, f: &Face) -> Made {
    let printed: Vec<_> = f
        .abilities
        .iter()
        .enumerate()
        .filter(|(_, a)| shows(a))
        .collect();
    if printed.is_empty() || f.is("Instant") || f.is("Sorcery") {
        return Made::default();
    }
    made(stock, i, f, &printed).into()
}

fn made(
    stock: &Stock<'_>,
    i: usize,
    f: &Face,
    printed: &[(usize, &Ab)],
) -> Result<Vec<Shown>, &'static str> {
    let all: Option<Vec<Vec<Kw>>> = printed.iter().map(|(_, a)| read_kw(a)).collect();
    let more = grown(f);
    let b = board(stock, i, f);
    let q = Quest {
        stock,
        f,
        all: all.ok_or(OTHER)?.concat(),
        c: b.c,
        o: crate::template::expand::seats(i).1,
        world: b.world,
        size: f
            .size
            .map(|(p, t)| more.map_or((p, t), |(x, y)| (p + x, t + y))),
    };
    let quiet = |s: Scene| {
        let sizes = matches!(s, Scene::Through | Scene::Clash(..) | Scene::Spell);
        let on = std::iter::once(&Event::Combat).chain(s.events());
        f.abilities
            .iter()
            .filter(|a| !shows(a))
            .all(|a| match a.kind.as_str() {
                "Replacement" => standing::beside(a, false).is_some(),
                "Static" => {
                    more.is_some()
                        || !sizes
                            && standing::standing(&a.kind, &a.value).is_some_and(|ops| {
                                ops.iter()
                                    .all(|o| matches!(o, Op::Pump(_, _, Num::Is(t)) if *t >= 0))
                            })
                }
                _ => on.clone().all(|e| trigger::calm(a, *e, &Value::Null)),
            })
    };
    let arr = Value::Arr(
        printed
            .iter()
            .map(|(_, a)| {
                Value::Obj(vec![
                    ("kind".into(), Value::Str(a.kind.clone())),
                    ("args".into(), a.value.clone()),
                ])
            })
            .collect(),
    );
    let need = misread::WRONG.map(|w| misread::spoiled(w, &arr).is_some());
    let bits = printed.iter().fold(0, |m, (k, _)| m | bit(*k));
    let (mut done, mut out) = (Vec::new(), Vec::new());
    let (scenes, un_aim) = pick_scenes(&q, quiet)?;
    for s in scenes {
        if done.contains(&s) {
            continue;
        }
        done.push(s);
        let kcase = scenes::play(s, &q, &q.all).ok_or(SAME)?;
        let tells = [
            false,
            false,
            false,
            scenes::play(s, &q, &[]).as_ref() != Some(&kcase),
        ];
        let mut shown = kcase
            .finish(f, &s.label(), Opener::Keyword, (need, tells, bits))
            .ok_or(SAME)?;
        if un_aim
            && matches!(s, Scene::Attack(_))
            && !shown.unclaimed.contains(&"protection-target")
        {
            shown.unclaimed.push("protection-target");
        }
        out.push(shown);
    }
    together(&mut out);
    Ok(out)
}

fn pick_scenes(
    q: &Quest<'_>,
    quiet: impl Fn(Scene) -> bool,
) -> Result<(Vec<Scene>, bool), &'static str> {
    let (mut out, mut un_aim) = (Vec::new(), false);
    let differs = |s, less: &[Kw]| {
        let (with, without) = (scenes::play(s, q, &q.all), scenes::play(s, q, less));
        with.is_some() && without.is_some() && with != without
    };
    for (n, k) in q.all.iter().enumerate() {
        let mut less = q.all.clone();
        less.remove(n);
        let mut seen = false;
        let found = Scene::of(k, n).into_iter().find(|&s| {
            let t = differs(s, &less);
            seen |= t;
            t && quiet(s)
        });
        let s = found.ok_or(if seen { BESIDE } else { SAME })?;
        out.push(s);
        if k.name == "Protection" && matches!(s, Scene::Attack(_)) {
            let aim = Scene::Aim(has(&less, "Hexproof"), Some(n));
            if quiet(aim) && differs(aim, &less) {
                out.push(aim);
            } else if !has(&less, "Shroud") {
                un_aim = true;
            }
        }
        let beside = match k.name.as_str() {
            "Landwalk" => Some(Scene::Attack(false)),
            "Hexproof" => Some(Scene::Aim(true, None)),
            "Ward" => Some(Scene::Ward(true)),
            _ => None,
        };
        if let Some(b) = beside {
            (quiet(b) && scenes::play(b, q, &q.all).is_some())
                .then_some(())
                .ok_or(SAME)?;
            out.push(b);
        }
    }
    Ok((out, un_aim))
}
