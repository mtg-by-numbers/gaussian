//! `gx-oracle::vizier::obs`: the version-1 observation, a typed record the
//! engine binding fills and one writer that prints every required fact
//! ([docs/compliance.md](../../../../docs/compliance.md#observations)).
//!
//! Required facts are fields, so a binding cannot leave one out; optional
//! facts are `Option`s and are printed only when present (an absent fact is
//! never printed as a value). Unordered lists are sorted before printing.

use std::fmt::Write;

/// One object of the observation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Object {
    /// Without the `$`.
    pub alias: String,
    /// Optional identity display (e.g. a token's portable definition).
    pub definition: Option<String>,
    pub owner: usize,
    pub controller: Option<usize>,
    /// `battlefield`, `stack`, `exile`, `command`, or `P.library` and the like.
    pub zone: String,
    /// `permanent`, `spell`, `stack_ability`, `emblem` or `zone_card`.
    pub role: &'static str,
    /// Optional face group `(face, face_down, orientation)` printed together.
    pub face_group: Option<(&'static str, bool, &'static str)>,
    pub can_be_commander: Option<bool>,
    pub unlimited_copies: Option<bool>,
    pub tapped: bool,
    pub phased_out: bool,
    pub damage: u32,
    /// The turn number since which its controller has controlled it; -1 when
    /// it has no controller or the engine keeps only "since before this turn".
    pub controlled_since: i64,
    pub counters: Vec<(String, u32)>,
    /// The object's current name (CR 201.2), omitted when it has none (CR 708.2).
    pub name: Option<String>,
    /// Colours (words), supertypes, card types and subtypes (strings), when
    /// the object has characteristics.
    pub chars: Option<[Vec<String>; 4]>,
    pub power: Option<i64>,
    pub toughness: Option<i64>,
    pub loyalty: Option<i64>,
    pub defense: Option<i64>,
}

/// One mana-unit entry in a player's mana pool.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ManaUnit {
    /// `white`, `blue`, `black`, `red`, `green` or `colorless`.
    pub kind: &'static str,
    pub amount: u32,
    pub snow: bool,
    pub restrictions: Vec<String>,
    pub riders: Vec<String>,
    /// `step`, `phase`, `turn` or `never`.
    pub expires: &'static str,
    /// Without the `$`, when known.
    pub source: Option<String>,
}

/// One player.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Player {
    pub life: i64,
    /// `playing`, `lost` or `conceded`.
    pub participation: &'static str,
    pub lands_played: u32,
    pub cards_drawn: u32,
    pub spells_cast: u32,
    pub attacks_declared: u32,
    pub counters: Vec<(String, u32)>,
    pub mana: Vec<ManaUnit>,
    /// Library top last (bottom to top), then hand and graveyard, by alias.
    pub library: Vec<String>,
    pub hand: Vec<String>,
    pub graveyard: Vec<String>,
    pub library_epoch: u32,
}

/// The whole observation of a legal run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Obs {
    pub labels: Vec<String>,
    pub players: Vec<Player>,
    pub battlefield: Vec<String>,
    /// Bottom to top.
    pub stack: Vec<String>,
    pub exile: Vec<String>,
    pub command: Vec<String>,
    pub objects: Vec<Object>,
    pub turn_number: u32,
    pub active: Option<usize>,
    pub phase: &'static str,
    pub step: &'static str,
    pub upcoming: Vec<usize>,
    pub priority: Option<usize>,
    pub priority_started_with: Option<usize>,
    pub passed: Vec<usize>,
    pub available: bool,
    pub combat: bool,
    pub attacking: Vec<usize>,
    pub defending: Vec<usize>,
    pub stage: Option<&'static str>,
    /// `(reason, per-player result)` once the match ended.
    pub ended: Option<(&'static str, Vec<&'static str>)>,
    /// One result word per fixture action: `committed`, `suspended`, `cancelled`, `rejected` or `faulted`.
    pub actions: Vec<&'static str>,
}

/// A JSON string literal.
pub fn quote(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => {
                let _ = write!(o, "\\u{:04x}", c as u32);
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn list(items: impl IntoIterator<Item = String>) -> String {
    let v: Vec<String> = items.into_iter().collect();
    format!("[{}]", v.join(", "))
}

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}

impl Obs {
    fn label(&self, p: usize) -> String {
        self.labels.get(p).cloned().unwrap_or_else(|| "?".into())
    }
    fn labels_of(&self, ps: &[usize]) -> String {
        list(ps.iter().map(|&p| self.label(p)))
    }
    fn aliases(v: &[String], ordered: bool) -> String {
        let v: Vec<String> = v.iter().map(|a| format!("${a}")).collect();
        list(if ordered { v } else { sorted(v) })
    }

    /// The fact stream, starting `observation = 1;` and `legal;`.
    pub fn render(&self) -> String {
        let mut o = String::from("observation = 1;\nlegal;\n");
        let mut f = |path: &str, v: String| {
            let _ = writeln!(o, "{path} = {v};");
        };
        let all: Vec<usize> = (0..self.labels.len()).collect();
        f("topology.players", self.labels_of(&all));
        f("topology.turn_order", self.labels_of(&all));
        f("topology.teams", "[]".into());
        for (i, p) in self.players.iter().enumerate() {
            self.player(i, p, &mut f);
        }
        let empty = Vec::new();
        for (z, v, order) in [
            ("battlefield", &self.battlefield, "unordered"),
            ("stack", &empty, "bottom_to_top"),
            ("exile", &self.exile, "unordered"),
            ("command", &self.command, "unordered"),
            ("ante", &empty, "unordered"),
        ] {
            f(&format!("{z}.order"), order.into());
            f(&format!("{z}.visibility"), "public".into());
            if z != "stack" {
                f(&format!("{z}.objects"), Self::aliases(v, false));
            }
            f(&format!("{z}.identity_epoch"), "0".into());
        }
        for ob in &self.objects {
            self.object(ob, &mut f);
        }
        f("turn.number", self.turn_number.to_string());
        if let Some(a) = self.active {
            f("turn.active_player", self.label(a));
        }
        f("turn.phase", self.phase.into());
        f("turn.step", self.step.into());
        f("turn.cleanup_iteration", "0".into());
        f("turn.upcoming_players", self.labels_of(&self.upcoming));
        if let Some(h) = self.priority {
            f("priority.holder", self.label(h));
        }
        if let Some(s) = self.priority_started_with {
            f("priority.started_with", self.label(s));
        }
        f("priority.passed", self.labels_of(&self.passed));
        f("priority.available", self.available.to_string());
        f("stack.objects", Self::aliases(&self.stack, true));
        f("stack.pending_triggers", "[]".into());
        f("combat.present", self.combat.to_string());
        f("combat.attacking_players", self.labels_of(&self.attacking));
        f("combat.defending_players", self.labels_of(&self.defending));
        if let Some(s) = self.stage {
            f("combat.stage", s.into());
        }
        f("result.ended", self.ended.is_some().to_string());
        if let Some((reason, per)) = &self.ended {
            f("result.reason", (*reason).into());
            for (i, r) in per.iter().enumerate() {
                f(&format!("result.{}", self.label(i)), (*r).into());
            }
        }
        for (i, r) in self.actions.iter().enumerate() {
            f(&format!("action[{i}].result"), (*r).into());
        }
        o
    }

    fn player(&self, i: usize, p: &Player, f: &mut impl FnMut(&str, String)) {
        let l = self.label(i);
        f(&format!("{l}.life"), p.life.to_string());
        f(&format!("{l}.participation"), p.participation.into());
        f(&format!("{l}.decision_authority"), l.clone());
        f(&format!("{l}.outside_game"), "[]".into());
        f(&format!("{l}.lands_played"), p.lands_played.to_string());
        f(&format!("{l}.cards_drawn"), p.cards_drawn.to_string());
        f(&format!("{l}.spells_cast"), p.spells_cast.to_string());
        f(
            &format!("{l}.attacks_declared"),
            p.attacks_declared.to_string(),
        );
        for (k, n) in &p.counters {
            f(&format!("{l}.counter[{}]", quote(k)), n.to_string());
        }
        for (j, m) in p.mana.iter().enumerate() {
            let pfx = format!("{l}.mana[{j}]");
            f(&format!("{pfx}.kind"), m.kind.into());
            f(&format!("{pfx}.amount"), m.amount.to_string());
            f(&format!("{pfx}.snow"), m.snow.to_string());
            f(
                &format!("{pfx}.restrictions"),
                list(sorted(m.restrictions.iter().map(|s| quote(s)).collect())),
            );
            f(
                &format!("{pfx}.riders"),
                list(sorted(m.riders.iter().map(|s| quote(s)).collect())),
            );
            f(&format!("{pfx}.expires"), m.expires.into());
            if let Some(src) = &m.source {
                f(&format!("{pfx}.source"), format!("${src}"));
            }
        }
        for (z, v, order, vis, epoch) in [
            (
                "library",
                &p.library,
                "bottom_to_top",
                "hidden",
                p.library_epoch,
            ),
            ("hand", &p.hand, "unordered", "owner_only", 0),
            ("graveyard", &p.graveyard, "unordered", "public", 0),
        ] {
            f(&format!("{l}.{z}.order"), order.into());
            f(&format!("{l}.{z}.visibility"), vis.into());
            f(
                &format!("{l}.{z}.objects"),
                Self::aliases(v, z == "library"),
            );
            f(&format!("{l}.{z}.identity_epoch"), epoch.to_string());
        }
    }

    fn object(&self, ob: &Object, f: &mut impl FnMut(&str, String)) {
        let r = format!("${}", ob.alias);
        if let Some(def) = &ob.definition {
            f(&format!("{r}.definition"), quote(def));
        }
        f(&format!("{r}.owner"), self.label(ob.owner));
        if let Some(c) = ob.controller {
            f(&format!("{r}.controller"), self.label(c));
        }
        f(&format!("{r}.zone"), ob.zone.clone());
        f(&format!("{r}.role"), ob.role.into());
        if let Some((face, down, orient)) = ob.face_group {
            f(&format!("{r}.face"), quote(face));
            f(&format!("{r}.face_down"), down.to_string());
            f(&format!("{r}.orientation"), quote(orient));
        }
        if let Some(v) = ob.can_be_commander {
            f(&format!("{r}.can_be_commander"), v.to_string());
        }
        if let Some(v) = ob.unlimited_copies {
            f(&format!("{r}.unlimited_copies"), v.to_string());
        }
        f(&format!("{r}.tapped"), ob.tapped.to_string());
        f(&format!("{r}.phased_out"), ob.phased_out.to_string());
        f(
            &format!("{r}.controlled_since"),
            ob.controlled_since.to_string(),
        );
        f(&format!("{r}.damage"), ob.damage.to_string());
        for (k, n) in &ob.counters {
            f(&format!("{r}.counter[{}]", quote(k)), n.to_string());
        }
        f(&format!("{r}.components"), "[]".into());
        if let Some(name) = &ob.name {
            f(&format!("{r}.name"), quote(name));
        }
        if let Some([colours, sup, types, sub]) = &ob.chars {
            f(&format!("{r}.colors"), list(sorted(colours.clone())));
            for (k, v) in [
                ("supertypes", sup),
                ("card_types", types),
                ("subtypes", sub),
            ] {
                f(
                    &format!("{r}.{k}"),
                    list(sorted(v.iter().map(|s| quote(s)).collect())),
                );
            }
        }
        for (k, v) in [
            ("power", ob.power),
            ("toughness", ob.toughness),
            ("loyalty", ob.loyalty),
            ("defense", ob.defense),
        ] {
            if let Some(v) = v {
                f(&format!("{r}.{k}"), v.to_string());
            }
        }
    }
}
