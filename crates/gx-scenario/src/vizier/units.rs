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

/// Converts unrestricted mana pool cells into observation entries; refuses
/// restricted, non-generic, or rider mana whose protocol strings are not yet
/// modelled (`fact:mana`, CR 106.6). `sticky` is the fixture-granted mana
/// that never expires, per kind: its units come first with `expires = never`,
/// apart from the step-expiring units of the same kind (CR 106.4). `made` is
/// the ledger of what each mana ability added (`super::source`): the newest
/// units of a kind came from its entries, the older ones from no known source.
pub(super) fn mana_units(
    cells: &[u32; mana::CELLS],
    sticky: &[u32; 6],
    made: &super::source::Made,
) -> Result<Vec<ManaUnit>, Refusal> {
    let mut sticky = *sticky;
    let (mut never, mut step) = (Vec::new(), Vec::new());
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
        let unit = |amount: u32, expires: &'static str| ManaUnit {
            kind: MANA_KINDS[ty],
            amount,
            snow,
            restrictions: Vec::new(),
            riders: Vec::new(),
            expires,
            source: None,
        };
        if kept > 0 {
            never.push(unit(kept, "never"));
        }
        if amount > kept {
            let (known, rest) = by_source(made, ty, if snow { 0 } else { amount - kept });
            if rest > 0 || known.is_empty() || snow {
                step.push(unit(amount - kept, "step"));
            } else {
                step.extend(known.into_iter().map(|(who, n)| ManaUnit {
                    source: Some(who),
                    ..unit(n, "step")
                }));
            }
        }
    }
    never.extend(step);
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
        let got = mana_units(&cells, &[0; 6], &Vec::new()).expect("unrestricted");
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
            mana_units(&restricted, &[0; 6], &Vec::new())
                .expect_err("restricted")
                .diagnostic(),
            "unsupported fact:mana: restricted or rider mana in a pool\n"
        );

        let mut no_generic = [0u32; mana::CELLS];
        no_generic[0] = u32::from(mana::key(0, 4, 0)) | (1 << 16);
        assert!(mana_units(&no_generic, &[0; 6], &Vec::new()).is_err());

        let mut rider = [0u32; mana::CELLS];
        rider[0] = u32::from(mana::key(128, 1, mana::GENERIC)) | (1 << 16);
        assert!(mana_units(&rider, &[0; 6], &Vec::new()).is_err());
    }

    #[test]
    fn fixture_mana_is_a_never_unit_apart_from_step_mana() {
        let mut cells = [0u32; mana::CELLS];
        let u = |ty: u8, attr: u8, n: u16| u32::from(mana::key(0, ty, attr)) | (u32::from(n) << 16);
        cells[0] = u(5, mana::GENERIC, 3);
        cells[1] = u(0, mana::GENERIC, 1);
        let got = mana_units(&cells, &[0, 0, 0, 0, 0, 2], &Vec::new()).expect("unrestricted");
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
