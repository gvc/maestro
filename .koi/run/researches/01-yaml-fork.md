# Research — yaml-fork

**Reference: cited findings.** Claims only; no "so we should…".

**Question:** Which maintained fork of `serde_yaml`, `serde_yaml_ng` or `serde_norway`, fits the
store: release state, YAML backend, advisories, and how each reads and writes the scalars the task
files and `config.yml` use? Checked 2026-12-14.

## Findings

- **Release state.** `serde_yaml_ng`: newest release 0.10.0 (2024-05-26); the repository has
  commits until 2025-09-14 that are not released. `serde_norway`: newest release 0.9.42
  (2024-12-21); last repository push 2025-08-04. Neither repository is archived.
- **YAML backend.** `serde_yaml_ng` 0.10.0 depends on `unsafe-libyaml ^0.2.11`. `serde_norway`
  0.9.42 depends on `unsafe-libyaml-norway ^0.2.13`; that crate's newest release is 0.2.15
  (2024-12-21).
- **Advisories.** RustSec lists `unsafe-libyaml` as unmaintained (RUSTSEC-2024-0449,
  informational: repository archived 2024-03-25, last release 0.2.11) and an unaligned-write
  issue fixed in 0.2.10 (RUSTSEC-2023-0075). RustSec has no folder for `serde_yaml_ng`,
  `serde_norway` or `unsafe-libyaml-norway`. `serde_yml` has RUSTSEC-2025-0068.
- **API.** Both are forks of `serde_yaml` 0.9 with its `from_str` / `to_string` API. Neither
  exposes source positions (node columns) through serde.
- **Reading front matter (`serde_norway` 0.9.42, probed).** Into `Option<String>` fields with
  `#[serde(default)]`: an empty document, a newline or a comment only gives every field `None`;
  `~`, `null` and an empty value give `None`; plain `123`, `true`, `1.0`, `0x1F`,
  `2026-12-01T09:30:00-03:00` and `!!int 5` give their text as written; unknown keys are ignored;
  aliases resolve; a duplicate key, a sequence or a mapping value, a scalar or a sequence
  document, and `title: [x` are errors. go-yaml v3 gives the same values for these inputs when it
  decodes into Go `string` fields (null gives `""`).
- **Writing a string.** The fork serializer quotes a string that would read as a bool, number or
  null with single quotes (`'123'`); go-yaml v3.0.6 `stringv` uses double quotes (`"123"`) and
  also double-quotes YAML 1.1 bools (`yes`, `on`), base-60 floats (`1:20`) and timestamps
  (`2026-12-01`), which the fork's resolver does not treat as special.
- **Error text.** Fork messages read `title: invalid type: sequence, expected a string at line 1
  column 8`; go-yaml messages read `yaml: line 1: …`.

## Sources

- `https://crates.io/api/v1/crates/serde_yaml_ng`, `…/serde_norway`, `…/unsafe-libyaml`,
  `…/unsafe-libyaml-norway` — versions, release dates, repositories.
- `https://crates.io/api/v1/crates/serde_yaml_ng/0.10.0/dependencies`,
  `…/serde_norway/0.9.42/dependencies` — the YAML backend of each.
- `https://api.github.com/repos/acatton/serde-yaml-ng` and `…/cafkafk/serde-norway` (commits,
  `archived`, `pushed_at`) — repository activity.
- `https://github.com/rustsec/advisory-db/tree/main/crates/unsafe-libyaml` — RUSTSEC-2024-0449,
  RUSTSEC-2023-0075; `crates/serde_yml` — RUSTSEC-2025-0068.
- A scratch crate on `serde_norway` 0.9.42 deserializing 21 front-matter inputs — the reading
  behavior above.
- `~/go/pkg/mod/go.yaml.in/yaml/v3@v3.0.6/encode.go` (`stringv`, `isBase60Float`,
  `isOldBool`), `resolve.go` (`resolve`, `parseTimestamp`) — Go's quoting rules.

## Open gaps

_None for reading task front matter. `config.yml` indentation (`configIndent`, P3) needs node
columns that neither fork exposes._
