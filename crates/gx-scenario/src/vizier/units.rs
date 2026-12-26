//! `gx-scenario::vizier::units`: the mana pool as observation units
//! ([docs/compliance.md](../../../../docs/compliance.md#observations)).

use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::obs::ManaUnit;
use gx_state::event::mana;

/// Mana unit kinds in `gx_state::event::mana` pip order (CR 106.1).
const MANA_KINDS: [&str; mana::TYPES] = ["white", "blue", "black", "red", "green", "colorless"];

/// The mana the case's state gives each of `n` seats, per kind in `COLOURS`
/// order (it never expires, CR 106.4).
pub(super) fn fixture_mana(case: &gx_oracle::vizier::case::Case, n: usize) -> Vec<[u32; 6]> {
    let mut out = vec![[0u32; 6]; n];
    for (p, units) in &case.mana {
        if let Some(row) = out.get_mut(*p) {
            for (c, amt) in units {
                if let Some(i) = gx_oracle::vizier::case::COLOURS.iter().position(|k| k == c) {
                    row[i] += *amt;
                }
            }
        }
    }
    out
}

/// The units of a kind that came from known sources, newest source last, as
/// (source, amount) with the units no entry of `made` accounts for. Units of
/// one kind merge in the pool: a source is told only when the ledger accounts
/// for every unit of the kind (`rest` is 0).
fn by_source(made: &super::source::Made, ty: usize, mut rest: u32) -> (Vec<(String, u32)>, u32) {
    let mut known: Vec<(String, u32)> = Vec::new();
    for (_, n, who) in made.iter().rev().filter(|m| usize::from(m.0) == ty) {
        let n = (*n).min(rest);
        rest -= n;
        match known.iter_mut().find(|k| k.0 == *who) {
            Some(k) => k.1 += n,
            None if n > 0 => known.push((who.clone(), n)),
            None => {}
        }
    }
    known.reverse();
    (known, rest)
}

/// The newest entries of `made` that hold the pool's `amount` units of `key`, oldest first, as
/// (entry number from 1, units); what they do not account for comes first, under 0.
fn by_making(made: &[(u16, u32)], key: u16, amount: u32) -> Vec<(usize, u32)> {
    let mut rest = amount;
    let mut out = Vec::new();
    for (i, &(_, n)) in made.iter().enumerate().rev().filter(|(_, m)| m.0 == key) {
        let n = n.min(rest);
        if n > 0 {
            out.push((i + 1, n));
            rest -= n;
        }
    }
    if rest > 0 {
        out.push((0, rest));
    }
    out.reverse();
    out
}

/// The pool's entries of one key, as (entry number, units, source): what one ability made
/// (`makings`, [`by_making`]) is one entry under the newest source of `known` left; units nothing
/// accounts for are split by source.
fn by_entry(
    makings: Vec<(usize, u32)>,
    mut known: Vec<(String, u32)>,
) -> Vec<(usize, u32, Option<String>)> {
    let mut out = Vec::new();
    for (at, n) in makings.into_iter().rev() {
        if at == 0 && !known.is_empty() {
            out.extend(known.drain(..).map(|(who, n)| (0, n, Some(who))));
            continue;
        }
        out.push((at, n, known.last().map(|k| k.0.clone())));
        let mut n = n;
        while let Some(k) = known.last_mut().filter(|_| n > 0) {
            let cut = n.min(k.1);
            k.1 -= cut;
            n -= cut;
            if k.1 == 0 {
                known.pop();
            }
        }
    }
    out
}

/// Converts unrestricted mana pool cells into observation entries; refuses
/// restricted, non-generic, or rider mana whose protocol strings are not yet
/// modelled (`fact:mana`, CR 106.6). `sticky` is the fixture-granted mana
/// that never expires, per kind: its units come first with `expires = never`,
/// apart from the step-expiring units of the same kind (CR 106.4). `made` is
/// the ledger of what each mana ability added (`super::source`): the newest
/// units of a kind came from its entries, the older ones from no known source.
/// `added` is all mana added to the pool, in order ([`by_making`]): what one ability or
/// effect made of one kind is one entry, and the entries keep that order.
pub(super) fn mana_units(
    cells: &[u32; mana::CELLS],
    sticky: &[u32; 6],
    made: &super::source::Made,
    added: &[(u16, u32)],
) -> Result<Vec<ManaUnit>, Refusal> {
    let mut sticky = *sticky;
    let mut never = Vec::new();
    let mut step: Vec<(usize, ManaUnit)> = Vec::new();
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
        let snow = attr & mana::SNOW != 0;
        let kept = if snow { 0 } else { amount.min(sticky[ty]) };
        sticky[ty] -= kept;
        let unit = |amount: u32, expires: &'static str, source: Option<String>| ManaUnit {
            kind: MANA_KINDS[ty],
            amount,
            snow,
            restrictions: Vec::new(),
            riders: Vec::new(),
            expires,
            source,
        };
        if kept > 0 {
            never.push(unit(kept, "never", None));
        }
        let left = amount - kept;
        let (mut known, rest) = by_source(made, ty, if snow { 0 } else { left });
        if rest > 0 || snow {
            known.clear();
        }
        // The fixture's mana is added again each step, so its kind has no order of its own.
        let added = if kept > 0 { &[] } else { added };
        let entries = by_entry(by_making(added, key, left), known);
        step.extend(
            entries
                .into_iter()
                .map(|(at, n, who)| (at, unit(n, "step", who))),
        );
    }
    step.sort_by_key(|s| s.0);
    never.extend(step.into_iter().map(|s| s.1));
    Ok(never)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mana_units_renders_unrestricted_and_snow_and_refuses_restricted_or_rider() {
        let mut cells = [0u32; mana::CELLS];
        let u = |ty: u8, attr: u8, n: u16| u32::from(mana::key(0, ty, attr)) | (u32::from(n) << 16);
        cells[0] = u(0, mana::GENERIC, 2);
        cells[2] = u(5, mana::GENERIC | mana::SNOW, 1);
        let got = mana_units(&cells, &[0; 6], &Vec::new(), &[]).expect("unrestricted");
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
            mana_units(&restricted, &[0; 6], &Vec::new(), &[])
                .expect_err("restricted")
                .diagnostic(),
            "unsupported fact:mana: restricted or rider mana in a pool\n"
        );

        let mut no_generic = [0u32; mana::CELLS];
        no_generic[0] = u32::from(mana::key(0, 4, 0)) | (1 << 16);
        assert!(mana_units(&no_generic, &[0; 6], &Vec::new(), &[]).is_err());

        let mut rider = [0u32; mana::CELLS];
        rider[0] = u32::from(mana::key(128, 1, mana::GENERIC)) | (1 << 16);
        assert!(mana_units(&rider, &[0; 6], &Vec::new(), &[]).is_err());
    }

    #[test]
    fn what_each_ability_made_is_an_entry_in_the_order_it_was_made() {
        let key = |ty: u8| mana::key(0, ty, mana::GENERIC);
        let mut cells = [0u32; mana::CELLS];
        cells[0] = u32::from(key(4)) | (3 << 16);
        cells[1] = u32::from(key(5)) | (1 << 16);
        // One green, spent since; then colourless, one green and two green (CR 106.4).
        let added = [(key(4), 1), (key(5), 1), (key(4), 1), (key(4), 2)];
        let units = |added: &[(u16, u32)]| -> Vec<(&str, u32)> {
            mana_units(&cells, &[0; 6], &Vec::new(), added)
                .expect("unrestricted")
                .iter()
                .map(|m| (m.kind, m.amount))
                .collect()
        };
        assert_eq!(
            units(&added),
            [("colorless", 1), ("green", 1), ("green", 2)]
        );
        assert_eq!(units(&[]), [("green", 3), ("colorless", 1)]);
    }

    #[test]
    fn fixture_mana_is_a_never_unit_apart_from_step_mana() {
        let mut cells = [0u32; mana::CELLS];
        let u = |ty: u8, attr: u8, n: u16| u32::from(mana::key(0, ty, attr)) | (u32::from(n) << 16);
        cells[0] = u(5, mana::GENERIC, 3);
        cells[1] = u(0, mana::GENERIC, 1);
        let got = mana_units(&cells, &[0, 0, 0, 0, 0, 2], &Vec::new(), &[]).expect("unrestricted");
        let seen: Vec<_> = got.iter().map(|m| (m.kind, m.amount, m.expires)).collect();
        assert_eq!(
            seen,
            [
                ("colorless", 2, "never"),
                ("colorless", 1, "step"),
                ("white", 1, "step")
            ]
        );
    }
}
