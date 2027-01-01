# Using BaseCraft

Details that the [README](../README.md) leaves out. The command line has its own page: [CLI.md](CLI.md).

## Protected and encrypted files

- **Encrypted files** (encryption at rest) open with their encryption password (the
  app asks for it; `basecraft-cli` reads `BASECRAFT_ENCRYPTION_PASSWORD` or, with
  `--encryption-password`, stdin) and are saved encrypted again with the same
  password; File › Save a Copy Without Encryption writes a decrypted copy. Encrypting
  a plain file from the app, and AES-128 files (which FileMaker's tools do not make),
  are not supported (FORMAT.md §17).
- **Accounts and privilege sets** are read, enforced and written (File › Manage ›
  Security, `accounts`/`privileges` commands); external-server and OAuth accounts
  are listed but cannot log in. The app and `basecraft-cli` open a protected file only with
  its account name and password. Accounts and privileges do not encrypt a file: only
  encryption at rest keeps its content from someone who has a copy of it.

## Clipboard

Copy and Paste of custom functions (Manage Custom Functions, Ctrl+C / Ctrl+V on
the list), scripts and steps (Script Workspace) and layout objects (Layout mode)
use FileMaker's clipboard formats (`Mac-XMFN`, `Mac-XMSC`, `Mac-XMSS`, `Mac-XML2`:
a length and an `fmxmlsnippet` XML document). A name already taken gets « 2 »;
pasted formulas are read with the active locale, and one that does not parse is
kept as a comment `/*…*/`. Fields, tables and value lists have the same Copy and
Paste; tables and fields use it in Manage Database.

On the system clipboard:
* BaseCraft ↔ FileMaker (Windows): works both ways. Copy writes FileMaker's
  registered format (`Mac-XM??`) and the snippet's XML as text; Paste (Ctrl+V,
  or Edit › Paste in Layout mode) reads FileMaker's formats first. FileMaker's
  Copy puts no text on the clipboard, so there BaseCraft pastes on the release
  of Ctrl+V: release V before Ctrl.
* BaseCraft to BaseCraft: works (an internal clipboard also keeps the format;
  layout objects keep every kind of object).
* BaseCraft to a text editor: Copy also puts the snippet's XML on the clipboard as text.
* Text to BaseCraft: a `<fmxmlsnippet …>` copied as text (from an editor, or a tool
  that converts FileMaker's formats to text) is pasted with Ctrl+V.
* Linux, macOS and the web build: text only (no exchange with FileMaker).

## ODBC import

File › Import Records › ODBC Data Source… reads the rows of an SQL query from a
data source name (DSN) of the system's ODBC driver manager, as FileMaker does
(IO-05): the data source list (name and driver), the account, then the SQL query
builder (SELECT, WHERE and ORDER BY tabs, or the query typed), then the field
mapping, where the source fields are the result's column labels. Numbers take the
file's decimal separator, typed dates, times and timestamps become the file's,
text going into a date, time or timestamp field is read as typed entry (kept as
text when it cannot be), NULL is empty. The Import Records step with an ODBC
source runs without its dialog: 802 when the data source cannot be opened, 1408
when the driver rejects the query; a query with no row leaves an empty found set.
The step keeps the user name and password as calculation text, so in clear, as
FileMaker does; copied, it puts FileMaker's step XML on the clipboard, and that
XML pasted back is stored as FileMaker stores it. Windows builds always
have it (odbc32 ships with Windows). Linux and macOS builds leave it out by
default, so they keep running without the driver manager; to have it, install
unixODBC and build with the `odbc` feature:

```sh
sudo apt install unixodbc-dev               # Debian, Ubuntu (to run only: libodbc2)
brew install unixodbc                       # macOS
cargo build --release -p basecraft --features odbc
```

## Web viewers

On Windows, macOS and Linux, web viewers show their page in Browse mode, with
Set Web Viewer, Perform JavaScript in Web Viewer and the `FileMaker.PerformScript`
bridge (when the web viewer allows JavaScript to perform scripts). Windows uses
the Microsoft Edge WebView2 runtime, already present on Windows 10 and 11. In
the web version a web viewer is a sandboxed iframe (the bridge and Perform
JavaScript work for `data:text/html` pages only, browsers keep other sites out
of reach).

Linux needs WebKitGTK 4.1, to build and to run (the .deb asks for it; the
AppImage and the tar.gz do not bring it):

```sh
sudo apt install libwebkit2gtk-4.1-dev      # Debian, Ubuntu (to run only: libwebkit2gtk-4.1-0)
sudo dnf install webkit2gtk4.1-devel        # Fedora (to run only: webkit2gtk4.1)
```

Linux webviews are X11 child windows. Under a Wayland session BaseCraft's window
is a Wayland window and web viewers stay a box with their address; to see the
pages, run it on XWayland: `env -u WAYLAND_DISPLAY basecraft`.

## Fonts in the web version

A page cannot read the installed fonts, so the web version draws text in egui's own font, and PDFs
embed egui's bundled TrueType font (Ubuntu Light, Hack for monospaced families). The desktop app
draws, and embeds in PDFs, the fonts the file asks for, with the same fallback when no TrueType
face is installed.

## If BaseCraft stops by itself

If BaseCraft stops by itself, the reason is added to `crash.log` in its settings folder
(`%APPDATA%\BaseCraft` on Windows, `~/.config/basecraft` elsewhere). Read it before you
share it: the message can quote text of the open file. The Windows release has no console,
so what it prints is seen only when redirected (`basecraft.exe 2> messages.txt`).
