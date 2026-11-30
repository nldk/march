# MARCH for Visual Studio Code

Syntax highlighting for `.march` files and a client for the MARCH language
server (`march lsp`): errors as you type, completion (keywords, constructs,
effects, triggers, properties, attributes, your own declarations), hover
documentation from the game pack, go to definition across the project,
document outline and formatting (`march fmt`).

The extension is thin: all language knowledge lives in the `march` binary,
which it starts as `march lsp`.

## Requirements

- `march` on your `PATH`, or set **`march.serverPath`** to the executable
  (for example `/home/me/HOI4Modding/target/release/march`).
- Build it from the repository root with `cargo build --release -p march-cli`.

## Settings

| Setting | Default | Meaning |
|---|---|---|
| `march.serverPath` | `march` | Executable started as `<serverPath> lsp` |
| `march.trace.server` | `off` | Log LSP traffic (`messages`, `verbose`) to the *MARCH* output channel |

Command: **MARCH: Restart Language Server**. Changing `march.serverPath`
restarts the server.

## Build and install

Needs Node.js 18+ and npm.

```sh
cd editors/vscode
npm install            # vscode-languageclient, TypeScript, grammar test deps
npm run compile        # src/extension.ts -> out/extension.js
npm test               # tokenizes samples with the real TextMate engine
```

Try it without installing: open `editors/vscode` in VS Code and press
<kbd>F5</kbd> (*Run Extension*); a new window opens with the extension loaded.

Install it permanently as a `.vsix`:

```sh
npx @vscode/vsce package           # writes march-0.1.0.vsix
code --install-extension march-0.1.0.vsix
```

## Highlighting

The TextMate grammar (`syntaxes/march.tmLanguage.json`) covers the lexical
layer of contract 1 §2: comments (`//`, nested `/* */`, `///` doc comments),
strings with escapes and `${…}` interpolation, numbers, percentages
(`5%`), durations (`70 days`), keywords, attributes (`@id`, `@if(…)`) and
`paradox { … }` raw blocks, highlighted as embedded Paradox script (`#`
comments, nested braces, interpolation).

Names whose meaning comes from the game pack (construct keywords such as
`event` or `focus`, effects, triggers, properties, scope types) are coloured
by the language server's semantic tokens.
