# Development

**English** · [繁體中文](development.zh-Hant.md)

You need [Rust](https://rustup.rs) with the Visual Studio C++ build tools, a Windows 11 SDK, and 64-bit Windows 11. The app also runs on Windows 10 22H2, but some tests expect Windows 11. Pinning works differently there, so try it on a Windows 10 PC after changing `crates/shell/src/pin.rs`.

```powershell
cargo test --workspace
cargo build --release
pwsh scripts\verify.ps1
pwsh scripts\verify-settings.ps1
pwsh scripts\verify-update.ps1
pwsh scripts\pack.ps1
```

GitHub builds and tests every pull request and every push to `main` (`.github/workflows/test.yml`). Its computers run Windows Server, so run `cargo test --workspace` on your own PC too before a release. The tests expect Traditional Chinese, which `.cargo/config.toml` sets, so they pass whatever language Windows uses.

`main` only changes through pull requests, and the “Build and test” check has to pass before you can merge. This applies to the repository owner too. Version tags (`v*`) can't be moved or deleted.

## Build the installer

`pack.ps1` packs the app into `artifacts\TaskbarPop-Setup-<version>.exe`. The first run takes several minutes. It doesn't install anything. The version number is `version` in `Cargo.toml`, so change it before you release. The first run downloads Inno Setup from nuget.org and keeps it in `artifacts`. The license notices for TaskbarPop and the packages it uses are installed in `app\licenses`. `.cargo\config.toml` builds the Visual C++ runtime into the programs, so people don't have to install it; `pack.ps1` stops if it is missing from the build. Add `-Test` to make a test installer that can only install into the folder set in `TASKBARPOP_HOME`.

It also writes `TaskbarPop-update.json` next to the installer. Installed copies read this small signed file to find out about a new version. Signing needs PowerShell 7 and the private key (see [The update key](#the-update-key)). Without them you still get an installer and a warning, but don't publish that installer: installed copies couldn't update to it.

GitHub can build the installer too: open the Actions tab, choose “Package” and select “Run workflow” (`.github/workflows/package.yml`). It has no private key, so use that installer only to check that the build works. The installer has no code signature yet. [Code signing](code-signing.md) (in Traditional Chinese) explains what is needed to get one.

## The update key

Installed copies only accept an update that is signed with the private key matching `crates/update/update-key.pub`, which is built into the app.

- The private key is `%USERPROFILE%\.taskbarpop-release\update-key.pem`. It has no password, so anyone who has the file can publish an update. Keep a backup in a safe place, and don't share it or add it to the project.
- `scripts\new-update-key.ps1` creates the pair. It has already been done for this project, and the script stops if either file exists.
- Don't replace the pair. Copies that are already installed would refuse every later update, and everyone would have to install the new version by hand.

## Release a new version

1. Change `version` in `Cargo.toml`, for example to `1.1.1`. Use three numbers, and make it higher than the last release, or installed copies won't see it as new.
2. Run `cargo test --workspace`, then `verify.ps1`, `verify-settings.ps1` and `verify-update.ps1` (see [Check scripts](#check-scripts)).
3. Commit to a branch, open a pull request and merge it once the check passes. Then switch to `main` and run `git pull`. Do this before you build the installer, because the app records the commit it was built from.
4. Run `pwsh scripts\pack.ps1`. Check that it also made `artifacts\TaskbarPop-update.json`, then install the new version over the old one and try it.
5. Create a draft release with both files attached. They must come from the same run of `pack.ps1`, and the tag must be `v` and the version number. This needs the [GitHub CLI](https://cli.github.com):

   ```powershell
   gh release create v1.1.1 artifacts\TaskbarPop-Setup-1.1.1.exe artifacts\TaskbarPop-update.json --target main --title "TaskbarPop 1.1.1" --generate-notes --draft
   ```

6. Check the notes on GitHub and publish the draft. Don't mark it as a pre-release: installed copies only look at the latest release, which doesn't include drafts and pre-releases. The download links in the READMEs also open the latest release, so they don't need to change.
7. On a PC with the previous version, open the General page, choose “Check for updates” and check that it finds the new version. Other PCs find it within a day.

## WinGet files

`pwsh scripts\winget.ps1` creates the three files that WinGet needs in `artifacts\winget\<version>` and checks them with `winget validate`. It reads `artifacts\TaskbarPop-Setup-<version>.exe`, and stops if the installer is missing or has another version.

- `-Version <x.y.z>` sets the version. The default is `version` in `Cargo.toml`.
- The files use manifest version 1.28.0. If `winget validate` rejects that version, update WinGet.
- `-Installer <file>` uses an installer in another folder. Its name must still be `TaskbarPop-Setup-<version>.exe`.

The script doesn't submit anything. Submit the files only after that version is published, and create them from the installer you published, because they contain its hash and download link.

## Check scripts

`verify.ps1` and `verify-settings.ps1` operate the real app with temporary settings, so don't touch the mouse or keyboard while they run. They start only after the PC has been idle for 10 seconds with no full-screen program in front. If that doesn't happen within 5 minutes, they stop with exit code 2.

- `verify.ps1`: opening, closing, the right-click menu, the dots under open apps, switching to their windows and opening a new one (Shift + click, middle-click and the menu), and the hint that appears when the pointer rests on an open app. It also measures response time and smoothness. Takes about a minute and a half. Everything about open apps is checked with a small program that the script compiles itself, so your own apps are left alone.
- `verify-settings.ps1`: every way to open the settings window, dragging and keyboard use, the colors of the light and dark themes, starting in the background, the notification area icon and changing the language. The details of each page are checked by `cargo test`. Takes about two minutes and shows one extra notification area icon while it runs.
  - `-Screenshots <folder>` saves screenshots of the settings window.
  - `-BackgroundOnly` checks only that the notification area icon appears and disappears. It takes about 10 seconds, opens no windows and doesn't take focus, so you can keep using the PC.
  - `-LanguageOnly` checks only changing the language. It opens windows and takes focus, so it also waits for the PC to be idle.
- `verify-update.ps1`: updates a test build from 9.0.0 to 9.0.1, and checks canceling, a changed installer, installs that fail, power loss, old files that are still in use and uninstalling. Takes about four minutes, including packing the two test installers. It runs on a hidden desktop and only connects to 127.0.0.1, so you can keep using the PC. It needs PowerShell 7.3. On a metered connection, the checks for automatic updates fail.
  - `-Packages <folder>` keeps the two test installers in that folder and uses them again next time. Use a new folder after you change the app.

`measure.ps1` isn't a check. It measures the numbers for “Size and resources” in the READMEs: the memory of the background program, its CPU time while idle, the size of the installer and the installed size. It also prints the hardware and the Windows version. It only reads the installed copy, which must be running in the background: it doesn't start or stop any program, open a window or change a file. You can keep using the PC while it measures the CPU for 60 seconds, but don't click a group or open the settings window. It needs PowerShell 7.3.

  - `-Seconds <number>` changes how long it measures the CPU.
  - `-Installer <file>` sets the installer to measure. Without it, the script looks in `artifacts` for the installer of the installed version, and ends with exit code 1 if there isn't one.

## Environment variables and logs

- `TASKBARPOP_HOME`: use another folder and leave your real settings and Start menu alone. “Show on taskbar” isn't available, the notification area icon isn't shown and there are no updates.
- `TASKBARPOP_TRAY=1`: show the notification area icon even when using another folder.
- `TASKBARPOP_TRACE=1`: write frame intervals and response times to `trace.log` in the settings folder.
- Errors are written to `error.log` in the settings folder. After an update that failed, the installer's log is `updates\install.log`.

Only the copy installed in `%USERPROFILE%\.taskbarpop\app` updates itself. When you run the app from `target`, it doesn't check for updates and the General page doesn't show the update settings. It still asks a website for its icon when you add a website without choosing an icon. Test installers made with `pack.ps1 -Test` read a few more variables that start with `TASKBARPOP_UPDATE_`; see `addresses.rs` and `conditions.rs` in `crates/update/src`.

## Specifications

The specifications are in Traditional Chinese: [app](spec.md), [settings window](settings-spec.md) and [languages](i18n-spec.md). Code comments, script output and commit messages are in Traditional Chinese too. Names in the code are in English.

## Translations

The interface text is in `crates/core/locales`, one JSON file per language. The format is a subset of vue-i18n:

```json
{
  "newGroup": "New group",
  "noGroups": "No groups yet. Choose “@:{'newGroup'}” on the left to start.",
  "appCount": "{count} app | {count} apps"
}
```

Names in braces such as `{count}` are replaced with a number or name. `@:{'newGroup'}` inserts another message. ` | ` separates singular and plural. The full rules are in [i18n-spec.md](i18n-spec.md).

### Change a translation

1. Change only the text to the right of the colon in the JSON file.
2. Run `cargo test --workspace`. It finds missing messages and mistakes such as a misspelled `{count}`.
3. If the term is in the glossary in `docs/i18n-spec.md`, change it there too. Some tests and `scripts/verify-settings.ps1` contain exact messages; a failing test tells you which one.
4. If the README for that language mentions the text, update it. The English README is `README.md`; the others are in `docs/readme`.

The JSON files are built into the program, so you need to build and install again to see the change.

### Add a language

1. Copy `en.json`, rename it to the language code (for example `it.json` for Italian) and translate it. `ownName` is the language's own name. `settingsTitle` is also the name of the settings shortcut, so it must differ from every other language.
2. Register the language in `crates/core/src/language.rs`. The comment above `Languages` lists what to add.
3. Add a column to the glossary in `docs/i18n-spec.md`, and update the documents, tests and `scripts/verify-settings.ps1` where all languages are listed. `cargo test --workspace` points out the tests that still need changes.
4. Add `docs/readme/README.<code>.md` and link to it from the language list at the top of every README.
