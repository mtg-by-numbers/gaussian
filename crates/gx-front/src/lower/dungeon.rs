//! `gx-front::lower::dungeon`: the release's dungeon cards (CR 309.1).
//!
//! A dungeon has no legality in any tracked format, so the census pool and its
//! index never hold one. [`cards`] reads the release's faces for the Dungeon
//! type and judges each as any face is judged: a dungeon some room of which
//! does not lower is left out whole, named in [`Dungeons::left_out`] with its
//! refusals. Nothing here is read by a game that holds no card of this kind.
//!
//! Cost: one pass over the release's faces, once per process and release.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md), "Dungeons".

use super::{Lowered, judge};
use crate::census::Schema;
use crate::json::Value;
use crate::ogram::{Error, Release};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// The release's dungeon cards.
#[derive(Clone, Debug, Default)]
pub struct Dungeons {
    /// The dungeons whose every room lowered, in release order.
    pub cards: Vec<Lowered>,
    /// Each dungeon face left out, by name, with the kinds that refused it.
    pub left_out: Vec<(String, Vec<String>)>,
}

/// Whether a face's reading has the Dungeon card type.
pub(super) fn is_dungeon(card: &Value) -> bool {
    card.get("characteristics")
        .and_then(|c| c.get("card_types"))
        .and_then(Value::arr)
        .is_some_and(|ts| ts.iter().any(|t| t.str() == Some("Dungeon")))
}

static MEMO: Mutex<Vec<(PathBuf, Arc<Dungeons>)>> = Mutex::new(Vec::new());

/// The dungeon cards of `rel`, judged once per process.
pub fn cards(rel: &Release) -> Result<Arc<Dungeons>, Error> {
    let find = |m: &Vec<(PathBuf, Arc<Dungeons>)>| {
        m.iter()
            .find(|(d, _)| d == rel.dir())
            .map(|(_, v)| Arc::clone(v))
    };
    let mut memo = MEMO.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(v) = find(&memo) {
        return Ok(v);
    }
    let schema = Schema::new(&rel.schema).ok_or(Error::Pin("schema types"))?;
    let mut out = Dungeons::default();
    rel.faces(|f, _| {
        if f.status != "unique" || !is_dungeon(&f.card) {
            return;
        }
        match judge(&schema, f) {
            Ok(l) => out.cards.push(l),
            Err(kinds) => out.left_out.push((f.name.clone(), kinds)),
        }
    })?;
    let out = Arc::new(out);
    memo.push((rel.dir().to_path_buf(), Arc::clone(&out)));
    Ok(out)
}
