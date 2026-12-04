//! `gx-scenario::dsl::words::ability::counters`: the
//! `triggered-counters-put` word (CR 603.2, 603.2h, 122.1a).

use super::*;

/// `triggered-counters-put KIND [once-each-turn] "ASM"`: a trigger on
/// counters being put on the source (CR 603.2, 122.1a), with the
/// once-each-turn limit (CR 603.2h). The source is the subject (no `this`
/// word).
pub(super) fn counters_put_trigger(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let counter = match c.word("plus-one or minus-one")? {
        "plus-one" | "+1/+1" => "plus-one",
        "minus-one" | "-1/-1" => "minus-one",
        w => {
            return err(
                line,
                format!("triggered-counters-put {w:?}: plus-one or minus-one"),
            );
        }
    };
    let once = c.peek_word() == Some("once-each-turn");
    c.i += usize::from(once);
    let does = c.string("op assembly")?;
    d.triggered.push(Triggered {
        on: "counters-put".to_string(),
        counter: Some(counter.to_string()),
        once,
        this: gx_prog::spell::this::SOURCE,
        filter: None,
        does,
        ..Triggered::default()
    });
    d.last = Owner::Triggered(d.triggered.len() - 1);
    Ok(())
}
