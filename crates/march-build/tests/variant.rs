use march_build::variant::{Variant, VariantSpec, descriptor_manifest, resolve_variant};
use march_project::Manifest;

const TOML: &str = r#"
[mod]
name = "M"
id = "m"
version = "1.0.0"
game = "game"
game_version = "1.*"

[mods]
always = { workshop = 1 }
alpha = { workshop = 2 }
beta = { path = "../beta" }

[variants]
big = { with = ["alpha", "beta"] }
"#;

fn manifest() -> Manifest {
    Manifest::parse(TOML).unwrap()
}

#[test]
fn default_includes_only_unconditional_mods() {
    let v = resolve_variant(&manifest(), &VariantSpec::Default, false).unwrap();
    assert_eq!(
        v,
        Variant {
            name: "default".into(),
            mods: vec!["always".into()],
            debug: false
        }
    );
}

#[test]
fn named_variant_adds_its_mods() {
    let v = resolve_variant(&manifest(), &VariantSpec::Named("big".into()), true).unwrap();
    assert_eq!(v.name, "big");
    assert_eq!(v.mods, ["alpha", "always", "beta"]);
    assert!(v.debug);
}

#[test]
fn ad_hoc_with_is_named_after_the_keys() {
    let spec = VariantSpec::With(vec!["beta".into(), "alpha".into()]);
    let v = resolve_variant(&manifest(), &spec, false).unwrap();
    assert_eq!(v.name, "alpha+beta");
    assert_eq!(v.mods, ["alpha", "always", "beta"]);
}

#[test]
fn unknown_variant_is_e0903() {
    let err = resolve_variant(&manifest(), &VariantSpec::Named("nope".into()), false).unwrap_err();
    assert_eq!(err.code, "E0903");
    assert!(err.help.unwrap().contains("big"));
}

#[test]
fn unknown_with_key_is_e0903() {
    let err =
        resolve_variant(&manifest(), &VariantSpec::With(vec!["gamma".into()]), false).unwrap_err();
    assert_eq!(err.code, "E0903");
}

#[test]
fn descriptor_manifest_keeps_only_the_variants_mods() {
    let m = manifest();
    let v = resolve_variant(&m, &VariantSpec::Default, false).unwrap();
    let d = descriptor_manifest(&m, &v);
    assert_eq!(d.mods.keys().collect::<Vec<_>>(), ["always"]);
    assert_eq!(d.r#mod, m.r#mod);
}
