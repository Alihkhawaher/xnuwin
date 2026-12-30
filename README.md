# macOS Sequoia's desktop on Windows, without a virtual machine

[![Moving pictures from the film: Finder, YouTube in Safari, QuickTime Player and a 3D game on the macOS desktop, on Windows](docs/images/desktop-film.webp)](https://github.com/alihkhawaher/xnuwin/releases/download/v0.2.0-desktop.1/macos-showcase.mp4)

**[Watch the whole film](https://github.com/alihkhawaher/xnuwin/releases/download/v0.2.0-desktop.1/macos-showcase.mp4)** (2 minutes, Full HD, with sound) ·
**[Download](https://github.com/alihkhawaher/xnuwin/releases/latest)** ·
**[Guide](docs/desktop.md)**

Apple's own desktop in a window on a Windows PC. Each Mac program runs on Windows as a program of its own, directly on the processor.

This is a fork of **[xnuwin](https://github.com/xnuwin/xnuwin)**, an open source project that has only just started. The idea and the foundation are its author's work.
This fork adds the whole desktop, and offers its changes to the author as [pull requests](https://github.com/xnuwin/xnuwin/pulls?q=is%3Apr+author%3Aalihkhawaher),
one for each topic. It is not an official release of xnuwin.

## Install

1. Download `Mac.exe` (1.2 MB) from [Releases](https://github.com/alihkhawaher/xnuwin/releases/latest) and start it.
2. Choose a folder. It gets macOS from Apple's own server (9 GB) and does the rest.

Later, the same file starts, stops and removes the Mac. It is not signed, so Windows may warn before the first start.

You need 64-bit Windows, 32 GB of free disk space (it keeps 25 GB) and 16 GB of memory. The first installation takes a while: the download, then about a quarter of an hour.
After that, the desktop is there in less than a minute.

## What it can do

- **The whole desktop:** Dock, menu bar, wallpaper, widgets, System Settings, Calendar and Calculator. The picture follows the size of the window, sharp at every size.
- **Finder:** search, Recents, tags, the Trash, undo and quick previews.
- **Sound and recording,** through the PC's own speakers and microphone.
- **3D on the graphics card:** programs that use OpenGL (2.1 and 4.1) draw on the PC's own card, fast enough for a 3D game.
- **Video:** YouTube plays in Safari with sound, and QuickTime Player shows films smoothly.
- **The internet,** through the PC's own connection.
- **Terminal:** zsh and the everyday tools, such as `top`, `ps` and `lsof`. Programs can be paused and continued.
- **Single apps, too:** each Mac window can be a Windows window of its own ([how](#single-apps-instead-of-the-desktop)).

## Screenshots

![The desktop: widgets, Terminal, Finder and the Dock](docs/images/desktop.jpg)

| | |
|---|---|
| ![Night Drive, a 3D driving game, at 59 frames a second](docs/images/night-drive.jpg) | ![Grapher turning a 3D knot, with Safari behind it](docs/images/grapher.jpg) |
| A small 3D game written for this test, at about 60 pictures a second | Apple's Grapher on the graphics card, Safari behind it |
| ![A film playing in QuickTime Player](docs/images/quicktime.jpg) | ![The installer: it asks where macOS should go, then shows what it is doing](docs/images/installer.jpg) |
| A film in QuickTime Player | The installer |

## The numbers

Measured on a Xeon E5-2699 v3 from 2014 with 128 GB of memory, an NVIDIA RTX 3060 and Windows 10, with macOS 15.8.3.

| What | Result |
|---|---|
| Start, until the desktop is there | 40 to 50 seconds |
| The 3D game | 59 to 60 pictures a second |
| YouTube in Safari, 720p60 | 56 to 58 pictures a second |
| A 720p film in QuickTime Player | 28.7 of 30 pictures a second |
| Processor, with nothing to do | less than one of 36 threads |
| Memory | 6.2 GB with the desktop open, 10.6 GB with YouTube playing |

## What does not work yet

- No Bluetooth of its own: Windows keeps the adapter.
- Finder's search does not look inside PDF and Word files.
- An app, or one of Apple's small helper programs, may still crash.
- Apple's developer tools, such as Xcode, Swift and git, are not tested.
- It was tested on one PC with one graphics card. On yours, something else may fail.

It is an experiment, not a replacement for a Mac, and it does not protect you as a Mac does: use no accounts or files in it that matter to you.
[The full list](docs/desktop.md#what-does-not-work).

## How it works

There is no virtual machine, no driver and no emulation. For each Mac program, xnuwin does what the kernel of macOS would do (system calls, messages between programs, memory,
signals) and leaves everything else to Apple's own code. Every Mac program is an ordinary Windows process that runs as you, without administrator rights. The files of the Mac are
in a folder on your disk.

[docs/internals.md](docs/internals.md) tells it in detail. For Metal, xnuwin has a separate download: [gpu/README.md](gpu/README.md). It was not tested with this fork.

## Single apps instead of the desktop

xnuwin's first way is still there: Finder, Safari or Terminal as Windows windows, each with its own taskbar button. This fork was tested with the whole desktop only. It needs the zip from
[xnuwin's releases](https://github.com/xnuwin/xnuwin/releases) or your own build, and Apple's `InstallAssistant.pkg`. In PowerShell, in the unzipped folder:

```powershell
powershell -ExecutionPolicy Bypass -File tools\install-macos.ps1 -Installer $env:USERPROFILE\Downloads\InstallAssistant.pkg
powershell -ExecutionPolicy Bypass -File tools\start-session.ps1 -Apps Finder,Safari
powershell -ExecutionPolicy Bypass -File tools\stop-session.ps1
```

![Safari on Windows in a window of its own, showing Wikipedia's article on Darwin](docs/images/safari.png)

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

The film shown in Safari is Big Buck Bunny, © Blender Foundation, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/).

[MIT licence](LICENSE), as xnuwin, except `gpu/bridge/`, which is GPL-2.0-or-later ([gpu/LICENSE](gpu/LICENSE)) and only in the separate Metal download.
