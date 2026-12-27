# Contributing to BaseCraft

Thank you for helping! You do not need to write code: testing BaseCraft with
your version of FileMaker Pro is just as useful.

* [Test without coding](#test-without-coding)
* [Rules](#rules)
* [Change the code](#change-the-code)
* [Use Claude Code](#use-claude-code)

## Test without coding

BaseCraft is an early test version. **Work on copies, never on your originals.**

1. In FileMaker Pro, create a small file with invented data, and close it.
2. Make a copy. Open the copy in BaseCraft, make one kind of change (a record,
   a table, a value list…) and save.
3. Open the copy in FileMaker Pro and check the data. Then run
   **File › Recover** on it (Recover writes a new file).
4. [Open an issue](https://github.com/ripleyXLR8/basecraft/issues) with:
   * what you changed in BaseCraft;
   * the exact message, if FileMaker showed one, and what Recover reported;
   * anything missing or different;
   * the versions of BaseCraft and FileMaker Pro, and your operating system.

"Everything worked" is a useful report too, above all with a FileMaker version
nobody has tested yet.

Issues are public. Attach only files made of invented data, and never post a
password.

## Rules

* **Clean sources only.** Learn the file format from this repository, from
  public documentation, and by observing FileMaker and comparing files it
  saved. Do not decompile, disassemble or debug FileMaker for a contribution,
  and do not use code or documents obtained that way. If you have already done
  so, say it in an issue before you write code. See
  [docs/CLEANROOM.md](docs/CLEANROOM.md).
* **No private data.** No real FileMaker files, names, passwords or personal
  paths in code, tests, issues or pull requests.
* **No FileMaker material.** Do not commit its screenshots, icons, templates or
  sample files.
* **No bypass** of passwords, file protection or licensing.
* **New dependencies** are discussed in an issue first. `unsafe` code is not
  accepted.
* AI tools are welcome. Say so in the pull request, and check the result
  yourself.

Contributions are published under the project's [MIT licence](LICENSE).

## Change the code

For anything bigger than a small fix, open an issue first, so that two people
do not do the same work. [docs/GAPS.md](docs/GAPS.md) lists what is missing, and
[docs/FORMAT.md](docs/FORMAT.md) describes the file format.

You need git and stable [Rust](https://rustup.rs) with `clippy` and `rustfmt`.
On Windows, Rust also needs the Visual Studio C++ Build Tools. On Linux, install
the packages listed in [ci.yml](.github/workflows/ci.yml). A full build and test
can take more than 12 GB of disk; `cargo clean` frees it.

```sh
# fork the repository on GitHub first
git clone https://github.com/YOUR-NAME/basecraft
cd basecraft
git switch -c fix/short-description
cargo run -p basecraft -- copy.fmp12
```

Keep each pull request to one subject. Fix the cause rather than the symptom,
and add a test that fails without your change. Build test data in code where
possible, not from a `.fmp12` file.

Run the same checks as the CI before you push:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

If you change how files are written, also open the result in FileMaker Pro.
`basecraft-cli check` helps, but it does not find every problem.

In the pull request (in English), give:

* the problem and how to reproduce it;
* the cause and the fix;
* the tests you ran and their real results, with your FileMaker version and
  operating system;
* what you did not test.

## Use Claude Code

Paste this into [Claude Code](https://claude.com/claude-code). It guides you
from the download to the pull request, and asks you before anything is made
public.

```text
Help me contribute to BaseCraft, an open-source Rust app that reads and writes
FileMaker .fmp12 files: https://github.com/ripleyXLR8/basecraft

Goal: check that files saved by BaseCraft open correctly in my version of
FileMaker Pro. If we find a bug, fix it and open a pull request.

Explain each step in plain words: I may not know Rust or git. Ask me before you
install anything, and before anything public (fork, push, pull request, issue
or comment): show me the exact text first. Never say that a test passed if you
did not run it or I did not confirm it. Never open my real FileMaker files.

1. SETUP. Tell me what is installed and what is missing (git, GitHub CLI,
   Rust). If the GitHub CLI is not signed in, ask me to run `gh auth login`
   myself. After my OK, fork and clone the repository. Read CONTRIBUTING.md and
   follow its rules throughout; also read README.md, docs/FORMAT.md and
   docs/GAPS.md. Check the free disk space, then run
   `cargo build --release -p basecraft -p basecraft-cli` and
   `cargo test --workspace`. Tell me about any failure before changing code.

2. TEST. Ask me for my FileMaker version and for a small file with invented
   data, made in FileMaker and closed. Keep it untouched, outside the
   repository. With target/release/basecraft-cli, make one kind of change per
   fresh copy: change a record, add a record, add a table without fields, add a
   table with fields, add a value list, add a relationship. Then make one copy
   with all of them. Run `basecraft-cli check` on each. Ask me to open each copy
   in FileMaker, check the data, run File > Recover, and give you the exact
   messages. Keep the results in a table.

3. DECIDE. If everything works, do not invent a code change: draft an issue with
   the table, the versions, my operating system and the BaseCraft commit, then
   stop. If something fails, look for an existing issue and find the smallest
   change that reproduces it. Make the same change in FileMaker on another copy
   and compare both files with `cargo run -p fmdump -- FILE chunks`. Explain the
   likely cause and your plan, and wait for my OK.

4. FIX. Work on a new branch. Fix the cause with the smallest change and add a
   test that fails without it. Run the three checks in CONTRIBUTING.md, repeat
   the failing case, and ask me to confirm the result in FileMaker.

5. PULL REQUEST. Explain `git diff` to me and check that it holds no private
   data or unrelated change. Commit, then after my OK push to my fork and open a
   pull request with the details CONTRIBUTING.md asks for. Say that Claude
   helped. Watch the checks and fix failures we caused; report the others. Do
   not merge.

Start with step 1.
```
