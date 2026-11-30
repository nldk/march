// Tokenizes MARCH samples with the real TextMate engine (Oniguruma) and
// checks the scopes. Run with `npm test` after `npm install`.
"use strict";
const fs = require("fs");
const path = require("path");
const assert = require("assert");
const vsctm = require("vscode-textmate");
const oniguruma = require("vscode-oniguruma");

const wasm = fs.readFileSync(
  path.join(path.dirname(require.resolve("vscode-oniguruma")), "onig.wasm"),
);

const onigLib = oniguruma.loadWASM(wasm.buffer).then(() => ({
  createOnigScanner: (patterns) => new oniguruma.OnigScanner(patterns),
  createOnigString: (s) => new oniguruma.OnigString(s),
}));

const registry = new vsctm.Registry({
  onigLib,
  loadGrammar: async (scopeName) => {
    if (scopeName !== "source.march") return null;
    const file = path.join(__dirname, "..", "syntaxes", "march.tmLanguage.json");
    return vsctm.parseRawGrammar(fs.readFileSync(file, "utf8"), file);
  },
});

/** [text, scopes] for every token of `source`. */
function tokenize(grammar, source) {
  let state = vsctm.INITIAL;
  const out = [];
  for (const line of source.split("\n")) {
    const r = grammar.tokenizeLine(line, state);
    for (const t of r.tokens) {
      out.push([line.slice(t.startIndex, t.endIndex), t.scopes]);
    }
    state = r.ruleStack;
  }
  return out;
}

/** The scopes of the first token whose text is `text`. */
function scopesOf(tokens, text) {
  const t = tokens.find(([s]) => s.trim() === text);
  assert.ok(t, `no token "${text}" in ${JSON.stringify(tokens.map(([s]) => s))}`);
  return t[1].join(" ");
}

function expectScope(source, text, scope) {
  const scopes = scopesOf(tokenize(grammar, source), text);
  assert.ok(scopes.includes(scope), `"${text}" in ${JSON.stringify(source)}: ${scopes} lacks ${scope}`);
}

function expectNoScope(source, text, scope) {
  const scopes = scopesOf(tokenize(grammar, source), text);
  assert.ok(!scopes.includes(scope), `"${text}" in ${JSON.stringify(source)}: ${scopes} has ${scope}`);
}

let grammar;

const cases = [
  () => expectScope("/// docs here", "/// docs here", "comment.line.documentation"),
  () => expectScope("// note", "// note", "comment.line.double-slash"),
  () => expectNoScope("/* a /* b */ c */ politicalPower", "politicalPower", "comment"),
  () => expectScope("/* a /* b */ c */ x", "c", "comment.block"),
  () => expectScope('desc = "Hi ${name}!"', "name", "meta.interpolation"),
  () => expectScope('desc = "Hi ${name}!"', "!", "string.quoted.double"),
  () => expectScope('x = "a\\$b"', "\\$", "constant.character.escape"),
  () => expectScope('x = "a\\qb"', "\\q", "invalid.illegal"),
  () => expectScope("time = 70 days", "days", "keyword.other.unit.duration"),
  () => expectScope("stability += 12.5%", "12.5", "constant.numeric.percent"),
  () => expectScope("x = 1.5", "1.5", "constant.numeric.decimal"),
  () => expectScope("@layout(x: 3)", "layout", "entity.name.function.decorator"),
  () => expectScope("@if(debug) {", "if", "keyword.control.conditional.compile-time"),
  () => expectScope("effect giveFactories(s: State) {", "giveFactories", "entity.name.function"),
  () => expectScope("comptime fn cost(t: Int) -> Days {", "cost", "entity.name.function"),
  () => expectScope("class Branch(s: State) {", "Branch", "entity.name.type.class"),
  () => expectScope("for (s in ownedStates where (s.isCoastal)) {", "where", "keyword.control"),
  () => expectScope("static assert(true)", "assert", "keyword.other.assert"),
  () => expectScope("return this", "this", "variable.language.this"),
  () => expectScope("let x: Percent = 5%", "Percent", "support.type.builtin"),
  () => expectScope("paradox {\n  add_ideas = x # a } brace\n  b = 1\n}\nlet y = 1", "# a } brace", "comment.line.number-sign.paradox"),
  () => expectScope("paradox {\n  add_ideas = x # a } brace\n  b = 1\n}\nlet y = 1", "b", "meta.embedded.block.paradox"),
  () => expectNoScope("paradox {\n  s = \"{}}\"\n}\nlet y = 1", "let", "meta.embedded"),
  () => expectScope("paradox { has_dlc = \"${dlc}\" }", "dlc", "meta.interpolation"),
  () => expectNoScope("paradox { a = { b = c } }\nlet y = 1", "let", "meta.embedded"),
];

(async () => {
  grammar = await registry.loadGrammar("source.march");
  assert.ok(grammar, "grammar loads");
  let failed = 0;
  for (const c of cases) {
    try {
      c();
    } catch (e) {
      failed++;
      console.error(`FAIL ${e.message}`);
    }
  }
  console.log(`${cases.length - failed}/${cases.length} grammar cases passed`);
  process.exit(failed ? 1 : 0);
})();
