# Install RustOffice by dubr1k 0.1.3

[Русский](install.ru.md) · **English** · [Home](../README.en.md) · [macOS](#macos) · [Windows](#windows) · [Linux](#linux) · [Updates and rollback](#updates-and-rollback)

Each download includes all five editors, the `rustoffice` command line tool and the `rustoffice-mcp` server. A prebuilt package runs without Rust, Docker, Microsoft Office or an AI provider. Spelling dictionaries are included. Scan recognition is optional.

## Get the right download

> **Already running 0.1.3?** No action is needed today. Version 0.1.4 has yet to be published. Once it is available, you will need [one manual installation](#upgrading-from-013).

1. These links and commands refer to [release 0.1.3, published on December 31, 2026](https://github.com/dubr1k/rustoffice/releases/tag/v0.1.3). For a different version, get the package and checksum list from the same release page. Substitute that version in the commands, including the extracted folder name.
2. On Windows, download the [EXE installer](https://github.com/dubr1k/rustoffice/releases/download/v0.1.3/RustOffice-0.1.3-windows-x64-Setup.exe). On Linux, download the [Ink archive](https://github.com/dubr1k/rustoffice/releases/download/v0.1.3/rustoffice-0.1.3-linux-x86_64.tar.gz). On Mac, [choose the archive for your processor](#macos). The **Source code** links contain the source tree.
3. Save [SHA256SUMS](https://github.com/dubr1k/rustoffice/releases/download/v0.1.3/SHA256SUMS). Open it in a text editor and locate the line with your download’s filename. The checksum list for 0.1.3 is unsigned. Comparing checksums can detect file corruption but cannot confirm the source of a download.
4. Before running or extracting the file, check its hash using the instructions for your system. All 64 characters should match, ignoring case. If they differ, do not run the downloaded software.

If you are testing a [new build from GitHub Actions](../tools/ci/README.md#github-actions), check its hash against that run’s summary. Two builds with the same version can have identical filenames and different contents.

If you already use RustOffice, [make a backup first](#updates-and-rollback). The examples assume the file is in Downloads. If you saved it elsewhere, open a terminal in that folder instead.

## macOS

In **Apple menu → About This Mac**, look for the chip or processor. Choose `RustOffice-0.1.3-macos-arm64.zip` for Apple silicon or `RustOffice-0.1.3-macos-x86_64.zip` for Intel. Keep the original ZIP for verification if Safari extracts it automatically.

In Terminal, check the line for the file you downloaded.

```sh
cd "$HOME/Downloads"
shasum -a 256 RustOffice-0.1.3-macos-*.zip
```

1. Double-click the verified ZIP in Finder. Drag the entire `RustOffice.app` bundle to Applications (`/Applications`). To install only for yourself, use `~/Applications` and replace `/Applications` with `$HOME/Applications` in the commands below.
2. Verify the integrity of the signature. The command is silent on success.

```sh
codesign --verify --deep --strict "/Applications/RustOffice.app"
```

3. Open RustOffice from Applications. This build uses ad hoc signing without Developer ID or notarization. If macOS cannot verify the developer, follow [Apple’s instructions](https://support.apple.com/en-us/102445) for Privacy & Security only if you trust the source and verified the download. Stop if macOS reports damage or malware.
4. Check the CLI version. Expect `rustoffice 0.1.3 (RustOffice by dubr1k)`.

```sh
"/Applications/RustOffice.app/Contents/MacOS/rustoffice" --version
```

**Remove.** Quit the app and move `RustOffice.app` to the Trash. Your profile is stored separately.

## Windows

If your copy of 0.1.1 shows a blue R, install version 0.1.3 over it. If only the pinned taskbar icon stays blue, unpin the shortcut and pin RustOffice again from the Start menu.

1. Download [**RustOffice-0.1.3-windows-x64-Setup.exe**](https://github.com/dubr1k/rustoffice/releases/download/v0.1.3/RustOffice-0.1.3-windows-x64-Setup.exe) for 64-bit Windows on Intel or AMD. The installer works without a separate ZIP.
2. If RustOffice is installed, save your documents and close the app, CLI and MCP server. Double-click the installer and choose **Install**.
3. Leave **Launch RustOffice** selected and click **Finish**. Next time, open **Start → RustOffice by dubr1k**.

Setup installs the programs for your account in `%LOCALAPPDATA%\Programs\RustOffice` and adds an **Open with** entry. Your default apps stay the same. You can install without administrator rights or typing any commands.

The installer and Windows programs have no Authenticode signature. SmartScreen may show a warning. Verify the source and [installer checksum](https://github.com/dubr1k/rustoffice/releases/download/v0.1.3/SHA256SUMS). Contact your administrator if your organization blocks installation.

<details>
<summary>Check the SHA-256 hash in PowerShell</summary>

Open PowerShell in the download folder and compare the Hash value with the installer entry in `SHA256SUMS`. This command does not run the installer.

```powershell
Get-FileHash -Algorithm SHA256 -LiteralPath .\RustOffice-0.1.3-windows-x64-Setup.exe
```

</details>

**Run without installing.** Download the [portable Ink ZIP](https://github.com/dubr1k/rustoffice/releases/download/v0.1.3/RustOffice-0.1.3-windows-x64.zip) and verify it against the ZIP entry in `SHA256SUMS`. Choose **Extract All** and open **`rustoffice-desktop.exe`** in the nested folder. Keep the other files alongside it. The `rustoffice.exe` file is the command line tool.

**Remove.** Quit the app and choose **Settings → Apps → Installed apps → RustOffice by dubr1k → Uninstall**. For a portable copy, move any personal files elsewhere and remove the extracted folder.

## Linux

The [rustoffice-0.1.3-linux-x86_64.tar.gz](https://github.com/dubr1k/rustoffice/releases/download/v0.1.3/rustoffice-0.1.3-linux-x86_64.tar.gz) archive is built on Ubuntu 24.04 for x86-64. It requires glibc 2.39 or later, OpenSSL 3 libraries (`libssl.so.3` and `libcrypto.so.3`) and a graphical Wayland or X11 session. X11 also requires `libxkbcommon-x11.so.0` from the `libxkbcommon-x11-0` package on Ubuntu 24.04. Check the CPU architecture with `uname -m` and the glibc version with `getconf GNU_LIBC_VERSION`.

```sh
cd "$HOME/Downloads"
sha256sum rustoffice-0.1.3-linux-x86_64.tar.gz
```

Check the hash against the archive entry in `SHA256SUMS`. Close RustOffice, extract to an empty folder and install as your own user without `sudo`. If you already use 0.1.1 with the blue R, install to the same folder.

```sh
work=$(mktemp -d "$HOME/rustoffice-install.XXXXXXXX") &&
tar -xzf rustoffice-0.1.3-linux-x86_64.tar.gz -C "$work" &&
cd "$work/rustoffice-0.1.3-linux-x86_64" &&
sh install.sh &&
"$HOME/.local/bin/rustoffice" --version
```

Open RustOffice from the application menu or run `"$HOME/.local/bin/rustoffice-desktop"`. To try it before installing, run `./bin/rustoffice-desktop` from the directory containing the installer. If icons are missing, check for `shared-mime-info` and `desktop-file-utils`. If you see `GLIBC_… not found`, [build on your distribution](../packaging/linux/README.md).

**Remove.** Keep the archive or the folder containing `install.sh`. The installer does not copy itself to `~/.local`. Run `sh install.sh --uninstall` from the extracted directory. If you used `--prefix /absolute/path`, specify the same prefix for updates and removal.

## First launch and OCR

Create a test document, type a sentence, save it, close it and reopen it. Start with copies of existing documents. See the [compatibility matrix](compatibility.md) for format limitations. Press **F7** to check spelling.

For scanned documents, install Tesseract 5 and the `eng` and `rus` language data separately. If your previous Mac app includes `Contents/Resources/tessdata`, keep a copy of that app until you have verified the languages in the new version.

- On macOS with [Homebrew](https://formulae.brew.sh/formula/tesseract-lang), run `brew install tesseract tesseract-lang`.
- On Ubuntu run `sudo apt install tesseract-ocr tesseract-ocr-rus tesseract-ocr-eng`.
- On Windows [choose a Tesseract installer](https://github.com/UB-Mannheim/tesseract/wiki) and select both languages.

Restart RustOffice. Replace `--version` in the CLI check with `capabilities --json`. If `features.ocr.available` is `true` but `features.ocr.languages` lacks `rus`, install the Russian language data. Use `RUSTOFFICE_TESSERACT` for a custom executable path and `TESSDATA_PREFIX` for the data directory. The [CLI and MCP guide](../skills/README.md) uses executables in the same folder.

## Updates and rollback

### Upgrading from 0.1.3

**Why won’t Check for updates work?** The published 0.1.3 app requests `SHA256SUMS.sig` before downloading an archive. Releases have shipped without that file since 0.1.3. When a new release is available, the old app may say “Could not retrieve files from GitHub.” Retrying or switching modes cannot change [what the installed app requires](decisions/0125-updates.md#переход-с-013).

**What should I do when 0.1.4 ships?** If you use 0.1.3 or earlier, download 0.1.4 or go straight to a later compatible version from [GitHub Releases](https://github.com/dubr1k/rustoffice/releases). Check its SHA-256 digest against the list from that release and [install it manually once](#manual-installation-and-rollback). There is no need to download 0.1.3 again. Keep your documents and profile.

### Subsequent updates

The new updater in 0.1.4 retrieves sizes and SHA-256 digests from GitHub Releases over HTTPS. It verifies `SHA256SUMS`, its entries and the downloaded archive. No separate signature is required for the list. On Mac the updater still checks the app signature.

Choose **⋯ → RustOffice Updates** or press **Ctrl+Shift+P** (**⇧⌘P** on Mac) and search for `GitHub`. On Mac you can also use the application menu.

**What’s new** shows notes for one release. The installed version’s notes are available offline. When a check finds an update, its GitHub release notes appear here. Choose **Release history** for a short [summary of each release](../CHANGELOG.en.md). Select a published version number to open its release page on GitHub. The local 0.1.4 build has no public release page yet. Choose **What’s new** to return to the details.

- **Manual** is the default. You decide when to check. Select **Check for updates**, then **Download** and, once the download finishes, **Install on exit** if available.
- **Download only** checks GitHub at startup and daily while running. Select **Show in folder** to install manually or **Install on exit** for a one-time installation.
- **Download and install on exit** uses the same schedule. Wait for the ready message, stop CLI and MCP and quit normally. You can cancel installation before quitting. RustOffice will not close documents automatically.

The verified archive stays in the `updates` subfolder of your profile. If the version, size or SHA-256 digest differs, installation is blocked. Move a corrupted cached archive out of this folder and check again. Built-in installation supports `/Applications/RustOffice.app`, `~/Applications/RustOffice.app`, Windows installations made with the EXE installer or `install.ps1` and the standard Linux prefix `~/.local`. Install manually for portable copies and other locations.

A backup called `RustOffice-<version>-<number>.backup` is kept beside the app or the `bin` directory. On Mac move the new app aside and rename the backup to `RustOffice.app` to restore it. On Windows and Linux the backup contains the replaced files. Linux updates the three executables. Reinstall from the archive to refresh icons and menu entries. GitHub archives do not include optional OCR data from local builds.

### Manual installation and rollback

1. Save your documents. To check version history after upgrading, save a version of a test document and note its path. Stop the app, CLI and MCP server. Keep the previous installer or archive, separate copies of your documents and a backup of your profile folder if it exists.

| System | Settings, drafts and version history |
|---|---|
| macOS | `~/Library/Application Support/RustOffice` |
| Windows | `%LOCALAPPDATA%\RustOffice` |
| Linux | `~/.local/state/rustoffice` or `$XDG_STATE_HOME/rustoffice` if XDG_STATE_HOME is an absolute path |

2. On Windows, run the verified EXE installer. For a portable copy, extract the ZIP to a new folder. On Mac, replace the entire `RustOffice.app` bundle in Applications. On Linux, extract the archive to an empty folder and repeat installation with the same prefix.
3. Open the updated copy. Check that the version in **RustOffice Updates** matches the release you downloaded. Check your settings and drafts. To verify version history, open the same test document at its original path and choose **File → Version history**.
4. To roll back, quit the app and reinstall from the previous installer or archive. If you also need the old profile, copy the current profile to a separate location before restoring the backup. Removing the application leaves the profile on disk. [Installation and rollback on Mac](compatibility-results/2027-01-01-macos-014-suite.md) used a test profile. Migration between incompatible profile schemas remains untested.
