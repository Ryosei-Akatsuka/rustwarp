# Production E2E

Real-browser checks against the deployed site (`https://rustwarp.1zworks.com/` by default),
run by [`.github/workflows/e2e-prod.yml`](../../.github/workflows/e2e-prod.yml) on GitHub
Actions runners.

It covers:

1. **Routes** — `/`, `/editor`, `/fullscreen`, `/embed`, `/#104`, `/addons`, `/addons.html`.
2. **URL parameters** — `size`, `fps`, `turbo`, `interpolate`, `stuck`, `clones`,
   `limitless`, `username`, `autoplay`, `addons`, `project_url`.
3. **Addons** — enable an addon through the `tw:addons` store, reload the editor, verify the
   documented visible effect (stage border radius), then disable it again.
4. **Load/save** — `File > Load` through the file picker, drag-and-drop, `Ctrl+S`
   download (validated as a zip whose `project.json` matches the VM), and `File > New`.
5. **No uncaught errors** — page errors, unhandled rejections, panics and the crash overlay.

Each check records measured values (`prod-e2e.json`) and the workflow publishes a markdown
summary. The job fails when any check fails.

## Running

Per repository policy, do not run Playwright on a development machine; push the branch and
use the workflow:

```sh
gh workflow run e2e-prod.yml --ref <branch>
gh run view --log
```

`workflow_dispatch` (and the schedule / deploy triggers) only exist once the workflow file is
on the default branch; before that, use a temporary `push` trigger or wait for the PR to land.

The script needs `playwright` from `tools/e2e/node_modules` (installed by the workflow).

Environment variables:

| Variable | Default | Meaning |
| --- | --- | --- |
| `E2E_BASE_URL` | `https://rustwarp.1zworks.com/` | Site under test |
| `E2E_TIMEOUT_MS` | `120000` | Per-navigation / wait timeout |
| `E2E_GPU_ARGS` | SwiftShader flags from the workflow | Chromium GPU flags |
| `E2E_HEADED` | unset (headless) | Set to `1` for a headed run |
| `CHROMIUM_PATH` | Playwright's Chromium | Override the browser binary |

## Notes on canvas pages

The editor and Addon Settings page are drawn by egui in a single `<canvas>`, so menu items and
addon toggles are not DOM elements. The tests therefore use the menu-bar keyboard shortcuts,
the same runtime commands the menu items send, and the same `tw:addons` localStorage store the
settings page writes. The method notes in the generated summary spell out which path each
check used, and the measured values make a regression visible even when a canvas interaction
cannot be automated.
