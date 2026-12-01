# MARCH example corpus

Normative examples for contract 1 (`docs/contracts/01-language-reference.md`).

- `valid/` — must compile without errors (warnings allowed) with the HOI4 game
  pack (`event`, `focusTree`, `spirit`, `decisionCategory`, `character`, …).
- `invalid/` — each file's first line is `// expect: E#### reason`; compiling it
  must produce that error code (other errors may follow).
- `valid/crlf_bom.march` is stored with CRLF line endings and a UTF-8 BOM on
  purpose; do not normalise it (see `.gitattributes`).

Tracks A (parser) and B (type checker) use these as tests.
