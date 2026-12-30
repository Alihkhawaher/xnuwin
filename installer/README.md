# Mac.exe, the installer

One program in Rust: it gets macOS 15.8.3 from Apple's own server, unpacks it with `xnuwin-setup.exe`, sets up the desktop, and later
starts, stops and removes the Mac. It carries xnuwin's own programs in it, and no Apple file.

```
Mac.exe                                   asks where to install; afterwards it starts the Mac
Mac.exe --to C:\Mac [--from InstallAssistant.pkg]       without questions
Mac.exe start | stop | uninstall
```

Build it on Windows, with xnuwin's programs built first into `out\`:

```
python pack.py .. ..\out payload.bin      # xnuwin's programs and scripts, compressed
cargo build --release
```

`plan.bin` says which 9 of the 15.6 GB of Apple's `InstallAssistant.pkg` are needed: places, lengths and SHA-256 of the pieces, nothing of their
content. `plan.py` makes it from a file whose checksum was checked. `out\` must also hold what is built apart from the main programs:
`xnuwin-session` and `xnuwin-mds` (`session/`), `XnuwinSound.driver` (`sound/`), `XnuwinGL.dylib` (`gl/build.sh`).
