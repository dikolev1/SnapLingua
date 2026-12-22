# SnapLingua

Click a word or drag a box around text in a picture, PDF, paused video or desktop app. SnapLingua shows the translation in a translucent card near the pointer. Copy either version with one click.

**[Download the Windows x64 build](https://github.com/dikolev1/SnapLingua/releases/latest)** · [Source](https://github.com/dikolev1/SnapLingua)

## Getting started

Extract the ZIP and run `SnapLingua.exe`. Look for two arrows on a mint tile in the notification area, including under the hidden icons arrow. Click the tray icon to choose **Translate to**. The initial settings are automatic source detection and Russian output.

| Shortcut | Action |
| --- | --- |
| Alt + Q | Click a word or drag a rectangle to translate |
| Alt + C | Click or drag to copy recognized text locally |
| Alt + T | Translate text already selected in an app that exposes its selection to Windows |
| Ctrl + C | Copy the translation while the result card is focused |
| Ctrl + Shift + C | Copy the original from the card |
| Esc | Cancel a selection or dismiss a result |

Click the language pair on the card to translate the same text into another language. Scroll with the mouse wheel to read a longer translation. Use **From** in the tray menu to correct a language guess. To quit, choose **Exit SnapLingua**.

## Languages and recognition

The source and target menus include English, Russian, Kazakh, Ukrainian, Japanese, Simplified Chinese, French, German, Spanish and Korean. Automatic detection combines script hints and MyMemory's detection. Short words can be ambiguous.

- **Selected text** works without OCR. If Alt + T cannot read your selection, copy it and choose **Translate clipboard** from the tray.
- **Pictures** rely on local Windows OCR language packs. Check the language options in Windows Settings for OCR support. Available packs depend on Windows. When a matching pack is missing, an English or Russian recognizer may approximate related scripts and miss accented or script-specific letters. Use selectable text or the clipboard for the most reliable results in those languages.
- **Capture limits** include protected video, secure desktops and some full-screen apps. Use a tight crop for small text. Click mode chooses the nearest recognized word.

## Privacy and performance

Screen crops stay on the computer. Copy mode works offline. Translation sends the extracted text and language pair to [MyMemory](https://mymemory.translated.net/doc/spec.php) over HTTPS. Avoid translating confidential material. The provider limits each request to 500 UTF-8 bytes and applies [daily usage limits](https://mymemory.translated.net/doc/usagelimits.php).

The app keeps up to 96 results in memory. Entries can be reused for 15 minutes, with expired entries removed on subsequent lookups. Choose **Clear translation cache** in the tray or exit to clear them. Only language preferences are saved by the app, in `%LOCALAPPDATA%\SnapLingua\languages.txt`.

The app waits for Windows messages when idle. Recognition and translation run on background threads. The overlay appears before the network response arrives. The first translation can take a second or longer. The cache speeds up repeats. Working set depends on screen resolution, installed recognizers and selection size.

## Building and testing

Use a current stable Rust toolchain on Windows x64. The binaries in the first release were built with the GNU target. Windows 11 x64 was used for testing.

```powershell
cargo build --release --locked
cargo test --release --locked
```

The executable is written to `target\release\snaplingua.exe`. To run the optional integration checks, use a desktop session with English and Russian Windows OCR. These tests show a temporary overlay and send fixed example phrases to MyMemory. The OCR fixtures are drawn in memory.

```powershell
cargo test --release --locked -- --include-ignored --test-threads=1 --nocapture
```

See [third-party notices](THIRD-PARTY.txt) for dependency licenses.
