//! Sprite definitions from Paradox `.gfx` files.

use march_diagnostics::FileId;
use march_pdx::{PdxNode, PdxValue, reader::read_script};

/// One sprite: `spriteType = { name = "GFX_x" texturefile = "gfx/x.dds" }`
/// and the other sprite kinds that name a texture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GfxSprite {
    pub name: String,
    /// As written, relative to the game or mod folder.
    pub texture_file: String,
    /// `noOfFrames` (1 when absent).
    pub frames: u32,
}

/// Every block with a `name` and a texture file (`texturefile`, or
/// `textureFile1` for progress bars and masked shields), at any depth.
/// Keys are matched case-insensitively, as the game does. Never fails:
/// unreadable parts are skipped.
pub fn parse_gfx(text: &str) -> Vec<GfxSprite> {
    let (nodes, _) = read_script(text, FileId(0));
    let mut out = Vec::new();
    collect(&nodes, &mut out);
    out
}

fn text_of(v: &PdxValue) -> Option<String> {
    match v {
        PdxValue::Ident(s) | PdxValue::Str(s) => Some(s.clone()),
        PdxValue::Int(i) => Some(i.to_string()),
        _ => None,
    }
}

fn collect(nodes: &[PdxNode], out: &mut Vec<GfxSprite>) {
    for node in nodes {
        let PdxValue::Block(children) = &node.value else {
            continue;
        };
        let get = |key: &str| {
            children
                .iter()
                .find(|c| c.key.eq_ignore_ascii_case(key))
                .and_then(|c| text_of(&c.value))
        };
        let name = get("name");
        let texture = get("texturefile").or_else(|| get("texturefile1"));
        if let (Some(name), Some(texture_file)) = (name, texture) {
            let frames = get("noOfFrames")
                .and_then(|f| f.parse::<u32>().ok())
                .filter(|f| *f >= 1)
                .unwrap_or(1);
            out.push(GfxSprite {
                name,
                texture_file: texture_file.replace('\\', "/"),
                frames,
            });
        } else {
            collect(children, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_gfx_reads_sprite_types_case_insensitively() {
        let text = r#"
spriteTypes = {
    SpriteType = {
        name = "GFX_goal_a"
        texturefile = "gfx/interface/goals/a.dds"
    }
    spriteType = { name = GFX_b textureFile = "gfx\interface\b.tga" noOfFrames = 4 }
    frameAnimatedSpriteType = {
        name = "GFX_anim" texturefile = "gfx/anim.dds" noOfFrames = 8 animation_rate_fps = 10
    }
    corneredTileSpriteType = { name = "GFX_tile" texturefile = "gfx/tile.dds" borderSize = { x = 4 y = 4 } }
    progressbartype = { name = "GFX_bar" textureFile1 = "gfx/bar1.dds" textureFile2 = "gfx/bar2.dds" }
    spriteType = { name = "GFX_no_texture" }
}
# trailing comment
"#;
        let s = parse_gfx(text);
        let names: Vec<_> = s.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            ["GFX_goal_a", "GFX_b", "GFX_anim", "GFX_tile", "GFX_bar"]
        );
        assert_eq!(s[0].texture_file, "gfx/interface/goals/a.dds");
        assert_eq!(s[1].texture_file, "gfx/interface/b.tga");
        assert_eq!(s[1].frames, 4);
        assert_eq!(s[2].frames, 8);
        assert_eq!(s[0].frames, 1);
        assert_eq!(s[4].texture_file, "gfx/bar1.dds");
    }

    #[test]
    fn broken_gfx_still_yields_what_it_can() {
        let s = parse_gfx(
            "spriteTypes = { spriteType = { name = \"GFX_ok\" texturefile = \"a.dds\" } } }} spriteType = {",
        );
        assert_eq!(s.len(), 1);
        assert!(parse_gfx("").is_empty());
    }
}
