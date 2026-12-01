//! `format_node`: print one node (or consecutive siblings) with the
//! formatter's rules.

use march_syntax::format_node;

fn range(text: &str, needle: &str) -> (u32, u32) {
    let start = text.find(needle).expect("needle") as u32;
    (start, start + needle.len() as u32)
}

#[test]
fn formats_one_field_entry() {
    let src = "focus A {\n    name = \"A\"\n    time =   70   days\n}\n";
    let (s, e) = range(src, "time =   70   days");
    assert_eq!(format_node(src, s, e).as_deref(), Some("time = 70 days"));
}

#[test]
fn formats_nested_block_with_comment() {
    let src = "focus A {\n    reward {\n  // keep me\n      politicalPower+=1\n    }\n}\n";
    let s = src.find("reward").unwrap() as u32;
    let e = src.rfind("    }\n}").unwrap() as u32 + 5;
    assert_eq!(
        format_node(src, s, e).as_deref(),
        Some("reward {\n    // keep me\n    politicalPower += 1\n}")
    );
}

#[test]
fn formats_whole_item_with_attributes() {
    let src = "// top\n@id(3)\nevent E for Country BEL {\n title = \"T\"\n option \"OK\" { politicalPower += 1 }\n}\n";
    let s = src.find("@id").unwrap() as u32;
    let e = src.len() as u32 - 1;
    assert_eq!(
        format_node(src, s, e).as_deref(),
        Some(
            "@id(3)\nevent E for Country BEL {\n    title = \"T\"\n    option \"OK\" { politicalPower += 1 }\n}"
        )
    );
}

#[test]
fn two_sibling_statements() {
    let src = "effect f() {\n    a  +=  1\n\n\n    b -=2 // two\n    c += 3\n}\n";
    let s = src.find("a  +=").unwrap() as u32;
    let e = src.find(" // two").unwrap() as u32;
    assert_eq!(format_node(src, s, e).as_deref(), Some("a += 1\n\nb -= 2"));
}

#[test]
fn partial_overlap_is_none() {
    let src = "effect f() {\n    a += 1\n    b += 2\n}\n";
    let s = src.find("1").unwrap() as u32;
    let e = src.find("b += 2").unwrap() as u32 + 6;
    assert_eq!(format_node(src, s, e), None);
}

#[test]
fn nothing_in_range_is_none() {
    let src = "effect f() {\n    a += 1\n}\n";
    assert_eq!(format_node(src, 0, 0), None);
}

#[test]
fn error_inside_range_is_none() {
    let src = "focus A {\n    time = = 3\n}\nfocus B { name = \"B\" }\n";
    let (s, e) = range(src, "focus A {\n    time = = 3\n}");
    assert_eq!(format_node(src, s, e), None);
}

#[test]
fn error_elsewhere_is_fine() {
    let src = "focus A {\n    name  =  \"A\"\n}\nfocus B { name = \n";
    let (s, e) = range(src, "name  =  \"A\"");
    assert_eq!(format_node(src, s, e).as_deref(), Some("name = \"A\""));
}

#[test]
fn out_of_bounds_is_none() {
    assert_eq!(format_node("a = 1\n", 3, 99), None);
    assert_eq!(format_node("a = 1\n", 4, 2), None);
}
