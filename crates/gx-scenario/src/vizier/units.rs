//! `gx-scenario::vizier::units`: the mana pool as observation units
//! ([docs/compliance.md](../../../../docs/compliance.md#observations)).

use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::obs::ManaUnit;
use gx_prog::mana_rider;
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

/// What the pool's cell `key` may be spent on and what spending it does, in the engine's own words: the
/// suite has a sentence for each of them, which the engine does not keep, so a case that asks for that
/// sentence shows a difference (CR 106.6).
fn terms(key: u16) -> (Vec<String>, Vec<String>) {
    let class = mana::class(key);
    let mut restrictions = Vec::new();
    let mut riders = Vec::new();
    if class != 0 && !mana_rider::is_rider(class) {
        restrictions.push(format!("restricted, class {class}"));
    }
    if mana::attr(key) & mana::GENERIC == 0 {
        restrictions.push("not for generic costs".into());
    }
    if mana_rider::is_rider(class) && !mana_rider::persists(class) {
        riders.push(format!("rider, class {class}"));
    }
    (restrictions, riders)
}

/// Whether the mana of `key` has neither a restriction nor a rider.
fn plain(key: u16) -> bool {
    let (restrictions, riders) = terms(key);
    restrictions.is_empty() && riders.is_empty()
}

/// Whether the pool holds a cell of `key`'s type apart from it, and one of the two is not plain: the ledger tells
/// types apart, not cells, so neither has a known source.
fn mixed(cells: &[u32; mana::CELLS], key: u16) -> bool {
    cells.iter().any(|&o| {
        let k = mana::key_of(o);
        let other = mana::count(o) > 0 && k != key && mana::ty(k) == mana::ty(key);
        other && !(plain(k) && plain(key))
    })
}

/// When the mana of `key` is lost (CR 106.4).
fn expiry(key: u16) -> &'static str {
    match mana::class(key) {
        c if mana_rider::persists_turn(c) => "turn",
        c if mana_rider::persists_combat(c) => "phase",
        _ => "step",
    }
}

/// Converts the mana pool's cells into observation entries. `sticky` is the fixture-granted mana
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
        let Some(&kind) = MANA_KINDS.get(ty) else {
            return Err(Refusal::unsupported("fact:mana", "mana of no known type"));
        };
        let (restrictions, riders) = terms(key);
        let snow = attr & mana::SNOW != 0;
        let kept = if snow || !plain(key) {
            0
        } else {
            amount.min(sticky[ty])
        };
        sticky[ty] -= kept;
        let unit = |amount: u32, expires: &'static str, source: Option<String>| ManaUnit {
            kind,
            amount,
            snow,
            restrictions: restrictions.clone(),
            riders: riders.clone(),
            expires,
            source,
        };
        if kept > 0 {
            never.push(unit(kept, "never", None));
        }
        let left = amount - kept;
        let told = !snow && !mixed(cells, key);
        let (mut known, rest) = by_source(made, ty, if told { left } else { 0 });
        if rest > 0 || !told {
            known.clear();
        }
        // The fixture's mana is added again each step, so its kind has no order of its own.
        let added = if kept > 0 { &[] } else { added };
        let entries = by_entry(by_making(added, key, left), known);
        let expires = expiry(key);
        step.extend(
            entries
                .into_iter()
                .map(|(at, n, who)| (at, unit(n, expires, who))),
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
    fn mana_units_renders_snow_restricted_and_rider_units() {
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

        // A plain and a restricted red unit, one that pays no generic cost, a rider, and one that lasts.
        let of = |class: u8, ty: u8, attr: u8| u32::from(mana::key(class, ty, attr)) | (1 << 16);
        let mut cells = [0u32; mana::CELLS];
        cells[0] = of(0, 3, mana::GENERIC);
        cells[1] = of(1, 3, mana::GENERIC);
        cells[2] = of(0, 4, 0);
        cells[3] = of(mana_rider::class(0), 1, mana::GENERIC);
        cells[4] = of(mana_rider::PERSIST_CLASS, 2, mana::GENERIC);
        // The ledger knows the red source, but not which of the two red units is its own.
        let made = vec![(3u8, 1u32, "land".to_string()), (1, 1, "isle".into())];
        let got = mana_units(&cells, &[0; 6], &made, &[]).expect("each unit is told");
        let seen: Vec<_> = got
            .iter()
            .map(|m| {
                let terms = (m.restrictions.len(), m.riders.len());
                (m.kind, terms, m.expires, m.source.as_deref())
            })
            .collect();
        assert_eq!(
            seen,
            [
                ("red", (0, 0), "step", None),
                ("red", (1, 0), "step", None),
                ("green", (1, 0), "step", None),
                ("blue", (0, 1), "step", Some("isle")),
                ("black", (0, 0), "turn", None),
            ]
        );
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
