//! The leader's post-deal shuffle results, kept for the follower (`R` records).
//!
//! A follower replays the leader's answers but draws its own random numbers, so
//! a library shuffle after the deal leaves the two libraries in different
//! orders. The log below sits behind the engine's `Full` journal seam: the
//! engine hands it the order of every `Shuffle` row (`StagedLog::stage`) and
//! every row it appends. A shuffle is shared as a permutation (`order[k]` is
//! the old position of the card now at `k`, CR 701.24a); every other random
//! result (`Chance` rows) still excludes the game.
//!
//! Refs through a shuffle: the leader's canonical refs are per slot
//! (`RefTable::dealt`) and the `Shuffle` fold moves card contents between
//! slots, so after a shuffle the card now at library position `k` carries the
//! ref of the card that was there before. Library cards are hidden, so this is
//! only a naming rule; the gorge follower relabels its own refs the same way
//! when it replays a shared shuffle (`canon_chance.go`, `relabel`).
//!
//! The follower must apply that order to the leader's own pre-shuffle library
//! order, which an engine may disturb before a shuffle without any rule saying
//! so (a search that keeps the found card in place against one that sets it
//! aside). So the log also follows every library-moving row (`LibOp`) from a
//! baseline the adapter gives it (`ChanceLog::set_baseline`), and a shuffle
//! record carries the library's slots as they stood at its row (`before`).
//!
//! Rows staged inside a mark that is later rolled back are dropped with it:
//! `mark` is the log's length and `restore` truncates to it.

use gx_state::event::{Event, EventKind};
use gx_state::journal::{FullLog, FullLogError, FullMark, StagedLog};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Pos};

/// One shuffle result: the seat whose library was shuffled and its order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShuffleRec {
    pub seat: u8,
    pub order: Vec<u16>,
    /// The seat's library slots, top first, when its row came (`None` when the
    /// followed moves do not reach the library the adapter reads afterwards).
    pub before: Option<Vec<u16>>,
}

/// A row that moves cards through a library (CR 401, 701.24a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LibOp {
    /// The top card of the seat's library left (a draw).
    Top(u8),
    /// A slot left every library (cast from one, or moved on).
    Out(u16),
    /// A slot moved to `to` at `pos`; a library destination takes it in.
    Move(u16, u8, Pos),
}

/// One logged random row.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Row {
    Shuffle(ShuffleRec),
    Chance,
    Lib(LibOp),
}

/// The log: random rows since the last flush, plus a staged order waiting for
/// its `Shuffle` row.
pub struct ChanceLog {
    /// Whether shuffles are shared as `R` records (always, outside tests that
    /// check the old exclusion). Off, a shuffle excludes the game as any
    /// random result does.
    pub share: bool,
    rows: Vec<Row>,
    /// Rows taken out by [`Self::take_shuffles`] (the mark positions count them).
    base: u64,
    staged: Option<Vec<u16>>,
    /// Shuffles ever seen and not rolled back.
    shuffles: u64,
    /// Non-shuffle `Chance` rows ever seen and not rolled back.
    chances: u64,
    /// Each seat's library slots, top first, as of the last flush, kept moving
    /// along by [`Self::take_shuffles`]'s replay.
    libs: Vec<Vec<u16>>,
}

impl Default for ChanceLog {
    fn default() -> Self {
        Self {
            share: true,
            rows: Vec::new(),
            base: 0,
            staged: None,
            shuffles: 0,
            chances: 0,
            libs: Vec::new(),
        }
    }
}

/// Applies one library row to `libs`.
fn apply_op(libs: &mut [Vec<u16>], op: LibOp) {
    match op {
        LibOp::Top(seat) => {
            if let Some(l) = libs.get_mut(usize::from(seat))
                && !l.is_empty()
            {
                l.remove(0);
            }
        }
        LibOp::Out(slot) => libs.iter_mut().for_each(|l| l.retain(|&x| x != slot)),
        LibOp::Move(slot, to, pos) => {
            libs.iter_mut().for_each(|l| l.retain(|&x| x != slot));
            if let Some(i) = (0..libs.len()).find(|&i| zone::library(i) == to)
                && let Some(l) = libs.get_mut(i)
            {
                let at = match pos {
                    Pos::Top => 0,
                    Pos::Bottom => l.len(),
                    Pos::FromTop(k) => usize::from(k).min(l.len()),
                };
                l.insert(at, slot);
            }
        }
    }
}

impl ChanceLog {
    /// Forgets everything seen so far (the deal's own shuffles are shared by
    /// the start record).
    pub fn clear(&mut self) {
        self.base += self.rows.len() as u64;
        self.rows.clear();
        self.libs.clear();
        self.staged = None;
        self.shuffles = 0;
        self.chances = 0;
    }

    /// Shuffles seen since the last [`Self::clear`], flushed or not.
    pub fn shuffles(&self) -> u64 {
        self.shuffles
    }

    /// Non-shuffle random rows seen since the last [`Self::clear`].
    pub fn chances(&self) -> u64 {
        self.chances
    }

    /// Sets the libraries the following rows move (each seat's slots, top
    /// first): after the deal and after every flush.
    pub fn set_baseline(&mut self, libs: Vec<Vec<u16>>) {
        self.libs = libs;
    }

    /// The libraries as the replay of the rows taken so far leaves them.
    pub fn followed(&self) -> &[Vec<u16>] {
        &self.libs
    }

    /// Takes the pending shuffles in order, leaving non-shuffle rows (they
    /// stay countable until a rollback drops them).
    pub fn take_shuffles(&mut self) -> Vec<ShuffleRec> {
        let mut out = Vec::new();
        let mut keep = Vec::new();
        for r in self.rows.drain(..) {
            match r {
                Row::Shuffle(mut s) => {
                    self.base += 1;
                    s.before = self
                        .libs
                        .get(usize::from(s.seat))
                        .filter(|l| l.len() == s.order.len())
                        .cloned();
                    out.push(s);
                }
                Row::Chance => keep.push(Row::Chance),
                Row::Lib(op) => {
                    self.base += 1;
                    apply_op(&mut self.libs, op);
                }
            }
        }
        // Marks refer to positions, so a kept row would shift them: a flush
        // only happens with no mark open (the caller checks), where none do.
        self.base += keep.len() as u64;
        self.rows = Vec::new();
        out
    }

    fn tail(&self) -> u64 {
        self.base + self.rows.len() as u64
    }
}

impl FullLog for ChanceLog {
    fn staged(&mut self) -> Option<&mut dyn StagedLog> {
        Some(self)
    }
    fn append(&mut self, ev: &Event) {
        match ev.event_kind() {
            Some(EventKind::Shuffle) => {
                let order = self.staged.take().unwrap_or_default();
                self.shuffles += 1;
                self.rows.push(Row::Shuffle(ShuffleRec {
                    seat: ev.seat(),
                    order,
                    before: None,
                }));
            }
            Some(EventKind::Draw) if ev.a != 0 => {
                self.rows.push(Row::Lib(LibOp::Top(ev.seat())));
            }
            Some(EventKind::PushSpell) => {
                let slot = ObjRef::from_u32(ev.a).slot;
                self.rows.push(Row::Lib(LibOp::Out(slot)));
            }
            Some(EventKind::ZoneMove) => {
                let (to, pos) = zone::unpack_dest(ev.c());
                let slot = ObjRef::from_u32(ev.a).slot;
                self.rows.push(Row::Lib(LibOp::Move(slot, to, pos)));
            }
            Some(EventKind::Chance) => {
                self.chances += 1;
                self.rows.push(Row::Chance);
            }
            _ => {}
        }
    }
    fn mark(&self) -> FullMark {
        FullMark {
            ring_tail: self.tail(),
            chain_hash: 0,
        }
    }
    fn check(&self, mark: FullMark) -> Result<(), FullLogError> {
        let tail = self.tail();
        if mark.ring_tail > tail {
            return Err(FullLogError::Ahead {
                mark: mark.ring_tail,
                tail,
            });
        }
        Ok(())
    }
    fn restore(&mut self, mark: FullMark) -> Result<(), FullLogError> {
        self.check(mark)?;
        let keep = mark.ring_tail.saturating_sub(self.base) as usize;
        for r in self.rows.drain(keep.min(self.rows.len())..) {
            match r {
                Row::Shuffle(_) => self.shuffles -= 1,
                Row::Chance => self.chances -= 1,
                Row::Lib(_) => {}
            }
        }
        self.staged = None;
        Ok(())
    }
}

impl StagedLog for ChanceLog {
    fn stage(&mut self, ev: &Event, words: &[u16]) {
        // Only a `Shuffle`'s order matters here; the other staged payloads
        // (frame bodies, records) are not copied.
        if ev.event_kind() == Some(EventKind::Shuffle) {
            self.staged = Some(words.to_vec());
        }
    }
}

/// `R\t<game>\t<k>\t<seat>\t<len>\t<perm>[\t<refs>]`: one shuffle result as a
/// side record (never in the digest). `perm` is comma-separated decimal old
/// positions, empty for an empty library. `refs`, when the leader knows its
/// library as the shuffle found it, names each old position's card by its
/// canonical ref (top first, decimal), so the follower applies `perm` to the
/// leader's order and not to its own.
pub fn r_line(game: u32, k: u32, rec: &ShuffleRec, refs: Option<&[u16]>) -> String {
    let perm: Vec<String> = rec.order.iter().map(u16::to_string).collect();
    let mut line = format!(
        "R\t{game}\t{k}\t{}\t{}\t{}",
        rec.seat,
        rec.order.len(),
        perm.join(",")
    );
    if let Some(refs) = refs {
        let refs: Vec<String> = refs.iter().map(u16::to_string).collect();
        line.push('\t');
        line.push_str(&refs.join(","));
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shuffle_ev(seat: u8) -> Event {
        Event::shuffle(0, seat, 0, gx_state::event::SourceFlag::Rng)
    }

    #[test]
    fn staged_order_rides_the_shuffle_row() {
        let mut l = ChanceLog::default();
        let ev = shuffle_ev(1);
        l.stage(&ev, &[2, 0, 1]);
        l.append(&ev);
        assert_eq!((l.shuffles(), l.chances()), (1, 0));
        let got = l.take_shuffles();
        assert_eq!(
            got,
            vec![ShuffleRec {
                seat: 1,
                order: vec![2, 0, 1],
                before: None
            }]
        );
        assert!(l.take_shuffles().is_empty());
        assert_eq!(l.shuffles(), 1);
    }

    #[test]
    fn rollback_drops_rows_after_the_mark() {
        let mut l = ChanceLog::default();
        let a = shuffle_ev(0);
        l.stage(&a, &[1, 0]);
        l.append(&a);
        let m = l.mark();
        let b = shuffle_ev(1);
        l.stage(&b, &[0]);
        l.append(&b);
        l.append(&Event::new(EventKind::Chance, 0));
        assert_eq!((l.shuffles(), l.chances()), (2, 1));
        l.restore(m).unwrap();
        assert_eq!((l.shuffles(), l.chances()), (1, 0));
        let got = l.take_shuffles();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].order, vec![1, 0]);
        // A mark past the tail is refused.
        assert!(
            l.check(FullMark {
                ring_tail: 99,
                chain_hash: 0
            })
            .is_err()
        );
    }

    #[test]
    fn clear_forgets_the_deal() {
        let mut l = ChanceLog::default();
        let a = shuffle_ev(0);
        l.stage(&a, &[0]);
        l.append(&a);
        l.append(&Event::new(EventKind::Chance, 0));
        l.clear();
        assert_eq!((l.shuffles(), l.chances()), (0, 0));
        assert!(l.take_shuffles().is_empty());
    }

    #[test]
    fn other_rows_are_ignored() {
        let mut l = ChanceLog::default();
        l.append(&Event::new(EventKind::MarkOpen, 0));
        assert_eq!((l.shuffles(), l.chances()), (0, 0));
    }

    #[test]
    fn r_line_format() {
        let r = ShuffleRec {
            seat: 1,
            order: vec![2, 0, 1],
            before: None,
        };
        assert_eq!(r_line(7, 3, &r, None), "R\t7\t3\t1\t3\t2,0,1");
        assert_eq!(
            r_line(7, 3, &r, Some(&[30, 31, 29])),
            "R\t7\t3\t1\t3\t2,0,1\t30,31,29"
        );
        let e = ShuffleRec {
            seat: 0,
            order: vec![],
            before: None,
        };
        assert_eq!(r_line(7, 3, &e, None), "R\t7\t3\t0\t0\t");
    }

    #[test]
    fn shuffle_finds_the_library_as_the_moves_left_it() {
        // Slots 10..14 are one library; a card is drawn, another set aside to
        // the bottom, the shuffle comes, and the set-aside one goes on top.
        let mut l = ChanceLog::default();
        l.set_baseline(vec![vec![10, 11, 12, 13, 14]]);
        l.append(&Event::draw(
            0,
            0,
            ObjRef {
                slot: 10,
                incarnation: 0,
            }
            .to_u32(),
        ));
        let mv = |slot: u16, pos| {
            Event::zone_move(
                0,
                ObjRef {
                    slot,
                    incarnation: 0,
                }
                .to_u32(),
                zone::pack_dest(zone::library(0), pos),
                zone::Cause::Effect,
            )
        };
        l.append(&mv(12, Pos::Bottom));
        let sh = shuffle_ev(0);
        l.stage(&sh, &[2, 0, 1, 3]);
        l.append(&sh);
        l.append(&mv(12, Pos::Top));
        let got = l.take_shuffles();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].before, Some(vec![11, 13, 14, 12]));
        assert_eq!(l.followed(), &[vec![12, 11, 13, 14]]);
    }

    #[test]
    fn a_library_of_another_length_is_not_claimed() {
        let mut l = ChanceLog::default();
        l.set_baseline(vec![vec![1, 2, 3]]);
        let sh = shuffle_ev(0);
        l.stage(&sh, &[1, 0]);
        l.append(&sh);
        assert_eq!(l.take_shuffles()[0].before, None);
    }
}
