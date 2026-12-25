//! A board: one player's permanents and one play that may or may not be payable. One line of
//! text each, so a list of boards can be read, copied and sorted:
//!
//! `cast cc7dcb89 dear life 2 seats 4 : e0c3c87b 56719f6a`
//! `use 03fe19bb life 20 pool R : 2e5e0abd 8d02b297`
//!
//! `pay use a5e3ca74 life 3 pool B : 23467047` goes on: the ability is activated and the permanents
//! are tapped for mana in the order of the line, all of them.
//!
//! Cards are the first eight characters of their Oracle id. `dear`: the spell is aimed at the
//! creature that makes it cost {2} more. `mod` names a permanent that changes the life gained,
//! `yard` counts cards in the player's graveyard.

use std::fmt;

use super::cards::Cards;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Play {
    /// Cast this spell from the hand.
    Cast(String),
    /// Activate the ability of this host.
    Use(String),
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Board {
    /// Pay for the play too, with the permanents in the order of `perms`.
    pub pay: bool,
    pub play: Play,
    pub dear: bool,
    pub life: i8,
    pub seats: u8,
    pub pool: String,
    pub life_mod: Option<String>,
    pub yard: u8,
    pub perms: Vec<String>,
}

/// What is so once every permanent of a `pay` board is tapped for mana.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paid {
    /// The player is asked which mana is spent.
    Asked,
    /// The play is paid for, or taken back: so much mana and life is left.
    Done { pool: u8, life: i8 },
}

impl fmt::Display for Board {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.pay {
            write!(f, "pay ")?;
        }
        match &self.play {
            Play::Cast(s) => write!(f, "cast {s}")?,
            Play::Use(h) => write!(f, "use {h}")?,
        }
        if self.dear {
            write!(f, " dear")?;
        }
        write!(f, " life {}", self.life)?;
        if self.seats != 2 {
            write!(f, " seats {}", self.seats)?;
        }
        if !self.pool.is_empty() {
            write!(f, " pool {}", self.pool)?;
        }
        if let Some(m) = &self.life_mod {
            write!(f, " mod {m}")?;
        }
        if self.yard > 0 {
            write!(f, " yard {}", self.yard)?;
        }
        write!(f, " : {}", self.perms.join(" "))
    }
}

impl Board {
    pub fn parse(line: &str) -> Board {
        let (pay, rest) = match line.trim().strip_prefix("pay ") {
            Some(rest) => (true, rest),
            None => (false, line),
        };
        let (head, perms) = rest
            .split_once(':')
            .unwrap_or_else(|| panic!("no ':' in board: {line}"));
        let mut w = head.split_whitespace();
        let (verb, card) = (w.next().unwrap_or(""), w.next().unwrap_or("").to_string());
        let mut b = Board {
            pay,
            play: match verb {
                "cast" => Play::Cast(card),
                "use" => Play::Use(card),
                _ => panic!("a board starts with cast or use: {line}"),
            },
            dear: false,
            life: 20,
            seats: 2,
            pool: String::new(),
            life_mod: None,
            yard: 0,
            perms: perms.split_whitespace().map(str::to_string).collect(),
        };
        while let Some(k) = w.next() {
            if k == "dear" {
                b.dear = true;
                continue;
            }
            let v = w.next().unwrap_or_else(|| panic!("{k} of what? {line}"));
            let n = || v.parse::<u8>().unwrap_or_else(|_| panic!("{k} {v}: {line}"));
            match k {
                "life" => b.life = n() as i8,
                "seats" => b.seats = n(),
                "pool" => b.pool = v.into(),
                "mod" => b.life_mod = Some(v.into()),
                "yard" => b.yard = n(),
                _ => panic!("{k}: {line}"),
            }
        }
        if !pay {
            b.perms.sort();
        }
        b
    }

    /// The board as a scenario that asks the engine whether the play is offered, or, with `paid`,
    /// that pays for it and compares what is so after the last mana ability.
    pub fn scenario(&self, cards: &Cards, paid: Option<&Paid>) -> String {
        let mut defs: Vec<(&str, &str)> = Vec::new();
        let mut setup = format!("life p1 {}\n", self.life);
        let mut ask = match &self.play {
            Play::Cast(s) => {
                let spell = cards.spell(s);
                defs.push(("Spell", &spell.id));
                setup += "card p1 hand \"Spell\" as @s\n";
                if spell.target || spell.cost.life > 0 {
                    defs.push(("Easy", EASY));
                    setup += "card p2 battlefield \"Easy\" as @easy\n";
                }
                if spell.cost.life > 0 {
                    defs.push(("Land", LAND));
                    setup += "card p2 battlefield \"Land\" as @land\n";
                }
                if self.dear {
                    defs.push(("Dear", DEAR));
                    setup += "card p2 battlefield \"Dear\" as @dear\n";
                    "[actions]\np1 cast @s\n\n[expect]\noffered target @dear\ndecision p1 choose\n"
                        .to_string()
                } else {
                    "[expect]\ncastable @s\n".to_string()
                }
            }
            Play::Use(h) => {
                let host = cards.host(h);
                defs.push(("Host", &host.perm.id));
                setup += "card p1 battlefield \"Host\" as @h\n";
                format!("[expect]\noffered activate @h {}\n", host.ability)
            }
        };
        if let Some(m) = &self.life_mod {
            defs.push(("Mod", &cards.life_mod(m).0.id));
            setup += "card p1 battlefield \"Mod\" as @mod\n";
        }
        for (i, p) in self.perms.iter().enumerate() {
            if !defs.iter().any(|d| d.0 == p) {
                defs.push((p, &cards.perm(p).id));
            }
            setup += &format!("card p1 battlefield \"{p}\" as @k{i}\n");
        }
        if !self.pool.is_empty() {
            let mana: String = self.pool.chars().map(|c| format!("{{{c}}}")).collect();
            setup += &format!("mana p1 {mana}\n");
        }
        if self.yard > 0 {
            setup += &format!("card p1 graveyard \"Filler Card\" x {}\n", self.yard);
        }
        for s in 1..=self.seats {
            setup += &format!("card p{s} library \"Filler Card\" x 5\n");
        }
        if let Some(p) = paid {
            let begin = match &self.play {
                Play::Cast(_) => "p1 cast @s target @easy target @land".to_string(),
                Play::Use(h) => format!("p1 activate @h ability {}", cards.host(h).ability),
            };
            let taps = (0..self.perms.len()).map(|i| format!("p1 activate @k{i} ability 0\n"));
            let then = match p {
                // While it asks, the pool may already be shown without the cost.
                Paid::Asked => "decision p1 choose".to_string(),
                Paid::Done { pool, life } => {
                    format!("decision p1 priority\npool p1 {pool}\nlife p1 {life}")
                }
            };
            ask = format!(
                "[actions]\n{begin}\n{}\n[expect]\n{then}\n",
                taps.collect::<String>()
            );
        }
        let defs: String = defs
            .iter()
            .map(|(n, id)| format!("def \"{n}\" oracle {id}\n"))
            .collect();
        let format = if self.seats == 2 { "duel" } else { "commander" };
        format!(
            "scenario payment-board\ncites 601.2g 601.2h\nsource cr-rule 601.2g\nseats {}\nformat \
             {format}\ntag cast mana oracle\n{defs}\n[setup]\n{setup}turn p1 main1\npriority p1\n\n{ask}",
            self.seats
        )
    }
}

/// A creature that a spell can be aimed at for its own cost.
const EASY: &str = "6a462a69-3e42-41de-a3aa-a488d9f38d69";
/// A creature that makes the opponents' spells aimed at it cost {2} more.
const DEAR: &str = "aab55af7-8084-47b6-910f-75a75a6313a4";
/// A land to aim at.
const LAND: &str = "23467047-6dba-4498-b783-1ebc4f74b8c2";
