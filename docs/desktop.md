# The whole macOS desktop in one window

The menu bar, the Dock, widgets, wallpaper, Finder and the apps, with sound and with OpenGL on the PC's graphics card,
in one Windows window that you can resize. (`tools\start-session.ps1`, each Mac window as a Windows window, is still there.)

## Install

You need 64-bit Windows, 32 GB of free disk space (it keeps 26 GB) and 12 GB of RAM or more. We test macOS Sequoia 15.8.3 (24H241) on Windows 10 22H2.

Start `Mac.exe`. It asks where to install, gets the parts it needs from Apple's own server (9 GB, each part checked) and sets up the desktop.
If you have Apple's `InstallAssistant.pkg` of 15.8.3 already, choose it there and nothing is downloaded. Stopped halfway, it goes on from there.

The installer asks which icons you would like: Mac (the whole desktop), Mac Apps (next section), or both. Both open the same Mac.

Afterwards `Mac.exe` starts the Mac; `Mac.exe stop` stops it and `Mac.exe uninstall` removes it, with the files you made in it.

By hand, with the scripts, in PowerShell in the unzipped folder:

```powershell
powershell -ExecutionPolicy Bypass -File tools\install-macos.ps1 -Installer $env:USERPROFILE\Downloads\InstallAssistant.pkg
powershell -ExecutionPolicy Bypass -File tools\setup-desktop.ps1
powershell -ExecutionPolicy Bypass -File tools\start-desktop.ps1
powershell -ExecutionPolicy Bypass -File tools\stop-session.ps1
```

This needs about 40 GB while it runs. With another place, give every script the same `-Root`.

## Single apps

Without the Mac's desktop, Dock and Finder: `Mac Apps.exe` is an app drawer with all the Mac's apps and a search field. One click opens an app
in a Windows window of its own. The app's menus are in a strip above its window. When the last app is closed, all of macOS stops.
A right click on an app gives it a shortcut of its own on the desktop or in the Start menu. "The Whole Mac" opens the desktop, for
installing something or changing settings; only one of the two runs at a time, so it asks before it closes open single apps.

| Command | What it does |
|---|---|
| `"Mac Apps.exe"` | the app drawer |
| `Mac.exe app /System/Applications/Chess.app` | opens one app (this is what the drawer and a shortcut run) |
| `Mac.exe shortcuts Chess,TextEdit` | shortcuts on the Windows desktop for these apps, and for no others |
| `Mac.exe add Some.dmg` | puts a downloaded Mac app into the Mac, from a `.dmg`, `.zip`, `.xip` or `.app` (see below) |
| `Mac.exe slim` | cuts out of the installed system what only Apple's computers use, 4 GB (a new installation does it by itself) |

The first app takes nearly as long as the whole desktop's start, because the same base of macOS comes up; the next ones take a few seconds.
The Windows key is the Mac's Command key: Windows+Q ends an app.

### Add an app

Drop the downloaded file on the app drawer, or choose it with "Add an App...". A bar shows how far it is, "Stop" takes away what was unpacked, and at the end
the new app is chosen in the list. The desktop is not needed.

| File | |
|---|---|
| `.dmg` | plain and compressed images, HFS+ and APFS; not one with a password, nor one that asks for an agreement before it opens |
| `.zip`, `.app` | yes |
| `.xip` | Xcode: Apple's signature and checksum are checked first |
| `.pkg` | no: it runs programs of its own in the Mac. Open it on the whole desktop |

### Known

- Mac windows can only be on the main monitor.
- The strip with the menus is wider than a small window.
- An app without a close button (Stickies) ends with Windows+Q, not with Windows' own Close.

## Settings

| Setting | What it does |
|---|---|
| `-Mode fit`, `full`, `1440x900` | the window's size; `fit` follows the window when you resize it |
| `-Retina` | twice the pixels, for a sharp screen with a high resolution |
| `-Apps Finder,Terminal` | what opens at the start |
| `$env:XNUWIN_PROCESS_GB = '12'` | the most memory one Mac program may take (0: no limit) |
| `$env:XNUWIN_NCPU = '12'` | tells macOS of fewer processors than the PC has |
| `$env:XNUWIN_GL = '0'` | OpenGL on the processor instead of the graphics card |
| `$env:XNUWIN_SOUND = '0'` | no sound, played or recorded |

## What does not work

- Finder's search finds names, kinds, dates, sizes, tags and the text of plain-text files, not text in PDF or Word files.
- No Bluetooth of its own: Windows keeps the adapter.
- Moving wallpapers (Sequoia too) leave a white desktop. Pictures, colours and Sonoma work.
- The picture stands still while you drag the window's edge.
- `git`, `clang` and Swift are only Apple's placeholders until Xcode is added. Xcode 16.4 builds and runs Mac apps here; its debugger does not work, and neither do the iPhone and Watch simulators.
- An app or one of Apple's helpers may crash. `nslookup` hangs.
- OpenGL was only tried with an NVIDIA card (RTX 3060). Metal is xnuwin's own separate download; we did not test it with this build.

It does not protect you as a Mac does: use no accounts or files in it that matter to you.
