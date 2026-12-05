//! Loading the run's four decks: the card pool once per process, each deck's
//! list resolved, stood in where the run says so, and checked fit to play.

use std::path::PathBuf;

use gx_bench::real::Missing;
use gx_bench::real_cmdr::link::{List, Pool};
use gx_bench::real_cmdr::names::{self, Line, Names, Resolved};
use gx_bench::real_cmdr::playable::{Reporter, unfit};
use gx_bench::real_cmdr::standins::{Stock, stand_in};

use super::runfile::{Lists, Run};

/// Why the decks could not be prepared.
#[derive(Debug)]
pub enum PrepError {
    /// The card data is missing (exit 3).
    Absent,
    /// A deck is not fit, or its file is unreadable (exit 1).
    Bad(String),
}

/// What every worker reads: the pool and one list per deck.
pub struct Prepared {
    pub pool: Pool,
    pub lists: Vec<List>,
}

/// Where a deck's `.ids.tsv` text comes from: its stem to its text.
pub type IdsSource<'a> = &'a dyn Fn(&str) -> Result<String, String>;

fn missing(m: Missing) -> PrepError {
    match m {
        Missing::Absent => PrepError::Absent,
        Missing::Broken(b) => PrepError::Bad(b),
    }
}

fn from_ids(text: &str) -> Vec<Resolved> {
    names::ids_tsv(text)
        .into_iter()
        .enumerate()
        .map(|(row, (count, id, section))| Resolved {
            line: Line {
                count,
                name: String::new(),
                section,
                at: row as u32 + 1,
            },
            oracle: Some(id),
            by_name: false,
            disagree: false,
            nearest: Vec::new(),
        })
        .collect()
}

/// The directory of the player's name lists.
fn names_dir() -> PathBuf {
    let base = std::env::var_os("GX_DECKS_DIR")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache/gaussian/decks"))
        })
        .unwrap_or_default();
    base.join("precons")
}

/// Loads the pool and the four decks of `run`.
pub fn prepare(run: &Run, ids: IdsSource<'_>) -> Result<Prepared, PrepError> {
    let pool = Pool::load().map_err(missing)?;
    let stock = if run.standins {
        Some(Stock::load(&pool).map_err(missing)?)
    } else {
        None
    };
    let name_table = match run.lists {
        Lists::Names => Some(Names::load().map_err(missing)?),
        Lists::Ids => None,
    };
    let mut lists = Vec::new();
    for stem in &run.decks {
        let lines = match &name_table {
            None => from_ids(&ids(stem).map_err(PrepError::Bad)?),
            Some(n) => {
                names::read_list(n, &names_dir().join(format!("{stem}.txt")))
                    .map_err(PrepError::Bad)?
                    .1
            }
        };
        let (lines, stood_ok) = match &stock {
            None => (lines, true),
            Some(st) => {
                let s = stand_in(&lines, &pool, st);
                let ok = s.complete();
                (s.lines, ok)
            }
        };
        let report = Reporter::new(&pool).report(stem, &lines);
        if !stood_ok {
            return Err(PrepError::Bad(format!(
                "deck {stem}: a card has no stand-in"
            )));
        }
        // The deck check is Commander's; a two-seat Limited run skips it
        // (the link still refuses a card that does not compile).
        if let Some(why) = unfit(&report, run.game.seats != 4) {
            return Err(PrepError::Bad(format!("deck {stem}: {why}")));
        }
        lists.push(names::list_of(&lines));
    }
    Ok(Prepared { pool, lists })
}
