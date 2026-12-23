//! `--lists DIR`: Commander tables of other decks than the fixed ones. The `.ids.tsv` lists of
//! `DIR`, sorted by file name, go four at a time to the four seats; each group of four is one
//! table, linked once and restarted at every seed.

use std::path::Path;

use gx_bench::cmdr_set::list_of;
use gx_bench::real::Real;
use gx_bench::real_cmdr::SPELLS;
use gx_bench::real_cmdr::link::{self, Pool};
use gx_bench::transition::n4::{N, Policy, RealWorld};
use gx_core::control::Decision;
use gx_core::control::game::Options;

type Decks = ([Vec<u16>; N], [Vec<u16>; N]);

/// One table: two worlds of one program (the played one, the copy the search works on) and
/// the seats' decks to restart them with.
pub struct Table {
    pub live: RealWorld,
    pub work: RealWorld,
    /// The third world `--under` plays on.
    pub aux: RealWorld,
    libraries: [Vec<u16>; N],
    commanders: [Vec<u16>; N],
}

/// The texts of the lists under `dir`, by stem, in tables of four. A rest of fewer than four
/// lists is left out, and said so on stderr.
pub fn read(dir: &Path) -> Result<Vec<Vec<(String, String)>>, String> {
    let bad = |e: std::io::Error| format!("{}: {e}", dir.display());
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(bad)? {
        let path = entry.map_err(bad)?.path();
        let stem = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_suffix(".ids.tsv"));
        if let Some(stem) = stem {
            let text = std::fs::read_to_string(&path).map_err(bad)?;
            found.push((stem.to_owned(), text));
        }
    }
    found.sort();
    if found.len() < N {
        return Err(format!(
            "{}: {N} `.ids.tsv` lists are needed, found {}",
            dir.display(),
            found.len()
        ));
    }
    let rest = found.len() % N;
    if rest != 0 {
        eprintln!("offers: {rest} list(s) left out: tables take {N} at a time");
        found.truncate(found.len() - rest);
    }
    Ok(found.chunks(N).map(<[_]>::to_vec).collect())
}

/// One world of the linked lists, not yet started, with the seats' libraries and commanders.
fn world(pool: &Pool, group: &[(String, String)]) -> Result<(RealWorld, Decks), String> {
    let lists: [link::List; N] = core::array::from_fn(|k| list_of(&group[k].1));
    let l = link::link(pool, &lists).map_err(|r| format!("link refused: {:?}", r.by_reason))?;
    if l.commanders.iter().any(|c| c.len() != 1) {
        return Err("one commander a deck".into());
    }
    let libraries: [Vec<u16>; N] = core::array::from_fn(|k| l.decks[k].clone());
    let commanders: [Vec<u16>; N] = core::array::from_fn(|k| l.commanders[k].clone());
    let colours: [u8; N] = core::array::from_fn(|k| {
        l.facts
            .get(usize::from(commanders[k][0]))
            .map_or(0, |f| f.identity.bits().trailing_zeros() as u8)
    });
    let real = Real {
        lowerable: l.book.len(),
        book: l.book,
        decks: libraries.clone(),
        names: l.names,
        colours,
        spells: [SPELLS; N],
        facts: l.facts,
    };
    Ok((
        RealWorld::unstarted(real, Policy::Commander),
        (libraries, commanders),
    ))
}

/// The program of one table, and its cards' ids.
pub fn book(
    pool: &Pool,
    group: &[(String, String)],
) -> Result<(gx_bench::real::RealBook, Vec<String>), String> {
    let lists: [link::List; N] = core::array::from_fn(|k| list_of(&group[k].1));
    let l = link::link(pool, &lists).map_err(|r| format!("link refused: {:?}", r.by_reason))?;
    Ok((l.book, l.names))
}

/// Links one table.
pub fn table(pool: &Pool, group: &[(String, String)]) -> Result<Table, String> {
    let (live, (libraries, commanders)) = world(pool, group)?;
    let (work, _) = world(pool, group)?;
    let (aux, _) = world(pool, group)?;
    Ok(Table {
        live,
        work,
        aux,
        libraries,
        commanders,
    })
}

impl Table {
    /// Restarts the played world at `seed`; its first decision.
    pub fn start(&mut self, seed: u64) -> Result<Decision, String> {
        let libs: [&[u16]; N] = core::array::from_fn(|k| self.libraries[k].as_slice());
        let cmds: [&[u16]; N] = core::array::from_fn(|k| self.commanders[k].as_slice());
        self.live
            .reset_commander(&libs, &cmds, seed, Options::DEFAULT)
            .map_err(|e| format!("{e:?}"))
    }
}
