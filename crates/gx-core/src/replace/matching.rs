//! `gx-core::replace::matching`: whether prevention shields can all be used up on
//! damage dealt at once (CR 615.7, 615.8; `docs/hld/07-replacement.md` "Shields").
//!
//! Each shield applies to some of the groups of damage, so it is a matching of
//! shields to damage and not a sum. No game state is read here.

/// Most shields one matching holds, and most groups of damage.
pub const SHIELDS: usize = 32;
pub const GROUPS: usize = 32;

/// Place `i` of `a`; every place used here is one of the array.
pub(super) fn nth<T: Copy + Default>(a: &[T], i: usize) -> T {
    a.get(i).copied().unwrap_or_default()
}

/// Writes place `i` of `a`.
fn put<T>(a: &mut [T], i: usize, v: T) {
    if let Some(x) = a.get_mut(i) {
        *x = v;
    }
}

/// How much of each shield goes to each group of damage: shields are used up one
/// by one, moving what earlier ones took where that makes room.
#[derive(Clone)]
pub struct Flow {
    took: [[u32; DOOR]; SHIELDS],
    mask: [u32; DOOR],
    room: [u32; DOOR],
    n: usize,
    once: u32,
}

impl Flow {
    /// No shield placed yet. Bit `k` of `once`: shield `k` is for the next time.
    pub fn new(once: u32) -> Self {
        Self {
            took: [[0; DOOR]; SHIELDS],
            mask: [0; DOOR],
            room: [0; DOOR],
            n: 0,
            once,
        }
    }

    /// Adds damage of `room` that the shields of `mask` can prevent.
    pub fn group(&mut self, mask: u32, room: u32) {
        if let (Some(m), Some(r)) = (self.mask.get_mut(self.n), self.room.get_mut(self.n)) {
            (*m, *r) = (mask, room);
            self.n += 1;
        }
    }

    /// Uses `need` of shield `k`; whether all of it found room.
    pub fn fill(&mut self, k: usize, mut need: u32) -> bool {
        while need != 0 {
            let n = self.push(k, need);
            if n == 0 {
                return false;
            }
            need -= n;
        }
        true
    }

    /// Finds room for up to `need` of shield `k` along the shortest chain of
    /// moves; how much was placed. A "next time" shield enters a group by a door
    /// of its own (node `q + DOOR`), which one of them holds: a second would find
    /// the source's damage prevented (CR 615.8).
    fn push(&mut self, k: usize, need: u32) -> u32 {
        let mut chain = Chain {
            gives: [END; SHIELDS],
            wants: [END; 2 * DOOR],
        };
        let mut queue = [k; SHIELDS];
        let (mut head, mut tail) = (0, 1);
        put(&mut chain.gives, k, START);
        while head < tail {
            let s = nth(&queue, head);
            head += 1;
            for q in (0..self.n).filter(|&q| nth(&self.mask, q) & (1 << s) != 0) {
                let holder = self.holder(s, q);
                let node = if holder.is_some() { q + DOOR } else { q };
                if nth(&chain.wants, node) != END {
                    continue;
                }
                put(&mut chain.wants, node, s);
                let free = self.free(q);
                if free != 0 && holder.is_none() {
                    return self.shift(&chain, q, need.min(free));
                }
                for t in 0..SHIELDS {
                    let gives = holder.is_none_or(|h| h == t) && self.took(t, q) != 0;
                    if gives && nth(&chain.gives, t) == END {
                        put(&mut chain.gives, t, node);
                        put(&mut queue, tail, t);
                        tail += 1;
                    }
                }
            }
        }
        0
    }

    /// The other "next time" shield that holds the door of group `q`, where `s` is
    /// one too.
    fn holder(&self, s: usize, q: usize) -> Option<usize> {
        let once = |t: usize| self.once & (1 << t) != 0;
        (0..SHIELDS).find(|&t| once(s) && once(t) && self.took(t, q) != 0)
    }

    /// How much of shield `s` goes to group `q`.
    fn took(&self, s: usize, q: usize) -> u32 {
        self.took.get(s).map_or(0, |t| nth(t, q))
    }

    fn take(&mut self, s: usize, q: usize, n: u32) {
        if let Some(t) = self.took.get_mut(s) {
            put(t, q, n);
        }
    }

    fn free(&self, q: usize) -> u32 {
        let used = (0..SHIELDS).map(|s| self.took(s, q)).sum::<u32>();
        nth(&self.room, q).saturating_sub(used)
    }

    /// Moves `n`, or what the chain that ends in group `q` allows; how much.
    fn shift(&mut self, chain: &Chain, q: usize, mut n: u32) -> u32 {
        let mut to = q;
        loop {
            let s = nth(&chain.wants, to);
            let from = nth(&chain.gives, s);
            if from == START {
                break;
            }
            n = n.min(self.took(s, from % DOOR));
            to = from;
        }
        to = q;
        loop {
            let s = nth(&chain.wants, to);
            let from = nth(&chain.gives, s);
            self.take(s, to % DOOR, self.took(s, to % DOOR) + n);
            if from == START {
                return n;
            }
            self.take(s, from % DOOR, self.took(s, from % DOOR) - n);
            to = from;
        }
    }
}

const DOOR: usize = GROUPS + 1;
const END: usize = usize::MAX;
const START: usize = usize::MAX - 1;

/// The moves of one [`Flow::push`]: for each shield the node it gives up, for
/// each node the shield that wants it.
struct Chain {
    gives: [usize; SHIELDS],
    wants: [usize; 2 * DOOR],
}
