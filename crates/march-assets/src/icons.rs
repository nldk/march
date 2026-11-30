//! Icons: PNG → `.dds` textures plus sprite definitions (`.gfx` files).

use crate::dds::{DdsFormat, encode_dds};
use crate::{
    BinaryFile, NameClaims, ScriptFile, SourceImage, codes, decode_png, file_span, sorted,
};
use march_diagnostics::{Diagnostic, FileId};
use march_pdx::{PdxNode, PdxValue};
use march_project::naming::{NameOrigin, try_generated_name};
use std::collections::BTreeMap;

/// How icons are turned into textures and sprites. Built by the game pack.
#[derive(Debug, Clone, PartialEq)]
pub struct IconSpec {
    pub format: DdsFormat,
    /// An image belongs to the group with the longest matching `source_dir`.
    pub groups: Vec<IconGroup>,
}

/// One kind of icon, chosen by sub-folder of `icons/`.
#[derive(Debug, Clone, PartialEq)]
pub struct IconGroup {
    /// Sub-folder of `icons/` (`/`-separated, no trailing `/`); `""` covers
    /// every image no other group claims.
    pub source_dir: String,
    /// Folder for the `.dds` files, relative to the mod folder; `{mod_id}`
    /// is replaced.
    pub texture_dir: String,
    /// One sprite per template is generated for every icon of the group.
    pub sprites: Vec<SpriteTemplate>,
}

/// One sprite definition generated per icon.
#[derive(Debug, Clone, PartialEq)]
pub struct SpriteTemplate {
    /// Sprite file, relative to the mod folder; `{mod_id}` is replaced.
    pub gfx_file: String,
    /// Sprite name; `{name}` is replaced by the icon's generated name.
    pub name_pattern: String,
    /// Extra entries after `name` and `texturefile`. In every string,
    /// identifier and raw value, `{texture}`, `{name}` and `{sprite}` are
    /// replaced (texture path, generated name, this sprite's name).
    pub extra: Vec<PdxNode>,
}

/// What was generated for one icon. Other stages use it to resolve icon
/// references in source and check that they exist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconSprite {
    /// Path of the image relative to `icons/`.
    pub source: String,
    pub file: FileId,
    /// Path below the group folder without extension: `army/tank`.
    pub key: String,
    /// `source_dir` of the group the icon belongs to.
    pub group: String,
    /// Generated name (`<mod_id>__army_tank`).
    pub name: String,
    /// Texture path relative to the mod folder.
    pub texture: String,
    /// Sprite names, one per template, in template order.
    pub sprites: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct IconOutput {
    pub textures: Vec<BinaryFile>,
    /// One file per distinct `gfx_file`, sorted by path; each holds a single
    /// `spriteTypes = { spriteType = { … } … }` node.
    pub gfx: Vec<ScriptFile>,
    /// Sorted by source path.
    pub icons: Vec<IconSprite>,
}

/// Converts icon images to textures and sprite definitions.
///
/// Per image: pick the group with the longest `source_dir` containing it
/// (none → W1002), derive the generated name from the path below the group
/// folder (`army/tank.png` → `<mod_id>__army_tank`, empty → E1003), decode
/// (E1001), check that no sprite name or texture path is already taken
/// (E1002, the first file by path keeps it), then emit the texture and one
/// `spriteType` per template. A failing image is skipped; the rest are built.
pub fn build_icons(
    spec: &IconSpec,
    mod_id: &str,
    images: &[SourceImage],
) -> (IconOutput, Vec<Diagnostic>) {
    let mut out = IconOutput::default();
    let mut diags = Vec::new();
    let mut claims = NameClaims::default();
    let mut gfx: BTreeMap<String, Vec<PdxNode>> = BTreeMap::new();

    for image in sorted(images) {
        let Some(group) = group_for(spec, &image.path) else {
            diags.push(Diagnostic::warning(
                codes::IGNORED_ASSET,
                format!("`{}` is in a folder no icon kind uses; ignored", image.path),
                file_span(image.file),
            ));
            continue;
        };
        let rel = match group.source_dir.as_str() {
            "" => image.path.as_str(),
            dir => &image.path[dir.len() + 1..],
        };
        let key = strip_extension(rel);
        let parts: Vec<&str> = key.split('/').collect();
        let name = match try_generated_name(mod_id, &NameOrigin::Own, &parts) {
            Ok(name) => name,
            Err(_) => {
                diags.push(
                    Diagnostic::error(
                        codes::EMPTY_NAME,
                        format!(
                            "`{}` has no letters or digits usable in a sprite name",
                            image.path
                        ),
                        file_span(image.file),
                    )
                    .with_help("rename the file using Latin letters or digits"),
                );
                continue;
            }
        };
        let pixels = match decode_png(image) {
            Ok(pixels) => pixels,
            Err(d) => {
                diags.push(d);
                continue;
            }
        };
        let texture = format!(
            "{}/{name}.dds",
            group.texture_dir.replace("{mod_id}", mod_id)
        );
        let sprites: Vec<String> = group
            .sprites
            .iter()
            .map(|t| t.name_pattern.replace("{name}", &name))
            .collect();
        let mut claimed: Vec<&str> = sprites.iter().map(String::as_str).collect();
        claimed.push(&texture);
        if let Err(d) = claims.claim(&claimed, image) {
            diags.push(d);
            continue;
        }

        for (template, sprite) in group.sprites.iter().zip(&sprites) {
            let fill = |s: &str| {
                s.replace("{texture}", &texture)
                    .replace("{name}", &name)
                    .replace("{sprite}", sprite)
            };
            let mut fields = vec![
                PdxNode::new("name", PdxValue::Str(sprite.clone())),
                PdxNode::new("texturefile", PdxValue::Str(texture.clone())),
            ];
            fields.extend(template.extra.iter().map(|n| substitute(n, &fill)));
            gfx.entry(template.gfx_file.replace("{mod_id}", mod_id))
                .or_default()
                .push(PdxNode::new("spriteType", PdxValue::Block(fields)));
        }
        out.textures.push(BinaryFile {
            path: texture.clone(),
            bytes: encode_dds(&pixels, spec.format),
        });
        out.icons.push(IconSprite {
            source: image.path.clone(),
            file: image.file,
            key: key.to_owned(),
            group: group.source_dir.clone(),
            name,
            texture,
            sprites,
        });
    }

    out.gfx = gfx
        .into_iter()
        .map(|(path, sprites)| ScriptFile {
            path,
            nodes: vec![PdxNode::new("spriteTypes", PdxValue::Block(sprites))],
        })
        .collect();
    (out, diags)
}

/// The group with the longest `source_dir` that is a folder prefix of `path`.
fn group_for<'a>(spec: &'a IconSpec, path: &str) -> Option<&'a IconGroup> {
    spec.groups
        .iter()
        .filter(|g| {
            g.source_dir.is_empty()
                || path
                    .strip_prefix(g.source_dir.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
        })
        .max_by_key(|g| g.source_dir.len())
}

/// `army/tank.png` → `army/tank` (only the last component's extension).
pub(crate) fn strip_extension(path: &str) -> &str {
    let file_start = path.rfind('/').map_or(0, |i| i + 1);
    match path[file_start..].rfind('.') {
        Some(dot) if dot > 0 => &path[..file_start + dot],
        _ => path,
    }
}

fn substitute(node: &PdxNode, fill: &dyn Fn(&str) -> String) -> PdxNode {
    let value = match &node.value {
        PdxValue::Str(s) => PdxValue::Str(fill(s)),
        PdxValue::Ident(s) => PdxValue::Ident(fill(s)),
        PdxValue::Raw(s) => PdxValue::Raw(fill(s)),
        PdxValue::Block(children) => {
            PdxValue::Block(children.iter().map(|c| substitute(c, fill)).collect())
        }
        other => other.clone(),
    };
    PdxNode {
        value,
        ..node.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::png;
    use march_diagnostics::Severity;
    use march_pdx::{PdxValue, write_script};

    fn spec() -> IconSpec {
        IconSpec {
            format: DdsFormat::Bgra8,
            groups: vec![
                IconGroup {
                    source_dir: String::new(),
                    texture_dir: "gfx/interface/{mod_id}".into(),
                    sprites: vec![SpriteTemplate {
                        gfx_file: "interface/{mod_id}_icons.gfx".into(),
                        name_pattern: "GFX_{name}".into(),
                        extra: vec![],
                    }],
                },
                IconGroup {
                    source_dir: "focus".into(),
                    texture_dir: "gfx/interface/goals/{mod_id}".into(),
                    sprites: vec![
                        SpriteTemplate {
                            gfx_file: "interface/{mod_id}_goals.gfx".into(),
                            name_pattern: "GFX_{name}".into(),
                            extra: vec![],
                        },
                        SpriteTemplate {
                            gfx_file: "interface/{mod_id}_goals_shine.gfx".into(),
                            name_pattern: "GFX_{name}_shine".into(),
                            extra: vec![PdxNode::new(
                                "animation",
                                PdxValue::Block(vec![PdxNode::new(
                                    "animationmaskfile",
                                    PdxValue::Str("{texture}".into()),
                                )]),
                            )],
                        },
                    ],
                },
            ],
        }
    }

    fn image(path: &str, file: u32) -> SourceImage {
        SourceImage {
            path: path.into(),
            file: FileId(file),
            bytes: png(4, 3),
        }
    }

    fn gfx_text<'a>(out: &'a IconOutput, path: &str) -> String {
        let file: &'a ScriptFile = out
            .gfx
            .iter()
            .find(|f| f.path == path)
            .unwrap_or_else(|| panic!("no {path}"));
        write_script(&file.nodes)
    }

    #[test]
    fn gfx_snapshot() {
        let images = [
            image("focus/industry.png", 1),
            image("focus/army/tank.png", 2),
        ];
        let (out, diags) = build_icons(&spec(), "mymod", &images);
        assert!(diags.is_empty(), "{diags:?}");
        assert_eq!(
            gfx_text(&out, "interface/mymod_goals.gfx"),
            "spriteTypes = {\n\
             \tspriteType = {\n\
             \t\tname = \"GFX_mymod__army_tank\"\n\
             \t\ttexturefile = \"gfx/interface/goals/mymod/mymod__army_tank.dds\"\n\
             \t}\n\
             \tspriteType = {\n\
             \t\tname = \"GFX_mymod__industry\"\n\
             \t\ttexturefile = \"gfx/interface/goals/mymod/mymod__industry.dds\"\n\
             \t}\n\
             }\n"
        );
        assert_eq!(
            gfx_text(&out, "interface/mymod_goals_shine.gfx"),
            "spriteTypes = {\n\
             \tspriteType = {\n\
             \t\tname = \"GFX_mymod__army_tank_shine\"\n\
             \t\ttexturefile = \"gfx/interface/goals/mymod/mymod__army_tank.dds\"\n\
             \t\tanimation = {\n\
             \t\t\tanimationmaskfile = \"gfx/interface/goals/mymod/mymod__army_tank.dds\"\n\
             \t\t}\n\
             \t}\n\
             \tspriteType = {\n\
             \t\tname = \"GFX_mymod__industry_shine\"\n\
             \t\ttexturefile = \"gfx/interface/goals/mymod/mymod__industry.dds\"\n\
             \t\tanimation = {\n\
             \t\t\tanimationmaskfile = \"gfx/interface/goals/mymod/mymod__industry.dds\"\n\
             \t\t}\n\
             \t}\n\
             }\n"
        );
        assert_eq!(out.gfx.len(), 2, "root group has no icons → no file");
        let paths: Vec<_> = out.textures.iter().map(|t| t.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "gfx/interface/goals/mymod/mymod__army_tank.dds",
                "gfx/interface/goals/mymod/mymod__industry.dds"
            ]
        );
        assert_eq!(&out.textures[0].bytes[0..4], b"DDS ");
        let tank = &out.icons[0];
        assert_eq!(tank.key, "army/tank");
        assert_eq!(tank.group, "focus");
        assert_eq!(tank.name, "mymod__army_tank");
        assert_eq!(
            tank.sprites,
            ["GFX_mymod__army_tank", "GFX_mymod__army_tank_shine"]
        );
    }

    #[test]
    fn sprite_name_sanitises_liege() {
        let (out, diags) = build_icons(&spec(), "mymod", &[image("Liège.png", 1)]);
        assert!(diags.is_empty(), "{diags:?}");
        assert_eq!(out.icons[0].sprites, ["GFX_mymod__Liege"]);
        assert_eq!(out.icons[0].key, "Liège");
        assert_eq!(out.textures[0].path, "gfx/interface/mymod/mymod__Liege.dds");
        assert_eq!(out.gfx[0].path, "interface/mymod_icons.gfx");
    }

    #[test]
    fn sprite_collision_is_e1002() {
        let images = [image("Liège.png", 1), image("Liege.png", 2)];
        let (out, diags) = build_icons(&spec(), "mymod", &images);
        assert_eq!(diags.len(), 1, "{diags:?}");
        let d = &diags[0];
        assert_eq!(d.code, "E1002");
        assert_eq!(d.severity, Severity::Error);
        // Sorted by path: `Liege.png` (file 2) comes first and keeps the name;
        // the error points at `Liège.png` with a label on the first.
        assert_eq!(d.primary.span.file, FileId(1));
        assert_eq!(d.secondary[0].span.file, FileId(2));
        assert_eq!(out.icons[0].source, "Liege.png");
        assert!(d.message.contains("GFX_mymod__Liege"), "{}", d.message);
        assert_eq!(out.icons.len(), 1);
    }

    #[test]
    fn empty_name_is_e1003() {
        let (out, diags) = build_icons(&spec(), "mymod", &[image("日本.png", 1)]);
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].code, "E1003");
        assert!(out.icons.is_empty());
    }

    #[test]
    fn undecodable_png_is_e1001() {
        let bad = SourceImage {
            path: "broken.png".into(),
            file: FileId(1),
            bytes: b"not a png".to_vec(),
        };
        let (out, diags) = build_icons(&spec(), "mymod", &[bad, image("ok.png", 2)]);
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].code, "E1001");
        assert_eq!(diags[0].primary.span.file, FileId(1));
        assert_eq!(out.icons.len(), 1);
        assert_eq!(out.icons[0].source, "ok.png");
    }

    #[test]
    fn unclaimed_folder_is_w1002() {
        let mut spec = spec();
        spec.groups.remove(0); // no root group
        let (out, diags) = build_icons(&spec, "mymod", &[image("misc/x.png", 1)]);
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].code, "W1002");
        assert_eq!(diags[0].severity, Severity::Warning);
        assert!(out.icons.is_empty());
    }

    #[test]
    fn group_longest_prefix() {
        let images = [image("focusing.png", 1), image("focus/a.png", 2)];
        let (out, diags) = build_icons(&spec(), "mymod", &images);
        assert!(diags.is_empty(), "{diags:?}");
        assert_eq!(out.icons[0].source, "focus/a.png");
        assert_eq!(out.icons[0].group, "focus");
        assert_eq!(out.icons[1].group, "", "`focusing.png` is not in `focus/`");
        assert_eq!(out.icons[1].name, "mymod__focusing");
    }
}
