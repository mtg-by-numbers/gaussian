//! `gx-front::lower::players::vote`: "starting with you, each player votes for [a word] or [a
//! word]", and what the votes for a word then do (CR 701.38).
//!
//! A vote is a choice of one word by each player in turn (701.38a), so the loop of the release is
//! kept and each word gets a bound number, 0 before the loop:
//!
//! ```text
//! a = 0; b = 0; for each player p, from you: p chooses one: { a = a + 1 } or { b = b + 1 }
//! ```
//!
//! | Later read | Read as |
//! |---|---|
//! | `Votes(Word)` | the word's number |
//! | `Voted(Word)` | it is more than 0 |
//! | `MostVotes(Word)` | it is more than every other word's (no word has the most in a tie) |
//! | `MostVotes(Word, tied)` | of two words, it is not less than the other's |
//!
//! A vote for an object is a choice of one by each player whose picks are counted: "with the most votes" is
//! every object no other has more votes than (`lanes::pick_set`, `Pick.votes`).
//!
//! A vote for a colour is one for its name, and "each colour with the most votes or tied" is said for one colour
//! after the other.
//!
//! What each player chose is kept, one answer a player, where a text asks who chose what or the choice is secret
//! ([`kept_apart`], [`super::secret`]): a secret vote for a word or for a player, and "each opponent chooses [a word] or
//! [a word]", which is no vote (701.38c). "For each player, choose friend or foe" is the controller's choice for each.
//!
//! | Later read | Read as |
//! |---|---|
//! | `VotedFor(Word, p)` | the answer of `p` is the word's number, from 1 |
//! | `AllVotedFor(Word)` | the highest and the lowest answer are that number |
//! | `Votes(Word)`, `Votes(Player p)` | how many answers are that |
//! | `ReceivedAVote(p)` | some answer is `p` |
//!
//! Any other read of the vote, a secret one for an object, or a second vote in the body keeps the refusal. So does
//! the card that has a player vote in another's place. Each loop here is one over the voters (`Seats::Voters`), who
//! may have more than one vote (701.38d).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::chosen::UNUSED;
use super::took::{bind_as, has_kind, node, obj, set_field};
use crate::json::Value;
use crate::lower::lanes::m1_thisway::lowered_copy;
use crate::lower::{Refusal, args, field, kind};
use gx_ir::ability::Ability;

/// The first word's bound number; the release counts its own from 0.
const FIRST: i64 = 200;

/// The result that a vote for objects is read by: the last a choice may have, far above the release's.
const CHOICE: i64 = 47;

/// The member of a loop whose body is one vote of each player ([`Seats::Voters`](gx_ir::players::Seats::Voters)).
/// No loop of the parser has it.
pub(super) const VOTERS: &str = "voters";

/// The most words of a vote: what one choice may offer.
const WORDS: usize = 8;

fn steps(v: Vec<Value>) -> Value {
    obj(&[("instructions", Value::Arr(v))])
}

fn number(k: usize) -> Value {
    node("BoundValue", Value::Int(id(k)))
}

fn id(k: usize) -> i64 {
    FIRST + i64::try_from(k).unwrap_or(0)
}

fn constant(n: i64) -> Value {
    node("Constant", Value::Int(n))
}

/// The voter and what the votes are for when the instruction `x` is a loop of one open vote by each
/// player.
fn ballot(x: &Value) -> Option<(&Value, &Value)> {
    cast(x, false)
}

/// The voter and what the votes are for when `x` is a loop of one vote by each player, secret or not.
fn cast(x: &Value, secret: bool) -> Option<(&Value, &Value)> {
    let each = (kind(x) == Some("ForEachPlayer")).then(|| args(x))?;
    let [one] = field(field(each, "body"), "instructions").arr()? else {
        return None;
    };
    let result = field(args(one), "result");
    let vote = field(args(one), "operation");
    let a = (kind(one) == Some("Effect") && kind(vote) == Some("Vote")).then(|| args(vote))?;
    let who = field(a, "actor");
    let voter = kind(who) == Some("One")
        && kind(args(who)) == Some("Bound")
        && args(args(who)) == field(each, "binding");
    let on = field(a, "ballot");
    // A secret vote is not told one by one, and every member not known here is refused.
    let hidden = matches!(a.get("secret"), Some(Value::Bool(true)));
    let plain = hidden == secret
        && a.obj()?.iter().all(|(k, _)| {
            matches!(k.as_str(), "actor" | "ballot" | "secret")
                || matches!(a.get(k), Some(Value::Null | Value::Bool(false)))
        });
    if !voter || !plain {
        return None;
    }
    crate::fields::consume(
        result,
        "CR 701.38b: the votes are read by what they are for, not by a result",
    );
    Some((who, on))
}

/// The voter and the words of a vote for a word, or for a colour by its name.
fn for_words(x: &Value) -> Option<(&Value, Vec<&str>)> {
    let (who, on) = ballot(x)?;
    let words: Vec<_> = (on.get("Words").or_else(|| on.get("Colors"))?.arr()?.iter())
        .map(Value::str)
        .collect::<Option<_>>()?;
    (2..=WORDS).contains(&words.len()).then_some((who, words))
}

/// The vote for an object: a `ChooseObjects` that `pick_set` alone reads, so that no lane takes it for a
/// choice whose picks are moved one player after another. No parser kind has this name.
pub(in crate::lower) const OBJECT: &str = "VoteObject";

/// The set that a vote for one of its objects is among: permanents, or cards that match a filter in some
/// players' graveyards.
fn for_objects(on: &Value) -> Option<Value> {
    if let Some(set) = on.get("Objects").filter(|v| !v.is_null()) {
        return Some(set.clone());
    }
    let f = on
        .get("GraveyardCards")
        .filter(|f| kind(f) == Some("AllOf"))?;
    let (zone, tests): (Vec<_>, Vec<_>) =
        (args(f).arr()?.iter()).partition(|t| kind(t) == Some("InZone"));
    let [zone] = zone[..] else { return None };
    let filter = node("AllOf", Value::Arr(tests.into_iter().cloned().collect()));
    Some(node(
        "Zone",
        obj(&[
            ("filter", filter),
            ("kind", Value::Str("Card".into())),
            ("scope", args(zone).clone()),
        ]),
    ))
}

/// Whether the set `x` is where the candidates are, every permanent or the cards in every graveyard: any
/// other place would be a test of its own on what won.
fn candidates_zone(x: &Value) -> bool {
    let scope = field(x, "scope");
    match field(x, "kind").str() {
        Some("Permanent") => scope.get("Shared").and_then(Value::str) == Some("Battlefield"),
        Some("Card") => scope.get("Players").is_some_and(|p| {
            kind(field(p, "players")) == Some("All") && field(p, "zone").str() == Some("Graveyard")
        }),
        _ => false,
    }
}

/// `v` with the objects that have the most votes as what the choice [`CHOICE`] chose.
fn winners(v: &Value) -> Value {
    let most = |v: &Value| {
        let f = field(args(v), "filter");
        kind(v) == Some("Zone")
            && kind(f) == Some("State")
            && args(f).str() == Some("MostVotes")
            && candidates_zone(args(v))
    };
    match v {
        _ if most(v) => node("Selected", Value::Int(CHOICE)),
        Value::Obj(m) => Value::Obj(m.iter().map(|(k, x)| (k.clone(), winners(x))).collect()),
        Value::Arr(xs) => Value::Arr(xs.iter().map(winners).collect()),
        _ => v.clone(),
    }
}

/// The instructions `ins` whose players vote for objects, each vote as a choice of one that `pick_set`
/// reads; `None` for any other list.
fn among_objects(ins: &[Value]) -> Option<Vec<Value>> {
    let i = ins.iter().position(|x| ballot(x).is_some())?;
    let (who, on) = ballot(&ins[i])?;
    let from = for_objects(on)?;
    let choice = obj(&[
        ("player", args(who).clone()),
        ("objects", from),
        ("count", obj(&[("Exactly", constant(1))])),
        ("constraints", Value::Arr(Vec::new())),
    ]);
    let one = node(
        "Effect",
        obj(&[
            ("result", Value::Int(CHOICE)),
            ("operation", node(OBJECT, choice)),
        ]),
    );
    let mut copy = ins.to_vec();
    copy[i] = voters(&ins[i], one)?;
    for x in &mut copy[i + 1..] {
        *x = winners(x);
    }
    let left = ["Vote", "Votes", "Voted", "VotedFor", "MostVotes"];
    let same = |x: &Value| left.iter().any(|k| has_kind(x, k));
    (!copy.iter().any(same)).then_some(copy)
}

/// The loop `x` over the voters, `one` in place of its vote.
fn voters(x: &Value, one: Value) -> Option<Value> {
    let Value::Obj(mut m) = set_field(args(x), "body", steps(vec![one]))? else {
        return None;
    };
    m.push((VOTERS.into(), Value::Bool(true)));
    Some(node("ForEachPlayer", Value::Obj(m)))
}

/// The loop `x` with each vote as the choice that adds one to its word's number.
fn counted(x: &Value, who: &Value, n: usize) -> Option<Value> {
    let one_more = |k: usize| {
        let sum = node("Add", Value::Arr(vec![number(k), constant(1)]));
        node("Program", steps(vec![bind_as(id(k), sum)]))
    };
    // Wrong lowering (scenario mutant): each vote is for the first word.
    let of = |k| {
        if crate::toggle::on("each-vote-is-for-the-first-word") {
            0
        } else {
            k
        }
    };
    let choice = node(
        "ChooseAction",
        obj(&[
            ("actor", who.clone()),
            (
                "options",
                Value::Arr((0..n).map(|k| one_more(of(k))).collect()),
            ),
            ("villainous", Value::Bool(false)),
        ]),
    );
    let ask = node("Effect", obj(&[("operation", choice)]));
    voters(x, ask)
}

/// Which word `v` names, `{"Word": w}`.
fn word(v: &Value, words: &[&str]) -> Option<usize> {
    let w = v.get("Word")?.str()?;
    words.iter().position(|x| *x == w)
}

/// "Word `k`'s number is `cmp` than `than`".
fn compare(k: usize, cmp: &str, than: Value) -> Value {
    let test = obj(&[("comparison", Value::Str(cmp.into())), ("value", than)]);
    node(
        "Compare",
        obj(&[("left", number(k)), ("test", node("Compare", test))]),
    )
}

/// `v` as a test of the numbers when it asks which word has the most votes.
fn most(v: &Value, words: &[&str]) -> Option<Value> {
    let k = word(field(v, "option"), words)?;
    let tied = match v.get("tied") {
        None | Some(Value::Null | Value::Bool(false)) => false,
        // CR 701.38: with three words a tie may be between two others.
        Some(Value::Bool(true)) if words.len() == 2 => true,
        _ => return None,
    };
    // Wrong lowering (scenario mutant): a tie is nobody's.
    let tied = tied && !crate::toggle::on("a-tied-vote-does-nothing");
    let cmp = if tied { "GreaterOrEqual" } else { "Greater" };
    let mut each: Vec<_> = (0..words.len())
        .filter(|j| *j != k)
        .map(|j| compare(k, cmp, number(j)))
        .collect();
    match each.len() {
        1 => each.pop(),
        _ => Some(node("AllOf", Value::Arr(each))),
    }
}

/// `v` with each read of the vote as a read of the numbers.
fn told(v: &Value, words: &[&str]) -> Value {
    let read = match kind(v) {
        Some("Votes") => word(args(v), words).map(number),
        Some("Voted") => word(args(v), words).map(|k| compare(k, "Greater", constant(0))),
        Some("MostVotes") => most(args(v), words),
        _ => None,
    };
    if let Some(r) = read {
        return r;
    }
    match v {
        Value::Obj(m) => Value::Obj(m.iter().map(|(k, x)| (k.clone(), told(x, words))).collect()),
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| told(x, words)).collect()),
        _ => v.clone(),
    }
}

/// `x`, or when it gives protection from each colour with the most votes, `x` for one colour after the other,
/// each if no other colour has more votes.
fn for_each_winner(x: Value, words: &[&str]) -> Vec<Value> {
    if one_winner(&x, words[0]).is_none() {
        return vec![x];
    }
    // Wrong lowering (scenario mutant): a colour has to have more votes than any other.
    let cmp = if crate::toggle::on("tied-colours-lose-the-vote") {
        "Greater"
    } else {
        "GreaterOrEqual"
    };
    let one = |(k, w): (usize, &&str)| {
        let tests = (0..words.len()).filter(|j| *j != k);
        let tests = tests.map(|j| compare(k, cmp, number(j))).collect();
        let then = vec![one_winner(&x, w)?];
        let parts = obj(&[
            ("condition", node("AllOf", Value::Arr(tests))),
            ("then", steps(then)),
            ("otherwise", steps(Vec::new())),
        ]);
        Some(node("If", parts))
    };
    words.iter().enumerate().filter_map(one).collect()
}

/// `v` with protection from the colour `w` in the place of each winning one; `None` when it names none.
fn one_winner(v: &Value, w: &str) -> Option<Value> {
    if kind(v) == Some("Protection") && args(v).str() == Some("EachWinningColor") {
        let of = obj(&[
            ("filter", node("Color", Value::Str(w.into()))),
            ("kind", Value::Str("Any".into())),
        ]);
        return set_field(v, "args", obj(&[("Objects", of)]));
    }
    let each: Vec<_> = match v {
        Value::Obj(m) => m.iter().map(|(_, x)| one_winner(x, w)).collect(),
        Value::Arr(xs) => xs.iter().map(|x| one_winner(x, w)).collect(),
        _ => return None,
    };
    each.iter().any(Option::is_some).then(|| replaced(v, each))
}

/// `v` with each member or item that `new` has a value for replaced.
fn replaced(v: &Value, new: Vec<Option<Value>>) -> Value {
    match v {
        Value::Obj(m) => {
            let one = |((k, x), y): (&(String, Value), Option<Value>)| {
                (k.clone(), y.unwrap_or_else(|| x.clone()))
            };
            Value::Obj(m.iter().zip(new).map(one).collect())
        }
        Value::Arr(xs) => {
            let each = xs.iter().zip(new);
            Value::Arr(each.map(|(x, y)| y.unwrap_or_else(|| x.clone())).collect())
        }
        _ => v.clone(),
    }
}

/// What the players of [`kept_apart`] choose from: the words, none for a choice of a player.
struct Asked {
    /// The loop that asks each of them.
    each: Value,
    words: Vec<String>,
    /// Whether each may answer more than once (CR 701.38d).
    votes: bool,
}

/// One choice of one of several words, by the player `who` says, as the loop's step.
fn word_step(by: Value, of: Value, words: usize, open: bool) -> Value {
    let a = obj(&[
        ("by", by),
        ("of", of),
        ("words", Value::Int(i64::try_from(words).unwrap_or(0))),
        ("open", Value::Bool(open)),
    ]);
    let step = node(super::secret::WORD, a);
    node("Effect", obj(&[("operation", step)]))
}

/// The words of the `ChooseValue` with arguments `a`, one of which is chosen openly.
fn chosen_words(a: &Value) -> Option<Vec<String>> {
    let t = field(a, "terms");
    let one = field(field(t, "count"), "Exactly");
    let plain = field(a, "kind").str() == Some("Word")
        && kind(one) == Some("Constant")
        && args(one).int() == Some(1)
        && ["except", "ordered", "random", "unchosen", "secret"]
            .iter()
            .all(|k| t.get(k).is_none_or(crate::lower::statics::is_inert));
    let word = |o: &Value| {
        (kind(o) == Some("Text"))
            .then(|| args(o).str())?
            .map(str::to_owned)
    };
    let words = field(t, "options").arr()?.iter().map(word);
    let words: Vec<_> = words.collect::<Option<_>>().filter(|_| plain)?;
    (2..=WORDS).contains(&words.len()).then_some(words)
}

/// The question the instruction `x` asks each player, when what each one chose is kept.
fn asked(x: &Value) -> Option<Asked> {
    if let Some((who, on)) = cast(x, true) {
        let me = args(who).clone();
        let step = if let Some(set) = on.get("Players") {
            let a = obj(&[("by", me), ("among", set.clone())]);
            node(
                "Effect",
                obj(&[("operation", node(super::secret::PLAYER, a))]),
            )
        } else {
            let n = on.get("Words")?.arr()?.len();
            word_step(me.clone(), me, n, false)
        };
        let words = on.get("Words").and_then(Value::arr).unwrap_or(&[]);
        let words: Vec<_> =
            (words.iter().map(|w| w.str().map(str::to_owned))).collect::<Option<_>>()?;
        if words.len() == 1 || words.len() > WORDS {
            return None;
        }
        let votes = kind(field(args(x), "players")) == Some("All");
        // CR 701.38a, 101.4: nobody sees who has voted for what, so that you are asked first tells nothing.
        let each = if votes {
            let from_you = set_field(args(x), "starting_with", you())?;
            voters(&node("ForEachPlayer", from_you), step)?
        } else {
            node(
                "ForEachPlayer",
                set_field(args(x), "body", steps(vec![step]))?,
            )
        };
        return Some(Asked { each, words, votes });
    }
    if kind(x) == Some("ForEachPlayer") {
        let [one] = field(field(args(x), "body"), "instructions").arr()? else {
            return None;
        };
        let op = field(args(one), "operation");
        let who = field(args(op), "choosers");
        let own = kind(one) == Some("Effect")
            && kind(op) == Some("ChooseValue")
            && kind(who) == Some("One")
            && kind(args(who)) == Some("Bound")
            && args(args(who)) == field(args(x), "binding");
        let words = own.then(|| chosen_words(args(op)))??;
        let me = args(who).clone();
        let step = word_step(me.clone(), me, words.len(), true);
        let each = node(
            "ForEachPlayer",
            set_field(args(x), "body", steps(vec![step]))?,
        );
        return Some(Asked {
            each,
            words,
            votes: false,
        });
    }
    let op = (kind(x) == Some("Effect")).then(|| field(args(x), "operation"))?;
    let a = (kind(op) == Some("ChooseValue")).then(|| args(op))?;
    let words = (kind(field(a, "choosers")) == Some("All")).then(|| chosen_words(a))??;
    // What was chosen is asked by its words, never by the number of this instruction.
    field(args(x), "result").uint().filter(|&r| r >= UNUSED)?;
    friend_or_foe(words)
}

/// "For each player, choose friend or foe": you choose for each, not they (the rulings of 2018-06-08).
fn friend_or_foe(words: Vec<String>) -> Option<Asked> {
    if words != ["Friend", "Foe"] {
        return None;
    }
    let me = node("Bound", Value::Int(0));
    // Wrong lowering (scenario mutant): each player says which one they are.
    let by = if crate::toggle::on("each-player-is-their-own-friend") {
        me.clone()
    } else {
        you()
    };
    let each = node(
        "ForEachPlayer",
        obj(&[
            ("binding", Value::Int(0)),
            ("body", steps(vec![word_step(by, me, 2, true)])),
            ("in_chosen_direction", Value::Bool(false)),
            ("players", obj(&[("kind", Value::Str("All".into()))])),
            ("starting_with", Value::Null),
        ]),
    );
    Some(Asked {
        each,
        words,
        votes: false,
    })
}

fn you() -> Value {
    obj(&[("kind", Value::Str("AbilityController".into()))])
}

/// "`left` is `cmp` than `n`".
fn number_is(left: Value, cmp: &str, n: i64) -> Value {
    let test = obj(&[
        ("comparison", Value::Str(cmp.into())),
        ("value", constant(n)),
    ]);
    node(
        "Compare",
        obj(&[("left", left), ("test", node("Compare", test))]),
    )
}

/// `v` with each read of what the players of `x` chose as a read of the answers kept.
fn read_apart(v: &Value, x: &Asked) -> Value {
    let word = |v: &Value| {
        let w = v.get("Word")?.str()?;
        let k = x.words.iter().position(|y| y == w)?;
        i64::try_from(k + 1).ok()
    };
    let answers = |how: &str| {
        let own = Value::Str("ChosenNumber".into());
        let all = obj(&[("kind", Value::Str("All".into()))]);
        let how = Value::Str(how.into());
        node(
            "AmongPlayers",
            obj(&[("aggregation", how), ("number", own), ("players", all)]),
        )
    };
    let for_player = |p: &Value| node(super::secret::FOR_PLAYER, p.clone());
    let a = args(v);
    let read = match kind(v) {
        Some("RevealChoices") if matches!(field(a, "kind").str(), Some("Word" | "Player")) => {
            let number = Value::Str("Number".into());
            Some(node("RevealChoices", obj(&[("kind", number)])))
        }
        Some("Votes") => match a.get("Player") {
            Some(p) if x.words.is_empty() => Some(for_player(p)),
            _ => word(a).map(|k| node(super::secret::TIMES, Value::Int(k))),
        },
        // A player with more than one vote has more than one answer (CR 701.38d).
        Some("VotedFor") if !x.votes => word(field(a, "option")).map(|k| {
            let own = obj(&[
                ("number", Value::Str("ChosenNumber".into())),
                ("player", field(a, "player").clone()),
            ]);
            number_is(node("PlayerNumber", own), "Equal", k)
        }),
        Some("AllVotedFor") => word(a).map(|k| {
            let of = |how| number_is(answers(how), "Equal", k);
            node("AllOf", Value::Arr(vec![of("Maximum"), of("Minimum")]))
        }),
        Some("PlayerState")
            if x.words.is_empty() && field(a, "state").str() == Some("ReceivedAVote") =>
        {
            Some(number_is(
                for_player(field(a, "player")),
                "GreaterOrEqual",
                1,
            ))
        }
        _ => None,
    };
    if let Some(r) = read {
        return r;
    }
    match v {
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(k, y)| (k.clone(), read_apart(y, x)))
                .collect(),
        ),
        Value::Arr(xs) => Value::Arr(xs.iter().map(|y| read_apart(y, x)).collect()),
        _ => v.clone(),
    }
}

/// The instructions `ins` with what each player chose kept for that player (module docs).
fn kept_apart(ins: &[Value]) -> Option<Vec<Value>> {
    let (i, x) = (ins.iter().enumerate()).find_map(|(i, v)| Some((i, asked(v)?)))?;
    let mut copy = ins[..i].to_vec();
    copy.push(x.each.clone());
    copy.extend(ins[i + 1..].iter().map(|v| read_apart(v, &x)));
    let left = [
        "Vote",
        "Votes",
        "Voted",
        "VotedFor",
        "AllVotedFor",
        "MostVotes",
    ];
    let said = copy.iter().any(|v| left.iter().any(|k| has_kind(v, k)))
        || copy.iter().any(|v| super::holds_word(v, "ReceivedAVote"));
    (!said).then_some(copy)
}

/// The instructions `ins` whose players vote, with a bound number for each word or a pick for the objects;
/// `None` for any other list.
fn body(ins: &[Value]) -> Option<Vec<Value>> {
    if let Some(copy) = among_objects(ins) {
        return Some(copy);
    }
    if let Some(copy) = kept_apart(ins) {
        return Some(copy);
    }
    let i = ins.iter().position(|x| for_words(x).is_some())?;
    let (who, words) = for_words(&ins[i])?;
    let after: Vec<_> = (ins[i + 1..].iter())
        .flat_map(|x| for_each_winner(told(x, &words), &words))
        .collect();
    let left = [
        "Vote",
        "Votes",
        "Voted",
        "MostVotes",
        "VotedFor",
        "BindValue",
    ];
    if (after.iter().chain(&ins[..i])).any(|x| left.iter().any(|k| has_kind(x, k))) {
        return None;
    }
    let mut copy = ins[..i].to_vec();
    copy.extend((0..words.len()).map(|k| bind_as(id(k), constant(0))));
    copy.push(counted(&ins[i], who, words.len())?);
    copy.extend(after);
    Some(copy)
}

/// `v` with every list of instructions that holds a vote as its [`body`]; `None` when there is none.
fn plain(v: &Value) -> Option<Value> {
    if let Some(new) = v.arr().and_then(body) {
        return Some(Value::Arr(new));
    }
    let new: Vec<_> = match v {
        Value::Arr(xs) => xs.iter().map(plain).collect(),
        Value::Obj(m) => m.iter().map(|(_, x)| plain(x)).collect(),
        _ => return None,
    };
    new.iter().any(Option::is_some).then(|| replaced(v, new))
}

/// The copy of the instruction `a` in `b`, the condition on it when there is one ([`for_each_winner`]).
fn said<'a>(a: &Value, b: &'a Value) -> &'a Value {
    let then = field(field(args(b), "then"), "instructions").arr();
    match then {
        Some([one]) if kind(b) == Some("If") && kind(a) != Some("If") => one,
        _ => b,
    }
}

/// Credits what the lowering read of the numbers that stand for the votes: a list that grew lines up
/// from its end.
fn credit(since: crate::fields::Mark, old: &Value, new: &Value) {
    match (old, new) {
        (Value::Arr(x), Value::Arr(y)) => {
            for (a, b) in x.iter().rev().zip(y.iter().rev()) {
                if x.len() != y.len() {
                    crate::fields::read_rewritten(since, a, said(a, b));
                }
                credit(since, a, b);
            }
        }
        (Value::Obj(x), Value::Obj(y)) => {
            for ((_, a), (_, b)) in x.iter().zip(y) {
                credit(since, a, b);
            }
        }
        _ => {}
    }
}

/// The ability `a` whose players vote for words, lowered with a number for each word. It is asked before
/// the readers of what an earlier instruction did, which then find the instructions as they lower.
pub(in crate::lower) fn ability(a: &Value) -> Option<Result<Ability, Refusal>> {
    let copy = plain(a)?;
    let since = crate::fields::mark();
    let lowered = lowered_copy(a, &copy);
    if lowered.is_ok() {
        credit(since, a, &copy);
    }
    Some(lowered)
}
