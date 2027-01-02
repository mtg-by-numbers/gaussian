//! `cards.txt` read into tables: what each card's mana abilities, costs and types are. The
//! file's head says how a line is written.

/// The colours of the pool, in the order its counts stand: `*` is one mana whose colour the
/// player still picks, which is the same as picking it when it is made.
pub const UNITS: &str = "WUBRGC*";
/// The place of `*` in the pool.
pub const ANY: usize = 6;
/// Mana in the pool, by [`UNITS`].
pub type Pool = [u8; 7];

/// What a mana ability adds as it resolves.
#[derive(Clone, Debug)]
pub enum Made {
    /// One of these.
    OneOf(Vec<Pool>),
    /// As much `{G}` as the greatest power among the player's creatures.
    GreatestPower,
}

/// When an ability can be activated.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum When {
    Always,
    /// Creatures of this total power.
    TotalPower(i32),
    /// One creature of this power.
    OnePower(i32),
}

/// Permanents of a type, with or without the one that asks.
#[derive(Clone, Copy, Debug)]
pub struct Kind {
    pub letter: u8,
    pub other: bool,
}

/// What activating a mana ability or playing the card costs.
#[derive(Clone, Debug, Default)]
pub struct Cost {
    /// The mana, one letter each: `1` generic, a small letter that colour or 2 life.
    pub mana: Vec<u8>,
    pub life: i8,
    /// Tap the permanent itself.
    pub tap: bool,
    /// Sacrifice the permanent itself.
    pub sac_self: bool,
    /// Sacrifice one of these.
    pub sac: Option<Kind>,
    /// Tap so many untapped ones.
    pub tap_others: Option<(u8, Kind)>,
    /// Exile one of these from the battlefield, or such a card from the player's graveyard.
    pub craft: Option<Kind>,
    /// Exile so many cards from the player's graveyard.
    pub exile: u8,
    /// Remove so many counters from the permanent itself.
    pub marks: u8,
    /// Remove so many counters, of any kind, from permanents of a kind.
    pub marks_of: Option<Marks>,
}

/// Counters that a cost takes from permanents.
#[derive(Clone, Copy, Debug)]
pub struct Marks {
    pub n: u8,
    pub kind: Kind,
    /// All of them from one permanent.
    pub one: bool,
}

/// A mana ability.
#[derive(Clone, Debug)]
pub struct Ability {
    pub cost: Cost,
    pub made: Made,
    /// Life gained or, below 0, lost as it resolves.
    pub life: i8,
    /// The life is gained only beside another mutant.
    pub mate: bool,
    /// It does something more, which changes nothing here.
    pub more: bool,
    pub once: bool,
    /// Activated abilities of other kinds printed right before it.
    pub after: usize,
    pub when: When,
}

/// A permanent's power.
#[derive(Clone, Copy, Debug)]
pub enum Power {
    Is(i32),
    /// Cards of this type in the graveyard, and so many more.
    Yard(u8, i32),
    /// Untapped artifacts, creatures and lands on the player's side.
    Untapped,
}

/// A permanent.
#[derive(Clone, Debug)]
pub struct Perm {
    pub id: String,
    pub types: Vec<u8>,
    pub power: Power,
    pub abilities: Vec<Ability>,
    /// Abilities it gives to every permanent of a type.
    pub grants: Vec<(u8, Ability)>,
    /// Whenever its player taps a permanent of this type for mana, it adds this too.
    pub hears: Option<(u8, Pool)>,
    /// Every permanent of the first type has the second one too.
    pub turns: Option<(u8, u8)>,
    /// The kind of the counters that a board puts on it.
    pub holds: String,
    /// The Aura on it, which makes it a creature.
    pub wears: Option<String>,
}

/// A spell.
#[derive(Clone, Debug)]
pub struct Spell {
    pub id: String,
    pub cost: Cost,
    pub target: bool,
}

/// A permanent with an ability whose cost takes something besides mana.
#[derive(Clone, Debug)]
pub struct Host {
    pub perm: Perm,
    pub ability: usize,
    pub cost: Cost,
}

/// The whole file.
#[derive(Default)]
pub struct Cards {
    pub perms: Vec<Perm>,
    pub spells: Vec<Spell>,
    pub hosts: Vec<Host>,
    /// Enchantments that change how much life their player gains, and the factor.
    pub mods: Vec<(Perm, i8)>,
}

fn num<T: std::str::FromStr>(s: &str) -> T {
    s.parse()
        .unwrap_or_else(|_| panic!("cards.txt: {s} is no number"))
}

/// `{3BR}` as letters: `111BR`.
pub fn letters(s: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for c in s.bytes() {
        match c {
            b'0'..=b'9' => out.extend(std::iter::repeat_n(b'1', usize::from(c - b'0'))),
            _ => out.push(c),
        }
    }
    out
}

/// `GU` as counts.
pub fn pool(s: &str) -> Pool {
    let mut p = Pool::default();
    for c in s.chars() {
        let at = UNITS
            .find(c)
            .unwrap_or_else(|| panic!("cards.txt: {c} is no mana"));
        p[at] += 1;
    }
    p
}

fn kind(s: &str) -> Kind {
    let other = s.len() > 1 && s.starts_with('o');
    Kind {
        letter: *s.as_bytes().last().expect("a type"),
        other,
    }
}

fn cost(s: &str) -> Cost {
    let mut c = Cost::default();
    for w in s.split_whitespace() {
        if let Some(m) = w.strip_prefix('{') {
            c.mana = letters(m.trim_end_matches('}'));
        } else if let Some(k) = w.strip_prefix("S:") {
            c.sac = Some(kind(k));
        } else if let Some(k) = w.strip_prefix("C:") {
            c.craft = Some(kind(k));
        } else if let Some(k) = w.strip_prefix("A:") {
            c.tap_others = Some((num(&k[..1]), kind(&k[1..])));
        } else if let Some(k) = w.strip_prefix("M:").or(w.strip_prefix("M1:")) {
            let (n, kind) = (num(&k[..1]), kind(&k[1..]));
            c.marks_of = Some(Marks { n, kind, one: w.starts_with("M1") });
        } else if let Some(n) = w.strip_prefix('M') {
            c.marks = num(n);
        } else if let Some(n) = w.strip_prefix('X') {
            c.exile = num(n);
        } else if let Some(n) = w.strip_prefix('L') {
            c.life = num(n);
        } else if w == "T" {
            c.tap = true;
        } else if w == "S" {
            c.sac_self = true;
        } else {
            panic!("cards.txt: cost {w}");
        }
    }
    c
}

fn made(s: &str) -> Made {
    const COLOURS: [&str; 5] = ["W", "U", "B", "R", "G"];
    let all: Vec<String> = if s == "max" {
        return Made::GreatestPower;
    } else if let Some(n) = s.strip_prefix("any") {
        COLOURS.iter().map(|c| c.repeat(num(n))).collect()
    } else if s == "diff2" {
        let pairs = |i: usize| COLOURS[i + 1..].iter().map(move |b| COLOURS[i].to_string() + b);
        (0..5).flat_map(pairs).collect()
    } else {
        s.split('|').map(str::to_string).collect()
    };
    Made::OneOf(all.iter().map(|m| pool(m)).collect())
}

fn ability(s: &str) -> Ability {
    let (c, rest) = s.split_once('>').expect("COST > MANA");
    let mut words = rest.split_whitespace();
    let mut a = Ability {
        cost: cost(c),
        made: made(words.next().expect("the mana")),
        life: 0,
        mate: false,
        more: false,
        once: false,
        after: 0,
        when: When::Always,
    };
    for w in words {
        match w {
            "once" => a.once = true,
            "more" => a.more = true,
            "after1" => a.after = 1,
            "pow8" => a.when = When::TotalPower(8),
            "big4" => a.when = When::OnePower(4),
            _ => {
                a.mate = w.starts_with("mate");
                a.life = num(w.trim_start_matches("mate").trim_start_matches("life"));
            }
        }
    }
    a
}

fn power(s: &str) -> Power {
    let (what, more) = s.split_once('+').unwrap_or((s, "0"));
    match what {
        "gc" => Power::Yard(b'c', num(more)),
        "ga" => Power::Yard(b'a', num(more)),
        "up" => Power::Untapped,
        _ => Power::Is(num(what)),
    }
}

fn perm(id: &str, types: &str, pw: &str, abilities: &str) -> Perm {
    let mut p = Perm {
        id: id.into(),
        types: types.bytes().chain(*b"p").collect(),
        power: power(pw),
        abilities: Vec::new(),
        grants: Vec::new(),
        hears: None,
        turns: None,
        holds: "+1/+1".into(),
        wears: None,
    };
    for a in abilities.split(';').map(str::trim).filter(|a| !a.is_empty()) {
        if let Some(t) = a.strip_prefix("hears ") {
            let (t, m) = t.split_once(" > ").expect("TYPE > MANA");
            p.hears = Some((t.as_bytes()[0], pool(m)));
            continue;
        }
        if let Some(t) = a.strip_prefix("turns ") {
            p.turns = Some((t.as_bytes()[0], t.as_bytes()[2]));
            continue;
        }
        if let Some(k) = a.strip_prefix("holds ") {
            p.holds = k.into();
            continue;
        }
        if let Some(id) = a.strip_prefix("wears ") {
            p.wears = Some(id.into());
            continue;
        }
        match a.strip_prefix("grant ") {
            Some(g) => p.grants.push((g.as_bytes()[0], ability(&g[1..]))),
            None => p.abilities.push(ability(a)),
        }
    }
    p
}

impl Cards {
    pub fn parse(text: &str) -> Cards {
        let mut out = Cards::default();
        let lines = text.lines().map(str::trim);
        for l in lines.filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let (head, tail) = l.split_once(" :").unwrap_or((l, ""));
            let w: Vec<&str> = head.split_whitespace().collect();
            match w[0] {
                "perm" => out.perms.push(perm(w[1], w[2], w[3], tail)),
                "mod" => out.mods.push((perm(w[1], "e", "0", ""), num(w[2]))),
                "spell" => {
                    // The words that are no part of the cost object: life3 and at.
                    let own = |n: &&&str| n.starts_with("S:");
                    let more: Vec<&str> = w[3..].iter().filter(own).copied().collect();
                    let life = w[3..].iter().find_map(|n| n.strip_prefix("life"));
                    out.spells.push(Spell {
                        id: w[1].into(),
                        cost: Cost {
                            mana: letters(w[2]),
                            life: life.map_or(0, num),
                            ..cost(&more.join(" "))
                        },
                        target: w[3..].contains(&"at"),
                    });
                }
                "host" => {
                    out.hosts.push(Host {
                        perm: perm(w[1], w[2], w[3], tail),
                        ability: num(w[4]),
                        cost: cost(&w[5..].join(" ")),
                    });
                }
                _ => panic!("cards.txt: {l}"),
            }
        }
        out
    }

    /// The permanent whose id starts with `short`.
    pub fn perm(&self, short: &str) -> &Perm {
        find(&self.perms, short, |p| &p.id)
    }

    pub fn spell(&self, short: &str) -> &Spell {
        find(&self.spells, short, |s| &s.id)
    }

    pub fn host(&self, short: &str) -> &Host {
        find(&self.hosts, short, |h| &h.perm.id)
    }

    pub fn life_mod(&self, short: &str) -> &(Perm, i8) {
        find(&self.mods, short, |m| &m.0.id)
    }
}

/// How many counters the word of a board puts on its card: `28c0fd21+3`.
pub fn counters(word: &str) -> u8 {
    word.split_once('+').map_or(0, |w| num(w.1))
}

fn find<'a, T>(all: &'a [T], word: &str, id: impl Fn(&T) -> &String) -> &'a T {
    let short = word.split('+').next().unwrap_or(word);
    all.iter()
        .find(|t| id(t).starts_with(short))
        .unwrap_or_else(|| panic!("{short} is not in cards.txt"))
}
