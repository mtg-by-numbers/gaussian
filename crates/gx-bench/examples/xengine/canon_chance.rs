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
//! Known gap: the leader's canonical refs are per slot (`RefTable::dealt`) and
//! the `Shuffle` fold moves card contents between slots, so after a shuffle the
//! leader's ref for a library card names the slot, not the card, while the
//! follower's follows the card. A shared shuffle therefore only compares once
//! the ref table follows the cards; until then sharing is opt-in
//! (`XENGINE_SHARE_SHUFFLES`).
//!
//! Rows staged inside a mark that is later rolled back are dropped with it:
//! `mark` is the log's length and `restore` truncates to it.

use gx_state::event::{Event, EventKind};
use gx_state::journal::{FullLog, FullLogError, FullMark, StagedLog};

/// One shuffle result: the seat whose library was shuffled and its order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShuffleRec {
    pub seat: u8,
    pub order: Vec<u16>,
}

/// One logged random row.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Row {
    Shuffle(ShuffleRec),
    Chance,
}

/// The log: random rows since the last flush, plus a staged order waiting for
/// its `Shuffle` row.
pub struct ChanceLog {
    /// Whether shuffles are shared as `R` records (`XENGINE_SHARE_SHUFFLES`
    /// set). Off, a shuffle excludes the game as any random result does: the
    /// leader's library refs follow slots, not cards, through a shuffle (see
    /// the module notes), so a shared shuffle is only comparable once they follow.
    pub share: bool,
    rows: Vec<Row>,
    /// Rows taken out by [`Self::take_shuffles`] (the mark positions count them).
    base: u64,
    staged: Option<Vec<u16>>,
    /// Shuffles ever seen and not rolled back.
    shuffles: u64,
    /// Non-shuffle `Chance` rows ever seen and not rolled back.
    chances: u64,
}

impl Default for ChanceLog {
    fn default() -> Self {
        Self {
            share: std::env::var_os("XENGINE_SHARE_SHUFFLES").is_some(),
            rows: Vec::new(),
            base: 0,
            staged: None,
            shuffles: 0,
            chances: 0,
        }
    }
}

impl ChanceLog {
    /// Forgets everything seen so far (the deal's own shuffles are shared by
    /// the start record).
    pub fn clear(&mut self) {
        self.base += self.rows.len() as u64;
        self.rows.clear();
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

    /// Takes the pending shuffles in order, leaving non-shuffle rows (they
    /// stay countable until a rollback drops them).
    pub fn take_shuffles(&mut self) -> Vec<ShuffleRec> {
        let mut out = Vec::new();
        let mut keep = Vec::new();
        for r in self.rows.drain(..) {
            match r {
                Row::Shuffle(s) => {
                    self.base += 1;
                    out.push(s);
                }
                Row::Chance => keep.push(Row::Chance),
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
                }));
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

/// `R\t<game>\t<k>\t<seat>\t<len>\t<perm>`: one shuffle result as a side
/// record (never in the digest). `perm` is comma-separated decimal old
/// positions, empty for an empty library.
pub fn r_line(game: u32, k: u32, rec: &ShuffleRec) -> String {
    let perm: Vec<String> = rec.order.iter().map(u16::to_string).collect();
    format!(
        "R\t{game}\t{k}\t{}\t{}\t{}",
        rec.seat,
        rec.order.len(),
        perm.join(",")
    )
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
                order: vec![2, 0, 1]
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
        };
        assert_eq!(r_line(7, 3, &r), "R\t7\t3\t1\t3\t2,0,1");
        let e = ShuffleRec {
            seat: 0,
            order: vec![],
        };
        assert_eq!(r_line(7, 3, &e), "R\t7\t3\t0\t0\t");
    }
}
