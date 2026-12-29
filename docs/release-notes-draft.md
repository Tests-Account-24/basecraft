# BaseCraft 0.1.0 (draft release notes)

*Draft for the first release. Not published.*

BaseCraft is an independent, open-source (MIT) desktop database written in
Rust. You design tables, relationships, layouts, calculations and scripts, and
work with records in Browse, Find, Layout and Preview modes. It reads and
writes FileMaker `.fmp12` files, and FileMaker Pro 26 opens the files it
writes.

BaseCraft is not affiliated with, endorsed by or sponsored by Claris
International Inc. FileMaker is a trademark of Claris International Inc.
BaseCraft contains no Claris code, binaries, artwork, themes, templates or
documentation text.

This is an early version. What works and what does not is measured in
[USABILITY.md](USABILITY.md) (65 of 87 user capabilities usable from the UI)
and [COVERAGE.md](COVERAGE.md). The full list of changes is in
[CHANGELOG.md](../CHANGELOG.md).

## Install

Download the file for your system from the release's assets and check it
against `SHA256SUMS.txt` (`sha256sum -c SHA256SUMS.txt --ignore-missing` on
Linux, `shasum -a 256 <file>` on macOS, `Get-FileHash <file>` in PowerShell).
Every package holds the app (`basecraft`) and the command line
(`basecraft-cli`). The builds are not code-signed.

**Windows 10 and 11 (x64, arm64)**

- `basecraft-0.1.0-windows-<arch>.msi`: installs to Program Files, adds a
  Start menu entry and is offered in « Open with » for `.fmp12` files.
- `basecraft-0.1.0-windows-<arch>-portable.zip`: unzip and run
  `basecraft.exe`.
- SmartScreen may warn about an unknown publisher: More info › Run anyway.
  Web viewers use the WebView2 runtime that Windows 10 and 11 already have.

**macOS 11 or later (Apple silicon and Intel)**

- `basecraft-0.1.0-macos-universal.dmg`: drag BaseCraft to Applications.
- The app is not notarized: the first time, Control-click it › Open (or run
  `xattr -dr com.apple.quarantine /Applications/BaseCraft.app`).
- The command line is at `BaseCraft.app/Contents/MacOS/basecraft-cli`.

**Linux (x86_64, aarch64)**

- `basecraft-0.1.0-linux-<arch>.deb`: `sudo apt install ./basecraft-0.1.0-linux-<arch>.deb`.
- `basecraft-0.1.0-linux-<arch>.AppImage`: `chmod +x` it and run it.
- `basecraft-0.1.0-linux-<arch>.tar.gz`: unpack and run `basecraft`.
- The AppImage and the tar.gz need WebKitGTK 4.1 (`libwebkit2gtk-4.1-0` on
  Debian and Ubuntu, `webkit2gtk4.1` on Fedora). Web viewers need an X11 or
  XWayland window: `env -u WAYLAND_DISPLAY basecraft`.

**Web**

- https://ripleyxlr8.github.io/basecraft/ runs in the browser, nothing to
  install; files stay on your machine.

## Known limitations

- No sharing or hosting of files. A file on FileMaker Server can be used
  through the server's Data API only.
- Printing makes a PDF and hands it to the system's viewer, which prints it.
- No AI or model functions and no AI script steps; they return FileMaker's
  "not available" error. No native plug-ins.
- Some dialogs are partial: External Data Sources, Manage Containers' Transfer
  Data, parts of Custom Menus, themes and text formatting in Layout mode.
- Encrypting a plain file from the app is not supported; external-server and
  OAuth accounts cannot log in.
- Back up your files before opening them in BaseCraft: it saves changes into
  the open file at once, as FileMaker does.

The ranked list of gaps is [GAPS.md](GAPS.md).

## Reporting issues

Open an issue at https://github.com/ripleyXLR8/basecraft/issues with the
BaseCraft version (Help › About BaseCraft), your system, the steps to
reproduce, and what you expected.

Issues and their attachments are public. Do not attach confidential or
personal files: reproduce the problem on a small file made for the purpose
(`basecraft-cli` can build one) and remove any private data before you attach
it.
