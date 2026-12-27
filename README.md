# SnapLingua

Sweep across words in a picture, PDF, video or desktop app. SnapLingua translates the words your stroke touches in a translucent card near the pointer. A single click picks one word.

**[Download for Windows x64](https://github.com/dikolev1/SnapLingua/releases/latest)**

## Quick start

Download the Windows x64 **.zip** from the latest release and extract it into a folder you can write to. The **.update** file is for SnapLingua itself. Keep the `ocr` folder next to `SnapLingua.exe`. Exit an older copy from its tray menu before starting the new one. Look for two arrows on a mint tile in the notification area, including under the hidden icons arrow.

| Shortcut | Action |
| --- | --- |
| Alt + Q | Click one word or hold the left mouse button and draw through several words to translate |
| Alt + C | Copy the original locally and show a brief status near the pointer |
| Alt + T | Translate the active selection, or open an empty two-way editor |
| Alt + S | Open a search box and type a query or AI prompt |
| Alt + G | Search highlighted text or sweep across words using your saved destination |
| Hold Alt + G for 1.2 seconds | Choose Google, YouTube, ChatGPT or Claude and save that choice |
| Ctrl + C | Copy the translation and close the card |
| Ctrl + C + C | Hold Ctrl and tap C twice within 320 ms to copy the original and close |
| Tab | Switch destinations in quick search or move between translation fields |
| Enter | Submit a typed search or translate immediately |
| Shift + Enter | Insert a line break |
| Esc | Cancel a stroke or dismiss the card |

### Quick search

Press **Alt + S** anywhere to type a search or AI prompt. **Enter** or the **Search** button submits it. Press **Tab** or **Shift + Tab** to cycle through saved destinations, or use the wheel below. The query stays in the box when you change destinations. Press **Esc** to dismiss it. The search box does not send keystrokes to MyMemory.

![Quick search box with a typed query and the selected destination](docs/quick-search.png)

Highlight a phrase and tap **Alt + G** to search in your default browser. Google is the starting destination. If there is no accessible selection, click one word or sweep across several on screen. With the translation card open, Alt + G uses the original text unless you highlight part of either field.

Hold **Alt + G for 1.2 seconds** and keep holding. A wheel appears around the pointer with your current destination highlighted.

![Search wheel with Google above, YouTube on the right, Claude below and ChatGPT on the left](docs/search-wheel.png)

Move toward the service you want. **Release either key** to save the destination without starting a search or a screen selection. SnapLingua saves the choice for future searches, including after a restart. Press Esc before releasing to cancel. You can also change the default under **Search destination** in Settings without starting a search.

Your browser opens the chosen service with your text in the URL. Google and YouTube use their search pages. ChatGPT and Claude receive the text as a prompt. An AI site may ask you to sign in or confirm the prompt, or it may submit the prompt immediately. Avoid sensitive text. The URL may appear in browser history. Search leaves your clipboard unchanged.

### Settings

Left-click the tray icon to open Settings. Changes save immediately. Right-click the icon for quick actions, Settings and Exit.

Enable **Start with Windows** to launch silently in the tray when you sign in. This setting applies to your Windows account and is off by default. If you move the app, enable it again from the new folder. Turn it off before deleting the app.

Under **Theme**, choose **Default** for the original navy and mint, **Light** for white and teal, or **Dark** for charcoal and aqua. Your choice applies immediately to Settings, translation cards and the Alt+G wheel.

![SnapLingua Settings showing languages, screen OCR, search destination, themes, updates and cache](docs/settings.png)

### Automatic updates

Starting with v0.5.0, SnapLingua checks [GitHub Releases](https://github.com/dikolev1/SnapLingua/releases) about 20 seconds after startup and once a day while running. On v0.4.0 or earlier, install the latest ZIP once to get this feature.

- Leave **Automatic updates** enabled in Settings to download and install newer stable builds automatically.
- Turn it off to skip background checks. **Check for updates** still checks, installs an available update and restarts the app.
- SnapLingua verifies the version and publisher signature before installing. It waits for Settings and the overlay to close and for translation and copy work to finish, then restarts in the tray. The update request sends no selected text or images to GitHub.
- Updates replace only the executable. Your OCR models and settings stay in place. Each previous executable is kept beside the app as a versioned `.bak` file. You can remove old backups after checking the new version.
- For a read-only folder, a release that requires new OCR files, or an installation that runs as administrator, exit the app and extract the full ZIP into a writable folder.

### Selecting words

Cross the middle of each word you want. Bend the line to skip other words or move to another row. The app checks where your stroke touches each word, groups the results by their position on the screen and reads each row from left to right. A short arc can also pick up a word grazed between two hits. Circling a word without touching it leaves it out.

### Choosing your language pair

Choose **Primary language** and **Second language** in Settings. Use the arrows between the two to swap them. The defaults are Russian and English. Input in your primary language translates into your second language. Other input translates into your primary language.

| Input with the default pair | Result |
| --- | --- |
| Russian | English |
| English | Russian |
| French | Russian |

Alt + T puts the caret in the bottom field. Both fields detect the input language, and the other field shows the translation. Click the language labels on an empty card to change the saved pair. With text present, the labels let you override the source or target for that card.

The last field you edit is the original. Translation starts after a 450 ms pause or when you press Enter. With the card focused, releasing Ctrl after one C or waiting 320 ms completes the single shortcut. If the translation is still loading, the card waits for it before copying. The two buttons perform the same actions.

## Languages and limitations

The Windows package includes local OCR models for English, Russian, Kazakh, Ukrainian, Japanese, Simplified Chinese, French, German, Spanish and Korean. On large white or gold lettering, SnapLingua can take a wider local capture and check the selected words with the bundled OCR models. For ordinary text it uses Windows OCR first where available. SnapLingua checks additional local models for missing scripts and accents. When Windows returns competing English and Russian readings of an uppercase headline, SnapLingua looks for a high-confidence match from the bundled models. Automatic recognition and language detection can still get short words or stylized fonts wrong. Choose **Screen OCR** in Settings before another sweep to specify an OCR language.

Alt + T checks the focused control and its containing document for selected text. It can also check the document under your pointer in the active window. It uses Windows accessibility APIs without simulating a copy or reading the clipboard. Apps that hide selections open the empty editor instead. You can paste there or use **Translate clipboard** in the tray. Protected video, secure desktops and some exclusive full-screen apps may prevent screen capture.

## Privacy and performance

Images stay on the computer. Alt + C works offline. Translation sends selected or typed text and the language pair to [MyMemory](https://mymemory.translated.net/doc/spec.php) over HTTPS. If the service returns broken formatting inside a word, SnapLingua can retry with the detected language and, for uppercase titles, sentence case. Avoid confidential material. The service limits each request to 500 UTF-8 bytes and applies [daily usage limits](https://mymemory.translated.net/doc/usagelimits.php).

The app keeps up to 96 translations in memory. Results can be reused for 15 minutes. Expired entries are removed on subsequent lookups. Choose **Clear cache** in Settings or exit to clear them. Language, search and update preferences are saved in `%LOCALAPPDATA%\SnapLingua\languages.txt`.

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

For the optional integration tests, use an interactive Windows desktop with English and Russian Windows OCR and fonts for the included scripts. These tests display a temporary overlay and send fixed test phrases to MyMemory. They use generated images, open the real Windows clipboard to test locking, and redirect the final clipboard write to a test buffer to preserve its contents. Search tests record the requested URL in memory without opening the browser.

```powershell
$env:SNAP_TEST_OCR = (Resolve-Path target/release/ocr).Path
cargo test --release --locked -- --include-ignored --skip signed_artifact --test-threads=1 --nocapture
```

### Publishing an update

Build a stable version with the release number in `Cargo.toml`. The Windows account that owns the **SnapLingua.Update.v1** CNG key can run the following commands from the repository. Use the exact same executable in the full ZIP.

```powershell
cargo build --release --locked
$env:SNAP_RELEASE_EXE = (Resolve-Path target/release/snaplingua.exe).Path
$env:SNAP_UPDATE = ./sign-update.ps1 -Executable $env:SNAP_RELEASE_EXE -OutputDirectory target/release
cargo test --release --locked signed_artifact -- --ignored
```

Publish both the ZIP and the generated `.update` as assets on the stable GitHub release tagged `vX.Y.Z`. If users need a new OCR bundle, publish just the ZIP and the app will direct them to a manual download.

The updater verifies an ECDSA P-256 signature over the platform, version and executable with the public key in `src/update-public.blob`. This signature is separate from Windows Authenticode. Keep the private key backed up securely. A replacement key cannot sign updates for installations that still trust the old key. Forks should change the GitHub repository paths and initialize their own signing identity before distribution.

See [third-party notices](THIRD-PARTY.txt). The Windows package includes [Tesseract and Leptonica native libraries](https://www.nuget.org/packages/Tesseract/5.2.0) and [tessdata_fast models](https://github.com/tesseract-ocr/tessdata_fast). Their notices are included in the OCR folder.
