//! `gx-scenario::run::engine::program::words`: the scen-words card-table
//! words compiled for the engine (docs/hld/16-scenarios.md, "Card table"):
//! filters in words, cost parts ([`Leg`]), ability and trigger targets,
//! and constant-pool filters. Face subtypes and statics are
//! `program::statics`.
//!
//! Subtype ids are numbered from 1 in the order the scenario's `def` lines
//! first name them, one table per scenario, as `gx-compile`'s `Subtypes`
//! numbers a program's (02 "Subtypes in faces and filters").

use super::super::mutant::Mutation;
use crate::dsl::{Activated, Def, FilterWords, LegWord, TargetKind, Where};
use crate::run::engine::mutant::cr2_status::M as Cr2StatusM;
use crate::run::engine::mutant::words::M as WordsM;
use gx_prog::filter::{Atom, Clause, Filter, MAX_WORDS, atom, cmp, defender, patch, sig};
use gx_prog::spell::{Leg, Target, leg};
use gx_prog::spell_legs;
use gx_view::ce::part::zone_bit;
use std::collections::BTreeMap;
mod read;

pub(super) const CREATURE: u16 = 1 << 3;
const BATTLE: u16 = 1 << 1;
const PLANESWALKER: u16 = 1 << 11;

/// The scenario's subtype ids, by name.
#[derive(Default)]
pub(super) struct Ids(BTreeMap<String, u16>);

impl Ids {
    /// The id of `name`, if it has one.
    pub(super) fn get(&self, name: &str) -> Option<u16> {
        self.0.get(name).copied()
    }

    /// The id of `name`, numbering a new one.
    pub(super) fn id(&mut self, name: &str) -> u16 {
        let next = u16::try_from(self.0.len() + 1).unwrap_or(u16::MAX);
        *self.0.entry(name.to_string()).or_insert(next)
    }

    /// The name of subtype `id`, if numbered.
    pub(super) fn name_of(&self, id: u16) -> Option<&str> {
        self.0
            .iter()
            .find_map(|(k, &v)| (v == id).then_some(k.as_str()))
    }

    /// One past the highest subtype id numbered, ids from 1 (a choice over
    /// creature types walks `1..end`, CR 205.3m).
    pub(super) fn end(&self) -> u16 {
        u16::try_from(self.0.len() + 1).unwrap_or(u16::MAX)
    }

    /// Whether subtype `id` is a creature subtype (CR 205.3m).
    pub(super) fn is_creature_subtype(&self, id: u16) -> bool {
        const NON_CREATURE: &[&str] = &[
            "Plains",
            "Island",
            "Swamp",
            "Mountain",
            "Forest",
            "Cave",
            "Desert",
            "Gate",
            "Lair",
            "Locus",
            "Mine",
            "Power-Plant",
            "Sphere",
            "Tower",
            "Town",
            "Urza's",
            "Attraction",
            "Blood",
            "Bobblehead",
            "Clue",
            "Contraption",
            "Equipment",
            "Food",
            "Fortification",
            "Gold",
            "Incubator",
            "Junk",
            "Lander",
            "Map",
            "Mutagen",
            "Powerstone",
            "Treasure",
            "Vehicle",
            "Vibranium",
            "Aura",
            "Background",
            "Cartouche",
            "Case",
            "Class",
            "Curse",
            "Role",
            "Room",
            "Rune",
            "Saga",
            "Shard",
            "Shrine",
            "Adventure",
            "Arcane",
            "Lesson",
            "Omen",
            "Trap",
            "Siege",
        ];
        id != 0 && self.name_of(id).is_some_and(|n| !NON_CREATURE.contains(&n))
    }
}

/// One residual atom more, refused past `MAX_ATOMS` (REVIEW-328 F5).
fn push_atom(f: &mut Filter, kind: u8, c: u8, value: i16) -> Result<(), String> {
    let Some(a) = f.atoms.get_mut(usize::from(f.atoms_n)) else {
        return Err(format!(
            "a filter holds at most {} where atoms",
            f.atoms.len()
        ));
    };
    *a = Atom {
        kind,
        cmp: c,
        value,
        clauses: 1,
    };
    f.atoms_n += 1;
    Ok(())
}

/// A filter from card types (all required), `where` words and, for a
/// routine's set, a zone bit (02 "Filter form"; the zone is a signature
/// literal). `FilterPatchIgnored` drops the patch and
/// `FilterResidualIgnored` the atoms. More atoms than `MAX_ATOMS`, or a
/// second context patch word in the clause, is refused (REVIEW-328 F5).
pub(super) fn filter(
    types: u16,
    wheres: &[&Where],
    zone: u8,
    ids: &mut Ids,
    m: Mutation,
) -> Result<Filter, String> {
    filter_in((types, 0, 0), wheres, zone, None, ids, m)
}

/// The signature's tapped status literal: `tapped` wants the bit set,
/// `untapped` wants it clear (CR 110.5).
fn tapped(w: &Where, c: &mut Clause) {
    let bit = 1u128 << (sig::STATUS + gx_prog::filter::status::TAPPED);
    c.mask |= bit;
    if matches!(w, Where::Tapped) {
        c.want |= bit;
    }
}

/// The wrong engines that drop one `where` word's atom or status literal
/// (CR 611.3a): a scope that reads nothing and so passes every object.
fn where_dropped(w: &Where, m: Mutation) -> bool {
    matches!(
        (w, m),
        (
            Where::PowerAtMost(_) | Where::PowerAtLeast(_),
            Mutation::Cr2Status(Cr2StatusM::PowerScopeIgnored)
        ) | (
            Where::Tapped | Where::Untapped,
            Mutation::Cr2Status(Cr2StatusM::TappedScopeIgnored)
        ) | (
            Where::Commander,
            Mutation::CommanderAtomMatchesAnyCreature
                | Mutation::Cr2Status(Cr2StatusM::CommanderScopeIgnored)
        )
    )
}

/// Applies one `where` word to the clause `c` or filter `f`'s residual atoms.
fn apply_where(
    w: &Where,
    f: &mut Filter,
    c: &mut Clause,
    ids: &mut Ids,
    m: Mutation,
) -> Result<(), String> {
    if where_dropped(w, m) {
        return Ok(());
    }
    match w {
        Where::YouControl | Where::OpponentControls | Where::YouOwn => {
            if c.patch != patch::NONE {
                return Err(
                    "one clause holds one of you-control, opponent-controls and you-own".into(),
                );
            }
            c.patch = match w {
                Where::YouControl => patch::CTRL_EQ,
                Where::OpponentControls => patch::CTRL_NE,
                _ => patch::OWNER_EQ,
            };
        }
        // CR 510.2: `filter-hurt-by-source` is `HasKeyword(MAX)`.
        Where::HasKeyword(u64::MAX) => push_atom(f, atom::DEALT_TO_CONTROLLER, cmp::EQ, 1)?,
        Where::HasKeyword(kw) if m != Mutation::FilterKeywordIgnored => {
            let bits = u128::from(*kw) << sig::KEYWORDS;
            c.mask |= bits;
            c.want |= bits;
        }
        Where::HasKeyword(_) => {}
        Where::PowerAtMost(n) => push_atom(f, atom::POWER, cmp::LE, *n)?,
        Where::PowerAtLeast(n) => push_atom(f, atom::POWER, cmp::GE, *n)?,
        // CR 110.5, 611.3a: the signature's tapped status bit.
        Where::Tapped | Where::Untapped => tapped(w, c),
        Where::Another => push_atom(f, atom::SOURCE, cmp::NE, 1)?,
        Where::Attached | Where::NotAttached => {
            let kind = if m == Mutation::AttachedFilterIgnored {
                atom::SOURCE
            } else {
                atom::ATTACHED
            };
            let op = if matches!(w, Where::Attached) {
                cmp::EQ
            } else {
                cmp::NE
            };
            push_atom(f, kind, op, 1)?;
        }
        Where::Subtype(s) | Where::NotSubtype(s) => {
            let op = if matches!(w, Where::Subtype(_)) {
                cmp::EQ
            } else {
                cmp::NE
            };
            let id = i16::try_from(ids.id(s)).unwrap_or(i16::MAX);
            push_atom(f, atom::SUBTYPE, op, id)?;
        }
        // CR 508.1b: the seat the creature attacks, which the tester reads
        // from the combat table (`AttackingAnywhere` matches any attacker).
        Where::AttackingYou if m == Mutation::AttackingAnywhere => {
            push_atom(f, atom::ATTACKING_SEAT, cmp::NE, i16::from(defender::NONE))?;
        }
        Where::AttackingYou => {
            push_atom(f, atom::ATTACKING_SEAT, cmp::EQ, i16::from(defender::YOU))?;
        }
        // CR 506.4, 611.3a: the signature's attacking status bit
        // (`AttackingScopeIgnored` drops the literal: every object passes).
        Where::Attacking if m == Mutation::Cr2Status(Cr2StatusM::AttackingScopeIgnored) => {}
        Where::Attacking => {
            let bit = 1u128 << (sig::STATUS + gx_prog::filter::status::ATTACKING);
            c.mask |= bit;
            c.want |= bit;
        }
        Where::PowerAtMostX | Where::ManaValueIsX => x_where(w, f, m)?,
        Where::PowerRead(..) | Where::AnotherTarget(_) | Where::AttackedYou => read::word(w, f, m)?,
        // CR 903.3: the object's commander marker, read from the slot.
        Where::Commander => push_atom(f, atom::COMMANDER, cmp::EQ, 1)?,
        Where::ProtectorControls => protector_where(f, c, m)?,
        // CR 506.2: the controller is the source attacker's defending player
        // (the mutant reads "an opponent" instead).
        Where::DefendingControls
            if m == Mutation::M1pCombat(
                crate::run::engine::mutant::m1p_combat::M::DefendingIsAnyOpponent,
            ) =>
        {
            c.patch = patch::CTRL_NE;
        }
        Where::DefendingControls => push_atom(f, atom::DEFENDING_PLAYER, cmp::EQ, 1)?,
        // CR 400.7: the source's card in any zone (`SourceCardComparesIncarnation`: whole ref).
        Where::NotSourceCard if m == Mutation::SourceCardComparesIncarnation => {
            push_atom(f, atom::SOURCE, cmp::NE, 1)?;
        }
        Where::NotSourceCard => push_atom(f, atom::SOURCE_CARD, cmp::NE, 1)?,
        Where::SourceCard => push_atom(f, atom::SOURCE_CARD, cmp::EQ, 1)?,
        // CR 607.2: the source's chosen type or colour (`ChosenAtomIgnoresMark`: all match).
        Where::ChosenType if m == Mutation::ChosenAtomIgnoresMark => {}
        Where::ChosenType => push_atom(f, atom::CHOSEN_TYPE, cmp::EQ, 1)?,
        Where::ChosenColour if m == Mutation::ChosenAtomIgnoresMark => {}
        Where::ChosenColour => push_atom(f, atom::CHOSEN_COLOUR, cmp::EQ, 1)?,
    }
    Ok(())
}

/// CR 310.9e: the candidate's controller is the player who protects the
/// ability's source, which the tester reads from the source slot's `PROTECTOR`
/// designation. `ProtectorAtomReadsController` reads the ability's own
/// controller instead, as a plain `CTRL_EQ` patch.
fn protector_where(f: &mut Filter, c: &mut Clause, m: Mutation) -> Result<(), String> {
    if m == Mutation::Pb12(crate::run::engine::mutant::pb12::M::ProtectorAtomReadsController) {
        c.patch = patch::CTRL_EQ;
        return Ok(());
    }
    push_atom(f, atom::PROTECTOR, cmp::EQ, 1)
}

/// "Power X or less" or "mana value X" (CR 107.3a): the announced X, read
/// through the filter context (`XReadAsZero` compares against 0 instead).
fn x_where(w: &Where, f: &mut Filter, m: Mutation) -> Result<(), String> {
    let (kind, op) = if matches!(w, Where::PowerAtMostX) {
        (atom::POWER, cmp::LE)
    } else {
        (atom::MANA_VALUE, cmp::EQ)
    };
    let x = if m == Mutation::Words(WordsM::XReadAsZero) {
        0
    } else {
        cmp::X
    };
    push_atom(f, kind, op | x, 0)
}

/// [`filter`] with the signature's tapped status as a literal too
/// (`tapped` and `untapped` words, CR 110.5).
fn filter_in(
    sig: (u16, u8, u8),
    wheres: &[&Where],
    zone: u8,
    tapped: Option<bool>,
    ids: &mut Ids,
    m: Mutation,
) -> Result<Filter, String> {
    let mut f = Filter::ANY;
    let mut c = Clause::default();
    let (types, supertypes, colours) = sig;
    let mut lit = u128::from(types) << sig::TYPES
        | u128::from(supertypes) << sig::SUPER
        | u128::from(colours) << sig::COLOURS
        | u128::from(zone) << sig::ZONE;
    let tap = 1u128 << (sig::STATUS + gx_prog::filter::status::TAPPED);
    let mut mask = lit;
    if let Some(t) = tapped {
        mask |= tap;
        lit |= if t { tap } else { 0 };
    }
    c.mask = mask;
    c.want = lit;
    for w in wheres {
        apply_where(w, &mut f, &mut c, ids, m)?;
    }
    let clause = c.mask != 0 || c.patch != patch::NONE || f.atoms_n > 0;
    if m == Mutation::FilterPatchIgnored {
        c.patch = patch::NONE;
    }
    if m == Mutation::FilterResidualIgnored {
        f.atoms_n = 0;
    }
    if clause {
        f.n = 1;
        f.clauses[0] = c;
    }
    Ok(f.with_reads())
}

/// A [`FilterWords`] as a filter, with `zone` as its signature literal.
pub(super) fn words_filter(
    fw: &FilterWords,
    zone: u8,
    ids: &mut Ids,
    m: Mutation,
) -> Result<Filter, String> {
    if fw.event_group {
        return Ok(Filter::EVENT_GROUP);
    }
    let (types, supertypes, ws, tapped): (u16, u8, Vec<&Where>, Option<bool>) =
        if m == Mutation::SearchFilterIgnored {
            (0, 0, Vec::new(), None)
        } else {
            (
                fw.types,
                fw.supertypes,
                fw.wheres.iter().collect(),
                fw.tapped,
            )
        };
    // A zone word of the filter overrides the routine's zone (CR 109.2a).
    let z = match fw.zone {
        0 if m == Mutation::UnzonedFilterAnyZone => 0,
        w if w != 0 && m != Mutation::FilterZoneWordIgnored => w,
        _ => zone,
    };
    filter_in((types, supertypes, fw.colour), &ws, z, tapped, ids, m)
}

/// A target kind's spec before its `where` words, as the mutation reads it.
pub(super) fn target(k: TargetKind, m: Mutation) -> Target {
    let k = match k {
        TargetKind::Any | TargetKind::PlayerOrPlaneswalker
            if m == Mutation::AnyTargetPlayersOnly =>
        {
            TargetKind::Player
        }
        k => k,
    };
    let wide = if m == Mutation::TargetZonesWidened {
        zone_bit::HAND | zone_bit::GRAVEYARD | zone_bit::EXILE
    } else {
        0
    };
    let bf = zone_bit::BATTLEFIELD | wide;
    let (zones, types, players) = match k {
        TargetKind::Player => (0, 0, true),
        // CR 102.2, 115.1c: the seat flag rides in the unused bit of `types`.
        TargetKind::Opponent => (0, Target::OPPONENTS, true),
        TargetKind::Creature => (bf, CREATURE, false),
        TargetKind::Permanent => (bf, 0, false),
        TargetKind::Any => (bf, CREATURE | PLANESWALKER | BATTLE, true),
        TargetKind::PlayerOrPlaneswalker => (bf, PLANESWALKER, true),
        // A spell or ability on the stack (CR 115.1a).
        TargetKind::Spell => (zone_bit::STACK, 0, false),
        // A card in its owner's graveyard: `where` words name its owner, type
        // and the rest (CR 400.1, 404.1).
        TargetKind::GraveyardCard => (zone_bit::GRAVEYARD, 0, false),
    };
    Target {
        zones,
        types,
        players,
        filter: Filter::ANY,
        gift_only: false,
        kicked_only: false,
    }
}

/// Under `SpellCopyNotASpell`, `target spell` requires `status::CARD`, so a
/// copy of a spell on the stack (no card, CR 112.1a) is never offered.
pub(super) fn spell_target_card_only(t: &mut Target, k: TargetKind, m: Mutation) {
    if m == Mutation::SpellCopyNotASpell && k == TargetKind::Spell {
        let bit = 1u128 << (sig::STATUS + gx_prog::filter::status::CARD);
        if t.filter.n == 0 {
            t.filter.n = 1;
            t.filter.clauses[0] = Clause::default();
        }
        t.filter.clauses[0].mask |= bit;
        t.filter.clauses[0].want |= bit;
        t.filter = t.filter.with_reads();
    }
}

/// An ability's or a trigger's targets with their `where` words; under
/// `SourceNeverTarget` each object target also excludes the source.
pub(super) fn ability_targets(
    aim: &crate::dsl::Aim,
    ids: &mut Ids,
    m: Mutation,
) -> Result<Vec<Target>, String> {
    aim.targets
        .iter()
        .enumerate()
        .map(|(i, &k)| {
            let mut ws: Vec<&Where> = aim
                .wheres
                .iter()
                .filter(|(at, _)| usize::from(*at) == i)
                .map(|(_, w)| w)
                .collect();
            if m == Mutation::SourceNeverTarget {
                ws.push(&Where::Another);
            }
            let mut t = target(k, m);
            if !ws.is_empty() {
                t.filter = filter(0, &ws, 0, ids, m)?;
            }
            spell_target_card_only(&mut t, k, m);
            Ok(t)
        })
        .collect()
}

/// A routine's constant pool: its `adds` words, then each `filter` encoded
/// (`Filter::encode`) in a slot of `MAX_WORDS` words, zero-padded, so the
/// first filter of a pool with no `adds` is `#0`, the next `#MAX_WORDS` (63), and no
/// mutation that shortens one filter moves a later one (REVIEW-328 F12).
pub(super) fn pool(
    adds: Vec<u32>,
    filters: &[FilterWords],
    ids: &mut Ids,
    m: Mutation,
) -> Result<Vec<u32>, String> {
    let mut out = adds;
    for fw in filters {
        let f = words_filter(fw, zone_bit::BATTLEFIELD, ids, m)?;
        let at = out.len();
        out.resize(at + MAX_WORDS, 0);
        if let Some(tail) = out.get_mut(at..) {
            f.encode(tail);
        }
    }
    Ok(out)
}

/// A leg of `n` objects the filter picks, as the engine reads it (CR 701.21a,
/// 701.9a, 602.2b, 702.122a).
fn object_leg(
    kind: u8,
    n: u16,
    fw: &FilterWords,
    ids: &mut Ids,
    m: Mutation,
) -> Result<Leg, String> {
    Ok(Leg {
        kind,
        n,
        filter: words_filter(fw, 0, ids, m)?,
    })
}

/// A counter cost leg (CR 118.3, 602.2b, 122.6): `n` is the amount in bits 0
/// to 7 and the counter kind in bits 8 to 15.
fn counter_leg(kind: u8, id: u8, n: u8) -> Leg {
    Leg {
        kind,
        n: u16::from(n) | u16::from(id) << 8,
        filter: Filter::ANY,
    }
}

/// A cost leg that moves the ability's own source to its owner's hand
/// (`hand`) or to exile (CR 118.3, 602.2b, 400.3, 406.2): one object, no
/// filter, no `Choose` decision. No other object can stand in for it.
fn self_move_leg(hand: bool, m: Mutation) -> Leg {
    // The `MoveSelfCostStaysPut` wrong engine leaves the source where it is.
    if m == Mutation::MoveSelfCostStaysPut {
        return Leg {
            kind: leg::REQUIRES_CONTROL,
            n: 0,
            filter: Filter::ANY,
        };
    }
    Leg {
        kind: if hand {
            spell_legs::MOVE_SELF
        } else {
            spell_legs::MOVE_SELF_EXILE
        },
        n: 1,
        filter: Filter::ANY,
    }
}

/// A cost leg that returns permanents to hand (`hand`) or exiles them; the
/// destination-swapped wrong engine reads the other kind (CR 400.3, 406.2).
fn move_leg(
    hand: bool,
    n: u16,
    fw: &FilterWords,
    ids: &mut Ids,
    m: Mutation,
) -> Result<Leg, String> {
    let kind = if hand != (m == Mutation::MoveCostDestinationSwapped) {
        leg::MOVE
    } else {
        leg::MOVE_EXILE
    };
    object_leg(kind, n, fw, ids, m)
}

/// Whether the wrong engine `m` drops the leg of cost word `l`: a life
/// payment, a loyalty cost or restriction, "once each turn", or an "activate
/// only if you control ..." restriction, each named by its own mutation.
fn dropped(l: &LegWord, m: Mutation) -> bool {
    match l {
        LegWord::Life(_) | LegWord::LifeIdentity => {
            matches!(m, Mutation::LifeFree | Mutation::LifePaymentSkipped)
        }
        LegWord::LoyaltyAdd(_) | LegWord::LoyaltyRemove(_) => matches!(
            m,
            Mutation::LoyaltyCostDropped
                | Mutation::LoyaltyRestrictionsDropped
                | Mutation::OncePerTurnDropped
        ),
        LegWord::OncePerTurn => m == Mutation::OncePerTurnDropped,
        LegWord::RequiresControl(..) => m == Mutation::RestrictionDropped,
        // CR 601.2h: the chosen leg no longer counts toward the hand check.
        LegWord::Discard(..) => m == Mutation::DiscardLegsSeparate,
        _ => false,
    }
}

/// An activated ability's cost parts, as the mutation reads them.
pub(super) fn legs(a: &Activated, ids: &mut Ids, m: Mutation) -> Result<Vec<Leg>, String> {
    if m == Mutation::CostLegsDropped {
        return Ok(Vec::new());
    }
    let mut out: Vec<Leg> = a
        .costs
        .iter()
        .filter(|l| !dropped(l, m))
        .map(|l| match l {
            LegWord::SacrificeThis => Ok(Leg {
                kind: leg::SACRIFICE_SELF,
                n: 1,
                filter: Filter::ANY,
            }),
            LegWord::Sacrifice(n, fw) => object_leg(leg::SACRIFICE, *n, fw, ids, m),
            LegWord::Discard(n, fw) => object_leg(leg::DISCARD, *n, fw, ids, m),
            LegWord::DiscardRandom(n) => Ok(random_leg(*n, m)),
            LegWord::SacrificeAnotherAsX(fw) => {
                object_leg(leg::SACRIFICE_OTHER_POWER, 1, fw, ids, m)
            }
            LegWord::SacrificeAsX(k, fw) => object_leg(m.recording_leg(*k), 1, fw, ids, m),
            LegWord::Tap(n, fw) => object_leg(leg::TAP_UNTAPPED, *n, fw, ids, m),
            LegWord::TapPower(n, fw) => object_leg(leg::TAP_POWER, *n, fw, ids, m),
            LegWord::MoveToHand(n, fw) | LegWord::MoveToExile(n, fw) => {
                move_leg(matches!(l, LegWord::MoveToHand(..)), *n, fw, ids, m)
            }
            LegWord::UntapThis => Ok(super::cr2_costs::untap_leg(m)),
            LegWord::ExileFromGraveyard(n, fw) => super::cr2_costs::yard_leg(*n, fw, ids, m),
            LegWord::MoveThisToHand | LegWord::MoveThisToExile => {
                Ok(self_move_leg(matches!(l, LegWord::MoveThisToHand), m))
            }
            // CR 118.3, 602.2b, 122.6: the counters ride in `n` (amount in
            // bits 0 to 7, kind in bits 8 to 15), as the leg reads them.
            LegWord::AddCountersSelf(id, n) => Ok(counter_leg(leg::ADD_COUNTERS_SELF, *id, *n)),
            LegWord::RemoveCountersSelf(id, n) if m == Mutation::RemoveCounterFree => {
                Ok(counter_leg(leg::ADD_COUNTERS_SELF, *id, *n))
            }
            LegWord::RemoveCountersSelf(id, n) => {
                Ok(counter_leg(leg::REMOVE_COUNTERS_SELF, *id, *n))
            }
            LegWord::Life(0) if m == Mutation::ZeroLifePaymentRefused => Ok(Leg {
                kind: leg::LIFE,
                n: u16::MAX,
                filter: Filter::ANY,
            }),
            LegWord::Life(n) => Ok(Leg {
                kind: leg::LIFE,
                n: *n,
                filter: Filter::ANY,
            }),
            LegWord::LifeIdentity if m == Mutation::IdentityLifeIsFixed => Ok(Leg {
                kind: leg::LIFE,
                n: 1,
                filter: Filter::ANY,
            }),
            LegWord::LifeIdentity => Ok(Leg {
                kind: leg::LIFE_IDENTITY,
                n: 0,
                filter: Filter::ANY,
            }),
            LegWord::LoyaltyAdd(n) => Ok(Leg {
                kind: leg::LOYALTY_ADD,
                n: *n,
                filter: Filter::ANY,
            }),
            LegWord::LoyaltyRemove(_) if m == Mutation::LoyaltyNegativeFree => Ok(Leg {
                kind: leg::LOYALTY_ADD,
                n: 0,
                filter: Filter::ANY,
            }),
            LegWord::LoyaltyRemove(n) => Ok(Leg {
                kind: leg::LOYALTY_REMOVE,
                n: *n,
                filter: Filter::ANY,
            }),
            LegWord::OncePerTurn => Ok(Leg {
                kind: leg::ONCE_PER_TURN,
                n: 1,
                filter: Filter::ANY,
            }),
            LegWord::RequiresControl(n, fw) => super::cr2_costs::requires(false, *n, fw, ids, m),
            LegWord::RequiresSameName(n, fw) => super::cr2_costs::requires(true, *n, fw, ids, m),
            LegWord::ReduceEach(per, fw) => super::cr2_costs::reduce_each(*per, fw, ids, m),
        })
        .collect::<Result<Vec<_>, String>>()?;
    if a.instant {
        out.push(Leg {
            kind: leg::INSTANT_ONLY,
            n: 0,
            filter: Filter::ANY,
        });
    }
    Ok(out)
}

/// A routine's text as the mutation reads it: under `OpponentsAreEveryone`
/// a `FOR_EACH_SEAT` over the opponents (`seats` 1) walks every seat (0);
/// under `AttachedFilterIgnored` a `GET` of `prop::ATTACHED` (`#10`) loads
/// `ctx.self` instead.
pub(super) fn text(t: &str, m: Mutation) -> String {
    if let Some(s) = m.ext_text(t) {
        return s;
    }
    if let Some(s) = m.life_text(t) {
        return s;
    }
    if let Some(s) = m.regenerate_text(t) {
        return s;
    }
    if m == Mutation::AttachedFilterIgnored {
        let needle = format!(", ctx.self, #{}", gx_prog::filter::prop::ATTACHED);
        return t
            .split(';')
            .map(|s| {
                let trimmed = s.trim_start();
                if let Some(rest) = trimmed.strip_prefix("GET ")
                    && let Some(dst) = rest.trim_end().strip_suffix(&needle)
                {
                    format!("LOAD {dst}, ctx.self")
                } else {
                    s.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join(";");
    }
    if m != Mutation::OpponentsAreEveryone {
        return m.cr61_text(t);
    }
    t.split(';')
        .map(|s| {
            if s.trim_start().starts_with("FOR_EACH_SEAT") {
                s.replacen(", #1,", ", #0,", 1)
            } else {
                s.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(";")
}

/// Target `i`'s spec with its `where` words compiled into its filter (02
/// "Filter form"): one clause with the controller or owner patch, the
/// power, subtype and source atoms residual (`program::words::filter`).
pub(super) fn filtered(
    d: &Def,
    i: usize,
    ids: &mut Ids,
    mutation: Mutation,
) -> Result<Target, String> {
    let k = d.targets.get(i).ok_or("no such target")?;
    let mut t = target(*k, mutation);
    let ws: Vec<&Where> = d
        .wheres
        .iter()
        .filter(|(at, _)| usize::from(*at) == i)
        .map(|(_, w)| w)
        .collect();
    if !ws.is_empty() {
        t.filter = filter(0, &ws, 0, ids, mutation)?;
    }
    if d.cr2_costs.gift_only.contains(&(i as u8)) {
        t.gift_only = true;
    }
    spell_target_card_only(&mut t, *k, mutation);
    Ok(t)
}

/// `cost discard-random N` (CR 701.9b), a chosen discard under
/// `RandomDiscardChosen` (the player picks: 701.9b broken).
fn random_leg(n: u16, m: Mutation) -> Leg {
    let kind = if m == Mutation::RandomDiscardChosen {
        leg::DISCARD
    } else {
        leg::DISCARD_RANDOM
    };
    Leg {
        kind,
        n,
        filter: Filter::ANY,
    }
}
