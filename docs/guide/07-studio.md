# 7. MARCH Studio

MARCH Studio is a visual editor for MARCH mods, laid out like the Unity
editor: a Hierarchy of everything in the mod, editors for focus trees and
events in the middle, an Inspector for the selected item, and a Console.
Everything you do in it is saved as ordinary `.march` files, so the same
project keeps working with `march build`, VS Code and git. Hand-written
code and Studio edits live side by side: the Studio only rewrites the part
of a file it changes and keeps your comments and formatting elsewhere.

## Install and start

The Studio is the `march-studio` program. Install it next to `march`:

```sh
cargo install --path crates/march-cli      # march
cargo install --path crates/march-studio   # march-studio
```

Both are self-contained: the HOI4 game pack is compiled into them (a pack
folder in `MARCH_PACKS_DIR` or next to the binary still takes precedence,
as for `march`).

Start it from a project folder, or with no folder for the welcome screen:

```sh
march studio                # welcome screen: recent projects, New, Open
march studio "Belgium Rework"
march-studio path/to/mod    # the same, without going through march
```

From a source checkout, `cargo run --release -p march-studio -- showcase`
opens the showcase mod.

**New project** makes the same project as `march new`. **Open project**
takes any folder with a `mod.toml` (or a folder inside one).

The Studio finds your HOI4 install like `march` does (Settings → Game
folder overrides it). With an install it shows the game's real focus icons
and event pictures and knows every effect and trigger of your game version
once you have run `march pack sync`; without one it still opens, icons are
placeholders and the Console says what is missing.

## The window

| Part | What it does |
|---|---|
| Toolbar | ▶ Play, Build, Preview, the variant to build, undo/redo, save |
| Hierarchy | Focus trees, events, national spirits, decisions, characters, functions, tests and the source files. Click to select, double-click to open, expand an item (▸) to see its focuses, options or roles, type in the filter to find anything by name. Right-click a group for **New …**. A dot marks unsaved files. |
| Scene tabs | The Start overview, focus tree editors, event editors and code tabs (a whole `.march` file, with highlighting and live errors). |
| Inspector | Every field of the selected item, built from the game pack's construct schemas: text, numbers with units, choices, references to other focuses or events, icons and pictures, conditions and effects as rows. |
| Project | Your `icons/` and `flags/` images, and a form for `mod.toml` (name, version, game version). |
| Console | Errors and warnings of the live check, of the last build and of the game's log, each with **Go to**. |
| Status bar | Error and warning counts, the current file, unsaved files, whether the game was found, autosave. |

Panels can be dragged, docked and tabbed; the layout is kept per project
in `.march-studio/layout.json` (which `march new` puts in `.gitignore`).
**View → Reset layout** brings back the default. **Settings** (the gear)
switches between the two themes, *Wartime* (olive and brass, like the
game) and *Slate* (a calm IDE look), and sets the game and mod folders.

## Editing a focus tree

Double-click a focus tree in the Hierarchy. The editor shows the tree the
way the game lays it out, with icons, prerequisite lines (solid for AND,
dashed for OR) and red markers between mutually exclusive focuses.

- **Select**: click a focus (Ctrl/Shift adds to the selection, dragging on
  empty space selects a box). The Inspector shows it.
- **Move**: drag a focus. The hint at the bottom shows what the drop writes,
  for example `@layout(dx: 2, dy: 1)`: an offset from the place the game
  would give it, so no other focus moves. Dropping it back on its own place
  removes the `@layout`. Dropping next to a focus offers *below / right of /
  left of* it; right-click → **Pin here** writes fixed `x`/`y` instead.
- **Prerequisites**: drag the dot under a focus onto another focus; the
  other one now requires it. Hold Ctrl for an OR group.
- **Mutually exclusive**: select two focuses, right-click → **Make mutually
  exclusive**.
- **New focus**: double-click empty space or **+ Focus**, then name it.
- **Delete**: the Delete key or the context menu; the Studio also removes
  references to it and warns when the ID change would break old saves.
- **Pan and zoom**: middle or right mouse button (or Space + drag), the
  mouse wheel, **F** to frame the whole tree.

In the Inspector you edit the name, description, icon (a picker of the
game's and your mod's icons), time in days, AI weight, prerequisites and
exclusions, the **available** and **bypass** conditions and the
**reward**. A dragged focus ends up in the file as:

```march
focusTree Belgium for BEL {
    @layout(dx: 2)
    focus Industry {
        name = "Industrial Effort"
        time = 35 days
        reward {
            politicalPower += 150
        }
    }
}
```

Focuses made by `comptime` code or classes are shown read-only with a
hatched badge; right-click → **Go to source** shows the code that makes
them.

## Editing an event

Double-click an event. The editor draws it like the game's event window:
click the title, the description or an option to type over it (Enter keeps
it, Escape cancels), **Change picture** to pick from the game's and your
mod's event pictures. Next to it:

- **Fires for** — the scope type and target (`for Country BEL`).
- **Can happen when** — the `when` conditions as rows.
- Triggered only or mean time to happen, hidden, news, fire only once.
- **Options** — add, remove and reorder them; the selected option's
  effects and its conditions are edited below.
- **Fired by** — every place that fires this event, with a link to it.

## Editing a national spirit

Double-click a spirit. The editor draws it like the game's tooltip: its
icon, name and description, then one line per modifier, the value green
when it helps the country and red when it hurts, as the game colours it
(more consumer goods or a longer training time are red). Click the name,
the description or a value to type over it; hover a modifier for ✕ to
remove it; **+ Add modifier** opens the grouped, searchable modifier list.
Click the icon to pick another: the game's idea icons, or your own PNGs in
`icons/ideas/` (`icons/ideas/war.png` is the icon `war`). Next to it:

- **Spirit** — the country it is for, hidden.
- **Modifiers** — one row per modifier: its name, the value as written (green when good for the country, red when bad), × to remove it, and **Add modifier** for the grouped list. A line that is not a plain modifier (an `if`, a loop) is shown as code.
- **Conditions** — allowed, active while, shown while, removed when.
- **Effects** — when added, when removed.
- **Used by** — every focus, decision and event that adds, removes or
  checks the spirit, with a link to it.

## Conditions and effects as rows

Every condition and effect list (a reward, an option, `available`, `when`)
is a list of rows: *Political power add 100*, *Stability below 30 %*,
*Any of …*, *If … else*, *For each owned state …*. **+ Add effect** and
**+ Add condition** open a searchable menu grouped like the game (Politics,
Stability & war support, Industry & buildings, Military, Diplomacy, Ideas
& characters, Flags & variables, Events & flow). Values have units and
choices: days, percents, ideologies, tags, references to your focuses and
events.

Anything the rows cannot show stays as a **MARCH code** row, editable in
place with highlighting and errors; **MARCH** next to a list turns the
whole list into code and back. Nothing is dropped: what you cannot see as
a row is still there as code.

## National spirits, decisions and characters

Select one in the Hierarchy to edit it in the Inspector. Spirits have their
modifiers as rows (**+ Add modifier**), conditions and on-add/on-remove
effects; decision categories list their decisions; characters list their
roles (country leader, advisor, corps commander, …), each expandable in
the Inspector and in the Hierarchy.

### The character editor

Double-click a character (or one of its roles) to open it as a card like
the game shows it: the portrait, the name, each role with its key values
(ideology; slot and cost; skills) and traits. Click the name to rename,
click a role to select it for the Inspector.

- **Portrait**: click it to choose one of the game's portraits (search by
  name), or drop a PNG anywhere on the editor (or give its path in the
  picker): it is copied to `icons/portraits/` and referenced by its file
  name (`portrait = leopold`); the build turns it into a sprite. A missing
  portrait shows a placeholder.
- **Roles** are switches: turning one on adds it with the values it needs,
  off removes it. Each role's settings (ideology, slot, cost, skills, AI
  weight) and **traits** sit under its switch; **+ Add trait** only offers
  traits that role can have (a navy trait is never offered to a general),
  your own trait declarations first.
- **At game start**: recruited by its country when a new game starts, and
  party leader at start (needs a country and a country leader role).
- **Recruited by and used in** lists every effect and condition naming the
  character, each a link to it.

## Redrawing the 1936 map (Setup mode)

The Map tab (Hierarchy → **Map & setup → Map**, needs the installed game)
always shows the states as your mod starts them: the game's history
files (read as a player with every DLC) with your mod's
`setup State(n) { … }` declarations on top. Political colours, borders,
country names, the hover card and the Inspector's cards follow as soon as
you type or paint. So does the map picker (🗺, **Pick on map**, **+ Add**
on a list): it colours, filters ("show only BEL") and checks a field's
condition (`owner == BEL`) with the owners, controllers and cores as your
mod starts them.

Click **✎ Setup** in the map's toolbar to edit the map:

- **Owner brush.** Pick a country in the brush card (search by name or
  tag), or **Alt+click** one of its states. Then click a state, or drag
  across several, to give them to it; with **also add a core** on, the
  country gets a core too. The stroke shows at once and is written when
  you let go: one drag is one undo step. **Esc** puts the brush away.
  Drag with the right or middle button to pan while painting.
- **Several states.** **Shift+click** adds a state to the selection or
  takes it out; **Shift+drag** draws a box. The Inspector then edits what
  they share: owner, controller, cores and claims, category, building
  levels (each state steps from its own level). **Reset N states to game**
  removes their setups.
- **The state card.** In Setup mode the Inspector's state card is
  editable: owner and controller (a country list, or 🗺 to pick on the
  map), cores and claims as chips (× removes, **+ Add** picks on the map),
  category, manpower, buildings with − and +, resources and victory
  points. Victory points are listed by their name in the game (*Ghent*;
  hover for the province id); **+ Add victory point** picks a province of
  the state on the map, then you set its value. A field your mod changed
  has a gold dot: hover its name for the game's value, ↺ puts it back. **Reset <state> to game** removes the
  state's setup.
- Changed states have a small gold ● on the map.

What you do is written as ordinary MARCH code:

```
setup State(6) { // Flanders
    owner = HOL
    cores += [HOL]
    buildings {
        infrastructure = 6
    }
}
```

New setups go into the file that already has most of them, else
`src/map.march`. Edits touch only the values they change; comments, other
entries and blocks the map does not edit (`at 1939.1.1 { … }`,
`withDlc "…" { … }`, `provinceBuildings Province(n) { … }`) stay as you
wrote them, and you can edit any of it in the code tab.

## Editing a country's starting position

Select a country (on the map, or under **Map & setup → Countries** in the
Hierarchy) and click **Edit starting position** on its Inspector card, or
right-click the country in the Hierarchy. A `setup BEL { … }` declaration
opens the same editor when you double-click it. The editor shows the
country as the game starts it, with your changes on top. It needs the game
installed, because everything is read from the game's own history files.

- The **header** shows the flag, the name and two switches. **Bookmark**
  (1936.1.1, 1939.8.14) picks the start date. **Preview as** picks all
  DLC, no DLC or a chosen set; every value is recomputed for a player who
  owns those DLC.
- The **tabs** group the fields:
  - **Overview**: capital (the map button picks it), stability, war
    support, research slots, convoys.
  - **Politics**: ruling party; popularity as a bar whose splits you drag
    (the shares always sum to 100%); elections; the leader, from your
    characters of that country, with portrait; the characters recruited
    at start.
  - **Spirits**: chips; hover one for its tooltip. **+ Add spirit** offers
    your spirits and the game's.
  - **Research**: the game's technologies by research folder, with a
    search. Each is marked *game*, *added by you* or *removed by you*.
  - **Diplomacy**: guarantees, puppets and faction members as flag chips
    (**+ Add** or the map picker), plus starting opinions.
  - **Flags & variables**.
  - **Army**.
- **Every field shows the game's value.** A field you changed has a gold
  dot, shows `game: 45%` and a **↺ Reset to game** button. Reset removes
  exactly that change from your code. Hover the field's name to see the
  line that sets it; click to show it in the code.
- **Later bookmarks.** When the game changes a value again at a later
  bookmark, for example stability on 1939.8.14, a note says so: your 1936
  value is kept from then on. **Change it in 1939 too…** writes an
  `at 1939.8.14 { … }` entry with the game's value and switches to that
  bookmark, so you can adjust it there. With a later bookmark shown, edits
  go into that date's `at` block.
- **Writing.** Edits change `setup BEL` in place. The first edit writes the
  declaration, next to your other setups or else in the main file. Game
  objects are written by their game names (`infantry_weapons1`), your own
  by their MARCH names.

## The army of a country setup

A country's `setup` has an **Army** tab. Until your setup has an `army { }`
block, the tab shows the game's army read-only (templates, divisions, air
wings and production lines) under a banner. **Edit the army** copies the
game's army into your setup as MARCH code, in one undo step. From then on
your setup owns the army: it replaces the game's for every player, and the
navy stays the game's. Without the game's starting army, the button reads
**Start an army** and writes an empty block. If the country has no `setup`
yet, the button writes `setup BEL { army { … } }` at the end of the file.

- **Templates**: pick one on the left; **+ New template** adds one. Each
  has a **key**: one word, which divisions use to refer to it
  (`template = Infanterie`). It also has a **name in game**, which can be
  any text. The
  designer is the game's grid: a support column of 5 companies and 5
  regiments of up to 5 battalions. Click a **+** or a filled slot to choose
  a sub-unit; the picker is grouped like the game's (infantry, mobile,
  armour, combat support; support companies for the support column), and
  you can search it. **Remove** empties a slot. The game's battalion icons
  show when the game is installed; without it the slots show short labels
  and the picker takes a sub-unit id. A template bigger than 5 × 5 is
  flagged and stays read-only until you fix it in the code.
- **Stats** show the combat width, the number of battalions and
  *approximate* soft and hard attack, defense, breakthrough,
  organisation, speed and production cost. They come from the game's
  sub-units and equipment (the newest equipment the country's starting
  technologies unlock). Technologies' bonuses, doctrines and spirits are
  left out.
- **Divisions** list their name (or "next from name list"), template and
  province name. Click one to edit its name, template, location (**Pick on
  map**), experience, equipment and manpower, or to remove it. **+ Add
  division** picks a province on the map. **🗺 Show on map** opens the
  Map tab in Army mode with your divisions highlighted.
- **Air wings** are per state (click the state to pick another on the map),
  with the plane type (or design) and count. **Production lines** have the
  equipment and the number of factories. Hover either for the rest
  (designer, progress, …).

The live check's findings about the army are listed at the top of the
tab: a template bigger than 5 × 5 (E1340) or a division naming an unknown
template (E1341). A finding repeated in several places is shown once,
with a count.

The game's army is the one a player with **every** DLC gets, so after
**Edit the army** it usually uses units only some DLC unlock (E1342). The
tab then shows one notice — *This army uses units from No Compromise, No
Surrender and By Blood Alone.* — with the units counted, and two ways out:

- **Require these DLC** adds them to `requires_dlc` in `mod.toml`: the
  mod is then for players who own them. `mod.toml` is not part of undo;
  remove them there to go back.
- **Also keep an army for players without them** puts the game's army
  for a player *without* those DLC in your setup's `army { }` (the army
  for everyone), and moves the imported army, unchanged, into
  `withDlc "No Compromise, No Surrender" { withDlc "By Blood Alone" {
  army { … } } }` — players with both get it. One undo step. The tab then
  edits the army for everyone and says that the other one is in the code. Paradox
text the game had that has no field (`paradox { … }`) is kept as written
and shown read-only.

On the **Map** tab, the **⚔ Army** button in the toolbar, next to
**Setup**, turns on the Army layer. Only one of the two is on at a time;
click the lit button again to turn it off. Each province with divisions
gets a ⚔ counter showing how many it has:

- Drag a counter to another land province to move its divisions there.
- Click a counter to list its divisions in a side card and edit them.
- **+ Place division** with a template chosen, then click a province, adds
  one.
- **Esc** stops placing.

With several setups owning an army, choose which one at the top of the
Army card.

## States mode: moving provinces and new states

Click **▦ States** in the map's toolbar (next to Setup and Army; one mode
at a time) to change which province is in which state. The map switches
to the States colours (each state its own colour) and shows province
borders.

- **Painting into a state.** Pick a state in the **Painting into** card
  (search by name or number), or **Alt+click** one on the map. Then click a
  province, or drag across several, to move them into it; the painted
  state is outlined. One drag is one undo step, written as code when you
  let go (lists keep the way you wrote them: one province per line stays
  one per line, comments stay). **Esc** (or ×) stops painting; clicks
  select states again.
- **What can't be painted.** Sea provinces belong to no state: the pointer
  shows a crossed ring and a tooltip says why. Lakes can be painted like
  land. A state of the game keeps at least one land province (the game
  needs every state number; lakes alone don't count): the last one stays
  where it is, and a message says so. Move another province in first, or
  merge the other way.
- **New state.** **Shift+click** provinces to select them (Shift+click
  again takes one out), then **New state from N provinces**; type a name
  and press Enter or **Create** (**Esc** closes the name prompt and keeps
  painting). The new state copies owner, controller, cores, category and
  infrastructure from the state that gave it most of its provinces;
  manpower, resources and factories stay where they were. Provinces that
  can't go into it (sea, a game state's last land province) stay where
  they are, and a message says how many and why; a new state of only lakes
  is not made (it needs a land province).
  **New state** with nothing selected makes an empty state to paint into.
  The Inspector then shows the new state's card, and the brush paints
  into it.
- **The state card.** A new state's card has its name, the same setup
  fields as any state, its provinces, and **Merge into…**: its provinces go
  to the state you pick, and the new state is removed. A state of the game
  can't be emptied or merged away; its card says why.
- **Victory points and province buildings move with their province**: the
  cards show them in the state the province is in now, and the code
  follows: a `provinceBuildings Province(n) { … }` entry, and victory
  points and province buildings inside `at …` / `withDlc …` sections, move
  from the declaration of the state the province left into the one of the
  state it joined (into the same section).
- **Province terrain.** In Setup and States mode, the province card's
  **Terrain** is a dropdown (the terrains the map uses); ↺ puts back the
  game's.
- The Hierarchy's **States** list shows new states after the game's, as
  *Kempen — 1082 · new*, and marks the game's states your mod changes
  (*Flanders — 6 · changed*, with a dot).

What you do is written as MARCH code:

```
setup State(6) { // Flanders
    provinces += [Province(6446)]
}

state Kempen {
    name = "Kempen"
    provinces = [Province(11506), Province(9418)]
    owner = BEL
    cores += [BEL]
    category = rural
}

province Province(11506) {
    terrain = forest
}
```

Moving a province back where the game has it removes every mention of
it. A new state's number is the game's highest state number plus its
place in your mod's list (in `march.ids.toml`), so numbers have no gaps;
code refers to new states by name, never by number.

**Files that clash with other mods.** The game reads only one
`map/buildings.txt` (building positions), one `map/definition.csv`
(province terrain) and one set of supply areas: a mod that changes them
replaces the whole file. When your mod moves provinces, makes new states
or changes terrain, the build writes these files whole (from the game's,
with your changes), and another mod that also replaces them will clash
with yours: only one of the two wins. History files of changed states and
new states' files don't have this problem.

## Saving

Edits stay in the Studio until you save: **Ctrl+S** saves the current
file, **Ctrl+Shift+S** all files; ▶ Play, Build and Preview save all
first. Autosave (on by default) also saves every 2 minutes and when the
window loses focus. Closing with unsaved changes asks first.

Files on disk are the truth. When you edit a file in VS Code (or git
changes it) and the Studio has no unsaved changes to it, the Studio
reloads it. When it does, a dialog asks: **Keep my changes** (the next
save overwrites the other version), **Load the file** (drop yours), or
**Show diff**.

**Reload** (⟳ in the toolbar, File → Reload project, **Ctrl+R**) reads the
whole project again from disk, as closing and opening it would: every
source file, `mod.toml` (name, variants, `requires_dlc`) and the game's
data (after changing the game folder or updating the game). Open tabs stay.
With unsaved changes it asks first: **Save all**, **Don't save** (drop
them) or **Cancel**.

**Undo/redo** (Ctrl+Z, Ctrl+Y or Ctrl+Shift+Z) work per file across all
kinds of edits, Inspector, canvas and code tab alike, and survive saving.
One gesture that changed several files (a drag in States mode that takes a
province out of a state in one file and into a state in another) is one
step: undoing it in any of those files undoes it in all of them, unless
one was edited since. Loading a file from disk clears its history.

## Checking, building and ▶ Play

The Studio checks the project as you edit, with the same checker as
`march build`, so what it shows as fine is what the build accepts. Errors
appear in the Console and on the item in the Inspector.

- **Build** writes `target/<variant>/` like `march build`.
- **Preview** writes and opens the focus tree preview like `march preview`.
- **▶ Play** (F5) saves, builds, installs into the game's mod folder like
  `march install` (it asks before replacing a mod folder MARCH did not
  install) and starts the game through Steam. Enable the mod once in the
  launcher; the Studio never changes playsets. While the game runs, the
  Console shows its error log at your `.march` source, like `march log`.
