# Bundled fonts

All fonts here are licensed under the SIL Open Font License 1.1. The full
licence text of each font ships next to it. They are embedded in the
`march-studio` binary (OFL permits bundling with software).

**Modification:** the Inter and JetBrains Mono files are subsets of the
official files with the Private Use Area (U+E000–U+F8FF) removed, because
those glyphs collide with the Phosphor icon font's code points. Made with
`pyftsubset <font> --unicodes='U+0000-DFFF,U+F900-10FFFF' --layout-features='*'
--glyph-names --symbol-cmap --legacy-cmap --notdef-glyph --notdef-outline
--recommended-glyphs --name-IDs='*' --name-legacy --name-languages='*'
--hinting` (fontTools 4.68); for JetBrains Mono `--layout-features='ccmp,locl,mark,mkmk,kern'`
instead, which also drops the code ligatures (`==` stays two characters, as
modders expect). Neither font declares a Reserved Font Name, so the names
are kept. Libre Baskerville is unmodified.

| File | Font | Version / source | Licence |
|---|---|---|---|
| `Inter-Regular.ttf`, `Inter-SemiBold.ttf` | Inter, © 2016 The Inter Project Authors | v4.1 (PUA removed), `extras/ttf/` of the release zip at https://github.com/rsms/inter/releases/tag/v4.1 | OFL 1.1 — `OFL-Inter.txt` |
| `JetBrainsMono-Regular.ttf` | JetBrains Mono, © 2020 The JetBrains Mono Project Authors | v2.304 (PUA and ligatures removed), `fonts/ttf/` of https://github.com/JetBrains/JetBrainsMono/releases/tag/v2.304 | OFL 1.1 — `OFL-JetBrainsMono.txt` |
| `LibreBaskerville-Variable.ttf` | Libre Baskerville, © 2012 The Libre Baskerville Project Authors, Reserved Font Name "Libre Baskerville" | `ofl/librebaskerville/LibreBaskerville[wght].ttf` from https://github.com/google/fonts (file renamed only; font data unmodified) | OFL 1.1 — `OFL-LibreBaskerville.txt` |

Icons: `Phosphor-Regular.ttf` is the Phosphor icon font (regular weight),
© 2020–2023 Phosphor Icons, MIT licence (`LICENSE-Phosphor.txt`), taken
unmodified from `res/Phosphor.ttf` of the `egui-phosphor` 0.14.0 crate. The
code point constants in `src/icons.rs` come from the same crate (MIT,
© 2023 Romet Tagobert). Both are vendored because egui-phosphor 0.14 is
built against egui 0.36 and would pull a second egui into the Studio.
