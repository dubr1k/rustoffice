# Install RustOffice by dubr1k 0.1.1

[Русский](install.ru.md) · [Home](../README.en.md) · [macOS](#macos) · [Windows](#windows) · [Linux](#linux) · [Updates and rollback](#updates-and-rollback)

Each download includes all five editors, the `rustoffice` command line tool and the `rustoffice-mcp` server. A prebuilt package runs without Rust, Docker, Microsoft Office or an AI provider. Spelling dictionaries are included. Scan recognition is optional.

## Get the right download

1. Open [release 0.1.1](https://github.com/dubr1k/rustoffice/releases/tag/v0.1.1). You can download it without signing in to GitHub.
2. Under **Assets**, choose the archive for your system and processor. The **Source code** links contain the source tree. You can also use the direct links in the [download table](../README.en.md#installation).
3. Save [SHA256SUMS](https://github.com/dubr1k/rustoffice/releases/download/v0.1.1/SHA256SUMS) from the same release. Open it in a text editor and locate the line with your archive’s filename.
4. **Before extracting**, run the checksum command for your system below. Compare all 64 characters with the hash on that line. Letter case does not matter. If they differ, do not run the downloaded software.

If you are testing a [new build from GitHub Actions](../tools/ci/README.md#github-actions), check its hash against that run’s summary. Two builds with the same version can have identical filenames and different contents.

If you already use RustOffice, [make a backup first](#updates-and-rollback). The examples assume the file is in Downloads. If you saved it elsewhere, open a terminal in that folder instead.

## macOS

In **Apple menu → About This Mac**, look for the chip or processor. Choose `RustOffice-0.1.1-macos-arm64.zip` for Apple silicon or `RustOffice-0.1.1-macos-x86_64.zip` for Intel. Keep the original ZIP for verification if Safari extracts it automatically.

In Terminal, check the line for the file you downloaded.

```sh
cd "$HOME/Downloads"
shasum -a 256 RustOffice-0.1.1-macos-*.zip
```

1. Double-click the verified ZIP in Finder. Drag the entire `RustOffice.app` bundle to Applications (`/Applications`). To install only for yourself, use `~/Applications` and replace `/Applications` with `$HOME/Applications` in the commands below.
2. Verify the integrity of the signature. The command is silent on success.

```sh
codesign --verify --deep --strict "/Applications/RustOffice.app"
```

3. Open RustOffice from Applications. This build uses ad hoc signing without Developer ID or notarization. If macOS cannot verify the developer, follow [Apple’s instructions](https://support.apple.com/en-us/102445) for Privacy & Security only if you trust the source and verified the download. Stop if macOS reports damage or malware.
4. Check the CLI version. Expect `rustoffice 0.1.1 (RustOffice by dubr1k)`.

```sh
"/Applications/RustOffice.app/Contents/MacOS/rustoffice" --version
```

**Remove.** Quit the app and move `RustOffice.app` to the Trash. Your profile is stored separately.

## Windows

Choose `RustOffice-0.1.1-windows-x64.zip` for 64-bit Windows on Intel or AMD. Open PowerShell in the folder containing the ZIP and check its hash.

```powershell
Get-FileHash -Algorithm SHA256 -LiteralPath .\RustOffice-0.1.1-windows-x64.zip
```

1. Choose **Extract All** in File Explorer. Open the nested folder containing both `install.ps1` and `rustoffice-desktop.exe`. To try the app without installing, keep the files together and run the EXE. The programs have no Authenticode signature, so SmartScreen may show a warning.
2. To install, open PowerShell **in the folder containing install.ps1**. Administrator rights are unnecessary. Verify the download source and review the script. The [ExecutionPolicy option](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.core/about/about_powershell_exe?view=powershell-5.1#-executionpolicy) applies only to this PowerShell process. Contact your administrator if your organization blocks installation.

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\install.ps1
```

3. Open **Start → RustOffice by dubr1k**. The installer copies the programs to `%LOCALAPPDATA%\Programs\RustOffice` and adds an **Open with** entry. Your default apps stay unchanged. Check the installed version.

```powershell
& "$env:LOCALAPPDATA\Programs\RustOffice\rustoffice.exe" --version
```

**Remove.** Quit the app and choose **Settings → Apps → Installed apps → RustOffice by dubr1k → Uninstall**. For a portable copy, move any personal files elsewhere and remove the extracted folder.

## Linux

The `rustoffice-0.1.1-linux-x86_64.tar.gz` archive is built on Ubuntu 24.04 for x86-64. It requires glibc 2.39 or later, OpenSSL 3 libraries (`libssl.so.3` and `libcrypto.so.3`) and a graphical Wayland or X11 session. Check the CPU architecture with `uname -m` and the glibc version with `getconf GNU_LIBC_VERSION`.

```sh
cd "$HOME/Downloads"
sha256sum rustoffice-0.1.1-linux-x86_64.tar.gz
```

Extract to an empty folder and install as your own user without `sudo`.

```sh
work=$(mktemp -d "$HOME/rustoffice-install.XXXXXXXX") &&
tar -xzf rustoffice-0.1.1-linux-x86_64.tar.gz -C "$work" &&
cd "$work/rustoffice-0.1.1-linux-x86_64" &&
sh install.sh &&
"$HOME/.local/bin/rustoffice" --version
```

Open RustOffice from the application menu or run `"$HOME/.local/bin/rustoffice-desktop"`. To try it before installing, run `./bin/rustoffice-desktop` from the directory containing the installer. If icons are missing, check for `shared-mime-info` and `desktop-file-utils`. If you see `GLIBC_… not found`, [build on your distribution](../README.en.md#run-from-source).

**Remove.** Keep the archive or the folder containing `install.sh`. The installer does not copy itself to `~/.local`. Run `sh install.sh --uninstall` from the extracted directory. If you used `--prefix /absolute/path`, specify the same prefix for updates and removal.

## First launch and OCR

Create a test document, type a sentence, save it, close it and reopen it. Start with copies of existing documents. See the [compatibility matrix](compatibility.md) for format limitations. Press **F7** to check spelling.

For scanned documents, install Tesseract 5 and the `eng` and `rus` language data separately. If your previous Mac app includes `Contents/Resources/tessdata`, keep a copy of that app until you have verified the languages in the new version.

- On macOS with [Homebrew](https://formulae.brew.sh/formula/tesseract-lang), run `brew install tesseract tesseract-lang`.
- On Ubuntu run `sudo apt install tesseract-ocr tesseract-ocr-rus tesseract-ocr-eng`.
- On Windows [choose a Tesseract installer](https://github.com/UB-Mannheim/tesseract/wiki) and select both languages.

Restart RustOffice. Replace `--version` in the CLI check with `capabilities --json`. If `features.ocr.available` is `true` but `features.ocr.languages` lacks `rus`, install the Russian language data. Use `RUSTOFFICE_TESSERACT` for a custom executable path and `TESSDATA_PREFIX` for the data directory. The [CLI and MCP guide](../skills/README.md) uses executables in the same folder.

## Updates and rollback

From 0.1.1, press **Ctrl+Shift+P** (**⇧⌘P** on Mac), type `GitHub` and open **RustOffice Updates**. On Mac you can also use the application menu. To upgrade from 0.1.0, install the new archive manually once.

**What’s new** shows notes for one release. The installed version’s notes are available offline. When a check finds an update, its GitHub release notes appear here. Choose **Release history** for a short [summary of each release](../CHANGELOG.en.md). Select a version number to open its release page on GitHub. Choose **What’s new** to return to the details.

- **Manual** is the default. Select **Check for updates**, then **Download** if a newer version is available.
- **Download only** checks GitHub at startup and daily while running. Select **Show in folder** to install manually or **Install on exit** for a one-time installation.
- **Download and install on exit** uses the same schedule. Wait for the ready message, stop CLI and MCP and quit normally. You can cancel installation before quitting. RustOffice will not close documents automatically.

The verified archive stays in the `updates` subfolder of your profile. If the signature or checksum fails, installation is blocked. Move a corrupted cached archive out of this folder and check again. Built-in installation supports `/Applications/RustOffice.app`, `~/Applications/RustOffice.app`, Windows installations made with `install.ps1` and the standard Linux prefix `~/.local`. Install manually for portable copies and other locations.

A backup called `RustOffice-<version>-<number>.backup` is kept beside the app or the `bin` directory. On Mac move the new app aside and rename the backup to `RustOffice.app` to restore it. On Windows and Linux the backup contains the replaced files. Linux updates the three executables. Reinstall from the archive to refresh icons and menu entries. GitHub archives do not include optional OCR data from local builds.

### Manual installation and rollback

1. Save your documents and stop the app, CLI and MCP server. Keep the previous archive, separate copies of your documents and a backup of your profile folder if it exists.

| System | Settings, drafts and version history |
|---|---|
| macOS | `~/Library/Application Support/RustOffice` |
| Windows | `%LOCALAPPDATA%\RustOffice` |
| Linux | `~/.local/state/rustoffice` or `$XDG_STATE_HOME/rustoffice` if XDG_STATE_HOME is an absolute path |

2. Verify and extract the new archive into its own folder. Replace the entire app on Mac. On Windows run the installer from the **newly extracted folder**. On Linux repeat installation with the same prefix.
3. Verify the version, open a test copy and check your settings and history. Version history is associated with each document’s path.
4. To roll back, quit the app and reinstall from the previous archive. If you also need the old profile, copy the current profile to a separate location before restoring the backup. Removing the application leaves the profile on disk. Profile migration across different versions has not been tested.
