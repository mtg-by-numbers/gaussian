//! The stand-in stock as a sealed file beside the release, so a process that
//! needs one reads it instead of lowering and compiling the whole release.
//!
//! The file is `standins-<key>.tsv`: one `C` line a candidate and one `F` line
//! a card's facts, both in Oracle-id order, under `gx-front`'s cache seal. The
//! key covers what the stock is made from (release hashes, every lowering and
//! compiler source, the picker and the legality reader), so a change of any of
//! them is a new file.
//!
//! Design: [15-everything-in.md](../../../../../docs/hld/15-everything-in.md) ("Real lists with stand-ins").

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use gx_front::lower::cache;

use super::{Cand, Facts, Stock};

/// Cache key covering release hashes, lowering/compiler sources, picker, and legality reader.
pub fn cache_key() -> String {
    let picker = concat!(
        include_str!("../standins.rs"),
        include_str!("index.rs"),
        include_str!("stock_cache.rs")
    );
    crate::real_cmdr::lists_cache_key_for(
        &cache::key(),
        gx_compile::COMPILE_SOURCES,
        picker,
        include_str!("../../real.rs"),
    )
}

/// Where the stock of the current sources sits in release directory `dir`.
pub fn path(dir: &Path) -> PathBuf {
    gx_front::ogram::cache_dir(dir).join(format!("standins-{}.tsv", cache_key()))
}

/// The stock in `bytes`, or `None` when the seal or a line does not hold.
pub fn parse(bytes: &[u8]) -> Option<Stock> {
    let text = core::str::from_utf8(cache::unseal(bytes)?).ok()?;
    let mut cands = Vec::new();
    let mut facts = BTreeMap::new();
    for line in text.lines() {
        let mut f = line.split('\t');
        let kind = f.next()?;
        let id = f.next()?.to_owned();
        let mut num = || f.next()?.parse::<u16>().ok();
        let primary = num()?;
        let primary = (primary != NONE).then_some(usize::from(primary));
        let (mana_value, identity) = (num()?.try_into().ok()?, num()?.try_into().ok()?);
        let (role, flags) = (num()?, num()?);
        let bit = |i: u16| flags & (1 << i) != 0;
        match kind {
            "F" => {
                let x = Facts {
                    primary,
                    mana_value,
                    identity,
                    role,
                    avoid: bit(0),
                };
                facts.insert(id, x);
            }
            "C" => {
                let produces = num()?.try_into().ok()?;
                cands.push(Cand {
                    id,
                    name: f.next()?.to_owned(),
                    primary,
                    mana_value,
                    identity,
                    produces,
                    typed: bit(1),
                    basic: bit(2),
                    legend: bit(3),
                    legal: bit(4),
                    role,
                    avoid: bit(0),
                });
            }
            _ => return None,
        }
        if f.next().is_some() {
            return None;
        }
    }
    Some(Stock::from_parts(cands, facts))
}

/// A primary type outside the table.
const NONE: u16 = u16::MAX;

/// `stock` as the body [`parse`] reads, or `None` when a name cannot be held
/// in a line.
pub fn render(stock: &Stock) -> Option<Vec<u8>> {
    use std::fmt::Write;
    let prim = |p: Option<usize>| p.and_then(|p| u16::try_from(p).ok()).unwrap_or(NONE);
    let mut out = String::new();
    for c in &stock.cands {
        if [&c.id, &c.name]
            .iter()
            .any(|s| s.contains(['\t', '\n', '\r']))
        {
            return None;
        }
        let flags = [c.avoid, c.typed, c.basic, c.legend, c.legal]
            .iter()
            .enumerate()
            .fold(0u16, |b, (i, &on)| b | u16::from(on) << i);
        let (p, mv, ci) = (prim(c.primary), c.mana_value, c.identity);
        writeln!(
            out,
            "C\t{}\t{p}\t{mv}\t{ci}\t{}\t{flags}\t{}\t{}",
            c.id, c.role, c.produces, c.name
        )
        .ok()?;
    }
    for (id, x) in &stock.facts {
        let (p, mv, ci, av) = (
            prim(x.primary),
            x.mana_value,
            x.identity,
            u16::from(x.avoid),
        );
        writeln!(out, "F\t{id}\t{p}\t{mv}\t{ci}\t{}\t{av}", x.role).ok()?;
    }
    Some(out.into_bytes())
}

/// Reads the stock at `path`; a missing or broken file is `None`.
pub(super) fn read(path: &Path) -> Option<Stock> {
    parse(&std::fs::read(path).ok()?)
}

/// Writes `stock` at `path`, atomically, best effort.
pub(super) fn write(path: &Path, stock: &Stock) {
    if let Some(body) = render(stock) {
        cache::write_atomic(path, &cache::seal_owned(body));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stock_reads_back_as_written_and_a_changed_byte_is_refused() {
        let cand = Cand {
            id: "a".into(),
            name: "x y".into(),
            primary: None,
            mana_value: 3,
            identity: 5,
            produces: 1,
            typed: true,
            basic: false,
            legend: true,
            legal: false,
            role: 9,
            avoid: true,
        };
        let facts = Facts {
            primary: Some(7),
            mana_value: 255,
            identity: 31,
            role: 512,
            avoid: false,
        };
        let stock = Stock::from_parts(vec![cand], BTreeMap::from([("b".to_owned(), facts)]));
        let mut file = cache::seal_owned(render(&stock).expect("plain names"));
        let back = parse(&file).expect("reads back");
        assert_eq!(format!("{:?}", back.cands), format!("{:?}", stock.cands));
        assert_eq!(back.facts, stock.facts);
        let last = file.len() - 2;
        file[last] ^= 1;
        assert!(parse(&file).is_none());
    }
}
