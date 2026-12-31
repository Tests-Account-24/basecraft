# Contributing to BaseCraft

BaseCraft is an open-source app that aims to do what FileMaker Pro does and to
read and write its `.fmp12` files. Everyone is welcome: FileMaker users and
developers, testers, writers, translators, designers and programmers.

* [Ways to help](#ways-to-help)
* [Ask, report or suggest](#ask-report-or-suggest)
* [Rules](#rules)
* [Change the code or the docs](#change-the-code-or-the-docs)
* [Work with an AI assistant](#work-with-an-ai-assistant)

## Ways to help

| You want to | Start here |
|---|---|
| Try BaseCraft and say what you think | The [web version](README.md#web-version) needs no install; [packages](README.md#install) exist for Windows, macOS and Linux |
| Test it on real tasks | Repeat your usual FileMaker work on a copy of a file, and report what is missing, different or awkward |
| Check compatibility | Open files saved by BaseCraft in your version of FileMaker Pro, and the reverse |
| Explain how FileMaker behaves | Describe exactly what FileMaker does in a case BaseCraft gets wrong. This knowledge is precious, and needs no code |
| Suggest a feature or a better design | [Open an issue](#ask-report-or-suggest) |
| Improve accessibility | Try it with the keyboard or a screen reader, and report what blocks you |
| Improve the texts | Fix the documentation, or the English and French of the app |
| Write code | Take a [`good first issue`](https://github.com/ripleyXLR8/basecraft/labels/good%20first%20issue) or [`help wanted`](https://github.com/ripleyXLR8/basecraft/labels/help%20wanted) issue if there is one, a gap from [docs/GAPS.md](docs/GAPS.md), or a bug you met yourself |

BaseCraft is an early test version. **Open copies of your files, never the
originals.**

## Ask, report or suggest

Use the [issues](https://github.com/ripleyXLR8/basecraft/issues) for everything:
questions, bugs and ideas. Search first, in case the subject is already there.
English is preferred, but French is fine.

**For a bug**, give:

* what you did, step by step, starting from a new file if possible;
* what you expected (what FileMaker does, if you know) and what happened, with
  the exact message;
* the version of BaseCraft, your operating system or browser, and the version of
  FileMaker Pro if it is involved.

**For an idea**, describe what you are trying to do and what stops you today,
before the solution you have in mind.

Issues are public: remove private data from texts, screenshots and files.
A small file with invented data that shows the problem helps a lot.

**A security problem** doesn't belong in an issue: [report it privately](SECURITY.md).

## Rules

* **Be kind.** Discuss the work, not the person.
* **Clean sources only.** Learn how FileMaker works from this repository, from
  public documentation, and by using FileMaker and comparing files it saved. Do
  not decompile, disassemble or debug it for a contribution, and do not use code
  or documents obtained that way. If you have already done so, say it in an
  issue before you write code. See [docs/CLEANROOM.md](docs/CLEANROOM.md).
* **No private data.** No real customer files, names, passwords or personal
  paths in code, tests, issues or pull requests.
* **No FileMaker material** in the repository: no screenshots, icons, templates
  or sample files.
* **No bypass** of passwords, file protection or licensing.
* **AI tools are welcome.** Say so in the pull request. You remain responsible
  for what you send: read it, understand it and test it.

Contributions are published under the project's [MIT licence](LICENSE).

## Change the code or the docs

A small fix can go straight to a pull request. For anything bigger, open an
issue first: you may save yourself work that is already under way, or that does
not fit the project.

### Set up

For documentation only, GitHub's web editor is enough. For code you need git and
stable [Rust](https://rustup.rs) with `clippy` and `rustfmt`. On Windows, Rust
also needs the Visual Studio C++ Build Tools. On Linux, install the packages
listed in [ci.yml](.github/workflows/ci.yml). A full build and test can take
more than 12 GB of disk; `cargo clean` frees it.

```sh
# fork the repository on GitHub first
git clone https://github.com/YOUR-NAME/basecraft
cd basecraft
git switch -c short-description
cargo run -p basecraft
```

### Find your way

| Part | Where |
|---|---|
| App: windows, menus, dialogs | `crates/app` |
| App texts, English and French | `crates/app/src/i18n.rs` |
| Records, finds and sorts | `crates/engine`, `crates/find` |
| Calculations | `crates/calc`, `crates/cal01`, `crates/cal02`, `crates/cal15` |
| Scripts | `crates/script` |
| `.fmp12` files | `crates/fmstore`, `crates/fmp12`, [docs/FORMAT.md](docs/FORMAT.md) |
| Preview and PDF | `crates/print` |
| Files hosted by FileMaker Server | `crates/remote` |
| Command line and MCP server | `crates/cli` |

The README describes the [whole repository](README.md#layout-of-the-repository).
The server is [another project](https://github.com/ripleyXLR8/basecraft-server),
and the two share no code.

### Make the change

* One subject per pull request, and the smallest change that does the job.
* Fix the cause rather than the symptom, in the style of the code around it.
* When BaseCraft copies a FileMaker behaviour, say how you know it: a
  documentation page, or what you observed and in which version.
* Add a test that fails without your change. Build test data in code where
  possible.
* Texts shown in the app exist in English and in French. If you do not speak one
  of them, say so and we will complete it.
* Discuss new dependencies in an issue first. `unsafe` code is not accepted.
* New versions of packages wait 7 days before Cargo takes them, from Rust 1.100
  on (`.cargo/config.toml`). An urgent fix can come in at once:
  `cargo update <package> --config "resolver.incompatible-publish-age='allow'"`.
* If you change how files are written, open the result in FileMaker Pro if you
  have it. `basecraft-cli check` helps, but it does not find every problem.

Run the same checks as the CI:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

### Open the pull request

Write it in English and say:

* what changes, and why (link the issue if there is one);
* how you tested it, with real results, and what you did not test;
* for a visible change, a screenshot of BaseCraft with invented data.

A draft pull request is fine if you want an opinion early.

## Work with an AI assistant

You can contribute with [Claude Code](https://claude.com/claude-code) or a
similar tool, even if you do not program. Paste this prompt and fill in the
first line:

```text
What I want to do: [a bug, an idea, a test, a text to improve, or "help me choose"]

Help me contribute to BaseCraft, an open-source Rust app that aims to do what
FileMaker Pro does: https://github.com/ripleyXLR8/basecraft

How to work with me:
- Explain each step in plain words. I may not know Rust, git or GitHub.
- Ask me before you install anything, and before anything public (fork, push,
  issue, comment, pull request). Show me the exact text first.
- Never say that something works if you did not run it or I did not confirm it.
- Do not open my real FileMaker files. Use files with invented data.

1. UNDERSTAND. Read CONTRIBUTING.md in the repository and follow its rules
   throughout, then the documents it links that matter for my goal. Search the
   existing issues and pull requests. If I asked for help to choose, ask what I
   know and which tools I have (such as FileMaker Pro), then suggest three small
   tasks.
2. PLAN. Tell me whether my goal needs code at all. A good issue, a test report
   or a text fix may be enough. Propose a short plan and wait for my OK.
3. SET UP, only if the plan needs it. Tell me what is installed and what is
   missing. If the GitHub CLI is not signed in, ask me to run `gh auth login`
   myself. Fork and clone the repository, create a branch, build, and run the
   tests once before you change anything.
4. DO IT. For a bug, reproduce it first. Make the smallest change that solves
   the cause, with a test. When only I can check something, for example in
   FileMaker, tell me exactly what to do and what to report back.
5. CHECK. Run the checks listed in CONTRIBUTING.md. Show me the diff, explain
   it, and make sure it holds no private data or unrelated change.
6. SEND. After my OK, commit, push to my fork and open the pull request, or post
   the issue. Say that an AI assistant helped. Watch the automatic checks, fix
   the failures we caused and report the others. Do not merge.

Start with step 1.
```

Thank you for helping!
