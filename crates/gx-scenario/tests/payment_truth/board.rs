//! A board: one player's permanents and one play that may or may not be payable. One line of
//! text each, so a list of boards can be read, copied and sorted:
//!
//! `cast cc7dcb89 dear life 2 seats 4 : e0c3c87b 56719f6a`
//! `use 03fe19bb life 20 pool R : 2e5e0abd 8d02b297`
//!
//! `pay use a5e3ca74 life 3 pool B : 23467047` goes on: the ability is activated and the permanents
//! are tapped for mana in the order of the line, all of them.
//! `auto use 03fe19bb life 20 : 2e5e0abd 8d02b297` lets automatic payment pay, and with `window`
//! in place of `auto` the first payment window is read.
//!
//! Cards are the first eight characters of their Oracle id. `dear`: the spell is aimed at the
//! creature that makes it cost {2} more. `28c0fd21+3` is a permanent with three counters on it. `mod` names a permanent that changes the life gained,
//! `yard` counts cards in the player's graveyard.

use std::fmt;

use super::cards::{Cards, counters};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Play {
    /// Cast this spell from the hand.
    Cast(String),
    /// Activate the ability of this host.
    Use(String),
}

/// What is done with the play.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum How {
    /// The engine is asked whether it offers it.
    Offered,
    /// It is paid for by hand, with the permanents in the order of `perms`.
    ByHand,
    /// It is begun and automatic payment pays.
    Auto,
    /// It is begun and the payment window's list of mana abilities is read.
    Window,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Board {
    pub how: How,
    pub play: Play,
    pub dear: bool,
    pub life: i8,
    pub seats: u8,
    pub pool: String,
    pub life_mod: Option<String>,
    pub yard: u8,
    pub perms: Vec<String>,
}

/// What is so once every permanent of a `pay` board is tapped for mana, or as far as that goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paid {
    /// The player is asked which mana is spent.
    Asked,
    /// The play is paid for, or taken back: so much mana and life is left.
    Done { pool: u8, life: i8 },
    /// The permanent with this number is not offered for its mana, once those before it are tapped.
    NotOffered(usize),
}

impl fmt::Display for Board {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.how {
            How::Offered => {}
            How::ByHand => write!(f, "pay ")?,
            How::Auto => write!(f, "auto ")?,
            How::Window => write!(f, "window ")?,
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
        let line = line.trim();
        let (how, rest) = match line.split_once(' ') {
            Some(("pay", rest)) => (How::ByHand, rest),
            Some(("auto", rest)) => (How::Auto, rest),
            Some(("window", rest)) => (How::Window, rest),
            _ => (How::Offered, line),
        };
        let (head, perms) = rest
            .split_once(':')
            .unwrap_or_else(|| panic!("no ':' in board: {line}"));
        let mut w = head.split_whitespace();
        let (verb, card) = (w.next().unwrap_or(""), w.next().unwrap_or("").to_string());
        let mut b = Board {
            how,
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
        if how != How::ByHand {
            b.perms.sort();
        }
        b
    }

    /// The same board, for another question.
    pub fn how(&self, how: How) -> Board {
        Board {
            how,
            ..self.clone()
        }
    }

    /// The action that begins the play. What is asked after it, the target too, is answered in
    /// `auto.rs`, but for the target that a `dear` board is about.
    pub fn begin(&self, cards: &Cards) -> String {
        match &self.play {
            Play::Cast(_) if self.dear => "p1 cast @s target @dear".into(),
            Play::Cast(_) if matches!(self.how, How::Auto | How::Window) => "p1 cast @s".into(),
            Play::Cast(s) if cards.spell(s).cost.life > 0 => {
                "p1 cast @s target @easy target @land".into()
            }
            Play::Cast(_) => "p1 cast @s".into(),
            Play::Use(h) => format!("p1 activate @h ability {}", cards.host(h).ability),
        }
    }

    /// The board as a scenario that asks the engine whether the play is offered, or, with `paid`,
    /// that pays for it and compares what is so after the last mana ability. For automatic payment
    /// it begins the play and no more: `auto.rs` answers what is asked then.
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
                setup += &format!("card p1 battlefield \"Host\" as @h{}\n", put(h, &host.perm.holds));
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
            let marks = put(p, &cards.perm(p).holds);
            setup += &format!("card p1 battlefield \"{p}\" as @k{i}{marks}\n");
            if let Some(aura) = &cards.perm(p).wears {
                if !defs.iter().any(|d| d.0 == "Aura") {
                    defs.push(("Aura", aura));
                }
                setup += &format!("card p1 battlefield \"Aura\" attached @k{i}\n");
            }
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
            let begin = self.begin(cards);
            let last = match p {
                Paid::NotOffered(i) => *i,
                Paid::Asked | Paid::Done { .. } => self.perms.len(),
            };
            let taps = (0..last).map(|i| format!("p1 activate @k{i} ability 0\n"));
            let then = match p {
                // While it asks, the pool may already be shown without the cost.
                Paid::Asked => "decision p1 choose".to_string(),
                Paid::Done { pool, life } => {
                    format!("decision p1 priority\npool p1 {pool}\nlife p1 {life}")
                }
                Paid::NotOffered(i) => {
                    format!("decision p1 choose\nnot-offered activate @k{i} 0")
                }
            };
            ask = format!(
                "[actions]\n{begin}\n{}\n[expect]\n{then}\n",
                taps.collect::<String>()
            );
        }
        if self.how == How::Auto {
            setup += "autopay\n";
        }
        if matches!(self.how, How::Auto | How::Window) {
            ask = format!("[actions]\n{}\n", self.begin(cards));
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

/// The counters of a permanent as the scenario puts them on it.
fn put(word: &str, kind: &str) -> String {
    match counters(word) {
        0 => String::new(),
        n => format!(" counter {kind} {n}"),
    }
}

/// A creature that a spell can be aimed at for its own cost.
const EASY: &str = "6a462a69-3e42-41de-a3aa-a488d9f38d69";
/// A creature that makes the opponents' spells aimed at it cost {2} more.
const DEAR: &str = "aab55af7-8084-47b6-910f-75a75a6313a4";
/// A land to aim at.
const LAND: &str = "23467047-6dba-4498-b783-1ebc4f74b8c2";
