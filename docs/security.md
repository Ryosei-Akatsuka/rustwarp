# Security

RustWarp loads Scratch projects from the public Scratch site, from URLs, and from the user's own
disk. A project file is untrusted input: it is JSON and a ZIP archive the author controls, and
nothing stops it from declaring a million blocks, ten thousand nested C-blocks, a hundred
megabyte costume, or a ZIP entry that expands past four gigabytes.

The rule is simple:

> **Loading a malicious or huge project must never freeze RustWarp.**
> It opens normally, or it shows TurboWarp's load-error UI — within a bounded time.

This section documents how that requirement is tested. The limits themselves live in the loader
(`web/fast-sb3.js`, `web/host.js`, `crates/rw-host-core/src/sb3.rs`, `crates/rw-native-runtime`);
this page describes the gate that proves they exist and keeps existing.

## Malicious projects

### What the suite covers

`tools/e2e/malicious/gen.mjs` **generates** every fixture at CI time — nothing huge is committed.
The generator is deterministic (fixed DOS timestamps, seeded filler), so two runs produce
byte-identical archives and a measurement can be compared with a later one.

| Fixture | Shape | Why it is in the suite |
| --- | --- | --- |
| `huge-blocks-one-script` | 1 000 000 blocks in one `next` chain | JSON parse, VM block graph, one enormous workspace stack |
| `huge-blocks-many-scripts` | 1 000 000 blocks over 500 top-level scripts | the toolbox / many-hats path instead of one stack |
| `deep-c-blocks` | 10 000 nested `control_if` C-blocks via `SUBSTACK` | recursive block layout and a 10 000-deep stack visitor |
| `deep-reporters` | 10 000 nested `operator_add` reporters | recursive reporter rendering and evaluation |
| `deep-json` | a list value nested 10 000 JSON arrays | the JSON parser itself, before any Scratch code sees it |
| `zip-bomb` | three 1 GiB zero entries (≈3 GiB expanded) in a ~3 MB `.sb3` | ZIP decompression amplification |
| `zip-ratio-entry` | one 512 MiB zero entry (≈1000:1 ratio) | the per-entry ratio guard |
| `huge-list` | one 10 000 000-item list | list UI and monitor layout at 10M rows |
| `huge-svg` | 1 000 000 × 1 000 000 px SVG with 1 000 000 `<path>` nodes | SVG rasterization and DOM size |
| `many-targets` | 10 000 sprites | sprite pane, per-target workspace bookkeeping |
| `many-costumes` | 50 000 costumes on one sprite | asset list, thumbnail queue, skin cache |
| `oversized-asset` | a 200 MB costume asset inside the `.sb3` | whole-archive buffering and asset decoding |
| `real-700594743` | Scratch project [`#700594743`](https://scratch.mit.edu/projects/700594743) (the real ~1.4k-block community project) | end-to-end control fetched live through the Scratch API |

The real project is fetched at generation time through `api.scratch.mit.edu` (falling back to the
TurboWarp trampoline for the token) and then `projects.scratch.mit.edu`; if the network or the API
fails, the fixture records a `skipped` entry in `manifest.json` and the run continues — a Scratch
outage must not gate a RustWarp change.

Every generated `project.json` is a valid Scratch 3 file: the fixtures are accepted by the pinned
`scratch-parser` validator (`web/fast-sb3.js`'s gate) and therefore reach `vm.deserializeProject`.
The suite tests the *editor staying responsive*, not the schema rejecting input.

### How it runs

[`.github/workflows/malicious-projects.yml`](../.github/workflows/malicious-projects.yml) has three
jobs:

1. **Generate fixtures** (`ubuntu-latest`) — runs `gen.mjs` once and uploads
   `tools/e2e/malicious/out/fixtures` (including the fetched real project) as `malicious-fixtures`.
2. **Web** (`ubuntu-latest`) — builds `web/dist`, then `tools/e2e/malicious/web.mjs` loads every
   fixture in a fresh browser context per case:
   * **`file`** — the real `File > Load` path: `loadProjectFile` raises the hidden `#project-file`
     chooser and Playwright sets the generated `.sb3` on it, so `web/host.js` reads it with
     `arrayBuffer()` and calls `loadProject`, exactly as a user picking a file does;
   * **`url`** — `?project_url=<fixture>` on the harness server, exercising `loadProjectUrl`
     (fetch → arrayBuffer → VM) without exposing fixtures publicly;
   * **`id`** — only for the real project, the production `/#700594743` route.

   For each load it records: time to a terminal state, the longest main-thread task
   (`PerformanceObserver({type: 'longtask'})`), the longest frame gap (a `requestAnimationFrame`
   recorder sampled from Node), stalls where the page could not answer a probe within 1.5 s, and
   peak JS heap (CDP `Runtime.getHeapUsage`, sampled from Node so a frozen main thread cannot hide
   the growth).
3. **Native** (`macos-latest`, because the desktop binary only compiles there) — builds
   `rustwarp` and runs `rustwarp --smoke-sb3 <fixture>` for every fixture: the same headless load
   `DesktopRuntimeState` performs (`rw-host-core` ZIP reader → embedded V8 `scratch-vm` →
   `rw-stage-render`). It records the outcome (`loaded` / `load-error` / `timeout` / `crash`), the
   wall time, and peak RSS sampled from `/proc/<pid>/status` (Linux) or `ps -o rss=` (macOS).

Both jobs append their markdown table to the job summary and upload JSON + markdown artifacts.

Terminal states, identical across both runners:

| State | Web | Native |
| --- | --- | --- |
| `loaded` | `PROJECT_LOADED` and targets in the VM | exit 0 |
| `load-error` | `projectLoadError` → TurboWarp error UI / sb3fix dialog | exit 1 |
| `load-aborted` | load ended with no targets (a precheck declined it) | — |
| `crash-screen` | `.rw-crash-wrapper` visible | — |
| `crash` | page error / panic / target crash | killed by a signal |
| `timeout` | no terminal state within the budget | still running at the budget |

### Assertions today, and the stricter targets

The workflow enforces the loose gate:

* the page never crashes (no `pageerror` panic, no crash overlay, no target crash) — this is the
  one assertion that fails the job today, because a tab crash can never be a legitimate outcome;
* the native process is never killed by a signal;
* every fixture reaches a **terminal state within 120 s** (`MALICIOUS_TERMINAL_MS`). This one is
  measured and shown in the table for every run, but stays advisory until the loader limits land:
  a freeze is a known bug at this point, not a regression. Set `MALICIOUS_ENFORCE_TERMINAL=1`
  (which the workflow does once the fixes are in) to make it a hard assertion.

The stricter goals live in [`tools/e2e/malicious/targets.json`](../tools/e2e/malicious/targets.json)
as `{enforce: false}` per fixture:

* `terminalStateMs: 10000` — a hostile project is rejected or opened within ten seconds;
* `longestFrameGapMs: 200` — the UI never blocks for more than a fifth of a second while loading;
* `maxExpandedBytes` / `maxAssetBytes` (documentation, not yet asserted) — the intended limits.

With `enforce: false` the measured value is printed as an advisory `WARN` row, so a run records the
current behaviour without failing. When the loader limits land, the implementing agent flips
`enforce` to `true` for the fixtures it covers; the gate then fails a regression in that limit
instead of only reporting it. That is deliberately per fixture: the limits arrive in parallel, and
a fixture without its limit yet should not block the ones that have theirs.

### Measuring the current behaviour

The first run of the suite on `test/p0-malicious-projects-e2e` records the pre-limit behaviour of
every fixture. Rows that end `loaded` show the loader coped; rows that end `load-error` show it was
refused; `timeout`/`crash` rows are the bugs the implementing agents fix. The measured table is in
the workflow run's job summary and in `tools/e2e/malicious/out/malicious-web.md` /
`malicious-native.md` artifacts.

### Running it

Per repository policy, do not run Playwright or heavy builds on a development machine. Push the
branch and use the workflow:

```sh
gh workflow run malicious-projects.yml --ref <branch>
gh run view --log
```

The fixture generator alone is cheap and can be run locally when changing it:

```sh
node tools/e2e/malicious/gen.mjs --out /tmp/malicious-fixtures --no-real
```

`--only <id,id>` builds a subset; `--list` prints the fixture ids.

### Adding a fixture

1. Add a `build(dir)` entry to the `fixtures` array in `gen.mjs`; return `writeFixture(dir, id,
   {projectJson, assets})` so the archive lands at `out/fixtures/<id>/<id>.sb3`.
2. Add the id to `targets.json` with `enforce: false` and the goal the fix should meet.
3. If the fixture is small enough for the URL path (below `MALICIOUS_URL_MAX_BYTES`, 64 MiB by
   default) it gets both loads automatically; larger archives run the file path only.
4. Keep it deterministic: no `Date.now()`, no `Math.random()`, fixed asset ids.

### Limits are enforced by the loader, not by this suite

This suite is a regression gate, not the implementation. The actual caps belong in:

* `web/fast-sb3.js` / `web/host.js` — archive entry count, per-entry and total expanded bytes,
  compression ratio, `project.json` byte size, block count, nesting depth, target/costume counts;
* `crates/rw-host-core/src/sb3.rs` — the same checks before the native loader allocates;
* `crates/rw-native-runtime` — the V8-side load, so the native path fails the same way as the web
  path.

When a cap rejects a project it must emit a load error (the `InvalidProject` dialog or
`projectLoadError`), never a panic and never a frozen tab.
