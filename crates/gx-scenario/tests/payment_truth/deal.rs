//! Boards dealt by a fixed seed. Board `i` of a deal has a seed of its own, so any part of a
//! deal can be dealt without the rest: the pull request check plays the first of each deal, the
//! run on main plays all, in shards.

use super::board::{Board, How, Play};
use super::cards::Cards;
use super::truth;

/// What a deal is about.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Deal {
    /// Spells beside sources that give or take life and sources of several uses.
    Life,
    /// The same, with the spell aimed at a creature that makes it cost {2} more.
    Dear,
    /// The same as `Dear`, beside creatures whose power changes while mana is made.
    Power,
    /// Abilities whose cost sacrifices something, beside sources that take the same things.
    Sacrifice,
    /// The same, beside sources that cost mana.
    Fed,
    /// Abilities whose cost has life in it, beside sources that take life.
    Lives,
    /// The payment itself: such a cost, or a spell's, paid by hand to its end.
    Pay,
    /// Abilities whose cost takes counters from among creatures or from one, beside creatures whose mana costs
    /// counters, and others that can leave with theirs.
    Counters,
}

pub const DEALS: [Deal; 8] = [
    Deal::Life,
    Deal::Dear,
    Deal::Power,
    Deal::Sacrifice,
    Deal::Fed,
    Deal::Lives,
    Deal::Pay,
    Deal::Counters,
];

const HEAL: &[&str] = &["1b3d7fce", "c0d20e66", "d33c3fbb", "a94bb381"];
const COST: &[&str] = &[
    "351091cb", "026f4a4b", "262a5d83", "2cc8c24f", "23467047", "20347559", "0fe16212",
];
const MULTI: &[&str] = &[
    "af0ad159", "e0c3c87b", "cbef6ad5", "616d6013", "8d02b297", "1861e642", "68e1f7e0", "32e5339e",
    "bdeb440d", "68ac061a", "9ea58a77", "756b4bc9", "f720f80a",
];
const PLAIN: &[&str] = &[
    "56719f6a", "b34bb2dc", "a3fb7228", "315ddc7a", "6a462a69", "0ee14128",
];
const STRONG: &[&str] = &["f720f80a", "6a462a69", "9ea58a77", "756b4bc9", "68e1f7e0"];
const POWERS: &[&str] = &[
    "128b6751", "196d6ef6", "af4b67c5", "6a462a69", "0ee14128", "08e6c786", "315ddc7a",
];
const BESIDE_POWER: &[&str] = &[
    "8d02b297", "68e1f7e0", "756b4bc9", "68ac061a", "32e5339e", "1861e642", "56719f6a", "b34bb2dc",
    "af0ad159", "1b3d7fce", "cbef6ad5",
];
const TAKERS: &[&str] = &[
    "8d02b297", "4d18bcba", "c886fa01", "c18013e4", "e05c6c80", "24472823", "68ac061a", "7779525d",
    "68954295", "2e5e0abd", "043f869d", "bdeb440d", "1861e642", "fa602f8f", "14c8f55d", "68e1f7e0",
    "32e5339e", "0677f49e", "6223b1c0", "781542b7", "64b63847", "239fea8d", "3e922661",
];
const FED: &[&str] = &["6223b1c0", "781542b7", "64b63847", "239fea8d"];
/// Hosts whose cost has life in it.
const LIFE_HOSTS: &[&str] = &["a5827d57", "a5e3ca74", "94e8b0a9", "9a691e96"];
/// One tap, one kind of mana, nothing to choose.
const TAPS: &[&str] = &[
    "56719f6a", "b34bb2dc", "a3fb7228", "05d24b0c", "23467047", "23467047", "20347559", "20347559",
    "1b3d7fce", "2e5e0abd", "27eef5c1",
];
/// Named here and not read from `cards.txt`, so that a card added there changes no dealt board.
const SPELLS: &[&str] = &[
    "6d1f8073", "333555d6", "64cf5d59", "66442396", "76558381", "a9e33138", "655a2b78", "cc7dcb89",
    "837182db", "c17b9e5b", "fd74f8eb",
];
/// Spells with a target and no symbol that life could pay: that would hide the {2}.
const AIMED: &[&str] = &["655a2b78", "cc7dcb89", "837182db"];
const HOSTS: &[&str] = &[
    "03fe19bb", "b816b3cc", "2d92a035", "af6124cf", "87e65e36", "e6a35729", "1787ac2f", "e0af613a",
    "25fc274f", "8c8c9f16", "239fea8d", "0287d541",
];
/// Permanents whose mana costs counters of their own.
const SPEND: &[&str] = &["72e8d67a", "28c0fd21", "28c0fd21"];
/// Creatures that hold counters: two of them can be given up for mana.
const HOLD: &[&str] = &["68ac061a", "7779525d", "6a462a69", "2e5e0abd"];
const PLAIN_LANDS: &[&str] = &["56719f6a", "05d24b0c", "a3fb7228"];
/// Hosts whose cost takes counters.
const COUNTER_HOSTS: &[&str] = &["ebe988c1", "84be8354", "ba48a1a6"];
/// Legendary permanents: one of each.
const ONE: &[&str] = &["c0d20e66", "1861e642", "af4b67c5", "48d9747f"];

/// SplitMix64, written out so that the boards never change with a library.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn of<T: Copy>(&mut self, all: &[T]) -> T {
        all[(self.next() % all.len() as u64) as usize]
    }

    fn some(&mut self, all: &[&str], counts: &[usize]) -> Vec<String> {
        let n = self.of(counts);
        (0..n).map(|_| self.of(all).to_string()).collect()
    }

    /// `n` different ones.
    fn different(&mut self, all: &[&str], n: usize) -> Vec<String> {
        let mut left = all.to_vec();
        (0..n)
            .map(|_| {
                let i = (self.next() % left.len() as u64) as usize;
                left.swap_remove(i).to_string()
            })
            .collect()
    }
}

/// Board `i` of the deal.
pub fn board(cards: &Cards, deal: Deal, i: u32) -> Board {
    let mut r = Rng((deal as u64) << 32 | u64::from(i));
    loop {
        let mut b = match deal {
            Deal::Sacrifice | Deal::Fed => sacrifice(deal, &mut r),
            Deal::Lives => lives(&mut r),
            Deal::Counters => counters(&mut r),
            Deal::Pay => match pay(cards, &mut r) {
                Some(b) => return b,
                None => continue,
            },
            _ => spell(deal, &mut r),
        };
        let twice = |o: &&&str| b.perms.iter().filter(|p| p == *o).count() > 1;
        if b.perms.len() <= 7 && !ONE.iter().any(|o| twice(&o)) {
            b.perms.sort();
            return b;
        }
    }
}

fn spell(deal: Deal, r: &mut Rng) -> Board {
    let dear = deal != Deal::Life;
    let mut perms = Vec::new();
    if deal == Deal::Power {
        let n = r.of(&[2, 3]);
        perms.push("f720f80a".to_string());
        perms.extend(r.different(POWERS, n));
        perms.extend(r.some(BESIDE_POWER, &[1, 2, 3]));
    } else {
        perms.extend(r.some(HEAL, if dear { &[0, 0, 0, 1, 1] } else { &[1] }));
        perms.extend(r.some(COST, &[0, 1, 1, 2]));
        perms.extend(r.some(MULTI, &[1, 1, 2, 2]));
        perms.extend(r.some(PLAIN, &[0, 0, 1, 2]));
        if dear && r.of(&[true, false, false]) {
            perms.extend(r.different(STRONG, 2));
        }
    }
    Board {
        how: How::Offered,
        play: Play::Cast(r.of(if dear { AIMED } else { SPELLS }).into()),
        dear,
        life: r.of(&[1, 1, 2, 2, 3, 4]),
        seats: r.of(&[2, 2, 2, 4]),
        pool: String::new(),
        life_mod: r
            .of(&[None, None, None, None, Some("b86d3142")])
            .map(str::to_string),
        yard: 0,
        perms,
    }
}

fn sacrifice(deal: Deal, r: &mut Rng) -> Board {
    let mut perms = r.some(TAKERS, &[1, 2, 2, 3, 3, 4, 4, 5]);
    if deal == Deal::Fed {
        perms.truncate(3);
        perms.extend(r.some(FED, &[1, 1, 2]));
    }
    Board {
        how: How::Offered,
        play: Play::Use(r.of(HOSTS).into()),
        dear: false,
        life: 20,
        seats: 2,
        pool: r.of(&["", "", "", "", "C", "R", "B", "G"]).into(),
        life_mod: None,
        yard: 0,
        perms,
    }
}

fn lives(r: &mut Rng) -> Board {
    let mut perms = r.some(COST, &[0, 1, 1, 2]);
    perms.extend(r.some(HEAL, &[0, 0, 1]));
    perms.extend(r.some(MULTI, &[0, 1, 1, 2]));
    perms.extend(r.some(PLAIN, &[0, 1, 1]));
    Board {
        how: How::Offered,
        play: Play::Use(r.of(LIFE_HOSTS).into()),
        dear: false,
        life: r.of(&[1, 2, 2, 3, 3, 4]),
        seats: r.of(&[2, 2, 2, 4]),
        pool: r.of(&["", "", "", "B", "C"]).into(),
        life_mod: None,
        yard: 0,
        perms,
    }
}

/// Every creature holds so many counters that it lives.
fn counters(r: &mut Rng) -> Board {
    let mut perms = Vec::new();
    for _ in 0..r.of(&[1, 1, 2, 2]) {
        perms.push(format!("{}+{}", r.of(SPEND), r.of(&[1, 1, 2, 2, 3, 4, 5])));
    }
    for _ in 0..r.of(&[0, 0, 1, 2]) {
        perms.push(format!("{}+{}", r.of(HOLD), r.of(&[1, 1, 2, 3])));
    }
    if perms.iter().any(|p| p.starts_with(SPEND[0])) && r.of(&[true, true, true, false]) {
        perms.push("51092634".into());
    }
    perms.extend(r.some(PLAIN_LANDS, &[0, 0, 0, 1, 1, 2]));
    Board {
        how: How::Offered,
        play: Play::Use(format!("{}+1", r.of(COUNTER_HOSTS))),
        dear: false,
        life: 20,
        seats: 2,
        pool: r.of(&["", "", "", "C", "G"]).into(),
        life_mod: None,
        yard: 0,
        perms,
    }
}

/// `None` when the board leaves something to choose before the last tap.
fn pay(cards: &Cards, r: &mut Rng) -> Option<Board> {
    let b = Board {
        how: How::ByHand,
        play: match r.of(&["a5827d57", "a5e3ca74", "a9e33138"]) {
            s @ "a9e33138" => Play::Cast(s.into()),
            h => Play::Use(h.into()),
        },
        dear: false,
        life: r.of(&[1, 2, 3, 3, 4, 4, 5, 6]),
        seats: 2,
        pool: r.of(&["", "B", "R", "G", "BR", "BG", "RG", "BRG"]).into(),
        life_mod: None,
        yard: 0,
        perms: r.some(TAPS, &[1, 1, 2, 2, 3]),
    };
    truth::paid(cards, &b).map(|_| b)
}
