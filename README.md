# MD Converter

Windows 11 desktop app that converts documents to Markdown using Microsoft's
[markitdown](https://github.com/microsoft/markitdown). Electron front end; the
Python side ships as a self-contained PyInstaller sidecar — **no Python needed
on the user's machine**.

Supported formats: PDF, DOCX, PPTX, XLSX, XLS, CSV, JSON, XML, HTML, TXT, ZIP
(a ZIP converts to a single Markdown file concatenating its convertible
contents). Audio, images, YouTube, Azure Document Intelligence, and plugins are
deliberately out of scope.

## Installing

Two artifacts are produced in `release/`:

- **`MD Converter Setup <version>.exe`** (NSIS installer) — recommended.
  Installs per-user, no administrator rights.
- **`MD Converter <version>.exe`** (portable) — single file, no
  installation. Trade-off: it re-extracts the whole app (~350 MB) to `%TEMP%`
  on **every launch**, so expect a long startup (tens of seconds) plus
  antivirus scanning of the extracted files each time.

### Warnings you should expect (unsigned build)

- **SmartScreen**: the executables are not code-signed, so Windows shows
  "Windows protected your PC" — *More info → Run anyway*. Code signing (OV/EV
  certificate) is planned but out of scope for this iteration.
- **Antivirus false positives**: the sidecar `markitdown-bridge.exe` is a
  PyInstaller binary, a classic AV-heuristics target. If conversions suddenly
  fail instantly with an error naming that exe, your antivirus likely
  quarantined it — restore it or add an exclusion for the install folder.

## Notes and limitations

- The interface is in Portuguese. Technical diagnostics coming from the
  converter itself stay in English.
- Individual conversions can be canceled while a batch runs (Cancel on the
  row); canceled rows can be re-converted later.
- Generic `.xml` files pass through as plain text (markitdown has no
  structural XML converter; RSS/Atom feeds are the exception).
- Output files are always UTF-8. Name collisions are auto-suffixed
  (`report.md`, `report (1).md`) — nothing is ever overwritten.
- One file failing (corrupted, password-protected…) never stops the rest of
  the batch; the row shows a readable error instead.
- Per-conversion timeout: 120 s.

## Verifying on a clean machine

The development machine masks packaging failures because Python is installed.
The build was tested with Python stripped from `PATH`, but the honest test is:
install on a Windows 11 machine (or VM) that never had Python, and convert one
file of each format. A single successful conversion already proves the bundled
converter registry and magika model made it into the package.

## Development

Prerequisites: Node.js LTS, Python 3.12.

```
npm install
python -m venv python\.venv
python\.venv\Scripts\python.exe -m pip install -r python\requirements.txt -r python\requirements-dev.txt
python\.venv\Scripts\python.exe fixtures\make_fixtures.py   # test documents
npm start                                                   # dev app (uses the venv bridge)
npm run dist                                                # sidecar freeze + NSIS + portable
```

`src/bridge.js` picks the sidecar automatically: packaged exe in production,
`resources/py/` exe if you have run `npm run build:py`, otherwise the venv
Python running `python/bridge.py`.

Architecture, in one line per hop: renderer (sandboxed HTML/JS) →
`contextBridge` preload (named functions only) → `ipcRenderer.invoke` → main
process (validation, queue of 2, output reservation) → spawn
`markitdown-bridge.exe` per file (JSON over stdin/stdout, `windowsHide`) →
markitdown.

Dev self-test hooks (inert unless set): `MDGUI_SHOT=<png>` screenshots the
window and quits; `MDGUI_UITEST=<dir>` feeds a folder through the real UI;
`MDGUI_SELFTEST=<dir>` (+ optional `MDGUI_SELFTEST_OUT=<dir>`) runs the
conversion queue headlessly.

## Rust sidecar (experimental, branch `spike/rust-bridge`)

`rust/bridge/` is a Rust rewrite of `python/bridge.py`: one native binary,
no Python, same JSON-over-stdin/stdout contract and error codes. It is built on
[anytomd](https://crates.io/crates/anytomd) (DOCX, PPTX, XLSX, XLS, HTML, CSV,
JSON, XML, TXT), [pdf_oxide](https://crates.io/crates/pdf_oxide) (PDF) and
[zip](https://crates.io/crates/zip) (ZIP archives). The app does **not** use it
yet: `src/bridge.js` still launches the Python sidecar.

### Testing it

Prerequisites: Rust 1.89+ (`rustup`). On Windows, also the MSVC build tools
("Desktop development with C++"), because the `ring` dependency compiles C code.

1. Build the binary (release builds use LTO and take several minutes):

   ```
   cd rust/bridge
   cargo build --release
   ```

   Output: `rust/bridge/target/release/markitdown-bridge` (`.exe` on Windows).

2. Generate the test documents, if you have not yet (see Development):

   ```
   python\.venv\Scripts\python.exe fixtures\make_fixtures.py
   ```

3. Convert one file by piping a request into the binary. Forward slashes avoid
   JSON escaping of Windows paths.

   Linux/macOS:

   ```
   printf '{"input":"fixtures/out/documento em pdf.pdf","output":"/tmp/rust-out/documento.md"}' \
     | rust/bridge/target/release/markitdown-bridge
   ```

   Windows (PowerShell):

   ```
   '{"input":"fixtures/out/documento em pdf.pdf","output":"fixtures/saída-teste/documento.md"}' |
     rust\bridge\target\release\markitdown-bridge.exe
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

6. Run the unit tests (style-based DOCX lists, RSS/Atom feeds): `cargo test`
   in `rust/bridge`.

7. Run the app's own conversion test with the Rust binary. Copy
   `markitdown-bridge.exe` to `resources/py/markitdown-bridge/` (the path
   `src/bridge.js` already tries before the venv), then run the headless self-test:

   ```
   $env:MDGUI_SELFTEST = "fixtures\out"; $env:MDGUI_SELFTEST_OUT = "$env:TEMP\selftest"
   node_modules\electron\dist\electron.exe .
   ```

   Pass: `selftest: 11/12 succeeded` and exit code 1 (`corrompido.pdf` fails
   on purpose), the same as with the Python bridge. Delete `resources/py`
   afterwards, or `npm start` keeps using the Rust binary.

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
- Gap in both bridges: semicolon-delimited CSV (the Excel default for pt-BR)
  becomes a single column.
- Not yet tested: real documents (PDFs with tables, scans, Word exports).

### Next steps to a full version

1. **Windows validation.** Done for the fixtures (see above); still run 3–5
   real documents (PDFs with tables, scans, Word exports).
2. ~~**Fix the regressions.**~~ Done (see Windows 11 results).
3. **Decide on the behavior changes** above: accept them or normalize the
   output in the bridge (e.g. pass plain XML through unchanged, as the
   Notes section promises).
4. **Trim dependencies.** anytomd always compiles an HTTP client for Gemini
   (`ureq`, `rustls`, `ring`) that the bridge never uses. Ask upstream to put it
   behind a feature flag or vendor a fork; pin exact crate versions.
5. **Automated comparison.** Commit a script that runs both bridges on
   `fixtures/out/` and fails on regressions, plus `cargo test` cases for the
   contract (codes, truncation at 500 chars, panic safety).
6. **Swap the sidecar.** Point `locateBridge()` in `src/bridge.js` at
   `markitdown-bridge.exe` built by Cargo, replace `python/build.ps1` and the
   `build:py` script with `cargo build --release`, update `extraResources` in
   `electron-builder.yml`, and the `Dockerfile`.
7. **Remove Python.** Delete `python/` (keep `fixtures/make_fixtures.py` and
   its dev requirements, or port the fixtures), and update this README: the
   PyInstaller antivirus warning and the portable-build startup notes no longer
   apply.
