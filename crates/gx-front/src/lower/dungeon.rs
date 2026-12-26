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
use std::path::{Path, PathBuf};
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

/// The kinds of a card that ventures or takes the initiative (CR 701.49a, 726.2).
const VENTURES: [&str; 2] = ["KeywordAction::Venture", "KeywordAction::TakeInitiative"];

/// The dungeons a game of `cards` holds from outside the game (CR 309.2, 701.49a, 701.49d):
/// those of the release in `dir` when one of `cards` ventures, else none. A program lists them
/// after its own cards, whose ids stay the same. An error when the release does not read or one
/// of its dungeons is left out: a venture would offer too few, or do nothing.
pub fn outside(cards: &[&Lowered], dir: &Path) -> Result<Arc<Dungeons>, String> {
    let ventures = |l: &&Lowered| VENTURES.iter().any(|k| l.kinds.contains(*k));
    if !cards.iter().any(ventures) {
        return Ok(Arc::default());
    }
    // A statement of its own: `cards` takes the same lock.
    let seen = known(&MEMO.lock().unwrap_or_else(|e| e.into_inner()), dir);
    let read = || Release::open(dir).and_then(|rel| self::cards(&rel));
    let all = seen
        .map_or_else(read, Ok)
        .map_err(|e| format!("dungeons: {e:?}"))?;
    if all.cards.is_empty() || !all.left_out.is_empty() {
        return Err(format!(
            "dungeons: {} read, left out {:?}",
            all.cards.len(),
            all.left_out
        ));
    }
    Ok(all)
}

fn known(memo: &[(PathBuf, Arc<Dungeons>)], dir: &Path) -> Option<Arc<Dungeons>> {
    let found = memo.iter().find(|(d, _)| d == dir)?;
    Some(Arc::clone(&found.1))
}

/// The dungeon cards of `rel`, judged once per process.
pub fn cards(rel: &Release) -> Result<Arc<Dungeons>, Error> {
    let mut memo = MEMO.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(v) = known(&memo, rel.dir()) {
        return Ok(v);
    }
    let schema = Schema::new(&rel.schema).ok_or(Error::Pin("schema types"))?;
    let mut out = Dungeons::default();
    rel.faces(|f, _| {
        if f.status != "unique" || !is_dungeon(&f.card) {
            return;
        }
        // Kept for the whole process: never with a test's wrong lowering.
        match crate::toggle::with(None, || judge(&schema, f)) {
            Ok(l) => out.cards.push(l),
            Err(kinds) => out.left_out.push((f.name.clone(), kinds)),
        }
    })?;
    let out = Arc::new(out);
    memo.push((rel.dir().to_path_buf(), Arc::clone(&out)));
    Ok(out)
}
