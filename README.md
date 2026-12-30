# TaskbarPop

**English** · [繁體中文](docs/readme/README.zh-Hant.md) · [简体中文](docs/readme/README.zh-Hans.md) · [日本語](docs/readme/README.ja.md) · [한국어](docs/readme/README.ko.md) · [Español](docs/readme/README.es.md) · [Português (Brasil)](docs/readme/README.pt-BR.md) · [Français](docs/readme/README.fr.md) · [Deutsch](docs/readme/README.de.md)

Group your taskbar apps. Click a group icon and its apps pop up above it in an arc or a grid.

<img src="docs/images/demo.gif" width="720" alt="Three taskbar groups opening one after another">

- **Less clutter.** One taskbar icon holds up to 12 apps, files, folders or websites.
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

- **To turn this off:** open the settings window, choose “General” and turn off “Update automatically”. TaskbarPop then doesn't check for updates on its own. For everything it connects to, see [Privacy and connections](#privacy-and-connections).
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
| Launch an open app again | Right-click it and choose “Open new window”, hold Shift and click it, or middle-click it. |
| Choose one of an app's windows | Right-click the app and choose the window at the top of the menu. The windows are listed when the app has two or more, up to 9, with the one you used last first. |
| Run an app as administrator | Right-click it and choose “Run as administrator”. To do this every time, choose “Always run as administrator”, or select the shield next to the app in settings. Windows may still ask you to confirm. Only apps that support it have these options. |
| Change the layout | Open the settings window, choose “Appearance”, then choose “Arc” or “Grid” under “Layout”. It applies to all groups. |
| Change the style | Right-click an app in an open group and choose “Circles”, “Shared plate” or “Icons only”. |
| Open settings | Click the TaskbarPop icon at the right end of the taskbar, or open TaskbarPop from the Start menu. |
| Exit | Right-click the TaskbarPop icon at the right end of the taskbar and choose “Exit”. Clicking any group starts it again. |

A small dot below an app means it has a window open. If it has more than one, you go back to the one you used last, and clicking again goes through the others in turn. Two windows show two dots, and three or more show three. An app that only has an icon at the right end of the taskbar, with no window, has no dot. Clicking it launches it as usual.

Hotkeys work only while TaskbarPop is running, so it's best to turn on “Start with Windows”. A group that isn't on the taskbar opens at the bottom centre of the screen that the mouse pointer is on. On keyboards with an AltGr key, AltGr is the same as Ctrl+Alt, so a hotkey such as Ctrl+Alt+Q can stop you typing the character that AltGr+Q makes.

## Settings

<img src="docs/images/settings.png" width="700" alt="The Groups page of the settings window">

Changes are saved automatically and apply the next time you open a group.

- **Groups:** add, rename and delete groups. Add, remove and reorder apps. You can also drag files and shortcuts into a group. Click the icon of a group or an app to use your own image: PNG, JPG, BMP, ICO, or the icon of a program or shortcut. Choose “Add website…” to add a website: the name and icon are optional, and without an icon TaskbarPop tries to use the website's icon. Items that can't be found are marked, and you can choose “Locate…” to point them to the new place. To give a group a hotkey, click the small “Hotkey” button below the group's name. In the box that opens, click the field and press the keys you want, for example Ctrl+Alt+1. The hotkey is saved right away; press Esc to cancel. The button then shows the hotkey. To turn the hotkey off without losing it, click the button and clear “Enable hotkey”. Letters and digits need two of Ctrl, Alt and Shift, and F1 to F12 need Ctrl or Alt. Alt+F4 and the Windows key can't be used.
- **Appearance:** choose the layout, style, animation and theme, with a live preview.
- **General:** choose the language, whether TaskbarPop starts with Windows, whether clicking an open app switches to its window and whether TaskbarPop updates automatically. Four switches change how an open group behaves: “Close when the pointer leaves” (off unless you turn it on), “Show app names”, “Show dots for running apps” and “Show the new-window tip”. Under “Problem reports” you can open the log file, copy diagnostic info and report a problem.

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

TaskbarPop backs up `groups.json` to `%USERPROFILE%\.taskbarpop\backups` before the settings window changes it. Comments and formatting in the file are lost when the settings window changes it.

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

| Item | Measured |
|---|---|
| Memory in the background | 2.2 MB in the “Memory” column of Task Manager (14.8 MB of private bytes) |
| CPU when idle | 0% (0 ms of processor time in 60 seconds) |
| Installer | 6.9 MB |
| Installed | 26.9 MB, including the uninstaller |

Measured with version 2.0.0 after 13 hours in the background, on Windows 11 26H2 (build 26300.10251) with an Intel Core i9-10900KF and 64 GB of memory. Your numbers may differ. The settings window is a separate program that only runs while it's open, so it isn't counted. To measure on your own PC, run `pwsh scripts\measure.ps1` from the source code.

## Privacy and connections

TaskbarPop doesn't collect any data. There are no accounts, no usage statistics and no ads. It goes online in only two cases:

- **Updates.** It connects to GitHub once a day to look for a new version, and also when you choose “Check for updates”. To stop the daily check, open the settings window, choose “General” and turn off “Update automatically”.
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
