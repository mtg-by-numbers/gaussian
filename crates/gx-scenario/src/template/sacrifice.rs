//! Template `sacrifice-cost`: an instant or sorcery with a required "sacrifice one permanent of a
//! type" additional cost, cast from hand and for free.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Templates and relations".
//! Text: `templates/sacrifice-cost.tpl`. The expected facts come from the printed cost.

use super::expand::{self, Bindings};
use super::face::{Corpus, Face, Sym};
use super::{Case, Expansion};
use gx_front::json::Value;

const TPL: &str = include_str!("../../templates/sacrifice-cost.tpl");
/// The permission to cast spells from hand for free (an enchantment, invented name `Free Lens`).
pub const LENS: &str = "730e39e6-c61d-48b5-8827-bfd952bf1be7";
const TYPES: [&str; 3] = ["Creature", "Artifact", "Land"];

fn card_type(filter: Option<&Value>) -> Option<&str> {
    let f = filter?;
    (f.get("kind")?.str()? == "CardType")
        .then(|| f.get("args")?.str())
        .flatten()
        .filter(|t| TYPES.contains(t))
}

/// The type of the one required sacrifice of the additional cost, when it is that and nothing else.
fn cost_type(casting: &Value) -> Option<&'static str> {
    let add = casting.get("AdditionalCost")?;
    if add.get("optional") != Some(&Value::Bool(false)) || add.get("repetition")?.str()? != "Once" {
        return None;
    }
    let [part] = add.get("cost")?.get("parts")?.arr()? else {
        return None;
    };
    let sac = part.get("Sacrifice")?;
    let one = sac.get("choose")?.get("Exactly")?;
    if one.get("kind")?.str()? != "Constant" || one.get("args")?.int()? != 1 {
        return None;
    }
    let ty = card_type(sac.get("objects")?.get("args")?.get("filter"))?;
    TYPES.iter().find(|t| **t == ty).copied()
}

/// The spell has no modes and every target is one creature, artifact or land.
fn plain_spell(spell: &Value) -> Option<()> {
    let ann = spell.get("announcement")?;
    if !ann.get("modes")?.is_null() {
        return None;
    }
    for t in ann.get("targets")?.arr()? {
        let single = t.get("count")?.get("Exactly")?.get("args")?.int()? == 1;
        let object = t.get("kind")?.get("Object")?.get("kind")?.str()? == "Permanent";
        if !single || !object || card_type(t.get("filter")).is_none() {
            return None;
        }
    }
    Some(())
}

/// The type of the one required sacrifice, when the face is an instant or sorcery whose only
/// abilities are that additional cost and a spell whose targets (if any) are one creature,
/// artifact or land each.
pub fn sacrificed(f: &Face) -> Option<&'static str> {
    if !(f.types == ["Instant"] || f.types == ["Sorcery"]) || f.abilities.len() != 2 {
        return None;
    }
    let casting = f.abilities.iter().find(|a| a.kind == "Casting")?;
    let spell = f.abilities.iter().find(|a| a.kind == "Spell")?;
    let ty = cost_type(&casting.value)?;
    plain_spell(&spell.value)?;
    if f.cost.contains(&Sym::X) {
        return None;
    }
    expand::mana(&f.cost, 0)?;
    Some(ty)
}

fn plain_creature(f: &Face) -> bool {
    f.types == ["Creature"] && f.vanilla()
}

fn plain_artifact(f: &Face) -> bool {
    f.types.len() == 2 && f.is("Artifact") && f.is("Creature") && f.vanilla()
}

fn plain_land(f: &Face) -> bool {
    f.types == ["Land"] && f.supertypes.iter().any(|s| s == "Basic") && f.vanilla()
}

/// The defs of a case: the subject, three plain permanents and the free-cast permission.
fn defs(f: &Face, fixed: &[&Face; 3]) -> String {
    format!(
        "def \"Subject\" oracle {}\ndef \"Plain Creature\" oracle {}\ndef \"Plain Artifact\" oracle {}\n\
         def \"Plain Land\" oracle {}\ndef \"Free Lens\" oracle {LENS}",
        f.oracle_id, fixed[0].oracle_id, fixed[1].oracle_id, fixed[2].oracle_id
    )
}

/// The setup lines and the expected fact of one form: cast from hand (`free` false) or with the
/// permission, holding `own` (a def name) or nothing.
fn form(f: &Face, c: usize, free: bool, own: Option<&str>, castable: bool) -> (String, String) {
    let mut setup = String::new();
    if let Some(own) = own {
        setup.push_str(&format!("card p{c} battlefield \"{own}\" as @own\n"));
    }
    let not = if castable { "" } else { "not-" };
    if free {
        setup.push_str(&format!("card p{c} battlefield \"Free Lens\" as @lens\n"));
        return (setup, format!("{not}castable-as @a free"));
    }
    if let Some(m) = expand::mana(&f.cost, 0).filter(|m| !m.is_empty()) {
        setup.push_str(&format!("mana p{c} {m}\n"));
    }
    (setup, format!("{not}castable @a"))
}

/// The six cases of one subject: hand and free, holding nothing, a wrong type and the right one.
fn cases_of(f: &Face, fixed: &[&Face; 3], at: usize) -> Vec<Case> {
    let ty = sacrificed(f).unwrap_or("Creature");
    let right = ["Plain Creature", "Plain Artifact", "Plain Land"]
        [TYPES.iter().position(|t| *t == ty).unwrap_or(0)];
    let wrong = if ty == "Land" {
        "Plain Creature"
    } else {
        "Plain Land"
    };
    let mut cases = Vec::new();
    for free in [false, true] {
        for (name, own) in [("none", None), ("wrong", Some(wrong)), ("one", Some(right))] {
            let (c, s) = expand::seats(at + cases.len());
            let (setup, fact) = form(f, c, free, own, name == "one");
            let origin = if free { "free" } else { "hand" };
            let b: Bindings = [
                (
                    "name",
                    super::case_name("sacrifice-cost", f, &format!("{origin}-{name}")),
                ),
                ("defs", defs(f, fixed)),
                ("setup", setup.trim_end().to_string()),
                ("c", c.to_string()),
                ("s", s.to_string()),
                ("fact", fact),
            ]
            .into();
            cases.push(Case::new("sacrifice-cost", &b, TPL));
        }
    }
    cases
}

pub fn expand(corpus: &Corpus) -> Expansion {
    let fixed = (
        corpus.first(plain_creature),
        corpus.first(plain_artifact),
        corpus.first(plain_land),
    );
    let (Some(cr), Some(ar), Some(la)) = fixed else {
        return Expansion::default();
    };
    if !corpus.supported(LENS) {
        return Expansion::default();
    }
    let picked = expand::pick(
        corpus.faces.iter().filter(|f| sacrificed(f).is_some()),
        |f| format!("{}/{}", sacrificed(f).unwrap_or(""), f.cost.len().min(3)),
        |f| corpus.supported(&f.oracle_id),
        expand::PER_CLASS,
        expand::CAP,
    );
    let mut cases = Vec::new();
    for f in &picked.faces {
        let at = cases.len();
        cases.extend(cases_of(f, &[cr, ar, la], at));
    }
    cases.truncate(expand::CAP);
    Expansion {
        cases,
        unsupported: picked.unsupported,
    }
}
