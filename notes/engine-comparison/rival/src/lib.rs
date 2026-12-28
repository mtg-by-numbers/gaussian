//! The neutral driver of `neutral_uct.rs` (gaussian's), generic over an engine: the same UCT, draws, constant, seeds,
//! rollout end and root policy. An engine supplies `World`.
use std::hint::black_box;

pub const C: f64 = 1.4;
pub const CAP: u64 = 20_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Card { Mountain, Forest, Creature, Burn }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Say { Pass, Land(Card), Cast(Card), Discard(Card), Done, Other }

pub trait World: Clone {
    type Opt: Clone + std::fmt::Debug;
    /// Kind of the pending decision: 0 priority, 1 choose, 3 attack, 4 block.
    fn kind(&self) -> usize;
    /// Lists the searched options; false when the game is over.
    fn options(&mut self, out: &mut Vec<Self::Opt>) -> bool;
    /// The seat that decides (after `options`).
    fn seat(&self) -> usize;
    fn act(&mut self, o: &Self::Opt);
    fn over(&self) -> bool;
    fn winner(&self) -> Option<usize>;
    fn turn(&self) -> u32;
    fn life(&self) -> [i64; 2];
    fn first_main(&self) -> bool;
    fn say(&self, o: &Self::Opt) -> Say;
    /// Cards on the battlefield as (owner, card), and the hand sizes.
    fn field(&self) -> Vec<(usize, Card)>;
    fn hands(&self) -> [usize; 2];
    /// Copies a root to search on (the engine's own way).
    fn fork(&self) -> Self { self.clone() }
    /// Where a search comes back to, and coming back; engines without undo do not implement it.
    fn mark(&mut self) -> u64 { unimplemented!("no undo") }
    fn back(&mut self, _: u64) { unimplemented!("no undo") }
    /// Runs the engine's OWN search from here, unchanged, with budget `n`, and says what it did.
    fn own(&self, _how: &str, _n: u64) -> String { unimplemented!("own search") }
}

/// The engine's own search, apart from the neutral driver.
#[inline(never)]
pub fn counted_own<W: World>(r: &W, how: &str, n: u64) -> String { r.own(how, n) }

pub fn draw(state: &mut u64, n: usize) -> usize {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    (((z >> 32) * n as u64) >> 32) as usize
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Tally {
    pub games: u64, pub decisions: u64, pub choices: u64, pub kinds: [u64; 6], pub turns: u64, pub wins: [u64; 2],
    pub draws: u64, pub capped: u64, pub nodes: u64, pub tree_steps: u64, pub best: usize,
}

fn note<W: World>(w: &W, t: &mut Tally) {
    t.games += 1;
    t.turns += u64::from(w.turn());
    match w.winner() { Some(s) => t.wins[s] += 1, None => t.draws += 1 }
}

fn build<W: World>(w: &W, opts: &[W::Opt]) -> usize {
    let said: Vec<Say> = opts.iter().map(|o| w.say(o)).collect();
    let idle = said.iter().position(|s| matches!(s, Say::Pass | Say::Done)).unwrap_or(0);
    let rank = |c| [Card::Burn, Card::Creature, Card::Mountain, Card::Forest].iter().position(|&x| x == c).unwrap();
    if let Some((_, i)) = said.iter().enumerate().filter_map(|(i, s)| if let Say::Discard(c) = s { Some((rank(*c), i)) } else { None }).min() {
        return i;
    }
    if !w.first_main() { return idle; }
    let have = |c| w.field().iter().filter(|f| **f == (w.seat(), c)).count();
    let order = if have(Card::Forest) < have(Card::Mountain) { [Card::Forest, Card::Mountain] } else { [Card::Mountain, Card::Forest] };
    order.iter().find_map(|&c| said.iter().position(|s| *s == Say::Land(c)))
        .or_else(|| said.iter().position(|s| *s == Say::Cast(Card::Creature)))
        .unwrap_or(idle)
}

pub fn root<W: World>(decks: [&[Card]; 2], start: impl Fn([Vec<Card>; 2], u64) -> W, turn: u32, crowd: usize) -> W {
    for seed in 1..1_000u64 {
        let mut rng = seed;
        let libs = decks.map(|d| {
            let mut d = d.to_vec();
            for i in (1..d.len()).rev() { d.swap(i, draw(&mut rng, i + 1)); }
            d
        });
        let mut w = start(libs, seed);
        let mut opts = Vec::new();
        while w.options(&mut opts) {
            let field = w.field();
            let c = field.iter().filter(|f| f.1 == Card::Creature).count();
            if opts.len() >= 2 && w.turn() >= turn && w.first_main() && c >= crowd {
                eprintln!("root: seed {seed} turn {} creatures {c} permanents {} hands {:?} options {} life {:?}", w.turn(), field.len(), w.hands(), opts.len(), w.life());
                return w;
            }
            let i = build(&w, &opts);
            let o = opts[i].clone();
            w.act(&o);
        }
    }
    panic!("no such position");
}

fn rollout<W: World>(w: &mut W, rng: &mut u64, t: &mut Tally, opts: &mut Vec<W::Opt>) {
    for _ in 0..CAP {
        if !w.options(opts) { return; }
        t.choices += u64::from(opts.len() > 1);
        t.kinds[w.kind()] += 1;
        let i = draw(rng, opts.len());
        w.act(&opts[i]);
        t.decisions += 1;
    }
    t.capped += 1;
}

#[inline(never)]
pub fn counted_playouts<W: World>(r: &W, n: u64, undo: bool) -> Tally {
    let (mut t, mut rng, mut opts) = (Tally::default(), 7u64, Vec::new());
    if undo {
        let mut w = r.fork();
        let at = w.mark();
        for _ in 0..n { rollout(&mut w, &mut rng, &mut t, &mut opts); note(&w, &mut t); w.back(at); }
    } else {
        for _ in 0..n { let mut w = r.fork(); rollout(&mut w, &mut rng, &mut t, &mut opts); note(&w, &mut t); }
    }
    t
}

#[inline(never)]
pub fn counted_fork<W: World>(r: &W, n: u64) -> Tally {
    for _ in 0..n { black_box(black_box(r).fork()); }
    Tally { games: n, ..Tally::default() }
}

#[inline(never)]
pub fn counted_list<W: World>(w: &mut W, n: u64) -> Tally {
    let (mut o, mut s) = (Vec::new(), 0);
    for _ in 0..n { black_box(&mut *w).options(&mut o); s += o.len() as u64; }
    Tally { games: n, decisions: s, ..Tally::default() }
}

/// One option applied and taken back: by the engine's undo, or by forking the root first.
#[inline(never)]
pub fn counted_try<W: World>(w: &mut W, n: u64, undo: bool) -> Tally {
    let mut o = Vec::new();
    w.options(&mut o);
    if undo {
        let at = w.mark();
        for i in 0..n { w.act(&o[i as usize % o.len()]); w.back(at); }
    } else {
        for i in 0..n { let mut c = w.fork(); c.act(&o[i as usize % o.len()]); black_box(&c); }
    }
    Tally { games: n, ..Tally::default() }
}

struct Node<O> { kids: Vec<u32>, opts: Vec<O>, n: u32, w: f64, seat: usize }

fn node<W: World>(w: &mut W) -> Node<W::Opt> {
    let mut opts = Vec::new();
    let live = w.options(&mut opts);
    if !live { opts.clear(); }
    Node { kids: vec![0; opts.len()], seat: if live { w.seat() } else { 0 }, opts, n: 0, w: 0.0 }
}

fn pick<O>(nodes: &[Node<O>], at: usize) -> usize {
    let nd = &nodes[at];
    let l = f64::from(nd.n.max(1)).ln();
    let mut best = (0, f64::MIN);
    for (i, &k) in nd.kids.iter().enumerate() {
        if k == 0 { return i; }
        let c = &nodes[k as usize];
        let n = f64::from(c.n);
        let q = c.w / n;
        let q = if nd.seat == 0 { q } else { 1.0 - q };
        let u = q + C * (l / n).sqrt();
        if u > best.1 { best = (i, u); }
    }
    best.0
}

#[inline(never)]
pub fn counted_uct<W: World>(r: &W, sims: u64, leaf: bool, undo: bool) -> Tally {
    let (mut t, mut rng) = (Tally::default(), 7u64);
    let mut w = r.fork();
    let mut nodes = vec![node(&mut w)];
    let mark = if undo { w.mark() } else { 0 };
    let (mut path, mut opts) = (Vec::new(), Vec::new());
    for _ in 0..sims {
        if !undo { w = r.fork(); }
        path.clear();
        path.push(0usize);
        let mut at = 0;
        while !nodes[at].opts.is_empty() {
            let i = pick(&nodes, at);
            w.act(&nodes[at].opts[i]);
            t.tree_steps += 1;
            let kid = nodes[at].kids[i] as usize;
            if kid != 0 { at = kid; path.push(at); continue; }
            nodes.push(node(&mut w));
            let k = nodes.len() - 1;
            nodes[at].kids[i] = k as u32;
            path.push(k);
            break;
        }
        let v = if leaf && !w.over() {
            t.games += 1;
            let [a, b] = w.life();
            0.5 + ((a - b) as f64).clamp(-20.0, 20.0) / 40.0
        } else {
            rollout(&mut w, &mut rng, &mut t, &mut opts);
            note(&w, &mut t);
            w.winner().map_or(0.5, |s| if s == 0 { 1.0 } else { 0.0 })
        };
        for &k in &path { nodes[k].n += 1; nodes[k].w += v; }
        if undo { w.back(mark); }
    }
    t.nodes = nodes.len() as u64;
    t.best = nodes[0].kids.iter().enumerate().max_by_key(|(_, k)| if **k == 0 { 0 } else { nodes[**k as usize].n }).map_or(0, |(i, _)| i);
    t
}

fn cpu_ns() -> u64 {
    let s = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    s.rsplit(')').next().and_then(|r| r.split_whitespace().nth(11)).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0) * 10_000_000
}

pub fn deck(path: &str) -> Vec<Card> {
    let mut out = Vec::new();
    for l in std::fs::read_to_string(path).expect("deck").lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let (n, name) = l.split_once(' ').expect("N Name");
        let c = match name.trim() { "Mountain" => Card::Mountain, "Forest" => Card::Forest, "Grizzly Bears" => Card::Creature, "Lightning Bolt" => Card::Burn, o => panic!("card {o}") };
        out.extend(std::iter::repeat_n(c, n.parse().expect("count")));
    }
    out
}

pub fn name(c: Card) -> &'static str {
    match c { Card::Mountain => "Mountain", Card::Forest => "Forest", Card::Creature => "Grizzly Bears", Card::Burn => "Lightning Bolt" }
}

/// `MODE DECK_A DECK_B TURN[@CREATURES] N [full|leaf] [fork|undo]`, as the gaussian driver's.
pub fn main<W: World>(start: impl Fn([Vec<Card>; 2], u64) -> W) {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let d = [deck(&a[1]), deck(&a[2])];
    let (turn, crowd) = a[3].split_once('@').unwrap_or((&a[3], "0"));
    let mut r = root([&d[0], &d[1]], start, turn.parse().unwrap(), crowd.parse().unwrap());
    let n: u64 = a[4].parse().unwrap();
    let has = |w: &str| a.iter().skip(5).any(|x| x == w);
    let t0 = cpu_ns();
    if let Some(how) = a[0].strip_prefix("own-") {
        let said = counted_own(&r, how, n);
        println!("{} n {n} cpu_ms {} {said}", a[0], (cpu_ns() - t0) / 1_000_000);
        return;
    }
    let t = match a[0].as_str() {
        "playout" => counted_playouts(&r, n, has("undo")),
        "uct" => counted_uct(&r, n, has("leaf"), has("undo")),
        "fork" => counted_fork(&r, n),
        "list" => counted_list(&mut r, n),
        "try" => counted_try(&mut r, n, has("undo")),
        k => panic!("mode {k}"),
    };
    let ns = cpu_ns() - t0;
    println!("{} n {n} cpu_ms {} us_per {:.3} {t:?}", a[0], ns / 1_000_000, ns as f64 / 1e3 / n as f64);
}
