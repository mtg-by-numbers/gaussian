//! `gx-scenario::run::engine::program::words`: the scen-words card-table
//! words compiled for the engine (docs/hld/16-scenarios.md, "Card table"):
//! filters in words, cost parts ([`Leg`]), ability and trigger targets,
//! constant-pool filters, face subtypes and statics (layer-4 subtypes,
//! layer-7c pumps, layer-6 keyword grants).
//!
//! Subtype ids are numbered from 1 in the order the scenario's `def` lines
//! first name them, one table per scenario, as `gx-compile`'s `Subtypes`
//! numbers a program's (02 "Subtypes in faces and filters").

use super::super::mutant::{Mutation, StaticWord, Word};
use crate::dsl::{Activated, Def, FilterWords, LegWord, Scope, SubOp, TargetKind, Where};
use gx_prog::filter::{Atom, Clause, Filter, Subtypes, atom, cmp, patch, sig};
use gx_prog::spell::{Leg, Target, leg};
use gx_view::ce::part::{self, Op, Part, Rel, Static, layer, zone_bit};
use std::collections::BTreeMap;

const CREATURE: u16 = 1 << 3;
const BATTLE: u16 = 1 << 1;
const PLANESWALKER: u16 = 1 << 11;

/// Routine ids of `static` abilities: `STATIC_ROUTINES + row * 8 + i`,
/// above every triggered ability's.
pub(super) const STATIC_ROUTINES: u16 = 0x700;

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
}

fn push_atom(f: &mut Filter, kind: u8, c: u8, value: i16) {
    if let Some(a) = f.atoms.get_mut(usize::from(f.atoms_n)) {
        *a = Atom {
            kind,
            cmp: c,
            value,
            clauses: 1,
        };
        f.atoms_n += 1;
    }
}

/// A filter from card types (all required), `where` words and, for a
/// routine's set, a zone bit (02 "Filter form"; the zone is a signature
/// literal). `FilterPatchIgnored` drops the patch and
/// `FilterResidualIgnored` the atoms.
pub(super) fn filter(
    types: u16,
    wheres: &[&Where],
    zone: u8,
    ids: &mut Ids,
    m: Mutation,
) -> Filter {
    let mut f = Filter::ANY;
    let mut c = Clause::default();
    let lit = u128::from(types) << sig::TYPES | u128::from(zone) << sig::ZONE;
    c.mask = lit;
    c.want = lit;
    let mut clause = lit != 0;
    for w in wheres {
        clause |= matches!(
            w,
            Where::YouControl | Where::OpponentControls | Where::YouOwn
        );
        match w {
            Where::YouControl => c.patch = patch::CTRL_EQ,
            Where::OpponentControls => c.patch = patch::CTRL_NE,
            Where::YouOwn => c.patch = patch::OWNER_EQ,
            Where::PowerAtMost(n) => push_atom(&mut f, atom::POWER, cmp::LE, *n),
            Where::Another => push_atom(&mut f, atom::SOURCE, cmp::NE, 1),
            Where::Subtype(s) | Where::NotSubtype(s) => {
                let c = if matches!(w, Where::Subtype(_)) {
                    cmp::EQ
                } else {
                    cmp::NE
                };
                let id = i16::try_from(ids.id(s)).unwrap_or(i16::MAX);
                push_atom(&mut f, atom::SUBTYPE, c, id);
            }
        }
    }
    clause |= f.atoms_n > 0;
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
    f.with_reads()
}

/// A [`FilterWords`] as a filter, with `zone` as its signature literal.
fn words_filter(fw: &FilterWords, zone: u8, ids: &mut Ids, m: Mutation) -> Filter {
    let ws: Vec<&Where> = fw.wheres.iter().collect();
    filter(fw.types, &ws, zone, ids, m)
}

/// A target kind's spec before its `where` words, as the mutation reads it.
pub(super) fn target(k: TargetKind, m: Mutation) -> Target {
    let k = match k {
        TargetKind::Any | TargetKind::PlayerOrPlaneswalker if m.is(Word::AnyTargetPlayersOnly) => {
            TargetKind::Player
        }
        k => k,
    };
    let wide = if m.is(Word::TargetZonesWidened) {
        zone_bit::HAND | zone_bit::GRAVEYARD | zone_bit::EXILE
    } else {
        0
    };
    let bf = zone_bit::BATTLEFIELD | wide;
    let (zones, types, players) = match k {
        TargetKind::Player => (0, 0, true),
        TargetKind::Creature => (bf, CREATURE, false),
        TargetKind::Permanent => (bf, 0, false),
        TargetKind::Any => (bf, CREATURE | PLANESWALKER | BATTLE, true),
        TargetKind::PlayerOrPlaneswalker => (bf, PLANESWALKER, true),
        // A spell or ability on the stack (CR 115.1a).
        TargetKind::Spell => (zone_bit::STACK, 0, false),
    };
    Target {
        zones,
        types,
        players,
        filter: Filter::ANY,
    }
}

/// An ability's or a trigger's targets with their `where` words; under
/// `SourceNeverTarget` each object target also excludes the source.
pub(super) fn ability_targets(aim: &crate::dsl::Aim, ids: &mut Ids, m: Mutation) -> Vec<Target> {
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
            if m.is(Word::SourceNeverTarget) {
                ws.push(&Where::Another);
            }
            let mut t = target(k, m);
            if !ws.is_empty() {
                t.filter = filter(0, &ws, 0, ids, m);
            }
            t
        })
        .collect()
}

/// A routine's constant pool: its `adds` words, then each `filter` encoded
/// (`Filter::encode`), so the first filter of a pool with no `adds` is `#0`.
pub(super) fn pool(
    adds: Vec<u32>,
    filters: &[FilterWords],
    ids: &mut Ids,
    m: Mutation,
) -> Vec<u32> {
    let mut out = adds;
    for fw in filters {
        let f = words_filter(fw, zone_bit::BATTLEFIELD, ids, m);
        let at = out.len();
        out.resize(at + f.words(), 0);
        if let Some(tail) = out.get_mut(at..) {
            f.encode(tail);
        }
    }
    out
}

/// An activated ability's cost parts, as the mutation reads them.
pub(super) fn legs(a: &Activated, ids: &mut Ids, m: Mutation) -> Vec<Leg> {
    if m.is(Word::CostLegsDropped) {
        return Vec::new();
    }
    a.costs
        .iter()
        .filter(|l| !(m.is(Word::LifeFree) && matches!(l, LegWord::Life(_))))
        .map(|l| match l {
            LegWord::SacrificeThis => Leg {
                kind: leg::SACRIFICE_SELF,
                n: 1,
                filter: Filter::ANY,
            },
            LegWord::Sacrifice(n, fw) | LegWord::Discard(n, fw) => Leg {
                kind: if matches!(l, LegWord::Discard(..)) {
                    leg::DISCARD
                } else {
                    leg::SACRIFICE
                },
                n: *n,
                filter: words_filter(fw, 0, ids, m),
            },
            LegWord::Life(n) => Leg {
                kind: leg::LIFE,
                n: *n,
                filter: Filter::ANY,
            },
        })
        .collect()
}

/// A def's face subtypes, as the mutation reads them.
pub(super) fn face_subtypes(d: &Def, ids: &mut Ids, m: Mutation) -> Subtypes {
    let mut out: Subtypes = [0; gx_prog::filter::SUBTYPE_CELLS];
    if m.is(Word::FaceSubtypesDropped) {
        return out;
    }
    for (cell, s) in out.iter_mut().zip(&d.subtypes) {
        *cell = ids.id(s);
    }
    out
}

/// Whom a `static` word's part affects, as the mutation reads it.
fn scope_filter(s: Scope, m: Mutation) -> part::Filter {
    match s {
        Scope::This => part::Filter::SELF,
        Scope::Attached if m.is_static(StaticWord::AttachedBonusOnSource) => part::Filter::SELF,
        Scope::Attached => part::Filter::ATTACHED,
        _ => part::Filter {
            self_only: false,
            types_any: CREATURE,
            ctl: match s {
                _ if m.is_static(StaticWord::StaticHitsEveryone) => Rel::Any,
                Scope::YourCreatures | Scope::OthersYours => Rel::You,
                Scope::Opponents => Rel::Opponent,
                _ => Rel::Any,
            },
            other: matches!(s, Scope::OtherCreatures | Scope::OthersYours),
            attached: false,
        },
    }
}

/// A def's `static` words as statics of row `row`, with their parts by
/// routine: layer 4 for subtypes (none under `SubtypeEffectsDropped`),
/// 7c for `pump` and 6 for `grant` (none under `StaticPumpIgnored`).
pub(super) fn statics(
    d: &Def,
    row: usize,
    first: usize,
    ids: &mut Ids,
    m: Mutation,
) -> (Vec<Static>, Vec<(u16, Part)>) {
    let mut st = Vec::new();
    let mut parts = Vec::new();
    for (i, s) in d.statics.iter().enumerate() {
        let subtype = matches!(s.op, SubOp::Add | SubOp::Remove | SubOp::Set);
        if (subtype && m.is(Word::SubtypeEffectsDropped))
            || (!subtype && m.is_static(StaticWord::StaticPumpIgnored))
        {
            continue;
        }
        let routine = STATIC_ROUTINES + u16::try_from(row * 8 + first + i).unwrap_or(0xff);
        let (layer, op, arg, p, t) = match s.op {
            SubOp::Add => (layer::L4, Op::AddSubtypes, u64::from(ids.id(&s.name)), 0, 0),
            SubOp::Remove => (
                layer::L4,
                Op::RemoveSubtypes,
                u64::from(ids.id(&s.name)),
                0,
                0,
            ),
            SubOp::Set => (layer::L4, Op::SetSubtypes, u64::from(ids.id(&s.name)), 0, 0),
            SubOp::Pump(p, t) => (layer::L7C, Op::ModPt, 0, p, t),
            SubOp::Grant(k) => (layer::L6, Op::AddKeywords, k, 0, 0),
        };
        st.push(Static {
            routine,
            parts: 1,
            zones: 0,
        });
        parts.push((
            routine,
            Part {
                layer,
                op,
                arg,
                p,
                t,
                from_regs: false,
                cda: false,
                filter: scope_filter(s.scope, m),
            },
        ));
    }
    (st, parts)
}

/// A routine's text as the mutation reads it: under `OpponentsAreEveryone`
/// a `FOR_EACH_SEAT` over the opponents (`seats` 1) walks every seat (0).
pub(super) fn text(t: &str, m: Mutation) -> String {
    if !m.is(Word::OpponentsAreEveryone) {
        return t.to_string();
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
