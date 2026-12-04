//! The patch engine (`march_pdx::patch`) on small hand-written files in the
//! format of a country history file. The condition evaluator is test-only:
//! a limit is a DLC condition when it mentions `has_dlc`.

use march_diagnostics::FileId;
use march_pdx::patch::{CondEval, PatchNote, PatchOp, apply, drop_later_resets, view};
use march_pdx::reader::read_script_verbatim;
use march_pdx::{PdxNode, PdxValue, write_script};

/// Owned DLC of the previewed player.
struct Dlc(Vec<&'static str>);

fn mentions_dlc(n: &PdxNode) -> bool {
    n.key.eq_ignore_ascii_case("has_dlc")
        || matches!(&n.value, PdxValue::Block(b) if b.iter().any(mentions_dlc))
}

impl Dlc {
    fn all() -> Self {
        Dlc(vec!["Arms", "Ships", "Lead", "Other"])
    }
    fn none() -> Self {
        Dlc(vec![])
    }
    fn holds(&self, n: &PdxNode) -> bool {
        let block = || match &n.value {
            PdxValue::Block(b) => b.as_slice(),
            _ => &[],
        };
        match n.key.to_ascii_lowercase().as_str() {
            "has_dlc" => match &n.value {
                PdxValue::Str(s) | PdxValue::Ident(s) => self.0.contains(&s.as_str()),
                _ => false,
            },
            "not" => !block().iter().any(|c| self.holds(c)),
            "or" => block().iter().any(|c| self.holds(c)),
            "and" => block().iter().all(|c| self.holds(c)),
            _ => true,
        }
    }
}

impl CondEval for Dlc {
    fn is_dlc_branch(&self, limit: &[PdxNode]) -> bool {
        limit.iter().any(mentions_dlc)
    }
    fn takes(&self, limit: &[PdxNode]) -> bool {
        limit.iter().all(|n| self.holds(n))
    }
}

const COUNTRY: &str = r#"capital = 6
oob = "XYZ_1936"
set_research_slots = 3
set_stability = 0.6
set_technology = {
	infantry_weapons = 1
	tech_support = 1
}
if = {
	limit = {
		has_dlc = "Arms"
	}
	set_technology = {
		early_tanks = 1
	}
	add_ideas = dlc_idea
}
else = {
	set_technology = {
		old_tanks = 1
	}
}
add_ideas = neutrality_idea
add_ideas = {
	trade_idea
	army_idea
}
IF = {
	limit = {
		NOT = {
			has_dlc = "Ships"
		}
	}
	add_ideas = neutrality_idea
	set_naval_oob = "XYZ_old"
}
ELSE = {
	set_naval_oob = "XYZ_new"
	add_ideas = {
		neutrality_idea
		navy_idea
	}
}
if = {
	limit = {
		has_global_flag = some_rule
	}
	add_ideas = neutrality_idea
	set_politics = {
		ruling_party = fascism
	}
}
set_variable = {
	var = points
	value = 10
}
set_popularities = {
	democratic = 60
	fascism = 15
	communism = 5
	neutrality = 20
}
set_politics = {
	ruling_party = democratic
	last_election = "1932.11.27"
	election_frequency = 48
	elections_allowed = yes
}
if = {
	limit = {
		has_dlc = "Lead"
	}
	set_politics = {
		ruling_party = neutrality
	}
	recruit_character = XYZ_someone
}
else_if = {
	limit = {
		has_dlc = "Other"
	}
	set_politics = {
		ruling_party = communism
	}
}
1939.1.1 = {
	set_politics = {
		ruling_party = neutrality
		last_election = "1936.5.24"
	}
	remove_ideas = trade_idea
	if = {
		limit = {
			has_dlc = "Arms"
		}
		set_politics = {
			ruling_party = fascism
		}
		add_ideas = late_idea
	}
}
1937.6.1 = {
	add_ideas = mid_idea
}
1939.1.1 = {
	set_stability = 0.5
}
"#;

fn read(text: &str) -> Vec<PdxNode> {
    let (nodes, diags) = read_script_verbatim(text, FileId(0));
    assert!(diags.is_empty(), "{diags:?}");
    nodes
}

fn country() -> Vec<PdxNode> {
    read(COUNTRY)
}

fn path(p: &[&str]) -> Vec<String> {
    p.iter().map(|s| s.to_string()).collect()
}

fn ident(s: &str) -> PdxValue {
    PdxValue::Ident(s.into())
}

fn patched(text: &str, ops: &[PatchOp]) -> (String, Vec<PatchNote>) {
    let mut nodes = read(text);
    let notes = apply(&mut nodes, ops, &Dlc::all());
    (write_script(&nodes), notes)
}

/// Lines of `after` that differ from `before` (same line count required).
fn changed_lines(before: &str, after: &str) -> Vec<(String, String)> {
    let (b, a): (Vec<_>, Vec<_>) = (before.lines().collect(), after.lines().collect());
    assert_eq!(b.len(), a.len(), "line count changed:\n{after}");
    b.iter()
        .zip(&a)
        .filter(|(x, y)| x != y)
        .map(|(x, y)| (x.to_string(), y.to_string()))
        .collect()
}

// ---------------------------------------------------------------- Set

#[test]
fn patch_keeps_everything_else() {
    let original = write_script(&country());
    assert_eq!(original, COUNTRY, "the fixture is in writer layout");
    let (after, notes) = patched(
        COUNTRY,
        &[PatchOp::Set {
            path: path(&["set_stability"]),
            value: PdxValue::Fixed(march_pdx::Fixed(650)),
        }],
    );
    assert!(notes.is_empty());
    assert_eq!(
        changed_lines(&original, &after),
        vec![("set_stability = 0.6".into(), "set_stability = 0.65".into())]
    );
}

#[test]
fn set_replaces_top_level_value_keeping_operator() {
    let (after, _) = patched(
        "a = 1\nb < 2\nc = 3\n",
        &[PatchOp::Set {
            path: path(&["b"]),
            value: PdxValue::Int(5),
        }],
    );
    assert_eq!(after, "a = 1\nb < 5\nc = 3\n");
}

#[test]
fn set_reaches_else_branches() {
    let original = write_script(&country());
    let (after, _) = patched(
        COUNTRY,
        &[PatchOp::Set {
            path: path(&["set_naval_oob"]),
            value: PdxValue::Str("MOD_navy".into()),
        }],
    );
    // Both the `IF` (NOT has_dlc) and its `ELSE`; no new top-level key.
    assert_eq!(
        changed_lines(&original, &after),
        vec![
            (
                "\tset_naval_oob = \"XYZ_old\"".into(),
                "\tset_naval_oob = \"MOD_navy\"".into()
            ),
            (
                "\tset_naval_oob = \"XYZ_new\"".into(),
                "\tset_naval_oob = \"MOD_navy\"".into()
            ),
        ]
    );
}

#[test]
fn set_nested_path_reaches_dlc_branches_not_other_ifs_or_dates() {
    let original = write_script(&country());
    let (after, _) = patched(
        COUNTRY,
        &[PatchOp::Set {
            path: path(&["set_politics", "ruling_party"]),
            value: ident("fascism"),
        }],
    );
    let changes = changed_lines(&original, &after);
    // top level (democratic), Lead `if` (neutrality), Other `else_if`
    // (communism); not the has_global_flag `if` (already fascism, untouched
    // anyway), not the 1939.1.1 block.
    assert_eq!(
        changes,
        vec![
            (
                "\truling_party = democratic".into(),
                "\truling_party = fascism".into()
            ),
            (
                "\t\truling_party = neutrality".into(),
                "\t\truling_party = fascism".into()
            ),
            (
                "\t\truling_party = communism".into(),
                "\t\truling_party = fascism".into()
            ),
        ]
    );
    assert!(after.contains("1939.1.1 = {\n\tset_politics = {\n\t\truling_party = neutrality"));
}

#[test]
fn set_does_not_touch_non_dlc_if() {
    let text = "if = {\n\tlimit = {\n\t\thas_global_flag = r\n\t}\n\tx = 1\n}\nx = 2\n";
    let (after, _) = patched(
        text,
        &[PatchOp::Set {
            path: path(&["x"]),
            value: PdxValue::Int(9),
        }],
    );
    assert_eq!(
        after,
        "if = {\n\tlimit = {\n\t\thas_global_flag = r\n\t}\n\tx = 1\n}\nx = 9\n"
    );
}

#[test]
fn set_only_in_dlc_branch_does_not_add_top_level() {
    let text = "if = {\n\tlimit = {\n\t\thas_dlc = \"Arms\"\n\t}\n\tx = 1\n}\n";
    let (after, _) = patched(
        text,
        &[PatchOp::Set {
            path: path(&["x"]),
            value: PdxValue::Int(9),
        }],
    );
    assert_eq!(after, text.replace("x = 1", "x = 9"));
}

#[test]
fn set_new_key_goes_before_date_blocks() {
    let (after, _) = patched(
        "a = 1\n1939.1.1 = {\n\ta = 2\n}\n",
        &[PatchOp::Set {
            path: path(&["b"]),
            value: ident("yes"),
        }],
    );
    assert_eq!(after, "a = 1\nb = yes\n1939.1.1 = {\n\ta = 2\n}\n");
}

#[test]
fn set_new_nested_key_goes_into_existing_parent() {
    let (after, _) = patched(
        "set_politics = {\n\truling_party = x\n}\n",
        &[PatchOp::Set {
            path: path(&["set_politics", "elections_allowed"]),
            value: ident("no"),
        }],
    );
    assert_eq!(
        after,
        "set_politics = {\n\truling_party = x\n\telections_allowed = no\n}\n"
    );
    let (after, _) = patched(
        "a = 1\n",
        &[PatchOp::Set {
            path: path(&["set_politics", "ruling_party"]),
            value: ident("y"),
        }],
    );
    assert_eq!(after, "a = 1\nset_politics = {\n\truling_party = y\n}\n");
}

#[test]
fn keys_compare_case_insensitively() {
    let text = "IF = {\n\tLIMIT = {\n\t\thas_dlc = \"Arms\"\n\t}\n\tCapital = 1\n}\nELSE_IF = {\n\tlimit = {\n\t\thas_dlc = \"Ships\"\n\t}\n\tcapital = 2\n}\nElse = {\n\tcapital = 3\n}\n";
    let (after, _) = patched(
        text,
        &[PatchOp::Set {
            path: path(&["capital"]),
            value: PdxValue::Int(7),
        }],
    );
    assert_eq!(after.matches("= 7").count(), 3, "{after}");
    assert!(
        !after.contains("\ncapital = 7"),
        "no top-level add: {after}"
    );
}

// --------------------------------------------------------- RemoveItem

#[test]
fn removal_reaches_every_dlc_branch() {
    let (after, notes) = patched(
        COUNTRY,
        &[PatchOp::RemoveItem {
            path: path(&["add_ideas"]),
            item: ident("neutrality_idea"),
        }],
    );
    assert!(notes.is_empty());
    let before = country();
    let nodes = read(&after);
    // Gone for every player (outside the non-DLC `if`, which a DLC switch
    // does not resolve and the patch does not reach).
    let has_it = |nodes: &[PdxNode], dlc: &Dlc| {
        let flat: Vec<PdxNode> = view(nodes, "1936.1.1", dlc)
            .into_iter()
            .filter(|n| n.key != "if")
            .collect();
        write_script(&flat).contains("neutrality_idea")
    };
    for dlc in [
        Dlc::all(),
        Dlc::none(),
        Dlc(vec!["Ships"]),
        Dlc(vec!["Arms"]),
    ] {
        assert!(has_it(&before, &dlc));
        assert!(!has_it(&nodes, &dlc));
    }
    // The top-level scalar form went, the list in the ELSE kept navy_idea,
    // the non-DLC `if` still has it.
    assert!(!after.contains("\nadd_ideas = neutrality_idea\n"));
    assert!(after.contains(
        "ELSE = {\n\tset_naval_oob = \"XYZ_new\"\n\tadd_ideas = {\n\t\tnavy_idea\n\t}\n}"
    ));
    assert!(after.contains("has_global_flag = some_rule\n\t}\n\tadd_ideas = neutrality_idea"));
}

#[test]
fn remove_item_repeated_key_and_list_forms() {
    let text = "add_ideas = a\nadd_ideas = {\n\tb\n\ta\n}\nadd_ideas = c\n";
    let (after, _) = patched(
        text,
        &[PatchOp::RemoveItem {
            path: path(&["add_ideas"]),
            item: ident("a"),
        }],
    );
    assert_eq!(after, "add_ideas = {\n\tb\n}\nadd_ideas = c\n");
}

#[test]
fn remove_item_empties_list_node() {
    let text = "x = 1\nadd_ideas = {\n\ta\n}\nadd_ideas = { }\ny = 2\n";
    let (after, _) = patched(
        text,
        &[PatchOp::RemoveItem {
            path: path(&["add_ideas"]),
            item: PdxValue::Str("a".into()),
        }],
    );
    // The emptied list goes; a list that was already empty is not ours.
    assert_eq!(after, "x = 1\nadd_ideas = { }\ny = 2\n");
}

#[test]
fn remove_item_keyed_child() {
    let original = write_script(&country());
    let (after, _) = patched(
        COUNTRY,
        &[PatchOp::RemoveItem {
            path: path(&["set_technology"]),
            item: ident("tech_support"),
        }],
    );
    let removed: Vec<_> = original
        .lines()
        .filter(|l| !after.lines().any(|a| a == *l))
        .collect();
    assert_eq!(removed, vec!["\ttech_support = 1"]);
}

#[test]
fn remove_item_missing_is_a_note() {
    let (after, notes) = patched(
        COUNTRY,
        &[PatchOp::RemoveItem {
            path: path(&["add_ideas"]),
            item: ident("not_there"),
        }],
    );
    assert_eq!(after, COUNTRY);
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].path, path(&["add_ideas"]));
    assert!(
        notes[0].message.contains("doesn't have"),
        "{}",
        notes[0].message
    );
    assert!(notes[0].message.contains("not_there"));
}

#[test]
fn remove_item_does_not_reach_date_blocks() {
    let (after, _) = patched(
        COUNTRY,
        &[PatchOp::RemoveItem {
            path: path(&["add_ideas"]),
            item: ident("late_idea"),
        }],
    );
    assert!(after.contains("add_ideas = late_idea"));
}

// ------------------------------------------------------------ AddItem

#[test]
fn add_item_appends_to_top_level_list() {
    let text = "add_ideas = a\nadd_ideas = {\n\tb\n}\nif = {\n\tlimit = {\n\t\thas_dlc = \"Arms\"\n\t}\n\tadd_ideas = { c }\n}\n";
    let mut nodes = read(text);
    apply(
        &mut nodes,
        &[
            PatchOp::AddItem {
                path: path(&["add_ideas"]),
                item: ident("d"),
            },
            // already there unconditionally: nothing added
            PatchOp::AddItem {
                path: path(&["add_ideas"]),
                item: ident("a"),
            },
        ],
        &Dlc::all(),
    );
    assert_eq!(
        write_script(&nodes),
        "add_ideas = a\nadd_ideas = {\n\tb\n\td\n}\nif = {\n\tlimit = {\n\t\thas_dlc = \"Arms\"\n\t}\n\tadd_ideas = {\n\t\tc\n\t}\n}\n"
    );
}

#[test]
fn add_item_after_repeated_scalars() {
    let (after, _) = patched(
        "add_ideas = a\nx = 1\nadd_ideas = b\ny = 2\n",
        &[PatchOp::AddItem {
            path: path(&["add_ideas"]),
            item: ident("c"),
        }],
    );
    assert_eq!(
        after,
        "add_ideas = a\nx = 1\nadd_ideas = b\nadd_ideas = c\ny = 2\n"
    );
}

#[test]
fn add_item_is_unconditional() {
    // Only a DLC branch adds ideas: the new one still goes to the top level.
    let text = "if = {\n\tlimit = {\n\t\thas_dlc = \"Arms\"\n\t}\n\tadd_ideas = a\n}\n1939.1.1 = {\n\tadd_ideas = b\n}\n";
    let (after, _) = patched(
        text,
        &[PatchOp::AddItem {
            path: path(&["add_ideas"]),
            item: ident("c"),
        }],
    );
    assert_eq!(
        after,
        "if = {\n\tlimit = {\n\t\thas_dlc = \"Arms\"\n\t}\n\tadd_ideas = a\n}\nadd_ideas = c\n1939.1.1 = {\n\tadd_ideas = b\n}\n"
    );
}

// ------------------------------------------------------------- Remove

#[test]
fn remove_deletes_every_occurrence() {
    let original = write_script(&country());
    let (after, notes) = patched(
        COUNTRY,
        &[PatchOp::Remove {
            path: path(&["set_naval_oob"]),
        }],
    );
    assert!(notes.is_empty());
    assert!(!after.contains("set_naval_oob"));
    assert_eq!(original.lines().count() - 2, after.lines().count());
}

#[test]
fn remove_nested_drops_emptied_parent() {
    let (after, _) = patched(
        "set_politics = {\n\truling_party = x\n}\nset_politics = {\n\truling_party = y\n\tz = 1\n}\n",
        &[PatchOp::Remove {
            path: path(&["set_politics", "ruling_party"]),
        }],
    );
    assert_eq!(after, "set_politics = {\n\tz = 1\n}\n");
}

#[test]
fn remove_missing_is_a_note() {
    let (_, notes) = patched("a = 1\n", &[PatchOp::Remove { path: path(&["b"]) }]);
    assert_eq!(notes.len(), 1);
}

// ---------------------------------------------- AppendDateBlock & Raw

fn date_block(date: &str) -> PatchOp {
    PatchOp::AppendDateBlock {
        date: date.into(),
        nodes: vec![PdxNode::new("mine", ident("yes"))],
    }
}

fn top_keys(text: &str) -> Vec<String> {
    read(text).into_iter().map(|n| n.key).collect()
}

#[test]
fn append_date_block_after_game_blocks() {
    let (after, _) = patched(COUNTRY, &[date_block("1939.01.01")]);
    let keys = top_keys(&after);
    let n = keys.len();
    // the game's two 1939.1.1 blocks (the second one last in the file),
    // then ours.
    assert_eq!(keys[n - 1], "1939.01.01");
    assert_eq!(keys[n - 2], "1939.1.1");
    assert!(after.ends_with("1939.01.01 = {\n\tmine = yes\n}\n"));
}

#[test]
fn append_date_block_in_date_order() {
    let text = "a = 1\n1936.1.1 = {\n\tb = 1\n}\n1940.1.1 = {\n\tb = 2\n}\nc = 1\n";
    let (after, _) = patched(text, &[date_block("1938.3.12")]);
    assert_eq!(
        top_keys(&after),
        vec!["a", "1936.1.1", "1938.3.12", "1940.1.1", "c"]
    );
    let (after, _) = patched(text, &[date_block("1941.1.1")]);
    assert_eq!(
        top_keys(&after),
        vec!["a", "1936.1.1", "1940.1.1", "1941.1.1", "c"]
    );
}

#[test]
fn append_date_block_without_dates_goes_last() {
    let (after, _) = patched("a = 1\nb = 2\n", &[date_block("1939.1.1")]);
    assert_eq!(after, "a = 1\nb = 2\n1939.1.1 = {\n\tmine = yes\n}\n");
}

#[test]
fn raw_goes_before_date_blocks_in_order() {
    let text = "a = 1\n1939.1.1 = {\n\tb = 2\n}\n";
    let (after, _) = patched(
        text,
        &[PatchOp::Raw(vec![
            PdxNode::new("r1", ident("x")),
            PdxNode::raw("r2 = y"),
        ])],
    );
    assert_eq!(after, "a = 1\nr1 = x\nr2 = y\n1939.1.1 = {\n\tb = 2\n}\n");
}

// --------------------------------------------------- drop_later_resets

#[test]
fn drop_later_resets_removes_and_notes() {
    let mut nodes = country();
    let p = path(&["set_politics", "ruling_party"]);
    let notes = drop_later_resets(&mut nodes, &p, "1936.1.1");
    // 1939.1.1 top of block and inside its DLC `if`.
    assert_eq!(notes.len(), 2);
    for note in &notes {
        assert_eq!(note.path, p);
        assert!(note.message.contains("1939.1.1"), "{}", note.message);
        assert!(note.message.contains("your value is kept"));
    }
    let after = write_script(&nodes);
    // The 1939 set_politics keeps last_election; the emptied one in the `if` goes.
    assert!(after.contains(
        "1939.1.1 = {\n\tset_politics = {\n\t\tlast_election = \"1936.5.24\"\n\t}\n\tremove_ideas = trade_idea\n\tif = {\n\t\tlimit = {\n\t\t\thas_dlc = \"Arms\"\n\t\t}\n\t\tadd_ideas = late_idea\n\t}\n}"
    ), "{after}");
    // 1936 content untouched.
    assert_eq!(after.matches("ruling_party = ").count(), 4);
}

#[test]
fn drop_later_resets_keeps_earlier_and_equal_dates() {
    let text = "1937.1.1 = {\n\tx = 1\n}\n1938.1.1 = {\n\tx = 2\n}\n1939.1.1 = {\n\tx = 3\n}\n";
    let mut nodes = read(text);
    let notes = drop_later_resets(&mut nodes, &path(&["x"]), "1938.01.01");
    assert_eq!(notes.len(), 1);
    assert!(notes[0].message.contains("1939.1.1"));
    assert_eq!(
        write_script(&nodes),
        "1937.1.1 = {\n\tx = 1\n}\n1938.1.1 = {\n\tx = 2\n}\n1939.1.1 = { }\n"
    );
}

#[test]
fn drop_later_resets_reaches_any_if_in_date_blocks() {
    let text = "1939.1.1 = {\n\tif = {\n\t\tlimit = {\n\t\t\thas_global_flag = r\n\t\t}\n\t\tx = 1\n\t}\n\telse = {\n\t\tx = 2\n\t\ty = 1\n\t}\n}\n";
    let mut nodes = read(text);
    let notes = drop_later_resets(&mut nodes, &path(&["x"]), "1936.1.1");
    assert_eq!(notes.len(), 2);
    let after = write_script(&nodes);
    assert!(!after.contains("x = "), "{after}");
    assert!(after.contains("y = 1"));
}

// --------------------------------------------------------------- view

fn view_text(nodes: &[PdxNode], at: &str, dlc: &Dlc) -> String {
    write_script(&view(nodes, at, dlc))
}

#[test]
fn view_all_dlc_vs_none() {
    let nodes = country();
    let all = view_text(&nodes, "1936.1.1", &Dlc::all());
    let none = view_text(&nodes, "1936.1.1", &Dlc::none());
    // DLC branches resolved and spliced, limits gone.
    assert!(!all.contains("has_dlc") && !none.contains("has_dlc"));
    assert!(all.contains("early_tanks") && !all.contains("old_tanks"));
    assert!(none.contains("old_tanks") && !none.contains("early_tanks"));
    assert!(all.contains("add_ideas = dlc_idea") && !none.contains("dlc_idea"));
    // NOT has_dlc "Ships": taken without the DLC.
    assert!(none.contains("set_naval_oob = \"XYZ_old\""));
    assert!(all.contains("set_naval_oob = \"XYZ_new\""));
    // if Lead / else_if Other: all DLC takes the first.
    assert!(all.contains("ruling_party = neutrality") && !all.contains("ruling_party = communism"));
    assert!(
        view_text(&nodes, "1936.1.1", &Dlc(vec!["Other"])).contains("ruling_party = communism")
    );
    assert!(
        !none.contains("ruling_party = neutrality") && !none.contains("ruling_party = communism")
    );
    // non-DLC if kept as is in both.
    assert!(all.contains("has_global_flag = some_rule"));
    assert!(none.contains("has_global_flag = some_rule"));
    // no date blocks at 1936.
    assert!(!all.contains("mid_idea") && !all.contains("1939"));
}

#[test]
fn view_splices_date_blocks_up_to_at_in_date_order() {
    let nodes = country();
    let flat = view(&nodes, "1939.1.1", &Dlc::all());
    let keys: Vec<&str> = flat.iter().map(|n| n.key.as_str()).collect();
    let tail = &keys[keys.len() - 6..];
    // 1937.6.1 (add_ideas) before both 1939.1.1 blocks, even though it comes
    // later in the file; the DLC `if` inside 1939 is resolved.
    assert_eq!(
        tail,
        [
            "add_ideas",
            "set_politics",
            "remove_ideas",
            "set_politics",
            "add_ideas",
            "set_stability"
        ]
    );
    assert!(!flat.iter().any(|n| n.key.contains('.')));
    let none = view_text(&nodes, "1938.12.31", &Dlc::none());
    assert!(none.contains("mid_idea") && !none.contains("late_idea"));
}

#[test]
fn view_keeps_mixed_chain_as_is() {
    let text = "if = {\n\tlimit = {\n\t\thas_dlc = \"Arms\"\n\t}\n\ta = 1\n}\nelse_if = {\n\tlimit = {\n\t\thas_global_flag = r\n\t}\n\ta = 2\n}\n";
    let nodes = read(text);
    assert_eq!(view_text(&nodes, "1936.1.1", &Dlc::all()), text);
}

#[test]
fn view_nested_dlc_branches() {
    let text = "if = {\n\tlimit = {\n\t\thas_dlc = \"Arms\"\n\t}\n\tif = {\n\t\tlimit = {\n\t\t\thas_dlc = \"Ships\"\n\t\t}\n\t\ta = 1\n\t}\n\telse = {\n\t\ta = 2\n\t}\n}\n";
    let nodes = read(text);
    assert_eq!(view_text(&nodes, "1936.1.1", &Dlc::all()), "a = 1\n");
    assert_eq!(view_text(&nodes, "1936.1.1", &Dlc(vec!["Arms"])), "a = 2\n");
    assert_eq!(view_text(&nodes, "1936.1.1", &Dlc::none()), "");
    // apply reaches the nested branch too
    let (after, _) = patched(
        text,
        &[PatchOp::Set {
            path: path(&["a"]),
            value: PdxValue::Int(3),
        }],
    );
    assert_eq!(after.matches("a = 3").count(), 2);
}

// ----------------------------------------------------- property-style

/// xorshift64: deterministic, no dependency.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }
}

const KEYS: &[&str] = &["a", "b", "add_x", "set_y", "z"];
const ITEMS: &[&str] = &["p", "q", "r"];
const DATES: &[&str] = &["1936.1.1", "1939.1.1", "1940.5.1"];

fn gen_nodes(rng: &mut Rng, depth: usize, top: bool) -> Vec<PdxNode> {
    let mut out = Vec::new();
    for _ in 0..rng.below(6) + 1 {
        match rng.below(if depth == 0 { 3 } else { 7 }) {
            0 | 1 => out.push(PdxNode::new(rng.pick(KEYS), ident(rng.pick(ITEMS)))),
            2 => {
                let items = (0..rng.below(3))
                    .map(|_| PdxNode::bare(ident(rng.pick(ITEMS))))
                    .collect();
                out.push(PdxNode::new(rng.pick(KEYS), PdxValue::Block(items)));
            }
            3 => {
                let body = gen_nodes(rng, depth - 1, false);
                out.push(PdxNode::new(rng.pick(KEYS), PdxValue::Block(body)));
            }
            4 | 5 => {
                let cond = if rng.below(2) == 0 {
                    PdxNode::new("has_dlc", PdxValue::Str("Arms".into()))
                } else {
                    PdxNode::new("has_global_flag", ident("r"))
                };
                let mut body = vec![PdxNode::new("limit", PdxValue::Block(vec![cond]))];
                body.extend(gen_nodes(rng, depth - 1, false));
                out.push(PdxNode::new("if", PdxValue::Block(body)));
                if rng.below(2) == 0 {
                    let body = gen_nodes(rng, depth - 1, false);
                    out.push(PdxNode::new("else", PdxValue::Block(body)));
                }
            }
            _ if top => {
                let body = gen_nodes(rng, depth - 1, false);
                out.push(PdxNode::new(rng.pick(DATES), PdxValue::Block(body)));
            }
            _ => out.push(PdxNode::new(rng.pick(KEYS), PdxValue::Int(1))),
        }
    }
    out
}

/// The tree without any node keyed `key` (at any depth).
fn strip(nodes: &[PdxNode], key: &str) -> Vec<PdxNode> {
    nodes
        .iter()
        .filter(|n| n.key != key)
        .map(|n| match &n.value {
            PdxValue::Block(b) => PdxNode::new(n.key.clone(), PdxValue::Block(strip(b, key))),
            _ => n.clone(),
        })
        .collect()
}

#[test]
fn random_ops_keep_every_node_outside_the_touched_key() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for case in 0..2_000 {
        let nodes = gen_nodes(&mut rng, 3, true);
        let key = rng.pick(KEYS);
        let p = if rng.below(3) == 0 {
            vec![key.to_string(), rng.pick(KEYS).to_string()]
        } else {
            vec![key.to_string()]
        };
        let item = ident(rng.pick(ITEMS));
        let (op, stripped) = match rng.below(6) {
            0 => (
                PatchOp::Set {
                    path: p,
                    value: item,
                },
                key,
            ),
            1 => (PatchOp::RemoveItem { path: p, item }, key),
            2 => (PatchOp::AddItem { path: p, item }, key),
            3 => (PatchOp::Remove { path: p }, key),
            4 => {
                let date = rng.pick(DATES);
                (
                    PatchOp::AppendDateBlock {
                        date: date.into(),
                        nodes: vec![PdxNode::new(key, item)],
                    },
                    date,
                )
            }
            _ => (PatchOp::Raw(vec![PdxNode::new("raw", item)]), "raw"),
        };
        let mut after = nodes.clone();
        let dlc = if rng.below(2) == 0 {
            Dlc::all()
        } else {
            Dlc::none()
        };
        apply(&mut after, std::slice::from_ref(&op), &dlc);
        assert_eq!(
            strip(&nodes, stripped),
            strip(&after, stripped),
            "case {case}: {op:?}\nbefore:\n{}\nafter:\n{}",
            write_script(&nodes),
            write_script(&after)
        );

        let mut after = nodes.clone();
        drop_later_resets(&mut after, &[key.to_string()], rng.pick(DATES));
        assert_eq!(strip(&nodes, key), strip(&after, key), "case {case}");
    }
}

// ------------------------------------------- else written inside the if

/// The game's files also write `else_if` / `else` inside the `if` block
/// (1.20 `history/countries/BEL - Belgium.txt`: a 5-way `set_oob` chain).
const NESTED: &str = r#"IF = {
	limit = { has_dlc = "Arms" has_dlc = "Lead" }
	set_oob = "A"
	ELSE_IF = {
		limit = { has_dlc = "Arms" }
		set_oob = "B"
	}
	ELSE_IF = {
		limit = { NOT = { has_dlc = "Arms" } }
		set_oob = "C"
	}
}
if = {
	limit = { has_dlc = "Ships" }
	set_air_oob = "D"
	else = {
		set_air_oob = "E"
	}
}
1939.1.1 = {
	if = {
		limit = { has_dlc = "Arms" }
		set_oob = "F"
		else = { set_oob = "G" }
	}
}
"#;

#[test]
fn nested_else_members_are_reached() {
    let (text, _) = patched(
        NESTED,
        &[
            PatchOp::Remove {
                path: path(&["set_oob"]),
            },
            PatchOp::Set {
                path: path(&["set_air_oob"]),
                value: PdxValue::Str("M".into()),
            },
        ],
    );
    assert!(!text.contains("set_oob = \"A\""), "{text}");
    assert!(!text.contains("set_oob = \"B\""), "{text}");
    assert!(!text.contains("set_oob = \"C\""), "{text}");
    assert!(!text.contains("\"D\"") && !text.contains("\"E\""), "{text}");
    assert_eq!(text.matches("set_air_oob = \"M\"").count(), 2, "{text}");
    assert!(
        text.contains("set_oob = \"F\""),
        "date blocks are not scopes: {text}"
    );

    let mut nodes = read(NESTED);
    let notes = drop_later_resets(&mut nodes, &path(&["set_oob"]), "1936.1.1");
    assert_eq!(notes.len(), 2, "{notes:?}");
}

#[test]
fn view_takes_nested_else_members() {
    let nodes = read(NESTED);
    let oob = |dlc: Dlc, at: &str| -> Vec<String> {
        view(&nodes, at, &dlc)
            .iter()
            .filter(|n| n.key.contains("oob"))
            .map(|n| write_script(std::slice::from_ref(n)).trim().to_string())
            .collect()
    };
    assert_eq!(
        oob(Dlc::all(), "1936.1.1"),
        ["set_oob = \"A\"", "set_air_oob = \"D\""]
    );
    assert_eq!(
        oob(Dlc(vec!["Arms"]), "1936.1.1"),
        ["set_oob = \"B\"", "set_air_oob = \"E\""]
    );
    assert_eq!(
        oob(Dlc::none(), "1939.1.1"),
        ["set_oob = \"C\"", "set_air_oob = \"E\"", "set_oob = \"G\""]
    );
}

// ---------------------------------------------------------------- RemoveEverywhere

const HISTORY: &str = r#"owner = BEL
victory_points = { 516 30 }
victory_points = { 6560 5 }
buildings = {
	infrastructure = 3
	6560 = { naval_base = 3 }
}
if = {
	limit = { has_dlc = "Arms" }
	victory_points = { 6560 2 }
}
1939.1.1 = {
	buildings = { 6560 = { naval_base = 5 } }
}
1940.1.1 = {
	owner = GER
	buildings = { 516 = { bunker = 1 } 6560 = { bunker = 1 } }
}
"#;

#[test]
fn remove_everywhere_reaches_dates_and_branches() {
    let (out, notes) = patched(
        HISTORY,
        &[
            PatchOp::RemoveEverywhere {
                path: path(&["victory_points"]),
                first: Some(PdxValue::Int(6560)),
            },
            PatchOp::RemoveEverywhere {
                path: path(&["buildings", "6560"]),
                first: None,
            },
        ],
    );
    assert!(notes.is_empty());
    assert!(!out.contains("6560"), "{out}");
    let flat = out.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(flat.contains("victory_points = { 516 30 }"), "{out}");
    assert!(out.contains("infrastructure = 3"), "{out}");
    assert!(out.contains("516 = {"), "{out}");
    // Emptied blocks go: the 1939 date block; the DLC `if` keeps its limit.
    assert!(!out.contains("1939.1.1"), "{out}");
    assert!(out.contains("1940.1.1"), "{out}");
}

#[test]
fn remove_everywhere_of_nothing_changes_nothing() {
    let before = write_script(&read(HISTORY));
    let (out, _) = patched(
        HISTORY,
        &[PatchOp::RemoveEverywhere {
            path: path(&["victory_points"]),
            first: Some(PdxValue::Int(1)),
        }],
    );
    assert_eq!(out, before);
}
