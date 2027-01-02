# macOS Sequoia's desktop on Windows, without a virtual machine

[![Moving pictures from the film: the installer, the macOS desktop with a 3D game, and an app dropped on the app drawer, on Windows](docs/images/desktop-film.webp)](https://github.com/alihkhawaher/xnuwin/releases/download/v0.2.0-desktop.3/macos-on-windows.mp4)

**[Watch the whole film](https://github.com/alihkhawaher/xnuwin/releases/download/v0.2.0-desktop.3/macos-on-windows.mp4)** (2 minutes, Full HD, with sound) ·
**[Download](https://github.com/alihkhawaher/xnuwin/releases/latest)** ·
**[Guide](docs/desktop.md)**

Apple's own desktop in a window on a Windows PC. Each Mac program runs on Windows as a program of its own, directly on the processor.

This is a fork of **[xnuwin](https://github.com/xnuwin/xnuwin)**, an open source project that has only just started. The idea and the foundation are its author's work.
This fork adds the whole desktop, and offers its changes to the author as [pull requests](https://github.com/xnuwin/xnuwin/pulls?q=is%3Apr+author%3Aalihkhawaher),
one for each topic. It is not an official release of xnuwin.

## Install

![The installer: where the Mac should go, and which icons you want](docs/images/installer.png)

1. Download `Mac.exe` from [Releases](https://github.com/alihkhawaher/xnuwin/releases/latest) and start it.
2. Choose a folder and the icons you want. It gets macOS from Apple's own server (9 GB) and does the rest.

It is not signed, so Windows may warn before the first start. You need 64-bit Windows, 32 GB of free disk space (it keeps 26 GB) and 12 GB of memory or more.
The first installation takes a while: the download, then 15 to 25 minutes. "Show details" tells what it is doing. (In the picture macOS comes from a copy on the same PC, so the download looks faster than yours will be.)

## Two ways to use it

| `Mac.exe`: the whole Mac | `Mac Apps.exe`: the app drawer |
|---|---|
| ![The launcher while it opens an app](docs/images/launcher.png) | ![The app drawer with the Mac's apps and a search field](docs/images/drawer.png) |
| The desktop with Dock, Finder and widgets, in one window | One click opens an app in a Windows window of its own, without the desktop |

![Safari and Calculator as ordinary windows on the Windows desktop](docs/images/single-apps.png)

Both open the same Mac with the same files, one at a time. A right click on an app in the drawer puts an icon of its own on the Windows desktop or in the Start menu.

### Add an app: drop it on the drawer

![An app's disk image is dropped on the drawer, a bar shows the progress, and the new app appears](docs/images/drawer-install.webp)

Works with `.dmg`, `.zip`, `.xip` and `.app`. Packages (`.pkg`) do not work this way yet.

## What it can do

- **The whole desktop:** Dock, menu bar, wallpaper, widgets, System Settings, Calendar, Reminders, Clock and Calculator. The picture follows the size of the window, sharp at every size.
- **Finder:** search, Recents, tags, the Trash, undo and quick previews.
- **Sound and recording,** through the PC's own speakers and microphone.
- **3D on the graphics card:** programs that use OpenGL (2.1 and 4.1) draw on the PC's own card, fast enough for a 3D game.
- **Video:** QuickTime Player shows films smoothly. YouTube plays smoothly in Safari, with sound.
- **The internet,** through the PC's own connection.
- **Terminal:** zsh and the everyday tools, such as `top`, `ps` and `lsof`. Programs can be paused and continued.
- **Single apps, too:** each Mac window can be a Windows window of its own, opened from [the app drawer](#two-ways-to-use-it).

## Screenshots

![The desktop: widgets, Safari, Reminders and the Dock](docs/images/desktop.jpg)

| | |
|---|---|
| ![Night Drive, a 3D driving game, at 59 frames a second](docs/images/night-drive.jpg) | ![Grapher turning a 3D knot, with Safari behind it](docs/images/grapher.jpg) |
| A small 3D game written for this test, at about 60 pictures a second | Apple's Grapher on the graphics card, Safari behind it |
| ![A film playing in QuickTime Player](docs/images/quicktime.jpg) | ![A picture opened from Finder with the space bar](docs/images/finder.jpg) |
| A film in QuickTime Player | A picture opened from Finder with the space bar |

## The numbers

Measured on a Xeon E5-2699 v3 from 2014 with 128 GB of memory, an NVIDIA RTX 3060 and Windows 10, with macOS 15.8.3.

| What | Result |
|---|---|
| Start, until the desktop is there | 23 to 25 seconds; 33 with the PC busy |
| The 3D game | 59 to 60 pictures a second |
| YouTube in Safari | 0.4 % of the pictures lost at 480p (30 a second), 1.5 % at 1080p (60 a second), by YouTube's own count |
| A 720p film in QuickTime Player | 28 to 30 of 30 pictures a second |
| Processor, with nothing to do | less than one of 36 threads |
| On a clean Windows with 8 GB, no graphics card | installed in 10.5 minutes; in use, Windows included: 3.6 GB when the desktop is there, 5.0 GB a minute and a half later, 6.4 GB with TextEdit and Safari. A single app (Calculator): 2.5 GB |
| Memory, in a clean Windows with 12 GB | 3.6 GB in use with the desktop open, Windows itself included (5.6 GB right after the installation). Safari and Calculator as single apps: 4.1 GB |

## What does not work yet

- No Bluetooth of its own: Windows keeps the adapter.
- Finder's search does not look inside PDF and Word files.
- Glass effects (widgets, the Dock, some web pages) are plain grey: macOS draws them so without a graphics card of its own.
- An app, or one of Apple's small helper programs, may still crash.
- Xcode 16.4 built and ran Mac apps in our tests, in one Mac that had been in use for a while. Its debugger does not work. The iPhone and Watch simulators do not work in this download yet.
- It was tested on one PC with one graphics card, and in a clean Windows without one. On yours, something else may fail.

It is an experiment, not a replacement for a Mac, and it does not protect you as a Mac does: use no accounts or files in it that matter to you.
[The full list](docs/desktop.md#what-does-not-work).

## How it works

There is no virtual machine, no driver and no emulation. For each Mac program, xnuwin does what the kernel of macOS would do (system calls, messages between programs, memory,
signals) and leaves everything else to Apple's own code. Every Mac program is an ordinary Windows process that runs as you, without administrator rights. The files of the Mac are
in a folder on your disk.

[docs/internals.md](docs/internals.md) tells it in detail. For Metal, xnuwin has a separate download: [gpu/README.md](gpu/README.md). It was not tested with this fork.

## Build it yourself

With [Docker](https://www.docker.com/), in a clone of this repository. No Apple file is needed:

```powershell
docker run --rm -v "${PWD}:/src" -w /src mstorsjo/llvm-mingw:latest sh build.sh
```

The programs land in `out\`, where the scripts look for them. For `Mac.exe` see [installer/README.md](installer/README.md).

| Folder | What |
|---|---|
| `loader/` | `xnuwin.exe`, one per Mac process: maps the program and serves its system calls |
| `server/` | `xnuwin-server.exe`: messages between programs, the Mac's volumes, devices, host names |
| `display/` | `xnuwin-display.exe`: the screen, or each window as its own Windows window |
| `gl/`, `sound/` | OpenGL on the PC's graphics card, and the sound driver |
| `installer/` | `Mac.exe`, written in Rust |
| `setup/`, `prep/` | the steps of the installation |
| `session/`, `helper/`, `hid/` | small Mac programs of xnuwin's own: login, search, host names, keyboard and pointer |
| `gpu/` | Metal, a separate download |
| `tools/`, `test/`, `docs/` | scripts, tests, and how it all works |

## Legal

There is no Apple code here and none in the downloads: macOS comes from Apple's own server, to your computer. Apple's licence allows macOS only on Apple computers.
Whether you may use it is yours to check. This is research, and it is not sold.

The film shown in Safari in the older pictures is Big Buck Bunny, © Blender Foundation, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/).
The web pages in the film and pictures are Wikipedia's, by its authors, [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).

[MIT licence](LICENSE), as xnuwin, except `gpu/bridge/`, which is GPL-2.0-or-later ([gpu/LICENSE](gpu/LICENSE)) and only in the separate Metal download.
