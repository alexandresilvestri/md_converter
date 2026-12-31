# MD Converter

Windows 11 desktop app that converts documents to Markdown, with output modeled
on Microsoft's [markitdown](https://github.com/microsoft/markitdown). Electron
front end; conversions run in a native Rust sidecar (`rust/bridge/`, one 9 MB
exe) — **no Python needed on the user's machine**.

Supported formats: PDF, DOCX, PPTX, XLSX, XLS, CSV, JSON, XML, HTML, TXT, ZIP
(a ZIP converts to a single Markdown file concatenating its convertible
contents). Audio, images, YouTube, Azure Document Intelligence, and plugins are
deliberately out of scope.

## Installing

Two artifacts are produced in `release/`:

- **`MD Converter Setup <version>.exe`** (NSIS installer) — recommended.
  Installs per-user, no administrator rights.
- **`MD Converter <version>.exe`** (portable) — single file, no
  installation. Trade-off: it re-extracts the whole app (~360 MB) to `%TEMP%`
  on **every launch**, so startup is slower and antivirus scans the extracted
  files each time (a full launch plus the 12 test fixtures took 7 s here).

Both are ~105 MB (they were ~165 MB with the old PyInstaller sidecar).

### Warnings you should expect (unsigned build)

- **SmartScreen**: the executables are not code-signed, so Windows shows
  "Windows protected your PC" — *More info → Run anyway*. Code signing (OV/EV
  certificate) is planned but out of scope for this iteration.
- **Antivirus false positives**: the sidecar `resources\bin\markitdown-bridge.exe`
  is unsigned. It is a plain native binary now (no longer a PyInstaller bundle,
  a classic AV-heuristics target), but if conversions suddenly fail instantly
  with an error naming that exe, your antivirus likely quarantined it — restore
  it or add an exclusion for the install folder.

### Native version

The native app replaces the Electron build once its manual checks are done.
`installer/build.ps1` (Windows, needs [Inno Setup 6](https://jrsoftware.org/isinfo.php))
writes both files to `dist/`:

- **`MD-Converter-Setup-<version>.exe`**: per-user installer, no administrator
  rights. Uninstall the Electron version first.
- **`MD-Converter-<version>.exe`**: the same app as a single file. Nothing is
  extracted at startup.

A `v<version>` tag that matches `rust/app/Cargo.toml` runs every check and creates
a draft GitHub release with both files.

[![Made with Slint](https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png)](https://slint.dev)

## Notes and limitations

- The interface is in Portuguese. Technical diagnostics coming from the
  converter itself stay in English.
- Individual conversions can be canceled while a batch runs (Cancel on the
  row); canceled rows can be re-converted later.
- Generic `.xml` files come out as an indented XML code block; RSS/Atom feeds
  are rendered as text.
- CSV files separated by `;` (the Excel default in pt-BR) are detected and keep
  their columns.
- Output files are always UTF-8. Name collisions are auto-suffixed
  (`report.md`, `report (1).md`) — nothing is ever overwritten.
- One file failing (corrupted, password-protected…) never stops the rest of
  the batch; the row shows a readable error instead.
- Per-conversion timeout: 5 minutes.

## Verifying on a clean machine

The packaged app only needs `resources\bin\markitdown-bridge.exe`, a
self-contained native binary. The quick check is the headless self-test against
the unpacked build (`release\win-unpacked\MD Converter.exe` with
`MDGUI_SELFTEST`, see Development): it must report the `packaged exe` bridge and
11/12. The honest test is still to install on a Windows 11 machine (or VM) that
never had a development toolchain and convert one file of each format.

## Development

Prerequisites: Node.js LTS, Rust 1.89+ (`rustup`) with the MSVC build tools
("Desktop development with C++"), and
Python 3.12 only to generate the test documents.

```
npm install
npm run build:bridge                                        # cargo build --release (~10 min clean, LTO)
python -m venv python\.venv
python\.venv\Scripts\python.exe -m pip install -r python\requirements-dev.txt
python\.venv\Scripts\python.exe fixtures\make_fixtures.py   # test documents
npm start                                                   # dev app
npm run dist                                                # cargo build + NSIS + portable
```

`src/bridge.js` picks the sidecar automatically: `resources\bin\` exe in the
packaged app, `rust/target/release/` exe in development, and — only if
there is no Cargo build — the legacy venv Python running `python/bridge.py`
(needs `python\requirements.txt`; to be removed).

Architecture, in one line per hop: renderer (sandboxed HTML/JS) →
`contextBridge` preload (named functions only) → `ipcRenderer.invoke` → main
process (validation, queue of 2, output reservation) → spawn
`markitdown-bridge.exe` per file (JSON over stdin/stdout, `windowsHide`) →
anytomd / pdf_oxide / zip.

Dev self-test hooks (inert unless set): `MDGUI_SHOT=<png>` screenshots the
window and quits; `MDGUI_UITEST=<dir>` feeds a folder (or several, `;`-separated) through the real UI;
`MDGUI_SELFTEST=<dir>` (+ optional `MDGUI_SELFTEST_OUT=<dir>`) runs the
conversion queue headlessly. Pass over `fixtures\out`: `selftest: 11/12
succeeded` and exit code 1 (`corrompido.pdf` fails on purpose).

```
$env:MDGUI_SELFTEST = "fixtures\out"; $env:MDGUI_SELFTEST_OUT = "$env:TEMP\selftest"
node_modules\electron\dist\electron.exe .
```

## Rust sidecar

`rust/bridge/` (package `markitdown-bridge`, a member of the Cargo workspace in
`rust/`) is a Rust rewrite of `python/bridge.py`: one native binary,
no Python, same JSON-over-stdin/stdout contract and error codes. It is built on
[anytomd](https://crates.io/crates/anytomd) (DOCX, PPTX, XLSX, XLS, HTML, CSV,
JSON, XML, TXT), [pdf_oxide](https://crates.io/crates/pdf_oxide) (PDF) and
[zip](https://crates.io/crates/zip) (ZIP archives), plus two small converters of
its own (`docx_lists.rs`, `feed.rs`). Since 2026-12-03 it is the sidecar the app
ships and uses.

All the logic is in the library (`src/lib.rs`: `run` handles one request,
`worker_main` is the stdin/stdout loop); `src/main.rs` only calls `worker_main`,
so the future native app can link the same code. Dependency versions are pinned
exactly (`=x.y.z`): bump them on purpose and rerun the fixture comparison. On
Windows the C runtime is linked statically (`.cargo/config.toml` at the repo
root), so no Visual C++ Redistributable is needed.

### Testing it

Prerequisites: Rust 1.89+ (`rustup`). On Windows, also the MSVC build tools
("Desktop development with C++").

1. Build the binary (release builds use LTO and take several minutes):

   ```
   cargo build --release --locked --manifest-path rust/Cargo.toml -p markitdown-bridge
   ```

   (`npm run build:bridge` runs the same.) Output:
   `rust/target/release/markitdown-bridge` (`.exe` on Windows).

2. Generate the test documents, if you have not yet (see Development):

   ```
   python\.venv\Scripts\python.exe fixtures\make_fixtures.py
   ```

3. Convert one file by piping a request into the binary. Forward slashes avoid
   JSON escaping of Windows paths.

   Linux/macOS:

   ```
   printf '{"input":"fixtures/out/documento em pdf.pdf","output":"/tmp/rust-out/documento.md"}' \
     | rust/target/release/markitdown-bridge
   ```

   Windows (PowerShell):

   ```
   '{"input":"fixtures/out/documento em pdf.pdf","output":"fixtures/saída-teste/documento.md"}' |
     rust\target\release\markitdown-bridge.exe
   ```

   Expected: `{"ok":true,"output":"...","bytes":...}` on stdout, and the
   Markdown file written. Failures print `{"ok":false,"error":"...","code":"..."}`
   with exit code 0, exactly like the Python bridge.

4. Compare with the Python bridge by sending the same request, with a different
   `output`, to `python\.venv\Scripts\python.exe python\bridge.py`, then diff
   the two `.md` files. Do this for every file in `fixtures/out/` and for a few
   real documents.

5. Check the error paths: `fixtures/out/corrompido.pdf` must give
   `CONVERSION_FAILED`, a request like `{not json` must give `INVALID_REQUEST`,
   and a nonexistent `input` must give `INPUT_NOT_FOUND`.

6. Run the unit tests (style-based DOCX lists, RSS/Atom feeds, and the JSON
   contract: error codes, 500-character truncation, output folder creation):
   `cargo test` in `rust/`.

7. Run the app's own conversion test (see Development): the self-test line
   `bridge = …` must show `cargo release build (dev)` and the result 11/12,
   the same as with the Python bridge.

### What the spike found (Linux, 2026-12-02)

- Same contract on every success and error case tested.
- 3–9 ms per file, against 1.5–3 s for the Python bridge (which reloads
  markitdown and onnxruntime on every spawn). Binary: 9.4 MB.
- PDF: better than markitdown on six real manuals, scored against `pdftotext`
  (96.6–100% word F1, against 18.7–99.8%; pdfminer glues words together on some
  PDFs). Occasionally splits a word ("compressi on").
- Windows-1252 CSV/TXT decoded correctly (markitdown produced mojibake).
- Regressions (both fixed on 2026-12-03, see below): DOCX bullet/numbered lists
  defined by style lose their markers; RSS/Atom feeds come out as fenced XML
  instead of rendered text.
- Behavior changes: JSON and XML are wrapped in code fences (XML is
  pretty-printed); PPTX slides become `## Slide N: Title`; table separators are
  `|---|`; list bullets are `-`; `320.0` becomes `320`; empty cells instead of
  `NaN`.

### Windows 11 results (2026-12-03)

- Builds with rustc 1.100.1 + VS 2022 Build Tools (MSVC). A clean
  `cargo build --release` takes ~10 min (LTO). Binary: **9.2 MB**, against
  **151 MB** for the current PyInstaller `resources/py/markitdown-bridge`
  folder.
- All 12 fixtures: same outcome as the Python bridge (11 converted,
  `corrompido.pdf` → `CONVERSION_FAILED`). Unicode file names
  (`relatório anual (versão 2).docx`, …) and paths work.
- **11–22 ms per file vs 2.2–2.5 s** for the venv Python bridge. A 20 MB HTML
  (Chromium's `LICENSES.chromium.html`): 0.2 s vs 4.2 s, near-identical output.
- Error contract: `INVALID_REQUEST` (bad JSON, missing fields),
  `INPUT_NOT_FOUND`, `CONVERSION_FAILED`, `WRITE_FAILED` all match, exit code 0.
- The Linux findings reproduce: Windows-1252 CSV/TXT decoded correctly (markitdown
  gives `Joăo`/`Săo`); same JSON/XML fences, `## Slide N: Title`, `|---|`,
  `-` bullets, `320.0` → `320`.
- The app's own self-test (`MDGUI_SELFTEST` over `fixtures/out`) passes with the
  Rust binary exactly as with the frozen Python one: 11/12, exit code 1.
- **Regressions fixed** in the bridge, without forking anytomd:
  - `src/docx_lists.rs`: list numbering defined by paragraph styles
    (`List Bullet`, `List Number`, custom styles, following `w:basedOn`) is
    copied into the paragraphs before anytomd reads the DOCX. Markers and
    numbering now match markitdown.
  - `src/feed.rs`: RSS 2.0 and Atom `.xml` files render like markitdown's
    RssConverter (`# title`, `## item`, `Published on:`, HTML bodies converted).
    Unlike markitdown, a channel without a description no longer shows the
    first item's description. Other XML is unchanged.
  - Remaining nit: a bulleted list followed directly by a numbered one has no
    blank line between them (still valid Markdown, two separate lists).
- New differences:
  - A file **without extension** (e.g. `LICENSE`) is `UNSUPPORTED_FORMAT` in
    Rust; markitdown sniffs the content and converts it as text. The app only
    sends allowed extensions, so this does not reach users today.
  - DOCX/ZIP tables: Rust uses the first row as the header; markitdown inserts
    an empty header row above it. Rust's output is arguably better.
- Not yet tested: real documents (PDFs with tables, scans, Word exports).

### Next steps to a full version

1. **Windows validation.** Done for the fixtures (see above); still run 3–5
   real documents (PDFs with tables, scans, Word exports).
2. ~~**Fix the regressions.**~~ Done (see Windows 11 results).
3. ~~**Decide on the behavior changes**~~ above: accepted.
4. ~~**Trim dependencies.**~~ Done: `rust/ureq-stub` replaces the HTTP client
   anytomd compiles for Gemini, so `rustls` and `ring` are gone too.
5. ~~**Automated comparison.**~~ Done: `rust/bridge/tests/regression.rs` compares
   every fixture with `tests/expected/`. After an intended output change, run
   `UPDATE_EXPECTED=1 cargo test -p markitdown-bridge --test regression` and
   review the diff.
6. ~~**Swap the sidecar.**~~ Done on 2026-12-03: `npm run build:bridge` runs
   Cargo, electron-builder ships the exe as `resources/bin/`, `src/bridge.js`
   uses it (Cargo output in dev), and the `Dockerfile` builds it in a Rust stage.
   Verified on Windows 11: self-test 11/12 in dev, in `win-unpacked` and with
   the portable exe. The Docker image has not been rebuilt yet.
7. **Remove Python.** Delete `python/bridge.py`, `python/requirements.txt` and
   the venv fallback in `src/bridge.js` (keep `fixtures/make_fixtures.py` and
   `python/requirements-dev.txt`, or port the fixtures), once the comparison
   script from step 5 no longer needs the Python bridge.

## Native app (Slint) — Phase 0 spike

Plan: replace Electron with a native Rust UI built on [Slint](https://slint.dev),
Windows 11 only, one `md-converter.exe`, the converter running as a worker of that
same exe. The spike lives in `rust/spike/` (throwaway, standalone crate) and
answers the go/no-go questions. Results on Windows 11, Slint 1.19.1, rustc 1.100.1
(2026-12-03):

- **Drop from Explorer: works without patches.** Slint 1.19 still does not map
  OS file drops to `DropArea`, but winit registers every window as an OLE drop
  target by default on Windows and Slint does not turn it off, so
  `slint::winit_030::WinitWindowAccessor::on_winit_window_event` receives
  `HoveredFile` (one per file), `DroppedFile` (one per file) and
  `HoveredFileCancelled`. No cursor position is reported, so the whole window is
  the drop target and the drop zone only mirrors the hover state (the Electron
  app accepted drops on the drop zone only). Needs feature `unstable-winit-030`
  (pin Slint with `=`). Verified with synthesized events through
  `dispatch_winit_window_event` (`SPIKE_DROP`) and by hand: a PDF dragged from
  Explorer, from a Google Drive virtual drive (`G:\`), arrived as `DroppedFile`
  with its full path. Dropping several files at once by hand is not tested yet.
- **Renderer: FemtoVG by default, software as the GPU-less fallback** (keep Slint's
  default features; do not enable `renderer-skia`). Slint's
  winit backend already falls back automatically (Skia → FemtoVG → software) when
  a renderer cannot start, so no `BackendSelector` code is needed. Forcing the
  software renderer (`SLINT_BACKEND=winit-software`, or `SPIKE_RENDERER=software`)
  gives practically the same picture, outer shadows included; it does not draw
  `inner-shadow-*`, so the pressed button is flat there. FemtoVG does draw the
  inner shadow (the 1.17 notes call it Skia-only).
- **Fonts:** Slint does not read woff2. The app's woff2 subsets convert to TTF with
  fontTools, but the Space Grotesk subset is named `Space Grotesk Light` (its
  default instance) and must be renamed to `Space Grotesk` in the `name` table, or
  Slint silently falls back to Segoe UI. The variable `wght` axis works
  (`font-weight: 600/700`). Accented pt-BR text renders correctly.
- **Visual pieces:** SVG icons (`colorize` replaces `currentColor`), light/dark
  tokens in a `global`, tooltips (built-in `Tooltip`, text is `styled-text`: use
  `@markdown("\{value}")`), outer "neumorphic" shadows, and the dashed drop-zone
  border (no `border-style: dashed` in Slint; drawn as a row of 6 px dashes per
  edge with `for`) all work. `Window::take_snapshot()` gives the `MDGUI_SHOT` PNG.
- **Worker as the same exe:** `md-converter.exe --convert-worker` spawned with
  `CREATE_NO_WINDOW` and pipes works from a `windows_subsystem = "windows"` exe;
  4 workers spawned and answered in 80–90 ms in total (~20 ms each). A Job Object
  with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` kills a running worker when the app
  crashes (`abort()`); without it the worker survives — checked both ways.
- **Size and build time:** FemtoVG + software, release with LTO, 1 codegen unit and
  strip: **13.5 MB** (2 min 41 s clean build; 15.1 MB and ~1 min 20 s without
  LTO). Adding Skia: 25.9 MB without LTO, 1 min 48 s, and worse output — the
  variable font's 600 weight renders as regular. Skia is not worth it. Expected
  final exe with the converter linked in: roughly 20–25 MB.

Spike switches (see `rust/spike/src/main.rs`): `SPIKE_SHOT=<png>`, `SPIKE_DARK=1`,
`SPIKE_PRESSED=1`, `SPIKE_DROP=<path>[;<path>]`, `SPIKE_RENDERER=femtovg|skia|software`,
`SPIKE_WORKERS=1`, `SPIKE_JOBTEST=1|nojob`.

Verdict: **go** for Slint.

**Phase 1 (done, 2026-12-03):** `rust/` is now a Cargo workspace (target in
`rust/target/`), and the bridge is a library plus a thin binary, with exact
dependency versions, a statically linked C runtime and contract tests (12 tests).
Checked against the previous build: all 12 fixtures give the same response and
byte-identical Markdown, and the app's self-test is still 11/12 with exit code 1.
The previous exe imported `VCRUNTIME140.dll`; the new one imports only system
DLLs. The Docker image was not rebuilt.

**Phase 2 (done, 2026-12-03):** `rust/app` (package and exe `md-converter`) holds
the app's core, without a window yet. One exe with three roles:
`md-converter.exe --convert-worker` is the converter (it calls
`markitdown_bridge::worker_main`), `MDGUI_SELFTEST` runs the headless self-test,
and the window comes in Phase 3. Ports of the Electron logic, each with unit tests:

| Electron | Rust |
|---|---|
| `planJobs` (`src/queue.js`) | `jobs.rs`: validation, output reserved for the whole batch, case-insensitive ` (n).md` suffixes |
| `convertFile` (`src/bridge.js`) | `worker.rs`: spawns this exe as a worker (`CREATE_NO_WINDOW`), 5-minute timeout, cancel, stderr tail; every worker joins a Job Object that kills it if the app dies |
| `runQueue`, `requestCancel`, `resetCancels` | `queue.rs`: 2 at a time; checking a cancel and registering a running job happen under one lock |
| `renderer.js` rules | `state.rs`: rows, dedup, what "Converter tudo" takes, which buttons are enabled, the "Abrir pasta de saída" tooltip |
| `theme.js` | `prefs.rs`: same `%APPDATA%\MD Converter\preferences.json`, so the Electron choice carries over |
| `i18n.js` + renderer `L` | `strings.rs` |

`cargo test` in `rust/`: 12 bridge tests, 25 app unit tests, and 2 end-to-end
tests that run the built exe (worker mode, self-test). Release exe: 9.6 MB.
Gate on the 12 fixtures: `selftest: 11/12 succeeded`, exit 1, and the same
results as the Electron self-test (ok, code, bytes, output name, error for each
input) with byte-identical Markdown.

Run it from PowerShell with `Start-Process` (the exe uses the `windows`
subsystem, so PowerShell would not wait for it otherwise):

```
$env:MDGUI_SELFTEST = "fixtures\out"; $env:MDGUI_SELFTEST_OUT = "$env:TEMP\selftest"
Start-Process rust\target\release\md-converter.exe -Wait -NoNewWindow
```

`MDGUI_TIMEOUT_MS` lowers the per-file timeout for a run.

**Phase 3 (done, 2026-12-03):** `md-converter.exe` opens the Slint window when no
dev hook is set. Electron stays the shipped app until Phase 6.

| Electron | Rust / Slint |
|---|---|
| `src/styles.css` tokens | `rust/app/ui/theme.slint` (`Theme` global, light and dark) |
| `.btn`, `.chip`, `.progress`, `.banner`, `.drop`, `.list li` | `rust/app/ui/components.slint` |
| `src/index.html` | `rust/app/ui/app.slint` (`AppWindow`) |
| `renderer.js` handlers + `main.js` IPC | `src/ui.rs`: one controller; clicks change `AppState`, `render()` copies it to the window; progress comes back from the worker threads with `invoke_from_event_loop` |
| `dialog`, `shell` | `src/platform.rs`: `rfd` (native IFileDialog, opens in Documents, then the last folder used), `ShellExecuteW`, `SHOpenFolderAndSelectItems` |

Behaviour kept: the theme toggle shows the theme a click produces, follows Windows
until the first click and saves to the same `preferences.json`; "Abrir pasta de
saída" only works with exactly one folder and explains why in its tooltip; a
converted row's output name shows the file in Explorer; Cancel per row during a
batch, Remove outside it; Windows "Animation effects" off stops the pulses (the
`prefers-reduced-motion` rule). Differences: a file can be dropped anywhere on the
window (see the spike notes); Electron's two IPC guards ("batch already running",
"no files") have no counterpart, the controller just ignores those clicks; CSS
`line-height` is approximated with fixed line boxes. The window is 884×600 (client
area), which is Electron's 900×640 outer size.

Window dev hooks, same output lines as Electron where they exist:

| Variable | Effect |
|---|---|
| `MDGUI_SHOT=<png>` | screenshot after 1.5 s, then quit |
| `MDGUI_UITEST=<dir>[;<dir>]` | add every file, click "Converter tudo", wait, print `uitest: page text = …` (JSON of the rows, not Electron's `innerText`) and `uitest: open-outdir = …`, screenshot if `MDGUI_SHOT` is set, quit. Writes the `.md` files next to the inputs: point it at a copy |
| `MDGUI_UITEST_CANCEL=1` | with `MDGUI_UITEST`: cancel the last cancelable row 400 ms in |
| `MDGUI_UITEST_DROP=1` | with `MDGUI_UITEST`: add the files through drop events, as Explorer does |
| `MDGUI_DEMO=1` | show one row per status, as if a batch were running; nothing is converted |
| `MDGUI_THEME=light\|dark` | start in that theme without saving it |
| `MDGUI_RENDERER=femtovg\|software` | force a renderer |

Visual check against Electron: screenshots of both apps in light and dark, with an
empty list and with the 12 fixtures converted, match in layout, colours, fonts and
spacing. Both report the same rows (11 converted, `corrompido.pdf` with
"Invalid cross-reference table") and the same "Abrir pasta de saída" state.
Release exe: 24 MB.

**Phase 4 (tests):** `src/ui/tests.rs` clicks the real window's buttons without a
screen; `tests/exe.rs` runs the built exe with its window, including dropped files.
The click tests need debug info in the Slint code:

```
$env:SLINT_EMIT_DEBUG_INFO = "1"; cargo test --workspace --manifest-path rust/Cargo.toml
```

CI (`.github/workflows/ci.yml`) also runs the release exe on clean Windows Server
2022, Windows Server 2025 and Windows 11 (Arm, x64 emulation) machines with
`tests/windows/check-exe.ps1`: output compared with the reference, window opened,
screenshots uploaded. Still checked by hand: real dialogs, Explorer drag and
reveal, focus rings and 150%/200% scaling.
