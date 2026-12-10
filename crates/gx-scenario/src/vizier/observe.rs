//! `gx-scenario::vizier::observe`: the game read at the end of a case as
//! the version-1 observation ([docs/compliance.md](../../../../docs/compliance.md#observations)).
//! Each fact gaussian cannot state yet refuses the case under its kind.

use super::{Driver, STEPS};
use crate::dsl::Zone;
use crate::run::engine::{GameRead, ObjectRead};
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::obs::{ManaUnit, Object, Obs, Player};
use gx_state::event::mana;

/// Card type names in 02-signature bit order (CR 205.2a).
const TYPES: [&str; 15] = [
    "Artifact",
    "Battle",
    "Conspiracy",
    "Creature",
    "Dungeon",
    "Enchantment",
    "Instant",
    "Kindred",
    "Land",
    "Phenomenon",
    "Plane",
    "Planeswalker",
    "Scheme",
    "Sorcery",
    "Vanguard",
];
/// Supertype names in signature bit order (CR 205.4a).
const SUPERTYPES: [&str; 5] = ["Basic", "Legendary", "Ongoing", "Snow", "World"];
/// Colour words in signature bit order (CR 105.1).
const COLOURS: [&str; 5] = ["white", "blue", "black", "red", "green"];
/// Mana unit kinds in `gx_state::event::mana` pip order (CR 106.1).
const MANA_KINDS: [&str; mana::TYPES] = ["white", "blue", "black", "red", "green", "colorless"];

fn bits(mask: u32, names: &[&str]) -> Vec<String> {
    names
        .iter()
        .enumerate()
        .filter(|(i, _)| mask & (1 << i) != 0)
        .map(|(_, n)| (*n).to_string())
        .collect()
}

impl Driver<'_> {
    pub(super) fn observe(&mut self) -> Result<String, Refusal> {
        let r = self.read()?;
        let n = self.case.labels.len();
        if r.pending_triggers > 0 {
            return Err(Refusal::unsupported(
                "fact:pending_triggers",
                "triggers waiting for the stack",
            ));
        }
        if r.shuffles > 0 {
            return Err(Refusal::unsupported(
                "fact:identity_epoch",
                "a library was shuffled",
            ));
        }
        let mut obs = Obs {
            labels: self.case.labels.clone(),
            ..Obs::default()
        };
        let alias_of = self.aliases();
        let mut tokens = 0;
        for (z, seat, objs) in &r.zones {
            let mut names = Vec::new();
            for o in objs {
                if o.phased_out() {
                    return Err(Refusal::unsupported(
                        "fact:phased_out",
                        "a phased-out permanent",
                    ));
                }
                let alias = match o.handles.first().and_then(|h| alias_of.get(h)) {
                    Some(a) => a.clone(),
                    None if o.token() => {
                        tokens += 1;
                        format!("created_token_{tokens}")
                    }
                    None => {
                        return Err(Refusal::unsupported(
                            "fact:unnamed-object",
                            format!("{z:?}"),
                        ));
                    }
                };
                obs.objects
                    .push(object(&alias, o, *z, *seat, &self.case.labels, r.turn));
                names.push(alias);
            }
            match (z, seat) {
                (Zone::Library, Some(_)) | (Zone::Stack, _) => names.reverse(),
                _ => {}
            }
            let p = seat.map(usize::from);
            match (z, p) {
                (Zone::Library, Some(s)) => slot(&mut obs, s, n).library = names,
                (Zone::Hand, Some(s)) => slot(&mut obs, s, n).hand = names,
                (Zone::Graveyard, Some(s)) => slot(&mut obs, s, n).graveyard = names,
                (Zone::Battlefield, _) => obs.battlefield = names,
                (Zone::Stack, _) => obs.stack = names,
                (Zone::Exile, _) => obs.exile = names,
                _ => obs.command = names,
            }
        }
        self.players(&r, &mut obs)?;
        self.turn(&r, &mut obs)?;
        Ok(obs.render())
    }

    /// Handle to alias.
    fn aliases(&self) -> std::collections::BTreeMap<String, String> {
        self.handles
            .iter()
            .map(|(a, h)| (h.clone(), a.clone()))
            .collect()
    }

    fn players(&self, r: &GameRead, obs: &mut Obs) -> Result<(), Refusal> {
        let n = self.case.labels.len();
        for (i, s) in r.seats.iter().enumerate().take(n) {
            let mana = mana_units(&s.pool_cells)?;
            let p = slot(obs, i, n);
            p.life = i64::from(s.life);
            p.participation = match (s.left, self.conceded[i]) {
                (false, _) => "playing",
                (true, true) => "conceded",
                (true, false) => "lost",
            };
            p.lands_played = u32::from(s.lands);
            p.cards_drawn = u32::from(s.draws);
            p.spells_cast = u32::from(s.casts);
            p.attacks_declared = self.attacks[i];
            p.mana = mana;
            for (k, v) in [("energy", s.energy), ("poison", s.poison), ("rad", s.rad)] {
                if v > 0 {
                    p.counters.push((k.into(), u32::from(v)));
                }
            }
        }
        if r.decision.is_none() {
            // The match is over: the seats still in won, the rest lost.
            if !r.seats.iter().any(|s| s.left && s.drew_empty) {
                return Err(Refusal::unsupported(
                    "fact:result.reason",
                    "a match ended another way",
                ));
            }
            let per = r
                .seats
                .iter()
                .take(n)
                .map(|s| if s.left { "loss" } else { "win" })
                .collect();
            obs.ended = Some(("empty_library", per));
        }
        Ok(())
    }

    fn turn(&self, r: &GameRead, obs: &mut Obs) -> Result<(), Refusal> {
        let n = self.case.labels.len();
        let (_, phase, step) = STEPS
            .iter()
            .map(|s| (s.2, s.0, s.1))
            .find(|s| s.0 == r.step)
            .ok_or_else(|| Refusal::fault(format!("step {}", r.step)))?;
        obs.turn_number = r.turn;
        obs.active = Some(usize::from(r.active));
        obs.phase = phase;
        obs.step = step;
        obs.upcoming = (1..=n).map(|k| (usize::from(r.active) + k) % n).collect();
        if let Some((p, k)) = r.decision {
            obs.priority = (k == "priority").then_some(usize::from(p));
            obs.available = k == "priority";
        }
        let attacking = r
            .zones
            .iter()
            .flat_map(|z| &z.2)
            .any(|o| o.status & gx_state::zone::status::ATTACKING != 0);
        obs.combat = attacking;
        if attacking {
            obs.attacking = vec![usize::from(r.active)];
            obs.defending.clone_from(&self.defending);
        }
        obs.stage = combat_stage(phase, step, r.decision, self.blockers_declared);
        let last = if matches!(r.decision, Some((_, k)) if k != "priority") {
            "suspended"
        } else {
            "committed"
        };
        obs.actions = vec!["committed"; self.case.actions.len()];
        if let Some(a) = obs.actions.last_mut() {
            *a = last;
        }
        Ok(())
    }
}

fn slot(obs: &mut Obs, i: usize, n: usize) -> &mut Player {
    if obs.players.len() < n {
        obs.players.resize(n, Player::default());
    }
    &mut obs.players[i]
}

fn object(
    alias: &str,
    o: &ObjectRead,
    z: Zone,
    seat: Option<u8>,
    labels: &[String],
    turn: u32,
) -> Object {
    let label = |p: u8| labels.get(usize::from(p)).cloned().unwrap_or_default();
    let zone = match (z, seat) {
        (Zone::Library, Some(s)) => format!("{}.library", label(s)),
        (Zone::Hand, Some(s)) => format!("{}.hand", label(s)),
        (Zone::Graveyard, Some(s)) => format!("{}.graveyard", label(s)),
        (Zone::Battlefield, _) => "battlefield".into(),
        (Zone::Stack, _) => "stack".into(),
        (Zone::Exile, _) => "exile".into(),
        _ => "command".into(),
    };
    let (role, controller) = match z {
        Zone::Battlefield => ("permanent", Some(usize::from(o.controller))),
        Zone::Stack => ("spell", Some(usize::from(o.controller))),
        _ => ("zone_card", None),
    };
    let creature = o.types & (1 << 3) != 0;
    Object {
        alias: alias.into(),
        owner: usize::from(o.owner),
        controller,
        zone,
        role,
        tapped: o.tapped(),
        damage: o.damage,
        controlled_since: match (z, o.sick()) {
            (Zone::Battlefield, true) => i64::from(turn),
            (Zone::Battlefield, false) => 0,
            _ => -1,
        },
        counters: o.counters.clone(),
        name: (!o.face_down()).then(|| o.name.clone()).flatten(),
        chars: (!o.face_down()).then(|| {
            [
                bits(u32::from(o.colours), &COLOURS),
                bits(u32::from(o.supertypes), &SUPERTYPES),
                bits(u32::from(o.types), &TYPES),
                object_subtypes(o),
            ]
        }),
        power: creature.then_some(i64::from(o.power)),
        toughness: creature.then_some(i64::from(o.toughness)),
        loyalty: None,
        defense: None,
    }
}

/// Converts unrestricted mana pool cells into observation entries; refuses
/// restricted, non-generic, or rider mana whose protocol strings are not yet
/// modelled (`fact:mana`, CR 106.6).
fn mana_units(cells: &[u32; mana::CELLS]) -> Result<Vec<ManaUnit>, Refusal> {
    let mut out = Vec::new();
    for &c in cells {
        let amount = u32::from(mana::count(c));
        if amount == 0 {
            continue;
        }
        let key = mana::key_of(c);
        let ty = usize::from(mana::ty(key));
        let attr = mana::attr(key);
        if mana::class(key) != 0 || attr & mana::GENERIC == 0 || ty >= MANA_KINDS.len() {
            return Err(Refusal::unsupported(
                "fact:mana",
                "restricted or rider mana in a pool",
            ));
        }
        out.push(ManaUnit {
            kind: MANA_KINDS[ty],
            amount,
            snow: attr & mana::SNOW != 0,
            restrictions: Vec::new(),
            riders: Vec::new(),
            expires: "step",
            source: None,
        });
    }
    Ok(out)
}

/// The protocol `combat.stage` word for the current step and combat progress
/// (`None` outside the combat phase).
fn combat_stage(
    phase: &str,
    step: &str,
    decision: Option<(u8, &str)>,
    blockers_declared: bool,
) -> Option<&'static str> {
    if phase != "combat" {
        return None;
    }
    match step {
        "beginning_of_combat" => Some("beginning"),
        "declare_attackers" => match decision {
            Some((_, "attackers")) => Some("beginning"),
            _ => Some("attackers_declared"),
        },
        "declare_blockers" => match decision {
            Some((_, "blockers")) => Some("attackers_declared"),
            _ if blockers_declared => Some("blockers_declared"),
            _ => Some("attackers_declared"),
        },
        "combat_damage" => Some("damage"),
        "end_of_combat" => Some("complete"),
        _ => None,
    }
}

/// Subtypes of `o`, expanding `ch_flag::ALL_CREATURE_TYPES` (CR 205.3m, 702.73a)
/// to every creature subtype while preserving non-creature subtypes.
fn object_subtypes(o: &ObjectRead) -> Vec<String> {
    if !o.all_creature_types {
        return o.subtypes.clone();
    }
    let mut out = o.subtypes.clone();
    out.extend(gx_prog::subtype_kinds::names("creature").map(str::to_string));
    out.sort();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsl;
    use crate::run::{CoreEngine, Engine};
    use gx_state::zone::status;

    #[test]
    fn face_up_object_states_name_and_face_down_omits_it() {
        let labels = vec!["A".into(), "B".into()];
        let up = ObjectRead {
            owner: 0,
            controller: 0,
            name: Some("Sample Bear".into()),
            ..ObjectRead::default()
        };
        let ob_up = object("b", &up, Zone::Battlefield, None, &labels, 1);
        assert_eq!(ob_up.name.as_deref(), Some("Sample Bear"));

        let down = ObjectRead {
            status: status::FACE_DOWN,
            ..up
        };
        let ob_down = object("d", &down, Zone::Battlefield, None, &labels, 1);
        assert_eq!(ob_down.name, None);
    }

    #[test]
    fn engine_snapshot_omits_name_for_face_down_permanent() {
        let sc = dsl::parse(
            "scenario face-down-name\ncites 708.2\nsource cr-rule 708.2\nseats 2\n\
             def \"Test Cub\" creature 2/2\n\
             [setup]\n\
             card p1 battlefield \"Test Cub\" as @up\n\
             card p1 battlefield \"Test Cub\" as @down face-down\n\
             turn p1 main1\npriority p1\n",
        )
        .expect("scenario");
        let mut eng = CoreEngine::new();
        eng.setup(&sc).expect("setup");
        let read = eng.read().expect("game").expect("read");
        let bf = read
            .zones
            .iter()
            .find(|z| z.0 == Zone::Battlefield)
            .expect("battlefield");
        let up =
            bf.2.iter()
                .find(|o| o.handles.iter().any(|h| h == "up"))
                .expect("up");
        let down =
            bf.2.iter()
                .find(|o| o.handles.iter().any(|h| h == "down"))
                .expect("down");
        assert_eq!(up.name.as_deref(), Some("Test Cub"));
        assert!(down.face_down());
        assert_eq!(down.name, None);
        let labels = vec!["A".into(), "B".into()];
        let ob_down = object("down", down, Zone::Battlefield, None, &labels, read.turn);
        assert_eq!(ob_down.name, None);
    }

    #[test]
    fn changeling_expands_every_creature_type_in_all_zones_and_keeps_other_subtypes() {
        let sc = dsl::parse(
            "scenario changeling-subtypes\ncites 702.73a\nsource cr-rule 702.73a\nseats 2\n\
             def \"Test Shifter\" creature 2/2 subtype Shapeshifter keywords changeling\n\
             def \"Test Glade\" land creature 2/2 subtype Forest keywords changeling\n\
             def \"Test Cub\" creature 2/2 subtype Bear\n\
             [setup]\n\
             card p1 battlefield \"Test Shifter\" as @bf\n\
             card p1 hand \"Test Shifter\" as @hand\n\
             card p1 battlefield \"Test Glade\" as @glade\n\
             card p1 battlefield \"Test Cub\" as @cub\n\
             turn p1 main1\npriority p1\n",
        )
        .expect("scenario");
        let mut eng = CoreEngine::new();
        eng.setup(&sc).expect("setup");
        let read = eng.read().expect("game").expect("read");
        let find = |z: Zone, handle: &str| {
            read.zones
                .iter()
                .filter(|zr| zr.0 == z)
                .flat_map(|zr| &zr.2)
                .find(|o| o.handles.iter().any(|h| h == handle))
                .expect("object")
        };
        let labels = vec!["A".into(), "B".into()];
        let expected_creature_types: usize = gx_prog::subtype_kinds::names("creature").count();

        let bf_ob = object(
            "bf",
            find(Zone::Battlefield, "bf"),
            Zone::Battlefield,
            None,
            &labels,
            read.turn,
        );
        let bf_subs = &bf_ob.chars.as_ref().expect("chars")[3];
        assert_eq!(bf_subs.len(), expected_creature_types);
        assert!(bf_subs.iter().any(|s| s == "Advisor"));
        assert!(bf_subs.iter().any(|s| s == "Shapeshifter"));
        assert!(bf_subs.iter().any(|s| s == "Zombie"));
        assert_eq!(
            bf_subs
                .iter()
                .filter(|s| s.as_str() == "Shapeshifter")
                .count(),
            1,
            "Shapeshifter must not be duplicated"
        );

        let hand_ob = object(
            "hand",
            find(Zone::Hand, "hand"),
            Zone::Hand,
            Some(0),
            &labels,
            read.turn,
        );
        let hand_subs = &hand_ob.chars.as_ref().expect("chars")[3];
        assert_eq!(hand_subs.len(), expected_creature_types);

        let glade_ob = object(
            "glade",
            find(Zone::Battlefield, "glade"),
            Zone::Battlefield,
            None,
            &labels,
            read.turn,
        );
        let glade_subs = &glade_ob.chars.as_ref().expect("chars")[3];
        assert_eq!(glade_subs.len(), expected_creature_types + 1);
        assert!(glade_subs.iter().any(|s| s == "Forest"));
        assert!(glade_subs.iter().any(|s| s == "Elf"));

        let cub_ob = object(
            "cub",
            find(Zone::Battlefield, "cub"),
            Zone::Battlefield,
            None,
            &labels,
            read.turn,
        );
        assert_eq!(cub_ob.chars.as_ref().expect("chars")[3], vec!["Bear"]);
    }

    #[test]
    fn mana_units_renders_unrestricted_and_snow_and_refuses_restricted_or_rider() {
        let mut cells = [0u32; mana::CELLS];
        let u = |ty: u8, attr: u8, n: u16| u32::from(mana::key(0, ty, attr)) | (u32::from(n) << 16);
        cells[0] = u(0, mana::GENERIC, 2);
        cells[2] = u(5, mana::GENERIC | mana::SNOW, 1);
        let got = mana_units(&cells).expect("unrestricted");
        assert_eq!(
            got,
            vec![
                ManaUnit {
                    kind: "white",
                    amount: 2,
                    snow: false,
                    restrictions: Vec::new(),
                    riders: Vec::new(),
                    expires: "step",
                    source: None,
                },
                ManaUnit {
                    kind: "colorless",
                    amount: 1,
                    snow: true,
                    restrictions: Vec::new(),
                    riders: Vec::new(),
                    expires: "step",
                    source: None,
                },
            ]
        );

        let mut restricted = [0u32; mana::CELLS];
        restricted[0] = u32::from(mana::key(1, 3, mana::GENERIC)) | (1 << 16);
        assert_eq!(
            mana_units(&restricted)
                .expect_err("restricted")
                .diagnostic(),
            "unsupported fact:mana: restricted or rider mana in a pool\n"
        );

        let mut no_generic = [0u32; mana::CELLS];
        no_generic[0] = u32::from(mana::key(0, 4, 0)) | (1 << 16);
        assert!(mana_units(&no_generic).is_err());

        let mut rider = [0u32; mana::CELLS];
        rider[0] = u32::from(mana::key(128, 1, mana::GENERIC)) | (1 << 16);
        assert!(mana_units(&rider).is_err());
    }

    #[test]
    fn combat_stage_maps_every_step_and_omits_non_combat() {
        assert_eq!(combat_stage("precombat_main", "none", None, false), None);
        assert_eq!(
            combat_stage(
                "combat",
                "beginning_of_combat",
                Some((0, "priority")),
                false
            ),
            Some("beginning")
        );
        assert_eq!(
            combat_stage("combat", "declare_attackers", Some((0, "attackers")), false),
            Some("beginning")
        );
        assert_eq!(
            combat_stage("combat", "declare_attackers", Some((0, "priority")), false),
            Some("attackers_declared")
        );
        assert_eq!(
            combat_stage("combat", "declare_blockers", Some((1, "blockers")), false),
            Some("attackers_declared")
        );
        assert_eq!(
            combat_stage("combat", "declare_blockers", Some((0, "priority")), false),
            Some("attackers_declared")
        );
        assert_eq!(
            combat_stage("combat", "declare_blockers", Some((0, "priority")), true),
            Some("blockers_declared")
        );
        assert_eq!(
            combat_stage("combat", "combat_damage", Some((0, "priority")), true),
            Some("damage")
        );
        assert_eq!(
            combat_stage("combat", "end_of_combat", Some((0, "priority")), true),
            Some("complete")
        );
    }
}
