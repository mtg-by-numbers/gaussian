//! The alternatives left out of the combinations change no answer.

use super::*;

/// A small generator, so the boards are the same in every run.
struct Dice(u32);

impl Dice {
    fn roll(&mut self, n: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 % n
    }
}

/// One source: up to six abilities, each of one or two kinds of mana.
fn source(d: &mut Dice) -> SlotYield {
    let mut y = SlotYield::new();
    y.tap = true;
    for abil in 0..2 + d.roll(5) as u8 {
        let mut ly = LinearYield {
            words: [0; MAX_WORDS],
            len: 1 + (d.roll(4) == 0) as u8,
            total: 0,
        };
        for w in &mut ly.words[..usize::from(ly.len)] {
            let (class, n) = ((d.roll(5) == 0) as u8, 1 + d.roll(2) as u8);
            *w = unit::word(unit::key(class, d.roll(4) as u8, unit::GENERIC), n);
            ly.total += u16::from(n);
        }
        y.note(abil, Some(ly));
    }
    y
}

/// What one source does in a plan: the ability it uses and the mana that makes; `None` when it is not used.
type Used = Option<(u8, Vec<u32>)>;

/// The set of sources that pay for `pips` and the mana each of them makes, with alternatives left out or not.
fn answer(ys: &[SlotYield], pips: &[u8; 8], prune: bool) -> Option<Vec<Used>> {
    let (mut multi, mut cands) = (Multi::new(), Vec::new());
    for (i, y) in ys.iter().enumerate() {
        let mut y = *y;
        y.prune(prune.then_some(pips));
        let kept = y.n as u32 - y.left_out.count_ones();
        let m = multi.n;
        for (to, a) in multi.cand[m].iter_mut().zip(&y.alts[..y.n]) {
            let words = &a.words[..usize::from(a.len)];
            *to = PlanCand::fixed(i as u32, i % 2 == 1, words, a.abil).unwrap();
        }
        (multi.at[m], multi.na[m], multi.left_out[m]) = (i, y.n, y.left_out);
        (multi.n, multi.combos) = (m + 1, multi.combos * kept);
        cands.push(multi.cand[m][0]);
    }
    let mut chosen = vec![false; cands.len()];
    let pool = [0; unit::CELLS];
    best_over(&pool, pips, &mut cands, &mut chosen, &multi, 0b1)?;
    let made = cands.iter().zip(chosen).map(|(c, on)| match &c.yield_ {
        plan::Yield::Fixed { words, len, abil } if on => {
            Some((*abil, words[..usize::from(*len)].to_vec()))
        }
        _ => None,
    });
    Some(made.collect())
}

/// CR 601.2g: which sources pay, and which ability each uses, is what the search over all combinations finds.
#[test]
fn leaving_out_weaker_abilities_changes_no_answer() {
    let mut d = Dice(0x9e37_79b9);
    let (mut paid, mut left_out) = (0, 0);
    for _ in 0..3000 {
        let ys: Vec<_> = (0..1 + d.roll(4)).map(|_| source(&mut d)).collect();
        let mut pips = [0u8; 8];
        for _ in 0..1 + d.roll(3) {
            pips[d.roll(4) as usize] += 1;
        }
        pips[GENERIC] = d.roll(4) as u8;
        let all = answer(&ys, &pips, false);
        assert_eq!(answer(&ys, &pips, true), all, "{pips:?}");
        paid += u32::from(all.is_some());
        for mut y in ys {
            y.prune(Some(&pips));
            left_out += y.left_out.count_ones();
        }
    }
    assert!(paid > 1000 && left_out > 3000, "{paid} {left_out}");
}

/// A source of one unit for each of the types in `made`, an ability each.
fn each(made: impl Iterator<Item = u8>) -> SlotYield {
    let mut y = SlotYield::new();
    for (abil, t) in made.enumerate() {
        let mut ly = LinearYield {
            words: [0; MAX_WORDS],
            len: 1,
            total: 1,
        };
        ly.words[0] = unit::word(unit::key(0, t, unit::GENERIC), 1);
        y.note(abil as u8, Some(ly));
    }
    y
}

/// CR 601.2g: thirty abilities granted alike are read as the few kinds they are, the lowest ability of each kind; more
/// kinds than fit are not read.
#[test]
fn abilities_that_add_the_same_do_not_fill_the_list() {
    let y = each((0..30).map(|i| if i < 18 { 0 } else { (i % 4) as u8 }));
    assert!(y.all_proved());
    let mut first = [None; 4];
    for a in &y.alts[..y.n] {
        first[usize::from(unit::ty(unit::key_of(a.words[0])))].get_or_insert(a.abil);
    }
    assert_eq!(first, [Some(0), Some(21), Some(18), Some(19)]);
    assert!(y.alts[..y.n].windows(2).all(|w| w[0].abil < w[1].abil));
}

/// Seventeen abilities of different yields are more than the plan holds: it says so.
#[test]
fn more_kinds_than_fit_are_not_proved() {
    let mut y = SlotYield::new();
    for abil in 0..=MAX_ALTS as u8 {
        let mut ly = LinearYield {
            words: [0; MAX_WORDS],
            len: 1,
            total: 1 + u16::from(abil),
        };
        ly.words[0] = unit::word(unit::key(0, 0, unit::GENERIC), 1 + abil);
        y.note(abil, Some(ly));
    }
    assert!(!y.all_proved());
}
