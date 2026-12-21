//! Template `life-zone`: life gained and lost by zone-change triggers, played with real cards
//! (#6485).
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Interaction templates".
//! The subject is a printed permanent whose one trigger is a zone change ([`token_zone::event`]:
//! its own entering, leaving or death, or a watcher of another creature dying or entering) and
//! whose effect is one or two fixed life gains or losses for its controller, each opponent or each
//! player. The rules, paraphrased: a gain or loss of life moves the named players' totals by that
//! amount (CR 119.3); "you" is the controller of the trigger, who is whoever controlled the source
//! as the event happened, looked back at for a source that left (CR 603.3a, 603.10a); a trigger
//! that hears its own death fires on a destroy and not on an exile, a leaves trigger on either
//! (CR 700.4, 603.6c), an enters trigger as the card is put onto the battlefield (CR 603.6a);
//! triggers that fire together go on the stack in turn order from the active player, so the
//! last seat's resolves first (CR 603.3b); a player at 0 or less life loses at the next check of
//! the state-based actions, which comes before anyone gets priority, between two resolutions
//! (CR 119.6, 704.5a, 117.5); a player who left takes their abilities off the stack (CR 800.4a).
//! Every expected fact comes from the printed record and these rules ([`resolve`]), never from
//! the engine.

use super::expand::{self, Bindings, LIBS};
use super::face::{Corpus, Face, arr_at, at, int_at, str_at};
use super::token_zone::{self, Shape, Tok, Who};
use super::two::{perm, plain_ann};
use super::{Case, Expansion, case_name};
use gx_front::json::Value;

const TPL: &str = include_str!("../../templates/life-zone.tpl");
const NAME: &str = "life-zone";
/// A real permanent whose one trigger, on another creature dying, has each opponent lose 1 life.
pub const RIVAL_DIES: &str = "d0e810bb-5f38-4045-a718-30d423c05659";
/// A real permanent whose one trigger, on another creature entering, has its controller gain 1
/// life.
pub const RIVAL_ENTERS: &str = "6ca2a89e-7032-4864-b4e9-66f3178f90ab";
const ALL: [usize; 4] = [1, 2, 3, 4];

/// Whom one life instruction names.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Whom {
    /// The trigger's controller.
    You,
    /// Each opponent of the controller still in the game.
    Opponents,
    /// Each player still in the game.
    Each,
}

/// One life instruction: whom, and the change (a gain positive, a loss negative).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Life {
    pub whom: Whom,
    pub delta: i64,
}

fn whom(v: &Value) -> Option<Whom> {
    let you = str_at(v, &["args", "kind"]) == Some("AbilityController");
    match str_at(v, &["kind"])? {
        "One" if you => Some(Whom::You),
        "OpponentsOf" if you => Some(Whom::Opponents),
        "All" => Some(Whom::Each),
        _ => None,
    }
}

/// One instruction that gains or loses a fixed amount of life for [`Whom`], and nothing more.
pub fn life_ins(ins: &Value) -> Option<Life> {
    let op =
        (str_at(ins, &["kind"]) == Some("Effect")).then(|| at(ins, &["args", "operation"]))??;
    let a = op.get("args")?;
    let fixed = str_at(a, &["amount", "kind"]) == Some("Constant");
    let n = int_at(a, &["amount", "args"]).filter(|&n| n > 0 && fixed)?;
    let whom = whom(a.get("players")?)?;
    match str_at(op, &["kind"])? {
        "GainLife" => Some(Life { whom, delta: n }),
        "LoseLife" => Some(Life { whom, delta: -n }),
        _ => None,
    }
}

/// A body of one or two life instructions ([`life_ins`]).
pub fn life_body(body: Option<&Value>) -> Option<Vec<Life>> {
    let ins = arr_at(body?, &["instructions"])?;
    (1..=2).contains(&ins.len()).then_some(())?;
    ins.iter().map(life_ins).collect()
}

fn played(t: &Value) -> Option<(Shape, Vec<Life>)> {
    let plain = plain_ann(t) && t.get("intervening_if").is_some_and(Value::is_null);
    let parts = plain.then(|| life_body(t.get("body")))??;
    Some((token_zone::event(t.get("event")?)?, parts))
}

/// A subject's shape and life instructions: a permanent (no planeswalker) with one played trigger
/// and nothing else that acts. A token-only enters watcher is left out (no case makes a token
/// enter), and so is a dies trigger on a card that is no creature.
pub fn spec(f: &Face) -> Option<(Shape, Vec<Life>)> {
    if !perm(f) || f.is("Planeswalker") {
        return None;
    }
    let mut found = None;
    for a in &f.abilities {
        match (a.kind == "Triggered").then(|| played(&a.value)).flatten() {
            Some(x) if found.is_none() => found = Some(x),
            None if token_zone::idle(a) => {}
            _ => return None,
        }
    }
    let (s, parts) = found?;
    let bad =
        matches!(s, Shape::WatchEnters(_, Tok::Only)) || (s == Shape::Dies && !f.is("Creature"));
    (!bad).then_some((s, parts))
}

fn class(f: &Face) -> String {
    spec(f).map_or_else(String::new, |(s, parts)| {
        let w: Vec<String> = parts
            .iter()
            .map(|p| format!("{:?}{}", p.whom, p.delta.signum()))
            .collect();
        format!("{s:?}/{}", w.join("+"))
    })
}

/// Seat `s`'s next seat in turn order.
fn next(s: usize, by: usize) -> usize {
    (s - 1 + by) % 4 + 1
}

/// The life totals after the triggers `order` resolve one by one from `life`, and the seats that
/// lost: an ability whose controller has left does nothing (800.4a); each instruction moves the
/// totals of the seats it names that are still in the game (119.3, 102.3); after each resolution
/// every seat at 0 or less life loses (119.6, 704.5a, 117.5).
pub fn resolve(mut life: [i64; 4], order: &[(usize, &[Life])]) -> ([i64; 4], [bool; 4]) {
    let mut lost = [false; 4];
    for &(c, parts) in order {
        if lost[c - 1] {
            continue;
        }
        for p in parts {
            for s in ALL {
                let named = match p.whom {
                    Whom::You => s == c,
                    Whom::Opponents => s != c,
                    Whom::Each => true,
                };
                if named && !lost[s - 1] {
                    life[s - 1] += p.delta;
                }
            }
        }
        for s in 0..4 {
            lost[s] |= life[s] <= 0;
        }
    }
    (life, lost)
}

/// The net change the subject's instructions alone make to seat `s`, controlled by `c`.
fn net(parts: &[Life], c: usize, s: usize) -> i64 {
    let (life, _) = resolve([100; 4], &[(c, parts)]);
    life[s - 1] - 100
}

/// One form a subject is played in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Form {
    /// The event fires the trigger on another seat's turn; every total starts at 20.
    Fire,
    /// The leaving subject is exiled: a leaves trigger fires, a dies trigger does not.
    Exile,
    /// The watched creature is one the filter does not name: nothing fires.
    Miss,
    /// The leaving subject is owned by the next seat and controlled by its controller.
    Borrowed,
    /// A seat the subject makes lose life starts at that amount: it ends at 0 and loses.
    Zero,
    /// A rival watcher's trigger fires too and resolves after the subject's (its seat is earlier
    /// in turn order from the active seat).
    First,
    /// The rival's trigger resolves before the subject's.
    Last,
}

impl Form {
    fn word(self) -> &'static str {
        match self {
            Form::Fire => "fire",
            Form::Exile => "exile",
            Form::Miss => "miss",
            Form::Borrowed => "borrowed",
            Form::Zero => "zero",
            Form::First => "first",
            Form::Last => "last",
        }
    }
}

/// Whether a rival watcher of creatures dying or entering hears the event too: the object that
/// moves is a creature (the subject itself only when it is one).
fn rival_hears(s: Shape, creature: bool) -> bool {
    match s {
        Shape::Dies | Shape::WatchDies(..) | Shape::WatchEnters(..) => true,
        Shape::Leaves | Shape::Enters => creature,
    }
}

/// The forms of a subject: `creature` says whether it is one.
pub fn forms(s: Shape, parts: &[Life], creature: bool) -> Vec<Form> {
    let mut v = vec![Form::Fire];
    if matches!(s, Shape::Dies | Shape::Leaves) {
        v.extend([Form::Exile, Form::Borrowed]);
    }
    if miss(s).is_some() {
        v.push(Form::Miss);
    }
    if ALL.iter().any(|&p| net(parts, 1, p) < 0) {
        v.push(Form::Zero);
    }
    if rival_hears(s, creature) {
        v.extend([Form::First, Form::Last]);
    }
    v
}

/// The seats of a case with the subject's controller `c`: the active seat, the seat whose creature
/// a watcher hears (`t`) and the rival's seat (`d`).
struct Seats {
    a: usize,
    c: usize,
    t: usize,
    d: usize,
}

fn seats(s: Shape, form: Form, c: usize) -> Seats {
    // A watcher hears its own seat's creature or an opponent's; a miss by seat takes the other.
    let yours = matches!(
        s,
        Shape::WatchDies(Who::Yours, _) | Shape::WatchEnters(Who::Yours, _)
    );
    let flip = form == Form::Miss && miss(s) == Some(Miss::Seat);
    let t = if yours != flip { c } else { next(c, 1) };
    match form {
        // The active seat is neither the subject's nor the rival's: the subject's resolves first
        // when its seat comes later in turn order.
        Form::First => Seats {
            a: next(c, 2),
            c,
            t,
            d: next(c, 3),
        },
        Form::Last => Seats {
            a: next(c, 3),
            c,
            t,
            d: next(c, 2),
        },
        _ => Seats {
            a: next(c, 1),
            c,
            t,
            d: next(c, 2),
        },
    }
}

/// What a watcher's miss changes: the moved creature's token word, else its seat.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Miss {
    Token,
    Seat,
}

/// How a watcher is shown a creature its filter does not name, if it can be: a token or a card
/// against its token word (a dies watcher only: no case makes a token enter), else a creature of
/// the seat its filter leaves out.
fn miss(s: Shape) -> Option<Miss> {
    let (w, t, dies) = match s {
        Shape::WatchDies(w, t) => (w, t, true),
        Shape::WatchEnters(w, t) => (w, t, false),
        _ => return None,
    };
    if t != Tok::Any && dies {
        Some(Miss::Token)
    } else {
        (w != Who::Any).then_some(Miss::Seat)
    }
}

/// Whether the trigger fires in `form`.
fn fires(s: Shape, form: Form) -> bool {
    match form {
        Form::Miss => false,
        Form::Exile => s == Shape::Leaves,
        _ => true,
    }
}

/// The starting life totals of a case: 20 each, but in `Zero` the first seat the subject makes
/// lose life starts at that amount, and with a rival the subject's and the rival's seats start at
/// the first pair of totals (from 20, 1, 2, ... 5) at which the order of the two triggers changes
/// what the rules make of them, if there is one.
fn start(parts: &[Life], rival: &[Life], form: Form, ss: &Seats) -> [i64; 4] {
    let mut life = [20; 4];
    let at = |s: usize| -net(parts, ss.c, s);
    match form {
        Form::Zero => {
            let l = (0..4).map(|k| next(ss.c, k)).find(|&s| at(s) > 0);
            if let Some(l) = l {
                life[l - 1] = at(l);
            }
        }
        Form::First | Form::Last => {
            let (c, d) = (ss.c - 1, ss.d - 1);
            let tries = [20, 1, 2, 3, 4, 5];
            let pairs = tries
                .iter()
                .flat_map(|&x| tries.iter().map(move |&y| (x, y)));
            for (x, y) in pairs {
                let mut l = [20; 4];
                (l[c], l[d]) = (x, y);
                let one = resolve(l, &[(ss.d, rival), (ss.c, parts)]);
                if one != resolve(l, &[(ss.c, parts), (ss.d, rival)]) {
                    return l;
                }
            }
        }
        _ => {}
    }
    life
}

/// The facts of every seat after: a seat that lost, or its total and that it is still in.
fn after(life: [i64; 4], lost: [bool; 4]) -> String {
    let row = |s: usize| match lost[s - 1] {
        true => format!("lost p{s}"),
        false => format!("life p{s} {}\nalive p{s}", life[s - 1]),
    };
    ALL.map(row).join("\n")
}

/// The setup lines and the action that moves the object a case's event is about, and where that
/// object ends (a fact only while its owner is in the game).
fn event(s: Shape, form: Form, ss: &Seats) -> (String, String, (usize, String)) {
    let Seats { c, t, .. } = *ss;
    match s {
        Shape::Dies | Shape::Leaves => {
            let (o, ctl) = match form {
                Form::Borrowed => (next(c, 1), format!(" controller p{c}")),
                _ => (c, String::new()),
            };
            let (op, to) = match form {
                Form::Exile => ("EXILE", "exile"),
                _ => ("DESTROY", "graveyard"),
            };
            let setup = format!("card p{o} battlefield \"Subject\" as @s{ctl}");
            (
                setup,
                format!("p{o} op {op} @s"),
                (o, format!("zone @s {to}")),
            )
        }
        Shape::Enters => {
            let setup = format!("card p{c} hand \"Subject\" as @s");
            let act = format!("p{c} op MOVE @s battlefield");
            (setup, act, (c, "zone @s battlefield".into()))
        }
        Shape::WatchDies(_, tok) | Shape::WatchEnters(_, tok) => {
            // A token-only watcher hears a token and misses a card, a nontoken one the other way.
            let by_tok = form == Form::Miss && miss(s) == Some(Miss::Token);
            let token = (tok == Tok::Only) != by_tok;
            let dies = matches!(s, Shape::WatchDies(..));
            let (zone, tk) = match (dies, token) {
                (true, true) => ("battlefield", " token"),
                (true, false) => ("battlefield", ""),
                _ => ("hand", ""),
            };
            let setup = format!(
                "card p{c} battlefield \"Subject\" as @w\ncard p{t} {zone} \"Plain Creature\" as @v{tk}"
            );
            let (act, at) = if dies {
                (format!("p{t} op DESTROY @v"), "graveyard")
            } else {
                (format!("p{t} op MOVE @v battlefield"), "battlefield")
            };
            let fact = if token {
                String::new()
            } else {
                format!("zone @v {at}")
            };
            (setup, act, (t, fact))
        }
    }
}

/// The CR ids a case cites: life and the trigger's event, then what the form adds.
fn cites(s: Shape, form: Form) -> String {
    let ev = match (s, form) {
        (Shape::Enters | Shape::WatchEnters(..), _) => "603.6a",
        (Shape::Leaves, Form::Exile) => "603.6c 603.10a",
        (Shape::Leaves, _) => "603.6c 603.10a 701.8",
        (_, Form::Exile) => "603.6c 603.10a 700.4",
        _ => "603.6c 603.10a 700.4 701.8",
    };
    let more = match form {
        Form::Fire | Form::Exile => "",
        Form::Miss => " 603.2",
        Form::Borrowed => " 110.2",
        Form::Zero => " 119.6 704.5a 104.3b",
        Form::First | Form::Last => " 603.3b 117.5 119.6 704.5a 800.4a",
    };
    format!("119.3 603.3a {ev}{more}")
}

/// One case of a subject played in `form`, its controller `c`; `rival` is the fixed watcher's
/// instructions (it hears the same event, controlled by seat `d`).
fn case(s: Shape, parts: &[Life], form: Form, c: usize, rival: &[Life]) -> Option<Bindings> {
    let mut ss = seats(s, form, c);
    let life = start(parts, rival, form, &ss);
    if form == Form::Zero {
        // The seat brought to 0 is never the active one.
        let l = (1..=4).find(|&p| life[p - 1] < 20)?;
        if l == ss.a {
            ss.a = next(l, 1);
        }
    }
    let (mut setup, act, (owner, fact)) = event(s, form, &ss);
    let mut order: Vec<(usize, &[Life])> = Vec::new();
    if fires(s, form) {
        order.push((c, parts));
    }
    if matches!(form, Form::First | Form::Last) {
        setup.push_str(&format!("\ncard p{} battlefield \"Rival\"", ss.d));
        order.insert(usize::from(form == Form::First), (ss.d, rival));
    }
    for p in ALL.into_iter().filter(|&p| life[p - 1] != 20) {
        setup.push_str(&format!("\nlife p{p} {}", life[p - 1]));
    }
    let (end, lost) = resolve(life, &order);
    // A case that ends the game, or takes the active seat out, says more than the rules here.
    if lost.iter().filter(|&&l| l).count() > 2 || lost[ss.a - 1] {
        return None;
    }
    let mut expect = after(end, lost);
    if !lost[owner - 1] && !fact.is_empty() {
        expect = format!("{fact}\n{expect}");
    }
    let cites = cites(s, form);
    Some(Bindings::from([
        ("setup", setup),
        (
            "actions",
            format!("{act}\np{a} pass-to p{a} empty", a = ss.a),
        ),
        ("expect", expect),
        ("rule", cites.split(' ').next().unwrap_or_default().into()),
        ("cites", cites),
        ("turn", ss.a.to_string()),
    ]))
}

/// The template's cases: per kept card, each of its forms.
pub fn expand_life_zone(corpus: &Corpus) -> Expansion {
    let fixed = (
        corpus.by_id(super::token_sac::PLAIN),
        corpus.by_id(RIVAL_DIES).and_then(spec),
        corpus.by_id(RIVAL_ENTERS).and_then(spec),
    );
    let (Some(plain), Some((_, dies)), Some((_, enters))) = fixed else {
        return Expansion::default();
    };
    let want = (corpus.faces.iter()).filter(|f| spec(f).is_some());
    let p = expand::pick(
        want,
        class,
        |f| corpus.supported(&f.oracle_id),
        expand::PER_CLASS,
        expand::CAP,
    );
    let mut cases = Vec::new();
    for f in &p.faces {
        let Some((s, parts)) = spec(f) else { continue };
        let entering = matches!(s, Shape::Enters | Shape::WatchEnters(..));
        let (rival, rid) = if entering {
            (&enters, RIVAL_ENTERS)
        } else {
            (&dies, RIVAL_DIES)
        };
        for form in forms(s, &parts, f.is("Creature")) {
            let (c, _) = expand::seats(cases.len());
            let Some(mut b) = case(s, &parts, form, c, rival) else {
                continue;
            };
            b.extend([
                ("name", case_name(NAME, f, form.word())),
                ("id", f.oracle_id.clone()),
                ("plain", plain.oracle_id.clone()),
                ("rival", rid.to_string()),
                ("libs", LIBS.into()),
            ]);
            cases.push(Case::new(NAME, &b, TPL));
        }
    }
    cases.truncate(expand::CAP);
    Expansion {
        cases,
        unsupported: p.unsupported,
    }
}
