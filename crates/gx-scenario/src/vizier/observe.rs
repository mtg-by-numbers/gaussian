//! `gx-scenario::vizier::observe`: the game read at the end of a case as
//! the version-1 observation ([docs/compliance.md](../../../../docs/compliance.md#observations)).
//! Each fact gaussian cannot state yet refuses the case under its kind.

use super::alias::token_aliases;
use super::ending::match_end_reason;
use super::units::mana_units;
use super::{Driver, STEPS};
use crate::dsl::Zone;
use crate::run::engine::{GameRead, ObjectRead, SeatRead};
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::obs::{Object, Obs, Player};

/// Card type names in 02-signature bit order (CR 205.2a).
pub(super) const TYPES: [&str; 15] = [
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
        let mut obs = Obs {
            labels: self.case.labels.clone(),
            ..Obs::default()
        };
        let loose = self.eng.loose_meld_cards();
        let gen_alias = token_aliases(&r.zones, &self.primary, &self.named_handles(), &loose);
        for (z, seat, objs) in &r.zones {
            let mut names = Vec::new();
            for o in objs {
                let named = o.handles.iter().find_map(|h| self.primary.get(h));
                let alias = match named.or_else(|| gen_alias.get(&o.slot)) {
                    Some(alias) => alias.clone(),
                    // `token_aliases` names every one of these.
                    None if o.token() || (*z == Zone::Stack && o.stack_ability) => {
                        return Err(Refusal::fault("missing generated alias"));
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

    fn players(&self, r: &GameRead, obs: &mut Obs) -> Result<(), Refusal> {
        let n = self.case.labels.len();
        for (i, s) in r.seats.iter().enumerate().take(n) {
            let mana = mana_units(
                &s.pool_cells,
                &self.sticky_mana[i],
                &self.made[i],
                &self.eng.mana_made(i),
            )?;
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
            p.library_epoch = s.library_shuffles;
            for (k, v) in [
                ("energy", s.energy),
                ("experience", s.experience),
                ("ticket", s.tickets),
                ("poison", s.poison),
                ("rad", s.rad),
            ] {
                if v > 0 {
                    p.counters.push((k.into(), u32::from(v)));
                }
            }
        }
        if r.decision.is_none() {
            let seats = &r.seats[..n.min(r.seats.len())];
            let conceded = &self.conceded[..n.min(self.conceded.len())];
            let reason = match_end_reason(seats, conceded);
            let draw = seats.iter().all(|s| !s.won);
            let per = seats
                .iter()
                .map(|s| {
                    if draw {
                        "draw"
                    } else if s.won {
                        "win"
                    } else {
                        "loss"
                    }
                })
                .collect();
            obs.ended = Some((reason, per));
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
        let active = usize::from(r.active);
        let left = r.decision.is_some() && r.seats.get(active).is_some_and(|s| s.left);
        obs.turn_number = r.turn;
        obs.active = (!left).then_some(active);
        obs.phase = phase;
        obs.step = step;
        // The queued extra turns, next first (CR 500.7). While any is queued the
        // fixture's own normal turns follow them, the list the case declared
        // (CR 500.1); with none queued the list is empty.
        obs.upcoming = r.extra_turns.iter().map(|&s| usize::from(s)).collect();
        if !obs.upcoming.is_empty() && r.turn == self.case.turn_number {
            let c = &self.case;
            let k = super::turns::extra_turns(c.labels.len(), c.active, &c.upcoming).len();
            obs.upcoming.extend_from_slice(&c.upcoming[k..]);
        }
        if let Some((p, "priority")) = r.decision {
            let holder = usize::from(p);
            obs.priority = Some(holder);
            obs.available = true;
            obs.passed = passed_seats(&r.seats, n, holder, usize::from(r.priority_passes));
            obs.priority_started_with = Some(obs.passed.first().copied().unwrap_or(holder));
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

/// CR 306.5c, 310.4c: on the battlefield a planeswalker's loyalty or a
/// battle's defense is its counter count; elsewhere it is printed.
fn loyalty_or_defense(
    o: &ObjectRead,
    z: Zone,
    face_up: bool,
    (bit, counter, printed): (u16, &str, Option<i16>),
) -> Option<i64> {
    if !(face_up && o.types & bit != 0) {
        return None;
    }
    if z == Zone::Battlefield {
        let n = o
            .counters
            .iter()
            .find(|(k, _)| k == counter)
            .map_or(0, |(_, v)| i64::from(*v));
        Some(n)
    } else {
        printed.map(i64::from)
    }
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
        Zone::Stack if o.stack_ability => ("stack_ability", Some(usize::from(o.controller))),
        Zone::Stack => ("spell", Some(usize::from(o.controller))),
        // CR 114.1: an emblem has a controller; a card there has none.
        Zone::Command if alias.starts_with("created_emblem_") => {
            ("emblem", Some(usize::from(o.controller)))
        }
        _ => ("zone_card", None),
    };
    let face_up = !o.face_down();
    // CR 708.2, 708.2a: a face-down spell or permanent has its derived
    // characteristics (a 2/2 colourless creature with no name, supertypes, or
    // subtypes, plus continuous effects). Off the stack and battlefield a
    // face-down card has no characteristics (CR 406.3a, 406.4).
    let has_chars = face_up
        || (matches!(z, Zone::Battlefield | Zone::Stack)
            && o.status & gx_state::zone::status::PILE_DOWN == 0);
    let creature = has_chars && o.types & (1 << 3) != 0;
    let name = face_up.then(|| o.name.clone()).flatten();
    let definition = o
        .token()
        .then(|| name.as_ref().map(|n| format!("portable:token:{n}")))
        .flatten();
    let face_group = (!o.stack_ability).then_some((
        if o.back_face { "back" } else { "front" },
        !face_up,
        if o.flipped() { "flipped" } else { "normal" },
    ));
    Object {
        alias: alias.into(),
        definition,
        owner: usize::from(o.owner),
        controller,
        zone,
        role,
        face_group,
        can_be_commander: o.can_be_commander,
        unlimited_copies: o.unlimited_copies,
        tapped: o.tapped(),
        phased_out: o.phased_out(),
        damage: o.damage,
        controlled_since: match (z, o.sick()) {
            (Zone::Battlefield, true) => i64::from(turn),
            (Zone::Battlefield, false) => 0,
            _ => -1,
        },
        counters: o
            .counters
            .iter()
            .map(|(k, v)| (counter_name(k), *v))
            .collect(),
        name,
        chars: has_chars.then(|| {
            [
                bits(u32::from(o.colours), &COLOURS),
                bits(u32::from(o.supertypes), &SUPERTYPES),
                bits(u32::from(o.types), &TYPES),
                object_subtypes(o),
            ]
        }),
        power: creature.then_some(i64::from(o.power)),
        toughness: creature.then_some(i64::from(o.toughness)),
        loyalty: loyalty_or_defense(o, z, face_up, (1 << 11, "loyalty", o.printed_loyalty)),
        defense: loyalty_or_defense(o, z, face_up, (1 << 1, "defense", o.printed_defense)),
    }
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
/// to every creature subtype while
/// preserving non-creature subtypes.
fn object_subtypes(o: &ObjectRead) -> Vec<String> {
    if !o.all_creature_types {
        return o.subtypes.clone();
    }
    let mut out = o.subtypes.clone();
    out.extend(super::creature_types());
    out.sort();
    out.dedup();
    out
}

/// A counter's observed name: a keyword counter (CR 122.1b) is spelled with
/// spaces (`double strike`), not the scenario word's hyphens.
/// The engine's word for the suite's counter kind `k`: a keyword counter's words are joined by a
/// hyphen (CR 122.1b).
pub(super) fn counter_word(k: &str) -> String {
    let joined = k.to_lowercase().replace(' ', "-");
    if gx_view::chars::kw::NAMES.contains(&joined.replace('-', "_").as_str()) {
        joined
    } else {
        k.to_lowercase()
    }
}

fn counter_name(k: &str) -> String {
    if gx_view::chars::kw::NAMES.contains(&k.replace('-', "_").as_str()) {
        k.replace('-', " ")
    } else {
        k.to_string()
    }
}

fn passed_seats(seats: &[SeatRead], n: usize, holder: usize, passes: usize) -> Vec<usize> {
    let live: Vec<_> = (0..n)
        .filter(|&s| !seats.get(s).is_some_and(|st| st.left))
        .collect();
    let Some(pos) = (passes > 0)
        .then(|| live.iter().position(|&s| s == holder))
        .flatten()
    else {
        return Vec::new();
    };
    let k = passes.min(live.len().saturating_sub(1));
    (0..k)
        .map(|i| live[(pos + live.len() - k + i) % live.len()])
        .collect()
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
    fn face_down_chars_follow_derived_view_on_battlefield_and_omit_in_exile() {
        let sc = dsl::parse(
            "scenario face-down-chars\ncites 708.2\nsource cr-rule 708.2\nseats 2\n\
             def \"Test Drake\" creature 3/4 cost {2}{U} subtype Drake\n\
             [setup]\n\
             card p1 battlefield \"Test Drake\" as @up\n\
             card p1 battlefield \"Test Drake\" as @down face-down\n\
             card p1 exile \"Test Drake\" as @exiled face-down\n\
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

        let up = object(
            "up",
            find(Zone::Battlefield, "up"),
            Zone::Battlefield,
            None,
            &labels,
            read.turn,
        );
        assert_eq!(
            up.chars,
            Some([
                vec!["blue".into()],
                vec![],
                vec!["Creature".into()],
                vec!["Drake".into()],
            ])
        );

        let down = object(
            "down",
            find(Zone::Battlefield, "down"),
            Zone::Battlefield,
            None,
            &labels,
            read.turn,
        );
        assert_eq!(down.name, None);
        assert_eq!(
            down.chars,
            Some([vec![], vec![], vec!["Creature".into()], vec![]])
        );
        assert_eq!(down.power, Some(2));
        assert_eq!(down.toughness, Some(2));

        let exiled = object(
            "exiled",
            find(Zone::Exile, "exiled"),
            Zone::Exile,
            None,
            &labels,
            read.turn,
        );
        assert_eq!(exiled.name, None);
        assert_eq!(exiled.chars, None);
        assert_eq!(exiled.power, None);
        assert_eq!(exiled.toughness, None);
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
        let expected_creature_types: usize = crate::vizier::creature_types().len();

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

    #[test]
    fn keyword_counters_are_spelled_with_spaces() {
        assert_eq!(counter_name("double-strike"), "double strike");
        assert_eq!(counter_name("first-strike"), "first strike");
        assert_eq!(counter_name("flying"), "flying");
        assert_eq!(counter_name("-1/-1"), "-1/-1");
        assert_eq!(counter_name("+1/+1"), "+1/+1");
        assert_eq!(counter_word("double strike"), "double-strike");
        assert_eq!(counter_word("first strike"), "first-strike");
        assert_eq!(counter_word("flying"), "flying");
        assert_eq!(counter_word("+1/+1"), "+1/+1");
    }
}
