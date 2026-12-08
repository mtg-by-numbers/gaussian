//! The compliance-corpus batch transport and capabilities (docs/compliance.md),
//! and the case lexer, on bytes of our own.

gx_alloc::install!();

use gx_oracle::vizier::text::{Tok, lex, statements};
use gx_oracle::vizier::{Code, capabilities, frame};

#[test]
fn the_batch_transport_frames_each_case() {
    let input = b"MTCB 2\nCASE 7 3\nabc\nCASE 8 0\n\n";
    let mut out = Vec::new();
    let mut seen = Vec::new();
    frame::serve(&mut &input[..], &mut out, "{}", |b| {
        seen.push(b.to_vec());
        (Code::Unsupported, b"no\n".to_vec())
    })
    .expect("a clean end");
    assert_eq!(seen, [b"abc".to_vec(), Vec::new()]);
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "READY 2 2\n{}\nRESULT 7 3 3\nno\n\nRESULT 8 3 3\nno\n\n"
    );
    for bad in [
        &b"MTCB 1\n"[..],
        b"MTCB 2\nCASE 1 99999999\n",
        b"MTCB 2\nCASE 1 3\nabcX",
        b"MTCB 2\nRUN 1 0\n\n",
    ] {
        let r = frame::serve(&mut &bad[..], &mut Vec::new(), "{}", |_| {
            (Code::Legal, Vec::new())
        });
        assert!(r.is_err(), "{:?}", String::from_utf8_lossy(bad));
    }
}

#[test]
fn capabilities_name_version_five_and_oracle_ids() {
    let c = capabilities("rules-x", "oracle-y");
    assert!(c.contains("\"protocol\":2") && c.contains("\"grammar_versions\":[5]"));
    assert!(
        c.contains("\"oracle_id_v1\"") && c.contains("\"batch\":true") && c.contains("oracle-y")
    );
    assert!(!c.contains('\n'));
}

#[test]
fn statements_end_at_a_semicolon_or_a_brace_group() {
    let toks = lex("a = -3;\nb $x @d \"s\\\"q\" -> [1, 2] { c: 1 };\nd { }").expect("lexes");
    let st = statements(&toks).expect("splits");
    assert_eq!(st.len(), 3);
    assert_eq!(
        st[0].atoms,
        [Tok::Word("a".into()), Tok::Sym("="), Tok::Int(-3)]
    );
    assert_eq!(
        st[1].atoms[1..4],
        [
            Tok::Alias("x".into()),
            Tok::Def("d".into()),
            Tok::Str("s\"q".into())
        ]
    );
    assert!(matches!(&st[1].atoms[5], Tok::Group('[', l) if l.len() == 3));
    assert_eq!(st[1].block.as_ref().map(Vec::len), Some(3));
    assert_eq!(
        (st[2].word(0), st[2].block.as_deref()),
        (Some("d"), Some(&[][..]))
    );
    assert!(lex("a = %{x};").is_err(), "a template placeholder");
    assert!(statements(&lex("a b").expect("lexes")).is_err(), "no `;`");
}
