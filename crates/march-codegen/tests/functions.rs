mod common;

use common::*;
use march_codegen::{Emission, EmitHint, FnBody, FnDef, FnPlan, INLINE_MAX_SIZE};
use march_ir::ir::{IrArg, IrBlock, IrClause, IrDecl, IrEffect, IrTrigger};
use march_pdx::PdxValue;
use std::collections::BTreeMap;

fn x(n: i64) -> IrEffect {
    IrEffect::Call {
        game_name: "x".into(),
        args: vec![("value".into(), IrArg::Const(PdxValue::Int(n)))],
        span: sp(n as u32, n as u32 + 1),
    }
}

fn call(name: &str) -> IrEffect {
    IrEffect::CallScripted {
        name: name.into(),
        span: sp(0, 1),
    }
}

fn tcall(name: &str) -> IrTrigger {
    IrTrigger::CallScripted {
        name: name.into(),
        span: sp(0, 1),
    }
}

fn effect_fn(name: &str, body: Vec<IrEffect>) -> FnDef {
    FnDef {
        name: name.into(),
        body: FnBody::Effect(body),
        hint: EmitHint::Auto,
        external_uses: 0,
        span: sp(100, 101),
    }
}

fn big(n: usize) -> Vec<IrEffect> {
    (0..n as i64).map(x).collect()
}

pub fn decl(id: &str, effects: Vec<IrEffect>) -> IrDecl {
    let mut blocks = BTreeMap::new();
    blocks.insert("on_use".to_string(), IrBlock::Effect(effects));
    IrDecl {
        form: Default::default(),
        construct: "widget".into(),
        generated_id: id.into(),
        for_target: None,
        for_scope: None,
        fields: BTreeMap::new(),
        clauses: BTreeMap::new(),
        blocks,
        children: vec![],
        layout: None,
        span: sp(0, 10),
    }
}

fn plan(fns: &[FnDef], decls: &[IrDecl]) -> FnPlan {
    let refs: Vec<&IrDecl> = decls.iter().collect();
    let (plan, diags) = FnPlan::new(fns, &refs);
    assert!(diags.is_empty(), "{diags:?}");
    plan
}

fn on_use(d: &IrDecl) -> &Vec<IrEffect> {
    match &d.blocks["on_use"] {
        IrBlock::Effect(e) => e,
        _ => panic!("effect block expected"),
    }
}

#[test]
fn unused_is_dropped() {
    let p = plan(&[effect_fn("f", big(1))], &[]);
    assert_eq!(p.emission("f"), Some(Emission::Dropped));
    assert_eq!(p.scripted().count(), 0);
}

#[test]
fn single_use_is_inlined() {
    let fns = [effect_fn("f", big(INLINE_MAX_SIZE + 3))];
    let decls = [decl("a", vec![x(99), call("f")])];
    let p = plan(&fns, &decls);
    assert_eq!(p.emission("f"), Some(Emission::Inline));
    let mut expected = vec![x(99)];
    expected.extend(big(INLINE_MAX_SIZE + 3));
    assert_eq!(on_use(&p.inline_decl(&decls[0])), &expected);
}

#[test]
fn small_multi_use_is_inlined() {
    let fns = [effect_fn("f", big(INLINE_MAX_SIZE))];
    let decls = [
        decl("a", vec![call("f"), call("f")]),
        decl("b", vec![call("f")]),
    ];
    assert_eq!(plan(&fns, &decls).emission("f"), Some(Emission::Inline));
}

#[test]
fn large_multi_use_is_scripted() {
    let fns = [effect_fn("f", big(INLINE_MAX_SIZE + 1))];
    let decls = [decl("a", vec![call("f")]), decl("b", vec![call("f")])];
    let p = plan(&fns, &decls);
    assert_eq!(p.emission("f"), Some(Emission::Scripted));
    assert_eq!(on_use(&p.inline_decl(&decls[0])), &vec![call("f")]);
    let scripted: Vec<_> = p.scripted().collect();
    assert_eq!(scripted.len(), 1);
    assert_eq!(scripted[0].0, "f");
}

#[test]
fn forced_inline() {
    let mut f = effect_fn("f", big(INLINE_MAX_SIZE + 5));
    f.hint = EmitHint::Inline;
    let decls = [decl("a", vec![call("f")]), decl("b", vec![call("f")])];
    assert_eq!(plan(&[f], &decls).emission("f"), Some(Emission::Inline));
}

#[test]
fn forced_scripted_even_unused() {
    let mut f = effect_fn("f", big(1));
    f.hint = EmitHint::Scripted;
    let p = plan(&[f], &[]);
    assert_eq!(p.emission("f"), Some(Emission::Scripted));
}

#[test]
fn external_uses_force_scripted() {
    let mut f = effect_fn("f", big(1));
    f.external_uses = 1;
    assert_eq!(plan(&[f], &[]).emission("f"), Some(Emission::Scripted));
}

#[test]
fn effective_call_sites_multiply_through_inlined_callers() {
    // g is called once in the text, but f (small) is inlined three times.
    let fns = [
        effect_fn("f", vec![call("g")]),
        effect_fn("g", big(INLINE_MAX_SIZE + 1)),
    ];
    let decls = [decl("a", vec![call("f"), call("f"), call("f")])];
    let p = plan(&fns, &decls);
    assert_eq!(p.emission("f"), Some(Emission::Inline));
    assert_eq!(p.emission("g"), Some(Emission::Scripted));
    assert_eq!(
        on_use(&p.inline_decl(&decls[0])),
        &vec![call("g"), call("g"), call("g")]
    );
    // A scripted caller counts once.
    let mut f = effect_fn("f", vec![call("g")]);
    f.hint = EmitHint::Scripted;
    let fns = [f, effect_fn("g", big(INLINE_MAX_SIZE + 1))];
    let p = plan(&fns, &decls);
    assert_eq!(p.emission("g"), Some(Emission::Inline));
    let scripted: Vec<_> = p.scripted().collect();
    assert_eq!(
        scripted[0].1,
        &FnBody::Effect(big(INLINE_MAX_SIZE + 1)),
        "scripted bodies have their inlined callees spliced in"
    );
}

#[test]
fn inline_trigger_into_trigger() {
    let a = IrTrigger::Always(true);
    let t = FnDef {
        name: "t".into(),
        body: FnBody::Trigger(IrTrigger::And(vec![a.clone(), a.clone()])),
        hint: EmitHint::Auto,
        external_uses: 0,
        span: sp(0, 1),
    };
    let mut d = decl(
        "a",
        vec![IrEffect::If {
            cond: IrTrigger::Not(Box::new(tcall("t"))),
            then: vec![],
            els: vec![],
            span: sp(0, 1),
        }],
    );
    d.clauses
        .insert("available".into(), IrClause::Trigger(tcall("t")));
    let p = plan(&[t], &[d.clone()]);
    assert_eq!(p.emission("t"), Some(Emission::Inline));
    let out = p.inline_decl(&d);
    let IrEffect::If { cond, .. } = &on_use(&out)[0] else {
        panic!()
    };
    assert_eq!(
        cond,
        &IrTrigger::Not(Box::new(IrTrigger::And(vec![a.clone(), a.clone()])))
    );
    assert_eq!(
        out.clauses["available"],
        IrClause::Trigger(IrTrigger::And(vec![a.clone(), a]))
    );
}

#[test]
fn children_are_inlined() {
    let fns = [effect_fn("f", big(1))];
    let mut parent = decl("p", vec![]);
    parent.children.push(decl("c", vec![call("f")]));
    let p = plan(&fns, &[parent.clone()]);
    let out = p.inline_decl(&parent);
    assert_eq!(on_use(&out.children[0]), &big(1));
}

#[test]
fn recursion_reports_e1201() {
    let fns = [
        effect_fn("f", vec![call("g")]),
        effect_fn("g", vec![call("f")]),
    ];
    let decls = [decl("a", vec![call("f")])];
    let refs: Vec<&IrDecl> = decls.iter().collect();
    let (p, diags) = FnPlan::new(&fns, &refs);
    assert!(diags.iter().any(|d| d.code == "E1201"), "{diags:?}");
    assert!(
        p.decisions().values().any(|e| *e == Emission::Scripted),
        "a function in the cycle stays scripted"
    );
    let _ = p.inline_decl(&decls[0]); // terminates
}

#[test]
fn kind_mismatch_reports_e1202() {
    let fns = [effect_fn("f", big(1))];
    let decls = [decl(
        "a",
        vec![IrEffect::If {
            cond: tcall("f"),
            then: vec![],
            els: vec![],
            span: sp(0, 1),
        }],
    )];
    let refs: Vec<&IrDecl> = decls.iter().collect();
    let (_, diags) = FnPlan::new(&fns, &refs);
    assert!(diags.iter().any(|d| d.code == "E1202"), "{diags:?}");
}
