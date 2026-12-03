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

### What the spike found (Linux, 2026-12-02)

- Same contract on every success and error case tested.
- 3–9 ms per file, against 1.5–3 s for the Python bridge (which reloads
  markitdown and onnxruntime on every spawn). Binary: 9.4 MB.
- PDF: better than markitdown on six real manuals, scored against `pdftotext`
  (96.6–100% word F1, against 18.7–99.8%; pdfminer glues words together on some
  PDFs). Occasionally splits a word ("compressi on").
- Windows-1252 CSV/TXT decoded correctly (markitdown produced mojibake).
- Regressions: DOCX bullet/numbered lists defined by style lose their markers;
  RSS/Atom feeds come out as fenced XML instead of rendered text.
- Behavior changes: JSON and XML are wrapped in code fences (XML is
  pretty-printed); PPTX slides become `## Slide N: Title`; table separators are
  `|---|`; list bullets are `-`; `320.0` becomes `320`; empty cells instead of
  `NaN`.

### Next steps to a full version

1. **Windows validation.** Build with MSVC on Windows 11, run every fixture and
   3–5 real documents (PDFs with tables, scans, Word exports). Measure the size
   of the current `resources/py/markitdown-bridge` folder for a real comparison.
2. **Fix the regressions.** DOCX style-based list numbering (patch upstream in
   anytomd or handle `numPr` from styles in the bridge) and RSS/Atom rendering
   (a small feed converter in the bridge, as markitdown has).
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
