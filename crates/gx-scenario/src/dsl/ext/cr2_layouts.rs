//! `gx-scenario::dsl::ext::cr2_layouts`: the `layouts` lane's expectation and
//! setup words. A row is an [`ExtWord`]; the engine reads the parsed word in
//! `run::engine::ext::cr2_layouts`.

use super::{Arg, Cur, ExtWord, Problem};
use crate::dsl::err;

fn stats(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    Ok(vec![
        Arg::Handle(c.handle()?),
        Arg::Int(c.int("a power")?),
        Arg::Int(c.int("a toughness")?),
    ])
}

fn handle(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    Ok(vec![Arg::Handle(c.handle()?)])
}

fn count(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    Ok(vec![Arg::Int(i64::from(c.uint("a name choice count")?))])
}

fn face_cast(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let line = c.line;
    let h = c.handle()?;
    let face = c.int("a face")?;
    if !(0..=15).contains(&face) {
        return err(line, format!("face {face}: 0 to 15"));
    }
    let mode = match c.peek_word() {
        Some("half") => {
            c.i += 1;
            1
        }
        Some("inset") => {
            c.i += 1;
            3
        }
        Some("prototype") => {
            c.i += 1;
            4
        }
        Some("aftermath") => {
            c.i += 1;
            11
        }
        Some("fused") => {
            c.i += 1;
            2
        }
        None => 0,
        Some(w) => {
            return err(
                line,
                format!("cast mode {w:?}: half, fused, inset, prototype or aftermath"),
            );
        }
    };
    Ok(vec![Arg::Handle(h), Arg::Int(face), Arg::Int(mode)])
}

/// Expectation words of the `layouts` lane.
pub(super) const EXPECTS: &[ExtWord] = &[
    ExtWord {
        name: "card-stats",
        parse: stats,
        help: "card-stats @h P T: power and toughness of the card wherever it went (CR 400.7)",
    },
    ExtWord {
        name: "back-face-up",
        parse: handle,
        help: "back-face-up @h: the card's object has its back face up (CR 712.11a)",
    },
    ExtWord {
        name: "front-face-up",
        parse: handle,
        help: "front-face-up @h: the card's object has its front face up (CR 712.6a)",
    },
    ExtWord {
        name: "castable-face",
        parse: face_cast,
        help: "castable-face @h N [half|fused|inset|prototype|aftermath]: the pending decision lists casting the card as face N in that mode (CR 601.2a, 702.102a, 709.3, 712.8b, 716.3, 719.3)",
    },
    ExtWord {
        name: "not-castable-face",
        parse: face_cast,
        help: "not-castable-face @h N [half|fused|inset|prototype|aftermath]: the pending decision does not list casting the card as face N in that mode",
    },
    ExtWord {
        name: "name-choices",
        parse: count,
        help: "name-choices N: the pending card-name choice offers exactly N names (CR 201.4, 709.4a)",
    },
];

/// Setup words of the `layouts` lane.
pub(super) const SETUPS: &[ExtWord] = &[];

#[cfg(test)]
mod tests {
    use crate::dsl::{self, Arg, Expect, Step};

    const BASE: &str = "scenario t\ncites 716.3\nsource cr-rule 716.3\nseats 2\n[setup]\nturn p1 main1\n[expect]\n";

    #[test]
    fn castable_face_parses_modes_and_rejects_bad_args() {
        for (line, word, face, mode) in [
            ("castable-face @sq 0", "castable-face", 0, 0),
            ("castable-face @sq 1 half", "castable-face", 1, 1),
            ("castable-face @sq 1 inset", "castable-face", 1, 3),
            (
                "not-castable-face @sq 15 prototype",
                "not-castable-face",
                15,
                4,
            ),
        ] {
            let sc = dsl::parse(&format!("{BASE}{line}\n")).expect(line);
            assert_eq!(sc.steps.len(), 1);
            match &sc.steps[0].item {
                Step::Expect(Expect::Ext(f)) => {
                    assert_eq!(f.word, word);
                    assert_eq!(
                        f.args,
                        vec![Arg::Handle("sq".into()), Arg::Int(face), Arg::Int(mode)]
                    );
                }
                other => panic!("expected ext fact, got {other:?}"),
            }
        }
        for bad in [
            "castable-face @sq -1",
            "castable-face @sq 16",
            "castable-face @sq 1 bogus",
            "not-castable-face @sq 1 inset extra",
        ] {
            assert!(dsl::parse(&format!("{BASE}{bad}\n")).is_err(), "{bad}");
        }
    }
}
