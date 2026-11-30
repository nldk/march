use common::ir::*;
use common::{lower, script};
use march_ir::ir::{IrBlock, IrClause, IrScopeRef, IrTrigger};

mod common;

fn option(body: Vec<march_ir::ir::IrEffect>) -> march_ir::ir::IrDecl {
    let mut o = decl("option", "");
    o.blocks.insert("body".into(), IrBlock::Effect(body));
    o
}

fn basic() -> march_ir::ir::IrDecl {
    let mut e = decl("event", "m.1");
    e.for_scope = Some("Country".into());
    e.for_target = Some(IrScopeRef::Literal("BEL".into()));
    e.fields.insert("title".into(), text("A Peaceful Day"));
    e.fields.insert("desc".into(), text("Nothing."));
    e.fields
        .insert("picture".into(), ident("news_event_generic"));
    e.children.push(option(vec![pp(50)]));
    e
}

#[test]
fn event_basic_lowering() {
    let out = lower(
        "event",
        &input(
            basic(),
            vec![
                loc("m.1.title", "A Peaceful Day"),
                loc("m.1.desc", "Nothing."),
                loc("m.1.option1", "Good"),
            ],
        ),
    )
    .unwrap();
    let (path, text) = script(&out);
    assert_eq!(path, "events/m_events.txt");
    assert_eq!(
        text,
        "add_namespace = m\n\
         country_event = {\n\
         \tid = m.1\n\
         \ttitle = m.1.title\n\
         \tdesc = m.1.desc\n\
         \tpicture = GFX_news_event_generic\n\
         \tis_triggered_only = yes\n\
         \ttrigger = {\n\
         \t\ttag = BEL\n\
         \t}\n\
         \toption = {\n\
         \t\tname = m.1.option1\n\
         \t\tadd_political_power = 50\n\
         \t}\n\
         }\n"
    );
    assert!(out.loc.is_empty());
}

#[test]
fn event_conditions_lowering() {
    let mut e = basic();
    e.fields.remove("picture");
    e.clauses.insert(
        "when".into(),
        IrClause::Trigger(IrTrigger::And(vec![
            IrTrigger::Not(Box::new(trig("has_war", "yes"))),
            IrTrigger::Or(vec![
                trig("has_government", "democratic"),
                stability_below(300),
            ]),
        ])),
    );
    let mut second = option(vec![pp(-1)]);
    second
        .clauses
        .insert("when".into(), IrClause::Trigger(trig("has_war", "yes")));
    second.fields.insert("aiChance".into(), int(10));
    e.children.push(second);
    let out = lower("event", &input(e, vec![])).unwrap();
    let (_, text) = script(&out);
    assert!(
        text.contains(
            "\ttrigger = {\n\t\ttag = BEL\n\t\tNOT = {\n\t\t\thas_war = yes\n\t\t}\n\t\tOR = {\n\t\t\thas_government = democratic\n\t\t\thas_stability < 0.3\n\t\t}\n\t}\n"
        ),
        "{text}"
    );
    // Default picture.
    assert!(text.contains("\tpicture = GFX_report_event_generic_read_write\n"));
    assert!(text.contains(
        "\toption = {\n\t\tname = m.1.option2\n\t\ttrigger = {\n\t\t\thas_war = yes\n\t\t}\n\t\tai_chance = {\n\t\t\tbase = 10\n\t\t}\n\t\tadd_political_power = -1\n\t}\n"
    ), "{text}");
    // Texts missing from the checker's loc are added from the fields.
    let keys: Vec<&str> = out.loc.iter().map(|l| l.key.as_str()).collect();
    assert_eq!(keys, vec!["m.1.title", "m.1.desc"]);
    assert_eq!(out.loc[0].text, "A Peaceful Day");
}

#[test]
fn hidden_mtth_event() {
    let mut e = decl("event", "m.2");
    e.for_scope = Some("Country".into());
    e.fields.insert("title".into(), text(""));
    e.fields.insert("hidden".into(), boolean(true));
    e.fields.insert("fireOnlyOnce".into(), boolean(true));
    e.fields.insert("meanTimeToHappen".into(), days(14));
    e.blocks
        .insert("immediate".into(), IrBlock::Effect(vec![pp(1)]));
    e.blocks
        .insert("after".into(), IrBlock::Effect(vec![pp(2)]));
    let out = lower("event", &input(e, vec![])).unwrap();
    let (_, text) = script(&out);
    assert_eq!(
        text,
        "add_namespace = m\n\
         country_event = {\n\
         \tid = m.2\n\
         \thidden = yes\n\
         \tfire_only_once = yes\n\
         \tmean_time_to_happen = {\n\
         \t\tdays = 14\n\
         \t}\n\
         \timmediate = {\n\
         \t\tadd_political_power = 1\n\
         \t}\n\
         \tafter = {\n\
         \t\tadd_political_power = 2\n\
         \t}\n\
         }\n"
    );
}

#[test]
fn state_and_news_events() {
    let mut e = decl("event", "m.3");
    e.for_scope = Some("State".into());
    e.for_target = Some(IrScopeRef::Literal("6".into()));
    e.fields.insert("triggeredOnly".into(), boolean(false));
    let (_, text) = script(&lower("event", &input(e, vec![])).unwrap());
    assert!(text.starts_with("add_namespace = m\nstate_event = {\n\tid = m.3\n"));
    assert!(text.contains("\ttrigger = {\n\t\tstate = 6\n\t}\n"));
    assert!(!text.contains("is_triggered_only"));

    let mut n = decl("event", "m.4");
    n.for_scope = Some("Country".into());
    n.fields.insert("news".into(), boolean(true));
    let (_, text) = script(&lower("event", &input(n, vec![])).unwrap());
    assert!(text.contains("news_event = {"), "{text}");

    let mut c = decl("event", "m.5");
    c.for_scope = Some("Character".into());
    let (_, text) = script(&lower("event", &input(c, vec![])).unwrap());
    assert!(text.contains("unit_leader_event = {"), "{text}");
}

#[test]
fn bad_scope_e1310() {
    let mut e = decl("event", "m.6");
    e.for_scope = Some("Combatant".into());
    let errs = lower("event", &input(e, vec![])).unwrap_err();
    assert_eq!(errs[0].code, "E1310");

    let mut news = decl("event", "m.7");
    news.for_scope = Some("State".into());
    news.fields.insert("news".into(), boolean(true));
    assert_eq!(
        lower("event", &input(news, vec![])).unwrap_err()[0].code,
        "E1310"
    );
}

#[test]
fn children_hooks_produce_nothing() {
    let out = lower("option", &input(option(vec![pp(1)]), vec![])).unwrap();
    assert!(out.files.is_empty() && out.loc.is_empty());
    let out = lower("focus", &input(decl("focus", "m__F"), vec![])).unwrap();
    assert!(out.files.is_empty() && out.loc.is_empty());
}
