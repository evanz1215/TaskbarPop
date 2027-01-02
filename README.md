# TaskbarPop

**English** · [繁體中文](docs/readme/README.zh-Hant.md) · [简体中文](docs/readme/README.zh-Hans.md) · [日本語](docs/readme/README.ja.md) · [한국어](docs/readme/README.ko.md) · [Español](docs/readme/README.es.md) · [Português (Brasil)](docs/readme/README.pt-BR.md) · [Français](docs/readme/README.fr.md) · [Deutsch](docs/readme/README.de.md)

Keep a dozen apps within reach without filling up your taskbar. TaskbarPop puts them into a few group icons: click one and its apps pop up above it, ready to open, switch to or drag files onto.

<img src="docs/images/demo.gif" width="720" alt="Opening a group, adding a file from the desktop, reordering icons, opening a file with an app, switching to an open window, and the grid layout">

*In order: open a group, drag a file in from the desktop, reorder by dragging, drop a file on an app to open it, switch to a window that's already open, and the grid layout. The desktop is an illustration; the groups are drawn by TaskbarPop itself.*

<img src="docs/images/before-after.png" width="732" alt="Before and after: twelve app icons on the taskbar, and the same apps in three groups">

*Top: 12 apps, 12 icons. Bottom: the same 12 apps in three groups, with one group open.*

- **Less clutter.** One taskbar icon holds up to 12 apps, files, folders or websites.
- **Drag and drop.** Drag files in from the desktop, drag icons to reorder them, or drop a file on an app to open it.
- **Quick to set up.** The first run finds common apps on your PC and suggests groups.
- **Back to your windows.** Apps that are already open have a small dot below them. Click one to go back to its window.
- **Your look.** Two layouts, three styles, three animations, and light or dark theme.
- **9 languages.** It follows your Windows display language, or you can choose one.

<img src="docs/images/styles.png" width="732" alt="The three styles: Circles, Shared plate and Icons only">

*Styles, left to right: Circles, Shared plate, Icons only.*

## Install

You need 64-bit Windows 11 or Windows 10 (version 22H2), with the taskbar at the bottom of the screen. You don't need administrator rights or any other software.

1. Download `TaskbarPop-Setup-x.y.z.exe` from the [latest release](../../releases/latest) and run it.
2. The installer isn't signed, so Windows may show “Windows protected your PC”. If you trust where the file came from, choose “More info”, then “Run anyway”.
3. The last page has two options: “Create a desktop shortcut” and “Launch TaskbarPop”. Clear the ones you don't want.

The first time TaskbarPop opens, it takes you through three steps:

1. **Choose apps for your groups.** Each category you select becomes a group. You can change everything later.
2. **Put your groups on the taskbar.** Choose “Put on taskbar” for each group, then “Yes” if Windows asks.
3. **Start with Windows.** Turn this on to make the first click after startup fast.

You can skip the last two and do them later in the settings window.

TaskbarPop keeps running in the background and shows a blue icon with three white dots at the right end of the taskbar. Windows may hide it under “^”. Drag it out if you want to see it all the time.

## Updates

TaskbarPop connects to GitHub once a day to look for a new version. It downloads the new version and installs it once you've been away from the PC for 5 minutes and no full-screen app is open. Your groups, settings and pinned icons stay as they are. On a metered connection, it doesn't check or download on its own.

- **To turn this off:** open the settings window, choose “About” and turn off “Update automatically”. TaskbarPop then doesn't check for updates on its own. For everything it connects to, see [Privacy and connections](#privacy-and-connections).
- **To update right away:** choose “Check for updates” on the same page, then “Update now”. This also works when automatic updates are off.
- **To update by hand:** download the installer from the [latest release](../../releases/latest) and run it. Do this once if you have version 1.0.0, which can't update itself. It also repairs TaskbarPop if the PC lost power during an update.

## Put a group on the taskbar

Open TaskbarPop from the Start menu, select a group and turn on “Show on taskbar”. Choose “Yes” if Windows asks. Do this once for each group.

- **Windows doesn't ask:** Windows 10 never does. On Windows 11, check that Windows notifications are on. If you chose “No” before, you may need to restart your PC first.
- **To take a group off the taskbar:** right-click its icon and choose “Unpin from taskbar”. On Windows 10 you can also clear the checkbox. Windows 11 doesn't let programs unpin icons, so clearing it there has no effect.
- **Start menu shortcuts:** pinned groups also appear in the `TaskbarPop` folder of the Start menu. Windows needs these shortcuts, so please keep them.
- **There's no “Show on taskbar” checkbox:** your version of Windows doesn't support it. Open `%USERPROFILE%\.taskbarpop\shortcuts`, Shift + right-click the group's shortcut and choose “Pin to taskbar”.

## Use

| Goal | How |
|---|---|
| Open or close a group | Click its icon. Esc or a click anywhere else also closes it. |
| Open a group with the keyboard | Press the group's hotkey, for example Ctrl+Alt+1. The first app is selected, so you can use the Left and Right keys and Enter right away. Press the hotkey again to close the group. You set the hotkey on the “Groups” page of the settings window. |
| Open an app | Click it, or select it with the Left and Right keys and press Enter. In the grid layout, the Up and Down keys move between rows. If the app is already open, this switches to its window. |
| Open an app with one key | In an open group, press 1 to 9 for the first nine apps, or 0 for the tenth. The number pad works too. With Shift held, this launches the app again even if it's already open. |
| Open everything in a group | Press Ctrl+Enter in the open group, or right-click an app and choose “Open all”. Apps that already have a window open are skipped. Files, folders and websites always open. |
| Launch an open app again | Right-click it and choose “Open new window”, hold Shift and click it, or middle-click it. |
| Choose one of an app's windows | Right-click the app and choose the window at the top of the menu. The windows are listed when the app has two or more, up to 9, with the one you used last first. |
| Run an app as administrator | Right-click it and choose “Run as administrator”. To do this every time, choose “Always run as administrator”, or select the shield next to the app in settings. Windows may still ask you to confirm. Only apps that support it have these options. |
| Add something to a group | Open the group, then drag files, folders or shortcuts from the desktop or File Explorer into an empty spot in it. Your files stay where they are. |
| Open a file with an app | Open the group, then drag the file from the desktop or File Explorer onto the app. Shortcuts, programs and folders are added to the group instead. |
| Reorder apps | Drag an icon to its new place in the open group. |
| Move an app to another group | Drag its icon onto the other group's icon on the taskbar. That group must be pinned and visible there. |
| Change the layout | Open the settings window, choose “Appearance”, then choose “Arc” or “Grid” under “Layout”. It applies to all groups. |
| Change the style | Right-click an app in an open group and choose “Circles”, “Shared plate” or “Icons only”. |
| Open settings | Click the TaskbarPop icon at the right end of the taskbar, or open TaskbarPop from the Start menu. |
| Exit | Right-click the TaskbarPop icon at the right end of the taskbar and choose “Exit”. Clicking any group starts it again. |

While you drag, a label next to the pointer says what happens when you let go. Nothing changes until then. To cancel, press Esc or let go anywhere else.

A small dot below an app means it has a window open. If it has more than one, you go back to the one you used last, and clicking again goes through the others in turn. Two windows show two dots, and three or more show three. An app that only has an icon at the right end of the taskbar, with no window, has no dot. Clicking it launches it as usual.

Hotkeys work only while TaskbarPop is running, so it's best to turn on “Start with Windows”. A group that isn't on the taskbar opens at the bottom centre of the screen that the mouse pointer is on. On keyboards with an AltGr key, AltGr is the same as Ctrl+Alt, so a hotkey such as Ctrl+Alt+Q can stop you typing the character that AltGr+Q makes.

## Settings

<img src="docs/images/settings.png" width="700" alt="The Groups page of the settings window">

Changes are saved automatically and apply the next time you open a group.

- **Groups:** add, rename and delete groups. Add, remove and reorder apps. You can also drag files and shortcuts into a group. Click the icon of a group or an app to use your own image: PNG, JPG, BMP, ICO, or the icon of a program or shortcut. Choose “Add website…” to add a website: the name and icon are optional, and without an icon TaskbarPop tries to use the website's icon. Items that can't be found are marked, and you can choose “Locate…” to point them to the new place. To give a group a hotkey, click the small “Hotkey” button below the group's name. In the box that opens, click the field and press the keys you want, for example Ctrl+Alt+1. The hotkey is saved right away; press Esc to cancel. The button then shows the hotkey. To turn the hotkey off without losing it, click the button and clear “Enable hotkey”. Letters and digits need two of Ctrl, Alt and Shift, and F1 to F12 need Ctrl or Alt. Alt+F4 and the Windows key can't be used.
- **Appearance:** choose the layout, style, animation and theme, with a live preview.
- **General:** choose the language, whether TaskbarPop starts with Windows and whether clicking an open app switches to its window. Four switches change how an open group behaves: “Close when the pointer leaves” (off unless you turn it on), “Show app names”, “Show dots for running apps” and “Show the new-window tip”.
- **Backup and transfer:** at the bottom of the “General” page, choose “Export…” to save your groups, settings and custom icons to one file. On another PC, or to go back to an earlier state, choose “Import…”. TaskbarPop shows what the file contains first, and then replaces all of your current groups and settings; it doesn't merge them. It backs up the current ones, and you can choose “Undo” for 30 seconds. “Update automatically” isn't part of the file, so each PC keeps its own setting. “Always run as administrator” is only kept if you select it when importing. Groups that have a different name or aren't in the file need to be pinned to the taskbar again.
- **About:** see the version, check for updates and choose whether TaskbarPop updates automatically. Under “Problem reports” you can open the log file, copy diagnostic info and report a problem. You can also open the GitHub project page and the license.

If you rename a group that is already pinned, unpin it and pin it again to update its name on the taskbar.

## Edit the settings files

You can also edit your groups as text in `%USERPROFILE%\.taskbarpop\groups.json`:

```json
{
  "groups": [
    {
      "id": "dev",
      "name": "Development",
      "items": [
        { "name": "VS Code", "appId": "Microsoft.VisualStudioCode" },
        { "name": "My projects", "path": "%USERPROFILE%\\repos" },
        { "name": "GitHub", "path": "https://github.com" }
      ]
    }
  ]
}
```

- `id`: lowercase letters, digits and hyphens, up to 32 characters. Don't change it after you pin the group.
- `name`: the name you see. It is also the name of the shortcut.
- `items`: up to 12. Give each one either an `appId` or a `path`. The `path` can be a program, file, folder, shortcut or web address. Write each backslash as `\\`.
- `admin`: optional, in an item. `true` always runs that app as administrator.
- `icon`: added to a group or an item when you choose your own image in settings. It is the name of a file in `%USERPROFILE%\.taskbarpop\custom-icons`. Remove it to go back to the original icon.
- `hotkey`: optional, in a group. It is the hotkey that opens the group, such as `"Ctrl+Alt+1"`. It follows the same rules as in settings, and a hotkey that doesn't follow them is ignored. If two groups have the same hotkey, only the first one gets it.
- `hotkeyOff`: optional, in a group. `true` turns the group's hotkey off but keeps it in the file. Another group can then use the same hotkey.

To find an `appId`, replace `code` with part of the app's name:

```powershell
Get-StartApps code
```

Changes to apps show the next time you open the group. After you add, delete or rename a group, run this to update the shortcuts, then pin any new groups:

```powershell
& "$env:USERPROFILE\.taskbarpop\app\TaskbarPop.exe" --install
```

A hotkey you add or change here works after you open any group or restart TaskbarPop.

TaskbarPop backs up `groups.json` to `%USERPROFILE%\.taskbarpop\backups`. Both the settings window and dragging in an open group change this file. The settings window backs it up before its first change. Dragging backs it up before the first change of the day, and again if the file was changed elsewhere in between. The 10 most recent backups are kept, along with the original file. Comments and formatting in the file are lost when TaskbarPop changes it.

Layout, style, animation, theme, language, what clicking an open app does, the four switches for open groups and automatic updates are in `settings.json` in the same folder:

| Setting | Values |
|---|---|
| `layout` | `arc`, `grid` |
| `style` | `circle`, `fan`, `bare` |
| `feel` | `smooth`, `soft`, `bouncy` |
| `theme` | `system`, `light`, `dark` |
| `language` | `system`, `en`, `zh-Hant`, `zh-Hans`, `ja`, `ko`, `es`, `pt-BR`, `fr`, `de` |
| `whenRunning` | `switch`, `launch` |
| `collapseOnLeave` | `on`, `off` |
| `showNames` | `on`, `off` |
| `showDots` | `on`, `off` |
| `showHint` | `on`, `off` |
| `autoUpdate` | `on`, `off` |

## Size and resources

| Item | Measured (version 2.6.0) |
|---|---|
| Memory in the background | 10.6 MB in the “Memory” column of Task Manager (14.0 MB of private bytes), measured with version 2.5.0 |
| CPU when idle | 0% (0 ms of processor time in 60 seconds) |
| Installer | 7.3 MB |
| Installed | 28.5 MB, including the uninstaller |

Measured with version 2.6.0, except for the memory, which was measured with version 2.5.0 after 6 minutes in the background. The PC ran Windows 11 26H2 (build 26300.10251) with an Intel Core i9-10900KF and 32 GB of memory (64 GB when the memory use was measured). Your numbers may differ. The settings window is a separate program that only runs while it's open, so it isn't counted. To measure on your own PC, run `pwsh scripts\measure.ps1` from the source code.

## Compared with other tools

From each tool's official page, plus the release notes of Taskbar Groups, checked on December 30, 2026: [Taskbar Groups](https://github.com/tjackenpacken/taskbar-groups), [Stacky](https://github.com/pawelt/stacky) and [Start11](https://www.stardock.com/products/start11/). “Not mentioned” means those sources don't say, not that the feature is missing.

| Feature | TaskbarPop | Taskbar Groups | Stacky | Start11 |
|---|---|---|---|---|
| Price and license | Free, MIT | Free, MIT | Free, Apache-2.0 | Paid, commercial |
| Release status | [Latest release](../../releases/latest) | Latest is v0.2.0.0, a pre-release | No longer maintained | Latest is v3 |
| Windows versions | 11 and 10 (22H2), 64-bit | Not mentioned | Not mentioned | 11 and 10 |
| How it works | Group icons on the Windows taskbar open in an arc or a grid | A shortcut pinned to the taskbar opens a group | A folder of shortcuts becomes a menu on the taskbar | Replaces the Start menu and customizes the taskbar; Alt + drag groups taskbar apps |
| What a group can hold | Up to 12 apps, files, folders, shortcuts and websites | Apps, folders, .lnk shortcuts and Steam games | Shortcuts | Taskbar apps; a pinned group can launch several apps with one click |
| Hotkey to open a group | Yes | Not mentioned | Not mentioned | Not mentioned |
| Keys in an open group | Arrow keys and Enter; 1–0 open items, Ctrl+Enter opens all that aren't open yet | 1–0 open items, Ctrl+Enter opens all | Not mentioned | Not mentioned |
| Switch to a window that's already open | Yes | Not mentioned | Not mentioned | Not mentioned |
| Custom icons | PNG, JPG, BMP, ICO, or the icon of a program or shortcut | PNG, JPG, ICO, EXE, LNK | Not mentioned | Not mentioned |
| Automatic updates | Yes, can be turned off | Not mentioned | Not mentioned | Not mentioned |
| Interface languages | 9 | Not mentioned | Not mentioned | 9 |
| Taskbar position | Bottom of the screen only | Also vertical and top | Not mentioned | Also vertical |
| Digitally signed installer | No, not yet | Not mentioned | Not mentioned | Not mentioned |

## Privacy and connections

TaskbarPop doesn't collect any data. There are no accounts, no usage statistics and no ads. It goes online in only two cases:

- **Updates.** It connects to GitHub once a day to look for a new version, and also when you choose “Check for updates”. To stop the daily check, open the settings window, choose “About” and turn off “Update automatically”.
- **Website icons.** When you add a website with “Add website…” and don't choose an icon, it asks that website once for its icon (`/favicon.ico`). If the website redirects, it follows the redirect to where it points, up to 3 times. It sends no cookies and doesn't read the page. If you choose your own icon, it doesn't connect.

Your groups, settings and icons are stored only on your PC, in `%USERPROFILE%\.taskbarpop`. “Copy diagnostic info” only copies text to the clipboard. Nothing is sent unless you paste it somewhere yourself.

## Uninstall

1. Right-click each group on the taskbar and choose “Unpin from taskbar”.
2. In Windows, open Settings → Apps → Installed apps (“Apps & features” on Windows 10), find TaskbarPop and choose “Uninstall”.

Your groups and settings stay in `%USERPROFILE%\.taskbarpop` in case you install again. Delete that folder if you don't want them.

## Development

See [Development](docs/development.md) to build, test or translate TaskbarPop.

## License

TaskbarPop is available under the [MIT License](LICENSE).
