//! A partner's post-deal shuffles that gaussian follows (`--shuffles FILE`;
//! #3733).
//!
//! An engine that rebuilds its library from its own history cannot be handed
//! an order, so for library shuffles after the deal the direction is reversed:
//! the partner's driver writes each shuffle it made as an `R` record
//! (`crate::canon_chance::r_line`'s format, CR 701.24a) and gaussian applies
//! that order at the same chance point: the chance check that writes its own
//! `R` record for the shuffle of the same seat's library before decision `k`
//! of the same game (`CanonSession::check_chance`). The engine's fold checks
//! an `Rng` row's order against its own generator, so the draw itself cannot
//! be replaced from the driver: the check re-orders the library with a
//! `Tape` shuffle row instead, before any decision sees it, and the result is
//! the partner's order applied to the library as the shuffle found it. A
//! shuffle with no record keeps gaussian's own draw. Bottom orders (`R … b`,
//! CR 401.4) are not followed. This lives in the driver only.
//!
//! The file is read once per run and kept per thread ([`install`]); a game
//! arms its own follower after the deal ([`armed`]).

use std::cell::RefCell;
use std::rc::Rc;

/// One followed shuffle: the order (`perm[j]` the old position of the card now
/// at `j`) and, when the record names them, the partner's refs of the cards at
/// each old position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Supplied {
    pub perm: Vec<u16>,
    pub refs: Vec<u16>,
}

/// The `R` records of a partner trace, sorted by `(game, seat, k)`, records
/// with the same key kept in file order.
#[derive(Debug, Default)]
pub struct ShuffleScript {
    rows: Vec<((u32, u8, u32), Supplied)>,
}

impl ShuffleScript {
    /// Reads every shuffle record of a trace; other lines, and bottom orders,
    /// are skipped. A malformed `R` line is an error.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut rows = Vec::new();
        for (n, line) in text.lines().enumerate() {
            let f: Vec<&str> = line.split('\t').collect();
            if f.first() != Some(&"R") || f.len() == 8 {
                continue;
            }
            let bad = || format!("line {}: bad shuffle record", n + 1);
            if !(6..=7).contains(&f.len()) {
                return Err(bad());
            }
            let num = |w: &str| w.parse::<u32>().map_err(|_| bad());
            let list = |w: &str| -> Result<Vec<u16>, String> {
                if w.is_empty() {
                    return Ok(Vec::new());
                }
                w.split(',')
                    .map(|x| x.parse::<u16>().map_err(|_| bad()))
                    .collect()
            };
            let (game, k, seat, len) = (num(f[1])?, num(f[2])?, num(f[3])?, num(f[4])?);
            let perm = list(f[5])?;
            let refs = f.get(6).map_or(Ok(Vec::new()), |w| list(w))?;
            let mut seen = vec![false; perm.len()];
            let is_perm = perm.iter().all(|&p| {
                seen.get_mut(usize::from(p))
                    .is_some_and(|s| !std::mem::replace(s, true))
            });
            let seat = u8::try_from(seat).map_err(|_| bad())?;
            if !is_perm
                || perm.len() != len as usize
                || !(refs.is_empty() || refs.len() == perm.len())
            {
                return Err(bad());
            }
            rows.push(((game, seat, k), Supplied { perm, refs }));
        }
        rows.sort_by_key(|r| r.0);
        Ok(Self { rows })
    }

    /// The `nth` record for `seat`'s shuffle before decision `k` of `game`.
    pub fn get(&self, game: u32, seat: u8, k: u32, nth: usize) -> Option<&Supplied> {
        let key = (game, seat, k);
        let at = self.rows.partition_point(|r| r.0 < key);
        self.rows.get(at + nth).filter(|r| r.0 == key).map(|r| &r.1)
    }
}

thread_local! {
    static SCRIPT: RefCell<Option<Rc<ShuffleScript>>> = const { RefCell::new(None) };
}

/// Sets (or clears) the shuffles this thread's games follow.
pub fn install(script: Option<ShuffleScript>) {
    SCRIPT.with(|s| *s.borrow_mut() = script.map(Rc::new));
}

/// The follower of `game`, when a script is installed.
pub fn armed(game: u32) -> Option<ShuffleFollow> {
    SCRIPT
        .with(|s| s.borrow().clone())
        .map(|script| ShuffleFollow {
            script,
            game,
            seen: Vec::new(),
        })
}

/// One game's follower.
#[derive(Debug)]
pub struct ShuffleFollow {
    script: Rc<ShuffleScript>,
    game: u32,
    /// `(seat, k, shuffles seen)`: which record a second shuffle of the same
    /// seat before the same decision takes.
    seen: Vec<(u8, u32, usize)>,
}

impl ShuffleFollow {
    /// The record for the next shuffle of `seat`'s library before decision
    /// `k`, when the script has one.
    pub fn take(&mut self, seat: u8, k: u32) -> Option<Supplied> {
        let nth = match self.seen.iter_mut().find(|e| e.0 == seat && e.1 == k) {
            Some(e) => {
                e.2 += 1;
                e.2 - 1
            }
            None => {
                self.seen.retain(|e| e.1 == k);
                self.seen.push((seat, k, 1));
                0
            }
        };
        self.script.get(self.game, seat, k, nth).cloned()
    }
}

/// The re-order that turns a library gaussian shuffled with `own` (`own[i]`
/// the old position of the card now at `i`) into the partner's order: entry
/// `j` is the current position of the card that goes to `j`. The cards are
/// matched by ref when both sides named them (`ours`: gaussian's refs of the
/// old positions), else by old position. `None` when the two do not fit.
pub fn correction(own: &[u16], s: &Supplied, ours: Option<&[u16]>) -> Option<Vec<u16>> {
    let n = own.len();
    if s.perm.len() != n {
        return None;
    }
    // The old position (in gaussian's order) of the card that goes to `j`.
    let old: Vec<usize> = match ours.filter(|o| o.len() == n && s.refs.len() == n) {
        Some(ours) => s
            .perm
            .iter()
            .map(|&p| ours.iter().position(|&r| r == s.refs[usize::from(p)]))
            .collect::<Option<_>>()?,
        None => s.perm.iter().map(|&p| usize::from(p)).collect(),
    };
    old.iter()
        .map(|&o| {
            own.iter()
                .position(|&x| usize::from(x) == o)
                .map(|i| i as u16)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRACE: &str = "D\t7\t2\t0\t1\t0\t0\t0\t0\n\
                         R\t7\t3\t1\t3\t2,0,1\t16,17,18\n\
                         R\t7\t3\t1\t3\t1,2,0\n\
                         R\t7\t3\t0\t2\t1,0\t1,2\tb\n";

    #[test]
    fn records_are_taken_by_game_seat_and_decision() {
        install(Some(ShuffleScript::parse(TRACE).unwrap()));
        let mut f = armed(7).unwrap();
        assert_eq!(f.take(1, 3).unwrap().perm, [2, 0, 1]);
        assert_eq!(f.take(1, 3).unwrap().perm, [1, 2, 0]);
        assert_eq!(f.take(1, 3), None);
        // A bottom order is not followed; nor is another decision or game.
        assert_eq!(f.take(0, 3), None);
        assert_eq!(f.take(1, 4), None);
        assert_eq!(armed(8).unwrap().take(1, 3), None);
        install(None);
        assert!(armed(7).is_none());
    }

    #[test]
    fn correction_turns_the_own_order_into_the_partner_order() {
        let s = Supplied {
            perm: vec![2, 0, 1],
            refs: vec![16, 17, 18],
        };
        // gaussian drew [1,2,0]: now at 0,1,2 stand old 1,2,0; the partner wants old 2,0,1.
        let c = correction(&[1, 2, 0], &s, None).unwrap();
        assert_eq!(c, [1, 2, 0]);
        let fin: Vec<u16> = c.iter().map(|&i| [1u16, 2, 0][usize::from(i)]).collect();
        assert_eq!(fin, s.perm);
        // By ref: gaussian held 18,16,17 before its shuffle; the partner's order is 18,16,17 by ref.
        let c = correction(&[0, 1, 2], &s, Some(&[18, 16, 17])).unwrap();
        assert_eq!(c, [0, 1, 2]);
        // A card gaussian did not hold, or another length, does not fit.
        assert_eq!(correction(&[0, 1, 2], &s, Some(&[18, 16, 99])), None);
        assert_eq!(correction(&[0, 1], &s, None), None);
    }

    #[test]
    fn malformed_records_are_refused() {
        assert!(ShuffleScript::parse("R\t7\t3\t1\t3\t2,2,1").is_err());
        assert!(ShuffleScript::parse("R\t7\t3\t1\t2\t1,0\t16").is_err());
        assert!(
            ShuffleScript::parse("R\t7\t3\t1\t0\t")
                .unwrap()
                .get(7, 1, 3, 0)
                .is_some()
        );
    }
}
