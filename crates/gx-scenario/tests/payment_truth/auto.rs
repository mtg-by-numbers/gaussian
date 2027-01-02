//! Does automatic payment pay for a play that can be paid for?
//!
//! It may ask: which permanent is given up, which mana is made, or for the whole payment when its
//! rules find no step. So each answer that the engine lists is tried, from the start of the game
//! every time, until one of them ends with the play on the stack. Nothing here knows how automatic
//! payment chooses.

use gx_core::legal::operand::OBJECT_BASE;
use gx_scenario::dsl::{self, Step, Zone};
use gx_scenario::run::engine::CoreEngine;
use gx_scenario::run::{Engine, Observed, Refusal};

use super::board::{Board, Play};

/// Games begun before the search gives up.
const GAMES: u32 = 400;
/// The topic of the payment window.
const MANA: &str = "mana";
/// Stands for the topic of a question which permanent gives a counter: the engine takes its name, not its number.
const GIVES: &str = "gives";
/// Answers in a row before the search goes back: some abilities can be used without end. Most plays are
/// paid for with a few, so those are tried first; where that leaves the question open, all of them are.
const DEEP: &[usize] = &[5, 10, 30];
/// Abilities of one permanent that are looked for: the engine counts one of any colour as five.
const ABILITIES: usize = 12;

pub enum End {
    /// Some answers end with the play on the stack.
    Paid,
    /// The same, and one of them is an answer in the payment window.
    PaidByHand,
    /// None do: the play is taken back, or only giving it up is left.
    Undone,
    /// The engine refuses an answer that it lists.
    Error,
    TooMany,
    /// The game could not be played: a mistake of this check, not of the engine.
    NotPlayed(String),
}

/// The steps of a piece of scenario text after `head`, the scenario up to its first action.
fn steps(head: &str, more: &str) -> Vec<Step> {
    let text = format!("{head}{more}");
    let sc = dsl::parse(&text).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
    sc.steps.into_iter().map(|l| l.item).collect()
}

struct Search<'a> {
    head: &'a str,
    /// Each answer that is no plain choice: the topic of the question that lists it, the check
    /// that it does, and the answer. Another topic must not be asked for it: the check would
    /// answer an open question about the mana spent by itself.
    others: Vec<(&'static str, Step, String)>,
    games: u32,
    deep: usize,
}

fn holds(e: &mut CoreEngine, s: &Step) -> bool {
    match s {
        Step::Expect(x) => e.observe(x) == Observed::Holds,
        _ => panic!("no fact: {s:?}"),
    }
}

/// Whether the play is paid for: it is on the stack, or it took the last life, which is legal and
/// ends the game for the player (CR 119.4, 704.5a). A play taken back leaves an empty stack.
fn paid(e: &mut CoreEngine) -> bool {
    let g = e.read().expect("a game").expect("a state to read");
    let stack = |z: &(Zone, Option<u8>, Vec<_>)| z.0 == Zone::Stack && !z.2.is_empty();
    g.seats[0].life <= 0 || g.zones.iter().any(stack)
}

impl Search<'_> {
    /// Plays the answers `path`, one a line, and tries each next one.
    fn from(&mut self, path: &str) -> End {
        if self.games == 0 || path.lines().count() > self.deep {
            return End::TooMany;
        }
        self.games -= 1;
        let text = format!("{}{path}", self.head);
        let sc = dsl::parse(&text).unwrap_or_else(|e| panic!("{e:?}\n{text}"));
        let mut e = CoreEngine::new();
        if let Err(why) = e.setup(&sc) {
            return End::NotPlayed(format!("{why:?}\n{text}"));
        }
        for s in &sc.steps {
            let Step::Act(a) = &s.item else { continue };
            match e.apply(a) {
                Ok(_) => {}
                Err(Refusal::Refused(why)) => {
                    println!("automatic payment: {why}\n{path}");
                    return End::Error;
                }
                Err(why) => return End::NotPlayed(format!("{why:?}\n{text}")),
            }
        }
        let asked = match e.pending_choice() {
            None => None,
            Some(Ok(c)) => Some(c),
            Some(Err(why)) => return End::NotPlayed(format!("{why:?}\n{text}")),
        };
        let Some(asked) = asked else {
            return if paid(&mut e) {
                End::Paid
            } else {
                End::Undone
            };
        };
        let gives = asked.topic != MANA && asked.choices.iter().all(|c| *c >= OBJECT_BASE);
        let here = self.others.iter().filter(|o| o.0 == asked.topic || gives && o.0 == GIVES);
        let listed = here.filter(|(_, fact, _)| holds(&mut e, fact));
        let mut answers: Vec<String> = listed.map(|(_, _, a)| a.clone()).collect();
        let gives = gives && !answers.is_empty();
        if asked.done && asked.topic != MANA {
            answers.push("p1 choose done".into());
        }
        // A target is named: the first numbers of its question are the seats, the others objects,
        // and an object of the board that can be the target is in `others`.
        let named = |c: &u32| match asked.topic == "target" {
            true => (*c < OBJECT_BASE).then(|| format!("p1 choose target p{}", c + 1)),
            false => Some(format!("p1 choose {c}")),
        };
        answers.extend(asked.choices.iter().filter(|_| !gives).filter_map(named));
        // Said, not left out in silence: an object the engine lists that no name here stands for.
        let objects = asked.choices.iter().filter(|c| **c >= OBJECT_BASE).count();
        if asked.topic == "target" && objects > answers.iter().filter(|a| a.contains('@')).count() {
            println!("payment-truth: a target without a name here, not tried");
        }
        drop(e);
        let mut end = End::Undone;
        for a in answers {
            match self.from(&format!("{path}{a}\n")) {
                End::Undone => {}
                End::TooMany => end = End::TooMany,
                End::Paid if asked.topic == MANA => return End::PaidByHand,
                found => return found,
            }
        }
        end
    }
}

/// Begins the play of `text`, the board's scenario, and looks for answers that pay for it.
pub fn pay(b: &Board, text: &str) -> End {
    let (head, begin) = text.split_once("[actions]\n").expect("a play begun");
    let head = format!("{head}[actions]\n");
    let names = (0..b.perms.len()).map(|i| format!("k{i}"));
    let host = matches!(b.play, Play::Use(_)).then(|| "h".to_string());
    let holds = |n: &String| text.lines().any(|l| l.contains(&format!("@{n} counter ")));
    let giving: Vec<String> = names.clone().chain(host.clone()).filter(holds).collect();
    let mana = (names.chain(host)).flat_map(|n| {
        (0..ABILITIES).map(move |a| (format!("activate @{n} {a}"), format!("@{n} ability {a}")))
    });
    // "Done" first: it pays with what is there.
    let mut others = vec![(MANA, "choose done".to_string(), "choose done".to_string())];
    for at in ["easy", "land"] {
        if text.contains(&format!("@{at}\n")) {
            others.push(("target", format!("target @{at}"), format!("choose target @{at}")));
        }
    }
    others.extend(giving.iter().map(|n| (GIVES, format!("choose @{n}"), format!("choose @{n}"))));
    others.extend(mana.map(|(fact, a)| (MANA, fact, format!("activate {a}"))));
    let facts = others.iter().map(|o| format!("offered {}\n", o.1));
    let facts = format!("[expect]\n{}", facts.collect::<String>());
    let facts = steps(&text.replace(begin, ""), &facts).into_iter();
    let others = facts.zip(&others);
    let mut search = Search {
        head: &head,
        others: others
            .map(|(fact, o)| (o.0, fact, format!("p1 {}", o.2)))
            .collect(),
        games: GAMES,
        deep: 0,
    };
    for &deep in DEEP {
        (search.games, search.deep) = (GAMES, deep);
        match search.from(begin) {
            End::TooMany => {}
            found => return found,
        }
    }
    End::TooMany
}

/// The first payment window of the board's scenario `text`: whether it lists each of `entries`, an
/// ability of a permanent named in the scenario. `Ok(None)`: something else is asked before it than
/// a target, or the play asks for no mana. `Err`: a step was refused, so the board is not played.
pub fn window(text: &str, entries: &[(String, usize)]) -> Result<Option<Vec<bool>>, String> {
    let targets = ["easy", "land"].map(|at| {
        let there = text.contains(&format!("@{at}\n"));
        there.then(|| format!("p1 choose target @{at}\n"))
    });
    let targets: String = targets.into_iter().flatten().collect();
    let facts = entries
        .iter()
        .map(|(n, a)| format!("offered activate @{n} {a}\n"));
    let facts = facts.collect::<String>();
    let text = format!("{text}{targets}[expect]\n{facts}");
    let sc = dsl::parse(&text).map_err(|e| format!("{e:?}\n{text}"))?;
    let mut e = CoreEngine::new();
    e.setup(&sc).map_err(|why| format!("{why:?}\n{text}"))?;
    let mut topic = "";
    let mut listed = Vec::new();
    for (n, s) in sc.steps.iter().enumerate() {
        match &s.item {
            // The play itself, then each target that is asked for.
            Step::Act(a) if n == 0 || topic == "target" => {
                e.apply(a).map_err(|why| format!("{why:?}\n{text}"))?;
                let asked = e.pending_choice().transpose();
                topic = asked.map_err(|why| format!("{why:?}"))?.map_or("", |c| c.topic);
            }
            Step::Act(_) => {}
            _ if topic != MANA => return Ok(None),
            fact => listed.push(holds(&mut e, fact)),
        }
    }
    Ok(Some(listed))
}
