//! The card ledger of the soak: which cards were dealt and which of their
//! actions (`land`, `cast`, activated ability `a<i>`) were used in a game that
//! ended clean. A game records into a [`Game`]; a clean one folds into the
//! shared [`Tally`], which the soak drains after each block into
//! `<GX_SOAK_DIR>/ledger/ledger.tsv`. `tools/xengine/fuzz/ledger.py` folds that
//! file into played / dealt / never dealt per card and the weight file the
//! deck generator reads. See `docs/bench/methods.md`, "Continuous soak".
//!
//! Lines (tab separated, one per card or card action per block):
//! `D oracle abilities games`: the card was in a deck of `games` clean games,
//! and has `abilities` activated abilities in printed order;
//! `E oracle triggers statics`: the card has that many triggered and static
//! abilities (a fold takes the last);
//! `U oracle key games`: `key` was used in `games` clean games;
//! `O oracle key games`: `key` was offered (in a legal list) in `games` clean
//! games. Keys: `land`, `cast`, `a<i>` an activated ability, `t<i>` a
//! triggered ability that went on the stack, `s` the card stood on the
//! battlefield (its static abilities were in force).

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;

use gx_bench::real::RealBook;
use gx_bench::real_cmdr::link::{List, Pool};
use gx_bench::transition::n4::RealWorld;
use gx_core::control::{Decision, DecisionKind};
use gx_core::legal::operand::{Action, decode};
use gx_state::event::push_ability;
use gx_state::zone;
use gx_view::ce::part::Program;

/// Per dense card id: its Oracle id and its activated-ability count.
#[derive(Clone, Default)]
pub struct Cards {
    pub oracle: Vec<String>,
    pub abilities: Vec<u8>,
    /// Per card, the effect routine of each triggered ability, in printed order.
    pub routines: Vec<Vec<u16>>,
    /// Per card, its static abilities.
    pub statics: Vec<u8>,
}

impl Cards {
    /// The cards of a linked table: ids are dense from 1 over the lists' distinct
    /// Oracle ids in Oracle-id order (`real_cmdr::link`), so id `k` is the `k`th of them.
    pub fn of(pool: &Pool, four: &[List], book: &RealBook) -> Self {
        let mut oracle: Vec<String> = four
            .iter()
            .flat_map(|l| l.main.iter().map(|(c, _)| c).chain(l.commanders.iter()))
            .filter_map(|c| pool.resolve(c).map(str::to_owned))
            .collect();
        oracle.sort_unstable();
        oracle.dedup();
        let abilities = (1..=oracle.len())
            .map(|k| {
                let k = u16::try_from(k).unwrap_or(u16::MAX);
                (0..u8::MAX)
                    .take_while(|&i| book.ability(k, 0, i).is_some())
                    .count() as u8
            })
            .collect();
        let ids = || (1..=oracle.len()).map(|k| u16::try_from(k).unwrap_or(u16::MAX));
        let routines = ids()
            .map(|k| {
                (0..u8::MAX)
                    .map_while(|i| book.trigger(k, 0, i).map(|t| t.effect.routine))
                    .collect()
            })
            .collect();
        let statics = ids()
            .map(|k| book.statics(k, 0).len().min(usize::from(u8::MAX)) as u8)
            .collect();
        Cards {
            oracle,
            abilities,
            routines,
            statics,
        }
    }
}

/// The actions one game used: (dense card id, key).
#[derive(Default)]
pub struct Game {
    used: BTreeSet<(u16, Key)>,
    offered: BTreeSet<(u16, Key)>,
}

/// What was done with a card: play it as a land, cast it, or activate its
/// ability `i` (a mana ability counts as its printed index).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Land,
    Cast,
    Ability(u8),
    /// A triggered ability that went on the stack.
    Trigger(u8),
    /// The card stood on the battlefield.
    Static,
}

impl Key {
    fn text(self) -> String {
        match self {
            Key::Land => "land".to_owned(),
            Key::Cast => "cast".to_owned(),
            Key::Ability(i) => format!("a{i}"),
            Key::Trigger(i) => format!("t{i}"),
            Key::Static => "s".to_owned(),
        }
    }
}

/// The key and slot of an action code, when it is one of ours.
fn key_of(code: u32) -> Option<(u16, Key)> {
    Some(match decode(code) {
        Action::PlayLand { slot, .. } => (slot, Key::Land),
        Action::Cast { slot, .. } => (slot, Key::Cast),
        Action::Activate { slot, ability } | Action::Mana { slot, ability } => {
            (slot, Key::Ability(ability))
        }
        _ => return None,
    })
}

impl Game {
    /// Notes the action `code` that `w` just took, when it is one of ours.
    pub fn answered(&mut self, w: &RealWorld, code: u32) {
        if code == u32::MAX {
            return;
        }
        if let Some((slot, key)) = key_of(code)
            && let Some(s) = w.store().slots.get(usize::from(slot))
        {
            self.used.insert((s.card, key));
        }
    }

    /// At a priority decision `d` of a `seats`-seat game: what its legal list
    /// offers, the triggered abilities on the stack and the cards in play.
    pub fn seen(&mut self, w: &mut RealWorld, d: &Decision, cards: &Cards, seats: usize) {
        if d.kind != DecisionKind::Priority {
            return;
        }
        let mut codes = [0u32; 512];
        let n = w.offered(d, &mut codes);
        for &c in &codes[..n] {
            if let Some((slot, key)) = key_of(c)
                && let Some(s) = w.store().slots.get(usize::from(slot))
            {
                self.offered.insert((s.card, key));
            }
        }
        let (stack, field) = (zone::stack(seats), zone::battlefield(seats));
        let slots = &w.store().slots;
        for s in slots {
            if s.zone == field && s.card != 0 {
                self.used.insert((s.card, Key::Static));
            } else if s.zone == stack
                && s.stack_source != 0
                && s.cast_flags & (push_ability::ACTIVATED | push_ability::PROGRAM)
                    == push_ability::PROGRAM
                && let Some(src) = slots.get(usize::from(s.stack_source as u16))
                && let Some(i) = usize::from(src.card)
                    .checked_sub(1)
                    .and_then(|k| cards.routines.get(k))
                    .and_then(|r| r.iter().position(|&x| x == s.stack_ability))
            {
                self.used.insert((src.card, Key::Trigger(i as u8)));
            }
        }
    }
}

/// The counts of every clean game so far, since the last drain.
#[derive(Default)]
pub struct Tally {
    /// Oracle id to (activated abilities, clean games that dealt it).
    dealt: BTreeMap<String, (u8, u64)>,
    used: BTreeMap<(String, String), u64>,
    offered: BTreeMap<(String, String), u64>,
    /// Oracle id to its (triggered, static) ability counts.
    shape: BTreeMap<String, (u8, u8)>,
}

impl Tally {
    /// Folds one clean game: `dealt` are the dense ids of its four decks.
    pub fn add(&mut self, cards: &Cards, dealt: &BTreeSet<u16>, g: &Game) {
        let at = |id: u16| usize::from(id).checked_sub(1);
        for &id in dealt {
            if let Some(i) = at(id)
                && let Some(o) = cards.oracle.get(i)
            {
                let e = self.dealt.entry(o.clone()).or_default();
                e.0 = cards.abilities.get(i).copied().unwrap_or(0);
                e.1 += 1;
                let t = cards.routines.get(i).map_or(0, |r| r.len() as u8);
                self.shape
                    .insert(o.clone(), (t, cards.statics.get(i).copied().unwrap_or(0)));
            }
        }
        for (set, into) in [(&g.used, &mut self.used), (&g.offered, &mut self.offered)] {
            for &(id, k) in set {
                if let Some(o) = at(id).and_then(|i| cards.oracle.get(i)) {
                    *into.entry((o.clone(), k.text())).or_default() += 1;
                }
            }
        }
    }

    /// The ledger lines of what was added, and the tally emptied.
    pub fn drain(&mut self) -> String {
        let mut o = String::new();
        for (c, (n, g)) in std::mem::take(&mut self.dealt) {
            o += &format!("D\t{c}\t{n}\t{g}\n");
        }
        for (c, (t, s)) in std::mem::take(&mut self.shape) {
            o += &format!("E\t{c}\t{t}\t{s}\n");
        }
        for ((c, k), g) in std::mem::take(&mut self.used) {
            o += &format!("U\t{c}\t{k}\t{g}\n");
        }
        for ((c, k), g) in std::mem::take(&mut self.offered) {
            o += &format!("O\t{c}\t{k}\t{g}\n");
        }
        o
    }
}

/// The soak's shared ledger: a tally behind a lock (a game takes it once, at its end).
pub type Shared = Mutex<Tally>;

/// [`append`] for a batch run's ledger file, its error as text.
pub fn flush((path, t): &(std::path::PathBuf, Shared)) -> Result<(), String> {
    append(t, path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Appends the tally's lines to `path` (made with its directory) and syncs them.
pub fn append(t: &Shared, path: &Path) -> std::io::Result<()> {
    let text = t
        .lock()
        .map_or_else(|e| e.into_inner().drain(), |mut t| t.drain());
    if text.is_empty() {
        return Ok(());
    }
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    f.write_all(text.as_bytes())?;
    f.sync_data()
}
