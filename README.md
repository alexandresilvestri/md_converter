# MD Converter

Windows 11 desktop app that converts documents to Markdown. One native Rust
executable: nothing else to install.

Supported formats: PDF, DOCX, PPTX, XLSX, XLS, CSV, JSON, XML, HTML, TXT and ZIP
(a ZIP becomes a single Markdown file with its convertible contents).

## Installing

Download one of the two files from the
[releases page](https://github.com/alexandresilvestri/md_converter/releases):

- **`MD-Converter-Setup-<version>.exe`** (recommended): installer, about 10 MB.
  Installs for the current user, no administrator rights needed.
- **`MD-Converter-<version>.exe`**: the same app as a single file, about 24 MB. No
  installation and nothing extracted at startup.

If you have the old Electron version (0.1.0), uninstall it first. Your light or
dark theme choice is kept.

The files are not code-signed yet:

- **SmartScreen** shows "Windows protected your PC": *More info → Run anyway*.
- **Antivirus:** if every conversion suddenly fails with an error naming the app's
  exe, the antivirus probably quarantined it. Restore it or add an exclusion.

## Notes and limitations

- The interface is in Portuguese. Technical errors from the converter are in
  English.
- Output files are UTF-8. An existing file is never overwritten: `report.md`
  becomes `report (1).md`.
- One failing file does not stop the batch. Each conversion can be canceled and
  stops after 5 minutes.
- **Scanned PDFs** have no text to extract, so the result is an empty file. There is
  no text recognition (OCR).
- **PDF tables** come out as plain text, one line per row.
- **XML** comes out as an indented code block; RSS and Atom feeds are rendered as
  text. JSON is a code block too.
- **CSV** separated by `;` (the Excel default in pt-BR) is detected.

## How it works

`md-converter.exe` has two roles. It opens the window, and for each file it starts
itself again with `--convert-worker`, which reads one JSON request from stdin and
answers on stdout. A separate process can be canceled safely, and a crash in a
parser does not close the window. Two files are converted at a time.

| Folder | Content |
|---|---|
| `rust/app` | The app: window in [Slint](https://slint.dev) (`ui/`), queue, worker processes, Windows dialogs |
| `rust/bridge` | The converter library, plus `markitdown-bridge`, a small command-line program for it |
| `rust/ureq-stub` | Empty replacement for an HTTP client that `anytomd` includes and this app never uses |
| `installer` | Inno Setup script and `build.ps1` |
| `tests/windows` | Checks for the finished exe and the installer |

Conversion uses [anytomd](https://crates.io/crates/anytomd),
[pdf_oxide](https://crates.io/crates/pdf_oxide) (PDF) and
[zip](https://crates.io/crates/zip). Versions are pinned: output must not change by
accident.

## Development

The app builds only on Windows. It needs Rust 1.89+ (`rustup`) with the MSVC build
tools ("Desktop development with C++").

```
cd rust
cargo run -p md-converter
$env:SLINT_EMIT_DEBUG_INFO = "1"; cargo test --workspace
```

The window tests need `SLINT_EMIT_DEBUG_INFO`. `installer/build.ps1` writes the exe
and the installer to `dist/`; it needs
[Inno Setup 6](https://jrsoftware.org/isinfo.php).

The converter also works on Linux:

```
cd rust
cargo test -p markitdown-bridge
printf '{"input":"/tmp/a.pdf","output":"/tmp/a.md"}' | cargo run -q -p markitdown-bridge
```

`rust/bridge/tests/regression.rs` compares the output of every file in
`tests/fixtures/` with `tests/expected/`. After an intended change, run it with
`UPDATE_EXPECTED=1` and review the diff.

### Test switches

Environment variables for `md-converter.exe`, ignored unless set:

| Variable | Effect |
|---|---|
| `MDGUI_SELFTEST=<dir>[;<dir>]` | convert every file without a window, print the results, exit 1 if any failed |
| `MDGUI_SELFTEST_OUT=<dir>` | where the self-test writes the Markdown |
| `MDGUI_TIMEOUT_MS=<ms>` | time limit per file in the self-test |
| `MDGUI_UITEST=<dir>[;<dir>]` | convert every file through the window, print the rows, quit. Writes next to the inputs: use a copy |
| `MDGUI_UITEST_CANCEL=1` | with `MDGUI_UITEST`: cancel the last file after 400 ms |
| `MDGUI_UITEST_DROP=1` | with `MDGUI_UITEST`: add the files through drop events |
| `MDGUI_DEMO=1` | show one row per status and a focused button; converts nothing |
| `MDGUI_SHOT=<png>` | save a screenshot and quit |
| `MDGUI_THEME=light\|dark` | start in that theme without saving it |
| `MDGUI_RENDERER=femtovg\|software` | force a renderer |

### CI and releases

Every pull request runs the converter tests on Linux, all tests on Windows, and then
checks the finished exe and installer on clean Windows Server 2022, Windows Server
2025 and Windows 11 (Arm) machines, with screenshots.

To release: set the version in `rust/app/Cargo.toml` and `rust/Cargo.lock`, merge, and
push the tag `v<version>`. The workflow runs every check and creates a **draft**
release with both files. Before publishing, try on a real PC what CI cannot: the file
and folder dialogs, dragging from Explorer, and opening the output folder.

## License

MIT, see [LICENSE](LICENSE).

[![Made with Slint](https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png)](https://slint.dev)
