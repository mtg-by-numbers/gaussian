//! (i) A declaration root: its candidates are a subset of the macro variants
//! `{BASE, NONE, ALL}`, the choice is the chosen variant's first step, and
//! `macro_step` plays each variant through the declaration with a legal step
//! every time. A later decision of the same declaration is not searched.

use gx_core::control::{Env, Outcome as Step, StoreRng, apply};
use gx_search::sim::{Config, Never, Root, SearchCtx};
use gx_search::tree::Searcher;
use gx_search::tree::key::MACRO;
use gx_search::tree::macros::{NO_STEP, Variant, macro_step};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;

use super::roots::{self, St};

const VARIANTS: [Variant; 3] = [Variant::Base, Variant::None, Variant::All];

#[test]
fn a_declaration_root_searches_macro_variants() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let r = &fx.attack;
    let program = fx.program();
    let cfg = Config {
        sims: 48,
        ..Config::DEFAULT
    };
    let mut s = Searcher::new(program);
    let root = Root::new(&r.g, &r.d, program, r.dec, &r.codes);
    let o = s.run(&root, &SearchCtx { seed: super::SEED }, &cfg, &mut Never);
    eprintln!("tree: (i) {}: {o:?}", r.label);
    assert!(o.searched && o.root_n >= 2, "{o:?}");
    let mut seen = Vec::new();
    for k in &o.root_keys[..usize::from(o.root_n)] {
        assert_eq!(
            k.class(),
            MACRO,
            "a declaration candidate is a macro: {k:?}"
        );
        let v = VARIANTS
            .into_iter()
            .find(|v| *v as u8 == k.aux())
            .unwrap_or_else(|| panic!("no such variant: {k:?}"));
        assert!(!seen.contains(&v), "variant {v:?} twice");
        seen.push(v);
    }
    assert_eq!(
        seen[0],
        Variant::Base,
        "the base answer is the first candidate"
    );
    let chosen = o.variant.expect("a declaration root chooses a variant");
    assert_eq!(
        macro_step(chosen, &r.g, &r.dec, &r.codes, o.base),
        o.choice,
        "the choice is the chosen variant's first step"
    );
    for &v in &seen {
        if v == Variant::Base {
            continue;
        }
        let steps = play(r, program, v);
        eprintln!("tree: (i) variant {v:?}: {steps} steps to the end of the declaration");
        assert!(steps >= 1, "variant {v:?} played nothing");
    }
    // A later decision of the declaration is the base answer, unsearched.
    let later = Root::new(&r.g, &r.d, program, r.dec, &r.codes).after(Some(&r.dec));
    let o = s.run(&later, &SearchCtx { seed: super::SEED }, &cfg, &mut Never);
    assert!(
        !o.searched,
        "a later declaration decision was searched: {o:?}"
    );
    assert_eq!(o.choice, o.base);
    assert_eq!(o.sims, 0);
}

/// Plays `v` from the root through its declaration in a copy of the root,
/// one `macro_step` per decision; panics on a step with no legal answer.
fn play(r: &roots::Root, program: &dyn gx_view::ce::part::Program, v: Variant) -> u32 {
    let mut g: Box<St> = Box::new(*r.g);
    let mut d = Box::new(*r.d);
    let mut x = Box::new(Scratch::ZERO);
    let mut buf = [0u32; 1024];
    let mut dec = r.dec;
    let mut steps = 0;
    loop {
        let n = roots::list_codes(&mut x, &mut g, &mut d, program, &dec, &mut buf);
        let at = macro_step(v, &g, &dec, &buf[..n], NO_STEP);
        assert_ne!(at, NO_STEP, "variant {v:?}: no legal step after {steps}");
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, program, &mut *x);
        let o =
            apply::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, dec.tag, at)
                .expect("variant step applies");
        steps += 1;
        assert!(steps <= n as u32 + 1, "variant {v:?} does not end");
        match o {
            Step::Decision(nd)
                if (nd.kind, nd.answerer, nd.frame) == (dec.kind, dec.answerer, dec.frame) =>
            {
                dec = nd;
            }
            _ => return steps,
        }
    }
}
