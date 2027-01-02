//! `gx-scenario::run::engine::oracle::printed`: matching a printed or granted
//! mana ability's compiled routines to a requested mana type
//! ([docs/compliance.md](../../../../../../docs/compliance.md#driving),
//! [16-scenarios.md](../../../../../../docs/hld/16-scenarios.md)).

use gx_prog::op::{Arg, Instr, Opcode};
use gx_prog::spell::Ability;
use gx_state::event::mana;

/// Whether mana ability `ab` produces at least one unit of mana type `want`
/// (0..6 for W U B R G C), resolving [`mana::CHOSEN`] against `chosen`
/// (CR 106.1, 106.5, 607.2).
pub(in crate::run::engine) fn ability_produces(
    ab: &Ability<'_>,
    chosen: Option<u8>,
    want: u8,
) -> bool {
    if !ab.mana {
        return false;
    }
    for &op in ab.effect.ops {
        if !op.is(Opcode::AddMana) {
            continue;
        }
        let Ok(ins) = Instr::decode(op) else {
            continue;
        };
        let word = match ins.args.get(1) {
            Some(Arg::Const(k)) => ab.effect.consts.get(*k as usize).copied(),
            Some(Arg::Imm(v)) => Some(u32::from(*v)),
            // Computed mana word (e.g. `AddManaCounted`): read the base type
            // word from the routine's constants (CR 106.4).
            Some(Arg::Reg(_)) => ab.effect.consts.iter().copied().find(|&w| {
                let k = mana::key_of(w);
                mana::count(w) == 0
                    && mana::attr(k) == mana::GENERIC
                    && usize::from(mana::ty(k)) < mana::TYPES
            }),
            _ => None,
        };
        let Some(w) = word else {
            continue;
        };
        let raw = mana::ty(mana::key_of(w));
        let resolved = if raw == mana::CHOSEN {
            chosen
        } else if usize::from(raw) < mana::TYPES {
            Some(raw)
        } else {
            None
        };
        if resolved == Some(want) {
            return true;
        }
    }
    false
}

/// Whether `ab` is the twin of a "could produce" mana ability for no type to
/// produce (`gx_prog::spell_legs::COULD_NONE`, CR 106.7).
fn is_none_twin(ab: &Ability<'_>) -> bool {
    ab.costs.iter().any(|l| {
        l.kind == gx_prog::spell_legs::COULD_PRODUCE && l.n & gx_prog::spell_legs::COULD_NONE != 0
    })
}

/// The single fixed mana type (0..6) an unbranched constant mana ability adds,
/// or `None` when it adds several types, a dynamic word, or none.
fn single_mana_ty(ab: &Ability<'_>) -> Option<u8> {
    if !ab.mana {
        return None;
    }
    let mut ty = None;
    for &op in ab.effect.ops {
        if !op.is(Opcode::AddMana) {
            continue;
        }
        let ins = Instr::decode(op).ok()?;
        let w = match ins.args.get(1) {
            Some(Arg::Const(k)) => *ab.effect.consts.get(*k as usize)?,
            Some(Arg::Imm(v)) => u32::from(*v),
            _ => return None,
        };
        let t = mana::ty(mana::key_of(w));
        if usize::from(t) >= mana::TYPES {
            return None;
        }
        if ty.is_some_and(|prev| prev != t) {
            return None;
        }
        ty = Some(t);
    }
    ty
}

/// Groups consecutive granted activated abilities from the same split
/// mana-choice grant (CR 113.10a, 605.1a) into one range per logical granted
/// ability. A split mana choice emits consecutive ability routines on its
/// granting card with matching activation cost/flags and strictly increasing
/// mana types in W U B R G C order.
pub(in crate::run::engine) fn granted_groups(
    granted: &[Ability<'_>],
) -> Vec<core::ops::Range<usize>> {
    let mut out: Vec<core::ops::Range<usize>> = Vec::new();
    for (i, ab) in granted.iter().enumerate() {
        let r = ab.effect.routine;
        let merge = out.last().is_some_and(|last| {
            let pab = &granted[last.end - 1];
            let pr = pab.effect.routine;
            r == pr.wrapping_add(1)
                && r / 8 == pr / 8
                && pab.mana
                && ab.mana
                && pab.tap == ab.tap
                && pab.cost == ab.cost
                && pab.costs.len() == ab.costs.len()
                && matches!(
                    (single_mana_ty(pab), single_mana_ty(ab)),
                    (Some(a), Some(b)) if a < b
                )
        });
        if merge {
            if let Some(last) = out.last_mut() {
                last.end = i + 1;
            }
        } else {
            out.push(i..i + 1);
        }
    }
    out
}

/// Picks the ability index in `group` matching optional `producing` mana type
/// `0..6`, or `group.start` when `producing` is `None` (CR 106.1, 605.1a).
fn pick_in_group(
    abilities: &[Ability<'_>],
    group: core::ops::Range<usize>,
    chosen: Option<u8>,
    producing: Option<u8>,
) -> Option<usize> {
    match producing {
        Some(want) => group
            .clone()
            .find(|&j| ability_produces(&abilities[j], chosen, want)),
        None => Some(group.start),
    }
}

/// The place among the granted activated abilities of the `offset`-th ability
/// granted to `slot`, triggers and keywords counted in the order they were
/// granted (CR 113.10a), and a granted ward before them all (CR 702.21a):
/// `Some(None)` when that one is not activated, `None` when only activated
/// abilities are granted or there is no such one.
fn granted_place(
    prog: &super::super::Prog,
    view: &gx_view::derive::View<'_>,
    (slot, card, face): (usize, u16, u8),
    offset: usize,
) -> Option<Option<usize>> {
    use gx_view::ce::part::Program;
    let (head, count) = gx_view::chars::grants_at(view.chars, slot);
    let has = gx_view::chars::keywords(&gx_view::chars::entry_at(view.chars, slot));
    let gained = has & !prog.face(card, face).keywords;
    let ward = gained & gx_view::chars::kw::WARD != 0;
    let mut lines: Vec<Option<usize>> = if ward { vec![None] } else { Vec::new() };
    let (mut activated, mut other) = (0, ward);
    for r in gx_view::chars::granted_routines(view.chars_spill, head, count) {
        if prog.ability_by_routine(r).is_some() {
            lines.push(Some(activated));
            activated += 1;
        } else {
            lines.push(None);
            other = true;
        }
    }
    other.then(|| lines.get(offset).copied()).flatten()
}

/// Resolves the `offset`-th logical granted activated ability on `slot`,
/// optionally filtered to a mana type `0..6` (CR 113.10a, 605.1a).
fn select_granted(
    prog: &super::super::Prog,
    view: &gx_view::derive::View<'_>,
    slot: usize,
    (card, face): (u16, u8),
    offset: usize,
    chosen: Option<u8>,
    producing: Option<u8>,
) -> Option<super::super::Printed> {
    use super::super::Printed;
    let own = usize::from(gx_view::act_sets::own_count(prog, card, face));
    let granted: Vec<gx_prog::spell::Ability<'_>> =
        gx_view::act_sets::granted_abilities(prog, view, slot).collect();
    let groups = granted_groups(&granted);
    let group = groups.get(offset)?.clone();
    Some(match pick_in_group(&granted, group, chosen, producing) {
        Some(j) => u8::try_from(own + j).map_or(Printed::Missing, Printed::Past),
        None => Printed::NoColour,
    })
}

/// The ability a printed line with none of its own names: the `n`-th the object was given, or the one it
/// was given ("as long as ..., it has \"...\"" on that line, CR 113.10a). An object with no activated ability
/// at all has none on that line, however it is counted (CR 602.1); else, and where another line is a
/// special action (`acts`, CR 116.2), what is meant is not known.
fn select_inert(
    prog: &super::super::Prog,
    view: &gx_view::derive::View<'_>,
    slot: usize,
    (face, acts): ((u16, u8), bool),
    n: usize,
    chosen: Option<u8>,
    producing: Option<u8>,
) -> super::super::Printed {
    use super::super::Printed;
    let own = gx_view::act_sets::own_count(prog, face.0, face.1);
    let nth = (own == 0).then_some(n).into_iter().chain([0]);
    let given: Vec<Ability<'_>> = gx_view::act_sets::granted_abilities(prog, view, slot).collect();
    let many = granted_groups(&given).len();
    for at in nth.filter(|&at| at > 0 || n == 0 || many == 1) {
        if let Some(hit) = select_granted(prog, view, slot, face, at, chosen, producing) {
            return hit;
        }
    }
    let any = gx_view::act_sets::ability_at(prog, view, Some(face), slot, 0).is_some();
    if own == 0 && many == 0 && !any && !acts {
        Printed::Absent
    } else {
        Printed::Other
    }
}

/// The ability `slot` has from the card `from`, the `n`-th (from 0) that card gives (CR 113.10a), or the
/// `n`-th of all it was given where it gave them to itself.
pub(in crate::run::engine) fn select_given_by(
    prog: &super::super::Prog,
    view: &gx_view::derive::View<'_>,
    (slot, face): (usize, Option<(u16, u8)>),
    (from, itself): (u16, bool),
    n: usize,
    chosen: Option<u8>,
    producing: Option<u8>,
) -> super::super::Printed {
    use super::super::Printed;
    let own = face.map_or(0, |(c, f)| gx_view::act_sets::own_count(prog, c, f));
    let given: Vec<Ability<'_>> = gx_view::act_sets::granted_abilities(prog, view, slot).collect();
    let by = |g: &core::ops::Range<usize>| {
        gx_bench::real::ability_split(given[g.start].effect.routine).is_some_and(|(c, _)| c == from)
    };
    let groups = granted_groups(&given);
    let group = groups.into_iter().filter(|g| itself || by(g)).nth(n);
    match group.map(|g| pick_in_group(&given, g, chosen, producing)) {
        Some(Some(j)) => u8::try_from(usize::from(own) + j).map_or(Printed::Missing, Printed::Past),
        Some(None) => Printed::NoColour,
        None => Printed::Absent,
    }
}

/// Resolves a printed-ability line on a compiled token row (a card id past the
/// fixture's cards, CR 111.1, 111.3): `n` counts the token's own activated
/// abilities (with split mana abilities of one line merged via
/// [`granted_groups`]) and then any granted abilities, honouring `producing`.
fn select_token(
    prog: &super::super::Prog,
    view: &gx_view::derive::View<'_>,
    slot: usize,
    (card, face): (u16, u8),
    n: usize,
    chosen: Option<u8>,
    producing: Option<u8>,
) -> super::super::Printed {
    use super::super::Printed;
    use gx_view::ce::part::Program;
    let own: Vec<Ability<'_>> = (0..gx_view::act_sets::MAX_ABILITIES)
        .map_while(|i| prog.ability(card, face, i))
        .collect();
    let statics = prog.statics(card, face).len();
    let triggers = (0..u8::MAX)
        .take_while(|&i| prog.trigger(card, face, i).is_some())
        .count();
    let non_act = statics + triggers;
    if n < non_act {
        return Printed::Other;
    }
    let n = n - non_act;
    let groups = granted_groups(&own);
    if let Some(group) = groups.get(n).cloned() {
        return match pick_in_group(&own, group, chosen, producing) {
            Some(j) => u8::try_from(j).map_or(Printed::Missing, Printed::Activated),
            None => Printed::NoColour,
        };
    }
    let offset = n - groups.len();
    if let Some(hit) = select_granted(prog, view, slot, (card, face), offset, chosen, producing) {
        return hit;
    }
    let Ok(idx) = u8::try_from(own.len() + offset) else {
        return Printed::Missing;
    };
    if let Some(ab) = gx_view::act_sets::ability_at(prog, view, Some((card, face)), slot, idx) {
        return match producing {
            Some(want) if !ability_produces(&ab, chosen, want) => Printed::NoColour,
            _ => Printed::Past(idx),
        };
    }
    match producing {
        Some(_) => Printed::NoColour,
        None if own.is_empty() => Printed::Missing,
        None => Printed::Past(idx),
    }
}

/// A printed line of a permanent that lost its printed abilities (CR 305.7,
/// 613.1f; `LOST_ALL`) names the `n`-th ability it has now: the ones its
/// layer 4 and layer 6 effects gave it, in order, split mana merged as in
/// [`granted_groups`]. `None` when the permanent keeps its printed abilities
/// or has no `n`-th one left (the printed index then stands, and the engine
/// refuses it).
fn select_current(
    prog: &super::super::Prog,
    view: &gx_view::derive::View<'_>,
    slot: usize,
    face: (u16, u8),
    n: usize,
    chosen: Option<u8>,
    producing: Option<u8>,
) -> Option<super::super::Printed> {
    use super::super::Printed;
    if gx_view::chars::flags_at(view.chars, slot) & gx_view::chars::ch_flag::LOST_ALL == 0 {
        return None;
    }
    let (idx, now): (Vec<u8>, Vec<Ability<'_>>) = (0..gx_view::act_sets::MAX_ABILITIES)
        .filter_map(|i| {
            gx_view::act_sets::ability_at(prog, view, Some(face), slot, i).map(|a| (i, a))
        })
        .unzip();
    let group = granted_groups(&now).get(n)?.clone();
    Some(match pick_in_group(&now, group, chosen, producing) {
        Some(j) => Printed::Past(*idx.get(j)?),
        None => Printed::NoColour,
    })
}

/// Resolves a printed-ability line and optional `producing` colour to an ability index.
pub(in crate::run::engine) fn select_printed(
    prog: &super::super::Prog,
    view: &gx_view::derive::View<'_>,
    slot: usize,
    (card, face): (u16, u8),
    n: usize,
    chosen: Option<u8>,
    producing: Option<u8>,
) -> super::super::Printed {
    use super::super::{Printed, Prog};
    use super::PrintedLine;
    use gx_view::ce::part::Program;
    let Prog::Real(book) = prog else {
        return Printed::Missing;
    };
    let Some(line) = book.printed_line(card, face, n) else {
        return if face == 0 && book.is_token_row(card) {
            select_token(prog, view, slot, (card, face), n, chosen, producing)
        } else {
            Printed::Missing
        };
    };
    if matches!(&line, PrintedLine::Line(_))
        && let Some(hit) = select_current(prog, view, slot, (card, face), n, chosen, producing)
    {
        return hit;
    }
    match (line, producing) {
        (PrintedLine::Line(r), _) if r.is_empty() => {
            let acts = book.has_special(card, face);
            select_inert(prog, view, slot, ((card, face), acts), n, chosen, producing)
        }
        // CR 106.7: no type named, on a line whose ability asks what could be
        // produced: the ability that adds none of them.
        (PrintedLine::Line(r), None) => {
            let at = r
                .clone()
                .rev()
                .find(|&i| {
                    u8::try_from(i)
                        .ok()
                        .and_then(|k| prog.ability(card, face, k))
                        .is_some_and(|ab| is_none_twin(&ab))
                })
                .unwrap_or(r.start);
            u8::try_from(at).map_or(Printed::Missing, Printed::Activated)
        }
        (PrintedLine::Line(r), Some(want)) => {
            let hit = r.into_iter().find(|&i| {
                u8::try_from(i)
                    .ok()
                    .and_then(|k| prog.ability(card, face, k))
                    .is_some_and(|ab| ability_produces(&ab, chosen, want))
            });
            match hit {
                Some(i) => u8::try_from(i).map_or(Printed::Missing, Printed::Activated),
                None => Printed::NoColour,
            }
        }
        (PrintedLine::Past { end, offset }, None) => {
            let offset = match granted_place(prog, view, (slot, card, face), offset) {
                Some(Some(at)) => at,
                Some(None) => return Printed::Other,
                None => offset,
            };
            let Ok(idx) = u8::try_from(end + offset) else {
                return Printed::Missing;
            };
            // Past the printed lines only an ability the object has now
            // (granted, a basic land's) is named; else none is (CR 113.1, 602.1).
            match gx_view::act_sets::ability_at(prog, view, Some((card, face)), slot, idx) {
                Some(_) => Printed::Past(idx),
                None => Printed::Absent,
            }
        }
        (PrintedLine::Past { offset, .. }, Some(want)) => {
            select_granted(prog, view, slot, (card, face), offset, chosen, Some(want))
                .unwrap_or(Printed::NoColour)
        }
    }
}

/// The abilities that are choice `choice` (from 0) of a printed mana ability
/// with several outputs, one ability each in printed order (`{W}{W}, {W}{U},
/// or {U}{U}`; CR 106.1, 605.1a). A hybrid symbol in the cost repeats the
/// outputs once for each colour that pays it (CR 107.4e), so there can be one for
/// each payment. Empty when line `n` is not such a line or has no such choice.
pub(in crate::run::engine) fn mana_choice(
    prog: &super::super::Prog,
    (card, face): (u16, u8),
    n: usize,
    choice: usize,
) -> Vec<u8> {
    use super::PrintedLine;
    use gx_view::ce::part::Program;
    let super::super::Prog::Real(book) = prog else {
        return Vec::new();
    };
    let Some(PrintedLine::Line(r)) = book.printed_line(card, face, n) else {
        return Vec::new();
    };
    let line: Vec<(u8, Ability<'_>)> = r
        .filter_map(|i| u8::try_from(i).ok())
        .filter_map(|k| Some((k, prog.ability(card, face, k)?)))
        .collect();
    if line.iter().any(|(_, ab)| !ab.mana || is_none_twin(ab)) {
        return Vec::new();
    }
    // The outputs of one payment: the first abilities with one cost.
    let outputs = line
        .iter()
        .take_while(|(_, ab)| ab.cost == line[0].1.cost)
        .count();
    if line.len() < 2 || choice >= outputs || !line.len().is_multiple_of(outputs) {
        return Vec::new();
    }
    line.iter()
        .skip(choice)
        .step_by(outputs)
        .map(|(k, _)| *k)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{ability_produces, granted_groups, pick_in_group};
    use gx_prog::op::{Arg, Instr, Opcode};
    use gx_prog::spell::{Ability, Spell};
    use gx_state::event::mana;

    fn add_mana_op(const_idx: u16) -> gx_prog::op::d02_ir_program_filters::Op {
        Instr {
            op: Opcode::AddMana,
            args: [
                Arg::Ctx(gx_prog::op::Ctx::Controller),
                Arg::Const(const_idx),
                Arg::None,
            ],
        }
        .encode()
        .expect("encode ADD_MANA")
    }

    fn mana_ability<'a>(
        routine: u16,
        ops: &'a [gx_prog::op::d02_ir_program_filters::Op],
        consts: &'a [u32],
    ) -> Ability<'a> {
        Ability {
            mana: true,
            tap: true,
            effect: Spell {
                ops,
                consts,
                routine,
                ..Spell::EMPTY
            },
            ..Ability::default()
        }
    }

    #[test]
    fn chosen_colour_mana_resolves_only_when_chosen() {
        let ops = [add_mana_op(0)];
        let consts = [mana::word(mana::key(0, mana::CHOSEN, mana::GENERIC), 1)];
        let ab = mana_ability(100, &ops, &consts);

        assert!(!ability_produces(&ab, None, 0));
        assert!(!ability_produces(&ab, None, 1));
        assert!(ability_produces(&ab, Some(1), 1));
        assert!(!ability_produces(&ab, Some(1), 0));
    }

    #[test]
    fn granted_groups_merges_split_choices_and_separates_distinct_grants() {
        let ops = [add_mana_op(0)];
        let w = [mana::word(mana::key(0, 0, mana::GENERIC), 1)];
        let u = [mana::word(mana::key(0, 1, mana::GENERIC), 1)];
        let b = [mana::word(mana::key(0, 2, mana::GENERIC), 1)];
        let r = [mana::word(mana::key(0, 3, mana::GENERIC), 1)];
        let g = [mana::word(mana::key(0, 4, mana::GENERIC), 1)];
        let nonmana = Ability {
            effect: Spell {
                routine: 100,
                ..Spell::EMPTY
            },
            ..Ability::default()
        };

        // One non-mana grant, then a 5-colour split grant, then a second 2-colour grant.
        let list = vec![
            nonmana,
            mana_ability(200, &ops, &w),
            mana_ability(201, &ops, &u),
            mana_ability(202, &ops, &b),
            mana_ability(203, &ops, &r),
            mana_ability(204, &ops, &g),
            mana_ability(205, &ops, &w),
            mana_ability(206, &ops, &u),
        ];
        assert_eq!(granted_groups(&list), vec![0..1, 1..6, 6..8]);
    }

    #[test]
    fn pick_in_group_merges_token_split_mana_and_honours_producing() {
        let ops = [add_mana_op(0)];
        let w = [mana::word(mana::key(0, 0, mana::GENERIC), 1)];
        let u = [mana::word(mana::key(0, 1, mana::GENERIC), 1)];
        let b = [mana::word(mana::key(0, 2, mana::GENERIC), 1)];
        let r = [mana::word(mana::key(0, 3, mana::GENERIC), 1)];
        let g = [mana::word(mana::key(0, 4, mana::GENERIC), 1)];
        // A token row's own abilities: 5-colour split mana on routines 200..205
        // followed by a second (non-mana) activated ability on routine 205.
        let nonmana = Ability {
            effect: Spell {
                routine: 205,
                ..Spell::EMPTY
            },
            ..Ability::default()
        };
        let own = vec![
            mana_ability(200, &ops, &w),
            mana_ability(201, &ops, &u),
            mana_ability(202, &ops, &b),
            mana_ability(203, &ops, &r),
            mana_ability(204, &ops, &g),
            nonmana,
        ];
        let groups = granted_groups(&own);
        assert_eq!(groups, vec![0..5, 5..6]);
        // Group 0 defaults to index 0, picks each WUBRG colour, and rejects colourless.
        assert_eq!(pick_in_group(&own, groups[0].clone(), None, None), Some(0));
        for c in 0..5u8 {
            assert_eq!(
                pick_in_group(&own, groups[0].clone(), None, Some(c)),
                Some(usize::from(c))
            );
        }
        assert_eq!(pick_in_group(&own, groups[0].clone(), None, Some(5)), None);
        // Group 1 maps to index 5 (past the 5 split branches) and rejects `producing`.
        assert_eq!(pick_in_group(&own, groups[1].clone(), None, None), Some(5));
        assert_eq!(pick_in_group(&own, groups[1].clone(), None, Some(0)), None);
    }
}
