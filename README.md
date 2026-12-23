# SnapLingua

Sweep across words in a picture, PDF, video or desktop app. SnapLingua translates the words your stroke touches in a translucent card near the pointer. A single click picks one word.

**[Download for Windows x64](https://github.com/dikolev1/SnapLingua/releases/latest)**

## Quick start

Extract the entire ZIP. Keep the `ocr` folder next to `SnapLingua.exe`. Exit an older copy from its tray menu before starting the new one. Look for two arrows on a mint tile in the notification area, including under the hidden icons arrow.

| Shortcut | Action |
| --- | --- |
| Alt + Q | Click one word or hold the left mouse button and draw through several words to translate |
| Alt + C | Copy the original locally and show a brief status near the pointer |
| Alt + T | Translate the active selection, or open an empty two-way editor |
| Ctrl + C | Copy the translation and close the card |
| Ctrl + C + C | Hold Ctrl and tap C twice within 320 ms to copy the original and close |
| Tab | Move between the two text fields |
| Enter | Translate immediately |
| Shift + Enter | Insert a line break |
| Esc | Cancel a stroke or dismiss the card |

### Selecting words

Cross the middle of each word you want. Bend the line to skip other words or move to another row. The app checks where your stroke touches each word, groups the results by their position on the screen and reads each row from left to right. A short arc can also pick up a word grazed between two hits. Circling a word without touching it leaves it out.

### Choosing your language pair

Choose **Primary language** and **Second language** from the tray menu. Open either ⓘ submenu for an example using your current settings. The defaults are Russian and English. Input in your primary language translates into your second language. Other input translates into your primary language.

| Input with the default pair | Result |
| --- | --- |
| Russian | English |
| English | Russian |
| French | Russian |

Alt + T puts the caret in the bottom field. Both fields detect the input language, and the other field shows the translation. Click the language labels on an empty card to change the saved pair. With text present, the labels let you override the source or target for that card.

The last field you edit is the original. Translation starts after a 450 ms pause or when you press Enter. With the card focused, releasing Ctrl after one C or waiting 320 ms completes the single shortcut. If the translation is still loading, the card waits for it before copying. The two buttons perform the same actions.

## Languages and limitations

The Windows package includes local OCR models for English, Russian, Kazakh, Ukrainian, Japanese, Simplified Chinese, French, German, Spanish and Korean. Windows OCR runs first where available. SnapLingua checks additional local models for missing scripts and accents. When Windows returns competing English and Russian readings of an uppercase headline, SnapLingua looks for a high-confidence match from the bundled models. Automatic recognition and language detection can still get short words or stylized fonts wrong. Choose **Screen OCR** in the tray before another sweep to specify an OCR language.

Alt + T checks the focused control and its containing document for selected text. It can also check the document under your pointer in the active window. It uses Windows accessibility APIs without simulating a copy or reading the clipboard. Apps that hide selections open the empty editor instead. You can paste there or use **Translate clipboard** in the tray. Protected video, secure desktops and some exclusive full-screen apps may prevent screen capture.

## Privacy and performance

Images stay on the computer. Alt + C works offline. Translation sends selected or typed text and the language pair to [MyMemory](https://mymemory.translated.net/doc/spec.php) over HTTPS. Avoid confidential material. The service limits each request to 500 UTF-8 bytes and applies [daily usage limits](https://mymemory.translated.net/doc/usagelimits.php).

The app keeps up to 96 translations in memory. Results can be reused for 15 minutes. Expired entries are removed on subsequent lookups. Choose **Clear translation cache** in the tray or exit to clear them. Only language preferences are saved by the app, in `%LOCALAPPDATA%\SnapLingua\languages.txt`.

Alt + C retries for up to 700 ms when another app has the clipboard open. A mint **Copied** label rises and fades near the pointer after a successful write. A red label indicates an error, such as a busy clipboard or no text found. Repeat the sweep to try again.

Recognition and translation run on background threads. Network requests can take a second or longer. Large screens, long selections and complex OCR models, particularly Chinese and Japanese, can push peak memory above 50 MB. The app unloads extra OCR models after use.

## Build and test

Use stable Rust on Windows x64. The release was built with the GNU target and tested on Windows 11.

```powershell
cargo build --release --locked
./get-ocr.ps1
cargo test --release --locked
```

The app is written to `target\release\snaplingua.exe`. The script verifies the hashes in `ocr-files.json` and installs the OCR files next to the executable. Without these files, recognition depends on installed Windows OCR packs. The native OCR libraries may require the x64 Microsoft Visual C++ runtime.

For the optional integration tests, use an interactive Windows desktop with English and Russian Windows OCR and fonts for the included scripts. These tests display a temporary overlay and send fixed test phrases to MyMemory. They use generated images, open the real Windows clipboard to test locking, and redirect the final clipboard write to a test buffer to preserve its contents.

```powershell
$env:SNAP_TEST_OCR = (Resolve-Path target/release/ocr).Path
cargo test --release --locked -- --include-ignored --test-threads=1 --nocapture
```

See [third-party notices](THIRD-PARTY.txt). The Windows package includes [Tesseract and Leptonica native libraries](https://www.nuget.org/packages/Tesseract/5.2.0) and [tessdata_fast models](https://github.com/tesseract-ocr/tessdata_fast). Their notices are included in the OCR folder.
