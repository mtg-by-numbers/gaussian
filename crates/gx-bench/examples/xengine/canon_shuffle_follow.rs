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
//! the library the partner's record ends in, card for card ([`Origins`]), also
//! when cards went into the library before the shuffle or on top after it. A
//! shuffle with no record keeps gaussian's own draw. Cards put on the bottom
//! in a random order (`R … b`, CR 401.4) are followed the same way: the cards
//! at the bottom take the partner's order ([`bottom_order`]). Coin flips
//! (`R … f`, CR 705.1, 705.2) are answered in order when the step runs again
//! (`canon_chance_step.rs`). This lives in the driver only.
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
    /// The bottom orders, kept the same way.
    bottoms: Vec<((u32, u8, u32), Supplied)>,
    /// The cards that went from a hand to a graveyard (`R … c`), the same way.
    discards: Vec<((u32, u8, u32), Supplied)>,
    /// Coin flips (`R … f`), as `((game, k), (seat, bit))` in file order
    /// (`0` heads/won, `1` tails/lost; CR 705.1, 705.2).
    flips: Vec<((u32, u32), (u8, u8))>,
    /// The partner's `CHOOSE` decisions with no purpose, as `(game, k, seat)`:
    /// the choices of something that resolves.
    choices: Vec<(u32, u32, u8)>,
}

impl ShuffleScript {
    /// Reads every shuffle, bottom, discard and coin-flip record of a trace;
    /// other lines are skipped. A malformed `R` line is an error.
    pub fn parse(text: &str) -> Result<Self, String> {
        let (mut rows, mut bottoms, mut discards) = (Vec::new(), Vec::new(), Vec::new());
        let (mut flips, mut choices) = (Vec::new(), Vec::new());
        for (n, line) in text.lines().enumerate() {
            let f: Vec<&str> = line.split('\t').collect();
            if let ["D", game, k, seat, "4", "0000000000000000", ..] = f[..]
                && let (Ok(game), Ok(k), Ok(seat)) = (game.parse(), k.parse(), seat.parse())
            {
                choices.push((game, k, seat));
            }
            if f.first() != Some(&"R") {
                continue;
            }
            let bad = || format!("line {}: bad shuffle record", n + 1);
            // `b`: cards put on the bottom; `c`: cards discarded.
            let mark = (f.len() == 8).then(|| f[7]);
            let marked = matches!(mark, Some("b" | "c"));
            if !marked && !(6..=7).contains(&f.len()) {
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
            let seat = u8::try_from(seat).map_err(|_| bad())?;
            let perm = list(f[5])?;
            // `f`: coin-flip bits (`0` heads/won, `1` tails/lost; CR 705.1, 705.2).
            if f.len() == 7 && f[6] == "f" {
                if len == 0 || perm.len() != len as usize || perm.iter().any(|&b| b > 1) {
                    return Err(bad());
                }
                for bit in perm {
                    flips.push(((game, k), (seat, bit as u8)));
                }
                continue;
            }
            let refs = f.get(6).map_or(Ok(Vec::new()), |w| list(w))?;
            let mut seen = vec![false; perm.len()];
            let is_perm = perm.iter().all(|&p| {
                seen.get_mut(usize::from(p))
                    .is_some_and(|s| !std::mem::replace(s, true))
            });
            if !is_perm
                || perm.len() != len as usize
                || !(refs.is_empty() || refs.len() == perm.len())
                || (marked && refs.is_empty())
            {
                return Err(bad());
            }
            let to = match mark {
                Some("c") => &mut discards,
                Some(_) => &mut bottoms,
                None => &mut rows,
            };
            to.push(((game, seat, k), Supplied { perm, refs }));
        }
        rows.sort_by_key(|r| r.0);
        bottoms.sort_by_key(|r| r.0);
        discards.sort_by_key(|r| r.0);
        flips.sort_by_key(|r| r.0);
        Ok(Self {
            rows,
            bottoms,
            discards,
            flips,
            choices,
        })
    }

    /// The decision whose records hold `seat`'s shuffle before decision `k`:
    /// `k`, or a later one when `k` has none and only other seats chose between
    /// ("each player searches their library ..., then shuffles": one engine
    /// shuffles after each search, the other after all of them; CR 101.4).
    fn decision_of(&self, game: u32, seat: u8, k: u32) -> u32 {
        let has = |k: &u32| of_key(&self.rows, (game, seat, *k)).next().is_some();
        let others = |k: u32| {
            let at = self.choices.partition_point(|c| (c.0, c.1) < (game, k));
            self.choices
                .get(at)
                .is_some_and(|c| (c.0, c.1) == (game, k) && c.2 != seat)
        };
        let later = (k + 1..k + 8).take_while(|&j| others(j - 1)).find(has);
        if has(&k) { k } else { later.unwrap_or(k) }
    }

    /// The `nth` record for `seat`'s shuffle before decision `k` of `game`.
    pub fn get(&self, game: u32, seat: u8, k: u32, nth: usize) -> Option<&Supplied> {
        let key = (game, seat, k);
        let at = self.rows.partition_point(|r| r.0 < key);
        self.rows.get(at + nth).filter(|r| r.0 == key).map(|r| &r.1)
    }

    /// The coin flips recorded before decision `k` of `game`, in file order,
    /// each as `(seat, bit)` (`0` heads/won, `1` tails/lost; CR 705.1, 705.2).
    pub fn flips(&self, game: u32, k: u32) -> impl Iterator<Item = (u8, u8)> + '_ {
        let key = (game, k);
        let at = self.flips.partition_point(|r| r.0 < key);
        self.flips[at..]
            .iter()
            .take_while(move |r| r.0 == key)
            .map(|r| r.1)
    }

    /// The bottom record of the cards `refs`, listed as `seat`'s library held them, that `seat` put there
    /// before decision `k` of `game`: the last, after which nothing moved them. A record names the fewest
    /// cards at the bottom without which the rest of the library lies in its old order, so of a random order
    /// it can miss the highest: those are put above it, as they lay.
    fn bottom(&self, game: u32, seat: u8, k: u32, refs: &[u16]) -> Option<Supplied> {
        let holds = |s: &&Supplied| s.refs.iter().all(|r| refs.contains(r));
        let rows = || of_key(&self.bottoms, (game, seat, k));
        let same = rows().filter(|s| s.refs.len() == refs.len() && holds(s));
        let last = same.last().or_else(|| rows().last().filter(holds))?;
        let missed = refs.iter().copied().filter(|r| !last.refs.contains(r));
        let mut whole: Vec<u16> = missed.collect();
        let n = u16::try_from(whole.len()).ok()?;
        let perm = (0..n).chain(last.perm.iter().map(|p| p + n)).collect();
        whole.extend_from_slice(&last.refs);
        Some(Supplied { perm, refs: whole })
    }
}

/// The records of `key` in `rows`.
fn of_key(
    rows: &[((u32, u8, u32), Supplied)],
    key: (u32, u8, u32),
) -> impl Iterator<Item = &Supplied> {
    let at = rows.partition_point(|r| r.0 < key);
    rows[at..]
        .iter()
        .take_while(move |r| r.0 == key)
        .map(|r| &r.1)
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
            flip_seen: None,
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
    /// `(k, flips consumed)` before decision `k`: a second step before the
    /// same decision continues where the first left off.
    flip_seen: Option<(u32, usize)>,
}

impl ShuffleFollow {
    /// The record for the next shuffle of `seat`'s library before decision
    /// `k`, when the script has one.
    pub fn take(&mut self, seat: u8, k: u32) -> Option<Supplied> {
        let k = self.script.decision_of(self.game, seat, k);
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

    /// Every shuffle record of `seat` before decision `k`; none is taken.
    pub fn shuffles(&self, seat: u8, k: u32) -> Vec<Supplied> {
        let k = self.script.decision_of(self.game, seat, k);
        of_key(&self.script.rows, (self.game, seat, k))
            .cloned()
            .collect()
    }

    /// Those of [`Self::shuffles`] that no shuffle has taken yet.
    pub fn shuffles_left(&self, seat: u8, k: u32) -> Vec<Supplied> {
        let at = self.script.decision_of(self.game, seat, k);
        let taken = self.seen.iter().find(|e| e.0 == seat && e.1 == at);
        let mut left = self.shuffles(seat, k);
        left.drain(..taken.map_or(0, |e| e.2).min(left.len()));
        left
    }

    /// The cards of `seat` that went from hand to graveyard before decision `k`,
    /// the first put there first.
    pub fn discards(&self, seat: u8, k: u32) -> Vec<u16> {
        of_key(&self.script.discards, (self.game, seat, k))
            .flat_map(|s| s.refs.iter().copied())
            .collect()
    }

    fn flips_skip(&self, k: u32) -> usize {
        match self.flip_seen {
            Some((at, n)) if at == k => n,
            _ => 0,
        }
    }

    /// The coin flips not yet consumed before decision `k`, in order, each as
    /// `(seat, bit)` (`0` heads/won, `1` tails/lost; CR 705.1, 705.2).
    pub fn flips(&self, k: u32) -> Vec<(u8, u8)> {
        self.script
            .flips(self.game, k)
            .skip(self.flips_skip(k))
            .collect()
    }

    /// Marks `n` coin flips before decision `k` as consumed by a step that
    /// succeeded with them.
    pub fn take_flips(&mut self, k: u32, n: usize) {
        if n == 0 {
            return;
        }
        self.flip_seen = Some((k, self.flips_skip(k) + n));
    }

    /// Whether a shuffle, discard or unconsumed coin flip is on record before
    /// decision `k`.
    pub fn any(&self, k: u32) -> bool {
        if self
            .script
            .flips(self.game, k)
            .nth(self.flips_skip(k))
            .is_some()
        {
            return true;
        }
        (0..8).any(|s| {
            let key = (self.game, s, k);
            of_key(&self.script.rows, key).next().is_some()
                || of_key(&self.script.discards, key).next().is_some()
        })
    }

    /// The partner's order of the cards `refs` that `seat` put on the bottom
    /// before decision `k`, when the script has one.
    pub fn bottom(&self, seat: u8, k: u32, refs: &[u16]) -> Option<Supplied> {
        self.script.bottom(self.game, seat, k, refs)
    }
}

/// The re-order that puts the bottom cards of a library in the partner's order
/// `theirs`: `library` is the library by ref, top first, as it stands, and entry
/// `j` of the result the current position of the card that goes to `j`. `None`
/// when the record's cards are not the ones at the bottom.
pub fn bottom_order(library: &[u16], theirs: &Supplied) -> Option<Vec<u16>> {
    let top = library.len().checked_sub(theirs.perm.len())?;
    let moved = theirs.perm.iter().map(|&p| {
        let r = theirs.refs.get(usize::from(p))?;
        let i = library[top..].iter().position(|c| c == r)?;
        u16::try_from(top + i).ok()
    });
    (0..top)
        .map(|i| u16::try_from(i).ok())
        .chain(moved)
        .collect()
}

/// Where the cards of a step's shuffles came from. The `Shuffle` fold moves card contents between slots, so
/// after one a slot holds the card that stood in another: `of` names the slot each card stood in when the step
/// began, which is what both engines' refs name. Tracked only while a partner is followed.
#[derive(Debug, Default)]
pub struct Origins {
    /// `(slot, where its card stood)`; a slot not listed kept its card.
    moved: Vec<(u16, u16)>,
    /// Slots put into a library since its last shuffle: their places are known.
    placed: Vec<u16>,
    /// A shuffle whose library the log could not follow: nothing is known.
    lost: bool,
}

impl Origins {
    pub fn clear(&mut self) {
        self.moved.clear();
        self.placed.clear();
        self.lost = false;
    }

    /// The slot the card now in `slot` stood in when the step began.
    pub fn of(&self, slot: u16) -> u16 {
        self.moved
            .iter()
            .find(|m| m.0 == slot)
            .map_or(slot, |m| m.1)
    }

    /// A shuffle of the library that held the slots `before`, top first
    /// (`order[j]` the old position of the card now at `j`).
    pub fn shuffled(&mut self, before: Option<&[u16]>, order: &[u16]) {
        let Some(b) = before.filter(|b| b.len() == order.len()) else {
            self.lost = true;
            return;
        };
        let now: Vec<(u16, u16)> = b
            .iter()
            .zip(order)
            .filter_map(|(&s, &o)| Some((s, self.of(*b.get(usize::from(o))?))))
            .collect();
        self.moved.retain(|m| !b.contains(&m.0));
        self.moved.extend(now);
        self.placed.retain(|s| !b.contains(s));
    }

    /// `slot` was put into a library at a stated place.
    pub fn place(&mut self, slot: u16) {
        self.placed.push(slot);
    }

    /// The re-order that turns the library `slots` (top first, as it stands
    /// now) into the one that holds the cards `want`: entry `j` is the current
    /// position of the card that goes to `j`. `None` when they are not the same
    /// cards, or when a card put there since the shuffle would move.
    pub fn correction(&self, slots: &[u16], want: &[u16]) -> Option<Vec<u16>> {
        if self.lost || want.len() != slots.len() {
            return None;
        }
        let mut held: Vec<Option<u16>> = slots.iter().map(|&s| Some(self.of(s))).collect();
        want.iter()
            .enumerate()
            .map(|(j, &w)| {
                let i = held.iter().position(|&h| h == Some(w))?;
                held[i] = None;
                let still = i == j || !self.placed.contains(&slots[i]);
                still.then_some(i as u16)
            })
            .collect()
    }
}

/// The library the partner's records of one step leave, top first: each card
/// as the slot it stood in when the step began, and the refs the partner gives
/// the positions (`None` when its last record names none). `named` is
/// gaussian's ref of each such slot, `found` the library as gaussian's first
/// shuffle of the step found it, which an unnamed record permutes. A record
/// relabels its library by position, so the next one uses the new names.
pub fn partner_library(
    lines: &[Supplied],
    named: &[(u16, u16)],
    found: Option<&[u16]>,
) -> Option<(Vec<u16>, Option<Vec<u16>>)> {
    let mut named = named.to_vec();
    let mut cards = found.map(<[u16]>::to_vec);
    let mut labels = None;
    for s in lines {
        let is_named = !s.refs.is_empty();
        let old: Vec<u16> = if is_named {
            let slot = |r: &u16| named.iter().find(|n| n.0 == *r).map(|n| n.1);
            s.refs.iter().map(slot).collect::<Option<_>>()?
        } else {
            cards.take().filter(|c| c.len() == s.perm.len())?
        };
        let now: Vec<u16> = s.perm.iter().map(|&p| old[usize::from(p)]).collect();
        if is_named {
            named.retain(|n| !now.contains(&n.1));
            named.extend(s.refs.iter().copied().zip(now.iter().copied()));
        }
        labels = is_named.then(|| s.refs.clone());
        cards = Some(now);
    }
    cards.map(|c| (c, labels))
}

/// Puts the tokens among `stood`, the cards of a library, under the partner's library `want`: they
/// are still there when a step ends before they cease to exist, and nobody looks at them (CR 111.7,
/// 704.5d).
pub fn tokens_below(want: &mut Vec<u16>, stood: &[u16], token: impl Fn(u16) -> bool) {
    for &s in stood {
        if token(s) && !want.contains(&s) {
            want.push(s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRACE: &str = "D\t7\t2\t0\t1\t0\t0\t0\t0\n\
                         R\t7\t3\t1\t3\t2,0,1\t16,17,18\n\
                         R\t7\t3\t1\t3\t1,2,0\n\
                         R\t7\t3\t0\t2\t1,0\t1,2\tb\n\
                         R\t7\t5\t1\t2\t0,1\t21,19\tc\n";

    #[test]
    fn records_are_taken_by_game_seat_and_decision() {
        install(Some(ShuffleScript::parse(TRACE).unwrap()));
        let mut f = armed(7).unwrap();
        assert_eq!(f.take(1, 3).unwrap().perm, [2, 0, 1]);
        assert_eq!(f.take(1, 3).unwrap().perm, [1, 2, 0]);
        assert!(f.shuffles_left(1, 3).is_empty());
        assert_eq!(f.take(1, 3), None);
        // A bottom order is no shuffle; another decision or game has neither.
        assert_eq!(f.take(0, 3), None);
        assert_eq!(f.bottom(0, 3, &[2, 1]).unwrap().perm, [1, 0]);
        assert_eq!(f.bottom(0, 3, &[1, 5]), None);
        assert_eq!(f.bottom(0, 4, &[1, 2]), None);
        // The record misses card 7, the highest of the three: it stays above them.
        assert_eq!(
            f.bottom(0, 3, &[1, 7, 2]),
            Some(supplied(&[0, 2, 1], &[7, 1, 2]))
        );
        assert_eq!(f.take(1, 4), None);
        assert_eq!(armed(8).unwrap().take(1, 3), None);
        // Discarded cards come in the order they were discarded.
        assert_eq!(f.discards(1, 5), [21, 19]);
        assert_eq!((f.discards(0, 5), f.discards(1, 3)), (vec![], vec![]));
        assert_eq!(f.take(1, 5), None);
        assert_eq!(f.shuffles(1, 3).len(), 2);
        let mut again = armed(7).unwrap();
        again.take(1, 3);
        assert_eq!(again.shuffles_left(1, 3)[0].perm, [1, 2, 0]);
        assert_eq!([f.any(3), f.any(4), f.any(5)], [true, false, true]);
        install(None);
        assert!(armed(7).is_none());
    }

    /// "Each player searches, then shuffles": the partner's shuffles stand after
    /// the last search, gaussian's after each player's own.
    #[test]
    fn a_shuffle_the_partner_makes_after_other_seats_chose_is_found() {
        let d = |k: u32, seat: u8| format!("D\t7\t{k}\t{seat}\t4\t0000000000000000\t2\n");
        let r = |seat: u8, p: &str| format!("R\t7\t40\t{seat}\t2\t{p}\t1,2\n");
        let text = d(38, 0) + &d(39, 1) + &r(0, "1,0") + &r(1, "0,1");
        install(Some(ShuffleScript::parse(&text).unwrap()));
        let mut f = armed(7).unwrap();
        assert_eq!(f.take(0, 38), None, "seat 0 chose at 38 itself");
        assert_eq!(f.take(0, 39).unwrap().perm, [1, 0]);
        assert_eq!(f.take(0, 40), None, "each record is taken once");
        assert_eq!(f.take(1, 39), None, "seat 1 chose at 39 itself");
        assert_eq!(f.take(1, 40).unwrap().perm, [0, 1]);
        install(None);
    }

    /// Cards put on the bottom take the partner's order; the rest stays.
    #[test]
    fn the_bottom_cards_take_the_partner_order() {
        let theirs = supplied(&[2, 0, 1], &[18, 19, 20]);
        let end = |library: &[u16]| bottom_order(library, &theirs);
        assert_eq!(end(&[16, 17, 18, 19, 20]).unwrap(), [0, 1, 4, 2, 3]);
        assert_eq!(end(&[16, 17, 20, 18, 19]).unwrap(), [0, 1, 2, 3, 4]);
        assert_eq!(end(&[18, 16, 17, 19, 20]), None, "not at the bottom");
        assert_eq!(end(&[19, 20]), None, "too few cards");
    }

    fn supplied(perm: &[u16], refs: &[u16]) -> Supplied {
        Supplied {
            perm: perm.to_vec(),
            refs: refs.to_vec(),
        }
    }

    /// The library `slots` ends in under `lines`, by where each card stood.
    fn ends(
        o: &Origins,
        slots: &[u16],
        lines: &[Supplied],
        named: &[(u16, u16)],
    ) -> Option<Vec<u16>> {
        let (want, _) = partner_library(lines, named, Some(&[10, 11, 12]))?;
        let c = o.correction(slots, &want)?;
        Some(c.iter().map(|&i| o.of(slots[usize::from(i)])).collect())
    }

    /// A token shuffled in lies under the partner's cards, and only a token does.
    #[test]
    fn a_token_not_yet_gone_lies_under_the_partner_library() {
        let o = Origins::default();
        let (slots, token) = ([10, 50, 11, 12], |s| s == 50);
        let mut want = vec![12, 10, 11];
        assert_eq!(o.correction(&slots, &want), None);
        tokens_below(&mut want, &slots, token);
        assert_eq!(want, [12, 10, 11, 50]);
        assert_eq!(o.correction(&slots, &want).unwrap(), [3, 0, 2, 1]);
        tokens_below(&mut want, &slots, token);
        assert_eq!(want.len(), 4, "once");
        let mut short = vec![12, 10];
        tokens_below(&mut short, &slots, token);
        assert_eq!(o.correction(&slots, &short), None, "a card is missing");
    }

    const NAMED: [(u16, u16); 4] = [(16, 10), (17, 11), (18, 12), (19, 40)];

    #[test]
    fn the_own_order_becomes_the_partner_order() {
        let mut o = Origins::default();
        o.shuffled(Some(&[10, 11, 12]), &[1, 2, 0]);
        let end = |lines: &[Supplied]| ends(&o, &[10, 11, 12], lines, &NAMED);
        assert_eq!(end(&[supplied(&[2, 0, 1], &[])]).unwrap(), [12, 10, 11]);
        // By ref, whatever order the partner listed the old library in.
        let by_ref = supplied(&[0, 1, 2], &[18, 16, 17]);
        assert_eq!(end(std::slice::from_ref(&by_ref)).unwrap(), [12, 10, 11]);
        // A second record names the library as the first one left it.
        let again = supplied(&[1, 0, 2], &[18, 16, 17]);
        assert_eq!(end(&[by_ref, again]).unwrap(), [10, 12, 11]);
        // A card gaussian did not hold, or another length, does not fit.
        assert_eq!(end(&[supplied(&[0, 1, 2], &[18, 16, 99])]), None);
        assert_eq!(end(&[supplied(&[0, 1, 2], &[18, 16, 19])]), None);
        assert_eq!(end(&[supplied(&[1, 0], &[])]), None);
    }

    /// A card put on top after the shuffle, and a card shuffled in from outside
    /// the library (CR 701.24b, 701.24c).
    #[test]
    fn cards_moved_around_a_shuffle_are_followed() {
        let mut o = Origins::default();
        o.shuffled(Some(&[10, 11, 12]), &[1, 2, 0]);
        // Slot 11 holds the card of slot 12: put on top, it stays there.
        o.place(11);
        let top = [11, 10, 12];
        let fits = supplied(&[2, 1, 0], &[16, 17, 18]);
        assert_eq!(ends(&o, &top, &[fits], &NAMED).unwrap(), [12, 11, 10]);
        let other = supplied(&[0, 1, 2], &[16, 17, 18]);
        assert_eq!(ends(&o, &top, &[other], &NAMED), None);
        // Slot 40 comes in and the library is shuffled again: nothing is placed.
        o.place(40);
        o.shuffled(Some(&[40, 11, 10, 12]), &[3, 2, 1, 0]);
        let four = [40, 11, 10, 12];
        let all = supplied(&[3, 0, 2, 1], &[19, 16, 17, 18]);
        assert_eq!(ends(&o, &four, &[all], &NAMED).unwrap(), [12, 40, 11, 10]);
        o.shuffled(None, &[0]);
        let same = supplied(&[0, 1, 2, 3], &[19, 16, 17, 18]);
        assert_eq!(ends(&o, &four, &[same], &NAMED), None);
    }

    #[test]
    fn malformed_records_are_refused() {
        assert!(ShuffleScript::parse("R\t7\t3\t1\t3\t2,2,1").is_err());
        assert!(ShuffleScript::parse("R\t7\t3\t1\t2\t1,0\t16").is_err());
        assert!(ShuffleScript::parse("R\t7\t3\t1\t1\t2\tf").is_err());
        assert!(ShuffleScript::parse("R\t7\t3\t1\t0\t\tf").is_err());
        assert!(ShuffleScript::parse("R\t7\t3\t1\t2\t0\tf").is_err());
        assert!(
            ShuffleScript::parse("R\t7\t3\t1\t0\t")
                .unwrap()
                .get(7, 1, 3, 0)
                .is_some()
        );
    }

    #[test]
    fn flip_records_are_accepted_alongside_old_r_records() {
        let trace = "R\t7\t3\t1\t3\t2,0,1\t16,18,19\n\
                     R\t7\t21\t1\t1\t0\tf\n\
                     R\t7\t21\t0\t2\t1,0\tf\n\
                     R\t7\t25\t1\t1\t1\tf\n";
        let parsed = ShuffleScript::parse(trace).expect("flip records alongside shuffle");
        assert!(parsed.get(7, 1, 3, 0).is_some());
        assert_eq!(
            parsed.flips(7, 21).collect::<Vec<_>>(),
            [(1, 0), (0, 1), (0, 0)]
        );
        assert_eq!(parsed.flips(7, 25).collect::<Vec<_>>(), [(1, 1)]);
        assert_eq!(parsed.flips(8, 21).count(), 0);
        install(Some(parsed));
        let mut f = armed(7).unwrap();
        assert!(f.any(21));
        assert!(!f.any(22));
        assert_eq!(f.flips(21), [(1, 0), (0, 1), (0, 0)]);
        f.take_flips(21, 1);
        assert!(f.any(21));
        assert_eq!(f.flips(21), [(0, 1), (0, 0)]);
        f.take_flips(21, 2);
        assert!(!f.any(21));
        assert!(f.flips(21).is_empty());
        assert!(f.any(25));
        assert_eq!(f.flips(25), [(1, 1)]);
        install(None);
    }
}
