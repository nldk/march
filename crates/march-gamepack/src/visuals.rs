//! How tools draw a game's constructs (contract 2 §6, "visuals"): the event
//! window template, focus box size hints and sprite naming. Plain data plus
//! one trait; editors (MARCH Studio) read it through [`GamePack::visuals`],
//! so no game-specific drawing lives in the core.
//!
//! Coordinates are the game's own UI pixels, relative to the window's top
//! left corner. Colours are sRGB `[r, g, b, a]` (unmultiplied).
//!
//! [`GamePack::visuals`]: crate::GamePack::visuals

use std::path::Path;

/// A rectangle in window coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
}

/// Which kind of font a text uses; the tool maps it to a font it has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FontRole {
    /// The tool's normal UI font.
    #[default]
    Body,
    /// A heading font (serif).
    Heading,
    /// A typewriter / monospace look.
    Typewriter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    /// Right aligned (Studio part 3: costs in the decisions panel).
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TextStyle {
    /// Size in window pixels.
    pub size: f32,
    pub color: [u8; 4],
    pub font: FontRole,
    pub align: TextAlign,
}

/// A piece of frame art: a sprite (GFX name) drawn stretched into `rect`.
#[derive(Debug, Clone, PartialEq)]
pub struct SpritePiece {
    pub sprite: String,
    pub rect: Rect,
}

/// A national spirit tooltip, in game UI pixels: the icon beside the name,
/// the description, then one line per modifier (`Label: value`, the value
/// coloured `good` / `bad` / `neutral` by the modifier's `good_when`,
/// contract 2 §4.8), then the lines of `extra_blocks` the construct has.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TooltipTemplate {
    pub width: f32,
    /// Optional background/frame sprite.
    pub frame: Option<String>,
    /// Construct keyword this template draws (`spirit`).
    pub construct: String,
    /// Field shown as the name.
    pub name_field: String,
    /// Field shown as the description.
    pub desc_field: String,
    /// Field naming the icon sprite (see `icon_prefix`).
    pub icon_field: String,
    /// Modifier block shown as the tooltip's lines.
    pub modifiers_block: String,
    /// Further blocks listed after the modifiers when the construct has
    /// them (bonuses), each line as `Label: value`.
    pub extra_blocks: Vec<String>,
    /// Sprite names of icons start with this (`GFX_idea_`); the value
    /// written is the rest. [`Visuals::sprite_name`] maps a value back.
    pub icon_prefix: String,
    /// Sub-folder of the project's `icons/` with the mod's own icons for
    /// `icon_field` (`icons/<dir>/x.png` is written `x`).
    pub icon_dir: Option<String>,
    /// Size of an icon.
    pub icon_size: [f32; 2],
    /// Space between the frame and the content.
    pub padding: f32,
    /// Text sizes of the name and the other lines.
    pub title_size: f32,
    pub body_size: f32,
    /// Small text under the name (`National spirit`).
    pub kind_label: String,
    /// Background, border, name, text and description colours.
    pub fill: [u8; 4],
    pub border: [u8; 4],
    pub title_color: [u8; 4],
    pub text_color: [u8; 4],
    pub desc_color: [u8; 4],
    /// Value colours.
    pub good: [u8; 4],
    pub bad: [u8; 4],
    pub neutral: [u8; 4],
}

/// A decision category as the game's decisions panel shows it, in game UI
/// pixels: the category header (`header` tall), then the description box
/// (when the category has a description or picture), then one entry per
/// decision (`entry_height` apart). Rects of the header and the entries are
/// relative to their own top left; the panel's content starts at
/// `content.x`/`content.y` inside the frame.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DecisionPanelTemplate {
    /// Width of the decision entries.
    pub width: f32,
    /// Height of one decision entry (its slot; the art may be smaller).
    pub entry_height: f32,
    /// Background/frame sprite: drawn nine-sliced with `frame_border`.
    pub frame: Option<String>,
    /// Corner size of the frame sprite, in texture pixels.
    pub frame_border: f32,
    /// Where the header and entries start inside the frame; `w` is the
    /// frame's width, `h` the space below the last entry.
    pub content: Rect,
    /// Construct keyword of the category, and of its decisions (children).
    pub category_construct: String,
    pub decision_construct: String,
    /// Construct adding decisions to one of the game's categories (its name
    /// is the game category's id), if the game has one.
    pub extend_construct: Option<String>,
    /// Decision field choosing a target kind (targeted decisions; its enum's
    /// first value is "no target"), if the game has them.
    pub target_field: Option<String>,
    /// The other target settings (fields and clauses), each with the
    /// target kind it is for (`None`: any target).
    pub target_items: Vec<(String, Option<String>)>,
    /// Fields: shown name, description, icon (both constructs), category
    /// picture.
    pub name_field: String,
    pub desc_field: String,
    pub icon_field: String,
    pub picture_field: String,
    /// Decision fields shown in the entries: political power cost, active
    /// days, mission days, and whether a mission is good for the player.
    pub cost_field: String,
    pub days_field: String,
    pub mission_field: String,
    pub good_field: String,
    /// The AI's weight field, edited apart from the other settings.
    pub ai_field: String,
    /// Clauses and blocks only missions use (editors show them with the
    /// mission settings).
    pub mission_only: Vec<String>,
    /// Height of the category header and its art.
    pub header_height: f32,
    pub header_sprite: Option<String>,
    pub header_art: Rect,
    pub category_icon: Rect,
    pub category_name: Rect,
    pub category_name_style: TextStyle,
    /// The description box: its art (tiled), the picture, and the text
    /// with or without a picture. Its height grows with the text (at least
    /// the picture's height plus `desc_pad`).
    pub desc_sprite: Option<String>,
    /// Corner size of `desc_sprite` (nine-sliced), in texture pixels.
    pub desc_border: f32,
    pub desc_pad: f32,
    pub desc_picture: Rect,
    pub desc_text: Rect,
    pub desc_text_beside_picture: Rect,
    pub desc_style: TextStyle,
    /// One decision entry: its art, the icon (centered in `icon`), name,
    /// cost and timer texts, the timer icon and the select button art.
    pub entry_sprite: Option<String>,
    pub entry_art: Rect,
    pub icon: Rect,
    pub name: Rect,
    pub name_style: TextStyle,
    pub cost: Rect,
    pub cost_style: TextStyle,
    /// The political power icon drawn after the cost.
    pub cost_icon: Option<String>,
    pub timer_icon: Option<String>,
    pub timer: Rect,
    pub select_icon: Option<String>,
    pub select: Rect,
    /// Mission progress bar (good / bad mission).
    pub progress: Rect,
    pub progress_good: Option<String>,
    pub progress_bad: Option<String>,
    /// Fallback look without game art: panel, entry fill, text ink,
    /// border, and the header's fill.
    pub panel: [u8; 4],
    pub entry_fill: [u8; 4],
    pub ink: [u8; 4],
    pub border: [u8; 4],
    pub header_fill: [u8; 4],
}

/// One of the game's own decision categories (Studio part 3: the header of
/// a mod's decisions added to it).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GameCategory {
    pub id: String,
    /// Display name (localised, or the id).
    pub name: String,
    /// Sprite name of the icon (`GFX_…`).
    pub icon: String,
    /// Description (localised), if any.
    pub desc: String,
    /// Sprite name of the picture, if any.
    pub picture: Option<String>,
}

/// One of the game's own decisions in a game category, as the decisions
/// panel lists it (Studio part 3: a mod adding decisions to a vanilla
/// category sees the game's ones read-only).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GameDecision {
    /// Game id (`political_actions_x`).
    pub id: String,
    /// Display name (localised, or the id).
    pub name: String,
    /// Sprite name of the icon (`GFX_…`).
    pub icon: String,
    pub cost: i64,
    /// Active days (`days_remove`), 0 if none.
    pub days: i64,
    /// Mission days (`days_mission_timeout`), 0 if not a mission.
    pub mission_days: i64,
    /// Has `visible`/`available`/`allowed` conditions.
    pub conditional: bool,
    /// The game file defining it, relative to the install.
    pub file: String,
}

/// A character card, in game UI pixels (Studio part 3, track 3 extends this
/// additively).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CharacterCardTemplate {
    pub width: f32,
    pub height: f32,
    /// Portrait size.
    pub portrait: [f32; 2],
    /// Construct keyword this card draws (`character`).
    pub construct: String,
    /// String field shown as the name.
    pub name_field: String,
    /// Ident field naming the portrait sprite (see [`Visuals::sprite_name`]).
    pub portrait_field: String,
    /// Sub-folder of the project's `icons/` holding the mod's own portraits:
    /// `icons/<dir>/<key>.png` is referenced as `<key>` (the asset build
    /// turns it into a sprite). `None`: the pack has no portrait folder.
    pub portrait_icons: Option<String>,
    /// The roles a character can have (child constructs), in card order.
    pub roles: Vec<RoleCard>,
    /// Fallback look without game art: card fill, text ink, border/accent,
    /// and the fill behind trait chips.
    pub paper: [u8; 4],
    pub ink: [u8; 4],
    pub border: [u8; 4],
    pub chip: [u8; 4],
}

/// What kind of role a [`RoleCard`] is (the tool picks a glyph).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RoleKind {
    /// Heads the country.
    Leader,
    /// Hired into a government slot.
    Advisor,
    /// Commands land units.
    Army,
    /// Commands ships.
    Navy,
    #[default]
    Other,
}

/// One role of a character card.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RoleCard {
    /// Child construct keyword (`countryLeader`).
    pub keyword: String,
    /// Shown name ("Country leader").
    pub label: String,
    pub kind: RoleKind,
    /// Fields shown on the card after the label, in order (`ideology`,
    /// `slot`, `cost`, `skill`).
    pub summary: Vec<String>,
    /// List field holding the role's traits.
    pub traits_field: Option<String>,
}

/// How an event looks in game, and which schema items it shows where.
///
/// The window is drawn top to bottom: the title area, the description area
/// (starts at `desc.y`; its height grows with the text, pushing everything
/// below it down by the growth), then the picture and the option buttons.
#[derive(Debug, Clone, PartialEq)]
pub struct EventWindowTemplate {
    /// Construct keyword this template draws (`event`).
    pub construct: String,
    /// Field shown as the title.
    pub title_field: String,
    /// Field shown as the description.
    pub desc_field: String,
    /// Field naming the picture sprite.
    pub picture_field: String,
    /// Child construct keyword of the options (their name is the button text).
    pub option_child: String,
    /// Bool field: fired only by other code (`true`) or on its own.
    pub triggered_field: Option<String>,
    /// Duration field: mean time to happen (0 = not set).
    pub mtth_field: Option<String>,
    /// Bool field: the event shows no window.
    pub hidden_field: Option<String>,
    /// Whole window at the description's base height.
    pub size: (f32, f32),
    pub title: Rect,
    pub title_style: TextStyle,
    /// Top left and width of the description; `h` is its base height.
    pub desc: Rect,
    pub desc_style: TextStyle,
    pub picture: Rect,
    /// The first option button; the next ones follow every `option_step`.
    pub options: Rect,
    pub option_step: f32,
    pub option_style: TextStyle,
    /// Button art, drawn stretched over each option slot.
    pub option_sprite: Option<String>,
    /// Frame art; pieces whose top is at or below `desc.bottom()` move down
    /// with the description's growth, a piece spanning it is stretched.
    pub frame: Vec<SpritePiece>,
    /// Fallback look without game art: window paper, text ink, border, and
    /// option button fill.
    pub paper: [u8; 4],
    pub ink: [u8; 4],
    pub border: [u8; 4],
    pub option_fill: [u8; 4],
}

/// Focus tree drawing hints (window pixels).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FocusBoxHints {
    /// One layout grid unit in pixels (x, y).
    pub spacing: (f32, f32),
    /// The focus element's box.
    pub item_size: (f32, f32),
    /// A focus icon.
    pub icon_size: (f32, f32),
}

/// A pack's drawing data. Every method has a default: a pack implements what
/// it has.
pub trait Visuals: Send + Sync {
    /// The template of the event window, if this game has one.
    fn event_window(&self) -> Option<&EventWindowTemplate> {
        None
    }

    fn focus_box(&self) -> Option<&FocusBoxHints> {
        None
    }

    /// How the game draws a national spirit's tooltip (Studio part 3).
    fn spirit_tooltip(&self) -> Option<&TooltipTemplate> {
        None
    }

    /// How the game draws a decision category panel (Studio part 3).
    fn decision_panel(&self) -> Option<&DecisionPanelTemplate> {
        None
    }

    /// How the game draws a character card (Studio part 3).
    fn character_card(&self) -> Option<&CharacterCardTemplate> {
        None
    }

    /// The game's own category `id`, read from `install`. Default: none.
    fn game_category(&self, id: &str, install: Option<&Path>) -> Option<GameCategory> {
        let _ = (id, install);
        None
    }

    /// The game's own decisions in the game's category `category` (an id
    /// of the game, not of a mod), in panel order, read from `install`.
    /// Default: none.
    fn game_decisions(&self, category: &str, install: Option<&Path>) -> Vec<GameDecision> {
        let _ = (category, install);
        Vec::new()
    }

    /// The sprite (GFX) name to look up for `value`, written in field
    /// `field` of construct `construct` (e.g. an event picture). Default:
    /// the value itself.
    fn sprite_name(&self, construct: &str, field: &str, value: &str) -> String {
        let _ = (construct, field);
        value.to_owned()
    }

    /// Values offered for a sprite field (e.g. every event picture of the
    /// installed game), as written in MARCH, sorted. Default: none.
    fn sprite_catalog(&self, construct: &str, field: &str, install: Option<&Path>) -> Vec<String> {
        let _ = (construct, field, install);
        Vec::new()
    }

    /// The picture of a country's flag at the start (a sprite name or an
    /// image path relative to the game folder `install`), if this game has
    /// flags. Default: none.
    fn country_flag(&self, tag: &str, install: Option<&Path>) -> Option<String> {
        let _ = (tag, install);
        None
    }

    /// The game's land sub-units, equipment and which technology unlocks
    /// which equipment, read from `install` (Studio part 4, the template
    /// designer). Default: none (the designer shows generic glyphs).
    fn army_catalog(
        &self,
        install: Option<&Path>,
    ) -> Option<std::sync::Arc<crate::army::ArmyCatalog>> {
        let _ = install;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Nothing;
    impl Visuals for Nothing {}

    #[test]
    fn defaults_draw_nothing_and_keep_names() {
        assert!(Nothing.event_window().is_none());
        assert!(Nothing.focus_box().is_none());
        assert!(Nothing.character_card().is_none());
        assert_eq!(Nothing.sprite_name("event", "picture", "x"), "x");
        assert!(Nothing.sprite_catalog("event", "picture", None).is_empty());
        assert!(Nothing.decision_panel().is_none());
        assert!(Nothing.game_decisions("political_actions", None).is_empty());
        assert!(Nothing.game_category("political_actions", None).is_none());
        assert!(Nothing.country_flag("ABC", None).is_none());
        assert!(Nothing.army_catalog(None).is_none());
        let r = Rect::new(1.0, 2.0, 3.0, 4.0);
        assert_eq!((r.right(), r.bottom()), (4.0, 6.0));
    }
}
