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
("Desktop development with C++"; the `ring` dependency compiles C code), and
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
packaged app, `rust/bridge/target/release/` exe in development, and — only if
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

`rust/bridge/` is a Rust rewrite of `python/bridge.py`: one native binary,
no Python, same JSON-over-stdin/stdout contract and error codes. It is built on
[anytomd](https://crates.io/crates/anytomd) (DOCX, PPTX, XLSX, XLS, HTML, CSV,
JSON, XML, TXT), [pdf_oxide](https://crates.io/crates/pdf_oxide) (PDF) and
[zip](https://crates.io/crates/zip) (ZIP archives), plus two small converters of
its own (`docx_lists.rs`, `feed.rs`). Since 2026-12-03 it is the sidecar the app
ships and uses.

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
6. ~~**Swap the sidecar.**~~ Done on 2026-12-03: `npm run build:bridge` runs
   Cargo, electron-builder ships the exe as `resources/bin/`, `src/bridge.js`
   uses it (Cargo output in dev), and the `Dockerfile` builds it in a Rust stage.
   Verified on Windows 11: self-test 11/12 in dev, in `win-unpacked` and with
   the portable exe. The Docker image has not been rebuilt yet.
7. **Remove Python.** Delete `python/bridge.py`, `python/requirements.txt` and
   the venv fallback in `src/bridge.js` (keep `fixtures/make_fixtures.py` and
   `python/requirements-dev.txt`, or port the fixtures), once the comparison
   script from step 5 no longer needs the Python bridge.
