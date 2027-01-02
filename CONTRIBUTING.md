# Contributing to Lunite

Lunite welcomes bug reports, fixes, tests, and documentation. For anything beyond a small fix,
open an issue first, so the design is agreed before you write the code.

Lunite is in development, before its first release. The repository holds its design in `docs/`, the
rules its code, tests, and documents follow in `.claude/rules/`, and its crates in a Cargo
workspace. [`README.md`](README.md) says what works today,
[`docs/00-overview.md`](docs/00-overview.md) what Lunite is for, and
[`docs/roadmap.md`](docs/roadmap.md) what comes next.

## Set up

1. Install Rust with [rustup](https://rustup.rs), then install the version Lunite uses, with the
   `llvm-tools` component that the coverage check needs:

   ```bash
   rustup toolchain install 1.100.1 --component llvm-tools
   ```

   rustup prints `1.100.1-x86_64-unknown-linux-gnu installed` on Linux on x86-64, or `unchanged`
   if you have it already. Inside the repository, Cargo then uses this version, because
   `rust-toolchain.toml` pins it.

2. To record the expected output of a conformance script, which comes from its Lua 5.5 twin, install
   PUC-Rio Lua 5.5.1, the reference interpreter, from [lua.org](https://www.lua.org/download.html)
   or your operating system's package manager. Then record the twin:

   ```bash
   cargo xtask record tests/conformance/reference/hello.lua
   ```

   It prints `tests/conformance/reference/hello.out: unchanged` when the `.out` file already holds
   what Lua printed, and `new` or `changed` when it saved the file. It runs `lua` from the `PATH`;
   set `LUNITE_PUC_LUA` to the interpreter's path to run another one. With no script named, it
   records every twin.

3. To time Lunite against PUC-Rio Lua 5.5.1, use a machine that runs Linux, install `perf`, Linux's
   profiler, from your distribution, and run the benchmarks while the machine does nothing else:

   ```bash
   cargo xtask bench
   ```

   It builds `lunite` twice, runs for about two minutes, and prints the time and the memory that
   each script in `benches/lua/` takes, as [`04-quality.md`](docs/04-quality.md#xtask) describes.

There is nothing else to install. Lunite uses no third-party code, including test, lint, and
format tools, as [`dependencies.md`](.claude/rules/dependencies.md) describes. The website's
benchmarks are the one exception. They compare Lunite with three languages from crates.io, in
packages that none of these commands builds, as
[`04-quality.md`](docs/04-quality.md#the-website) describes.

## Make a change

- Put tests beside the code they cover, following the test layout in
  [`rust.md`](.claude/rules/rust.md):
  - unit tests in a `#[cfg(test)] mod tests` beside the code
  - integration tests that use only the public API in each crate's `tests/`
  - Lunite conformance scripts in `tests/conformance/`, each with a Lua 5.5 twin in
    `tests/conformance/reference/` and a `.out` file beside the twin that holds the output PUC-Rio
    Lua 5.5.1 printed for it, and a collection log in `tests/conformance/logs/`, which
    [`04-quality.md`](docs/04-quality.md#collection-logs) says how to record again
  - scripts for behavior with no Lua 5.5 counterpart in `tests/extensions/`, each with a `.out`
    file written from the spec section it tests
  - fuzz targets in `fuzz/`, with every input that ever crashed one in `fuzz/regressions/`
- Write the tests in the same change as the code. Coverage stays at 100% of lines and regions, and
  a failing test means the code is wrong: fix the code, never the test.
  [`testing.md`](.claude/rules/testing.md) has the details.
- Use `unsafe` only where an accepted architecture decision record (ADR) allows it, as the unsafe
  policy in [`rust.md`](.claude/rules/rust.md) describes.
- Run every check before you open a pull request. CI runs the same commands on it, as
  "Pull requests" below describes:

  ```bash
  cargo fmt --all --check
  cargo clippy --workspace --all-targets --locked -- -D warnings
  cargo test --workspace --locked
  RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
  cargo xtask coverage
  cargo tree --workspace --edges normal,build,dev --target all --prefix none
  ```

  A passing run prints no warnings, and each command exits with status 0. `cargo test` ends the
  summary of each test binary with `test result: ok.` and `0 failed`, and `cargo xtask coverage`
  ends its report with `every line and region is covered`. When it doesn't, it lists each line and
  region that no test ran, as [`docs/04-quality.md`](docs/04-quality.md#xtask) describes.
  `cargo tree` lists only Lunite's own crates, each with its path in your clone.

## Testing on other targets

`cargo xtask test --target <triple>` runs the tests on one of the targets in
[`docs/03-platforms.md`](docs/03-platforms.md#how-tests-run-on-each-target). It prints a line for
each test program or script, then a summary, and exits with status 1 unless every test passes.
Each target needs Rust's standard library for it, which rustup installs:

```bash
rustup target add wasm32-unknown-unknown
```

- **Linux, Windows, and macOS:** run it on a machine of that platform, for its own processor, such
  as `cargo xtask test --target x86_64-unknown-linux-gnu` on Linux on x86-64. It ends with
  ``x86_64-unknown-linux-gnu: `cargo test` passed``.
- **Android:**
  1. Install Google's Android SDK, from Android Studio or the command-line tools, and with its
     `sdkmanager` the platform tools, the emulator, a system image, and the NDK.
  2. Set `ANDROID_HOME` to the SDK's folder. `xtask` uses the newest NDK in the SDK's `ndk/`
     folder, or the one that `ANDROID_NDK_HOME` names.
  3. Start an emulator, or attach a device with USB debugging on. `adb devices` lists it as
     `device`. With more than one attached, set `ANDROID_SERIAL` to the one to use.
  4. Run `cargo xtask test --target x86_64-linux-android` for an x86-64 emulator, or
     `--target aarch64-linux-android` for an AArch64 emulator or a device. An x86-64 emulator
     with Google's system image for API level 36 also runs AArch64 programs, through Google's
     ARM translation, but 3.5 times slower, and some of the fuzzer's tests hang there, so CI
     only builds the AArch64 programs (ADR-0077). The task copies the workspace's files, the
     test programs, and the fuzzer's program, about 2.3 GB in a debug build, to
     `/data/local/tmp/lunite` on the device, where they stay until the next run replaces
     them, and ends with a line that counts the programs that passed and failed.

  A test that reads a file of the repository, makes files of its own, or runs one of the
  workspace's programs finds them through `CARGO_MANIFEST_DIR`, `CARGO_TARGET_TMPDIR`, or
  `CARGO_BIN_EXE_<name>` as they are set when it runs, and only without them through the paths
  that Cargo fixed when it compiled the test, which name folders on your machine, not the device's.
- **iOS:** on a Mac with Xcode, start a simulator, for example with `xcrun simctl boot "iPhone 16"`,
  then run `cargo xtask test --target aarch64-apple-ios-sim`. It runs the tests in the simulator
  that is running; set `LUNITE_IOS_SIMULATOR` to a simulator's name or ID to choose another.
- **Web:** install Chromium, Google Chrome, Microsoft Edge, or Firefox, then run
  `cargo xtask test --target wasm32-unknown-unknown`. `xtask` opens the first of `chromium`,
  `chromium-browser`, `google-chrome`, `google-chrome-stable`, `chrome`, `microsoft-edge`, `msedge`,
  and `firefox` that it finds on the `PATH`, or the program that `LUNITE_BROWSER` names, with no
  window and a profile of its own in `target/webtest/profile`. After the scripts, it uses the
  website's front page as a reader would, as
  [`docs/04-quality.md`](docs/04-quality.md#web-apps-in-the-page) describes. It ends with
  `wasm32-unknown-unknown: 59 passed, 0 failed, 4 skipped`: the run leaves out the saved input of
  a fuzzer fixture, which fails on purpose, and the three scripts that open files, as ADR-0076 in
  [`docs/decisions.md`](docs/decisions.md) describes.

## Commit

Commits follow [Conventional Commits](https://www.conventionalcommits.org/), as
[`commits.md`](.claude/rules/commits.md) describes:

```text
feat(syntax): parse goto statements and labels (M1.4)
```

- The scope is a crate's name without any `lunite-` prefix, such as `syntax` or `vm`, or
  `workspace`, `docs`, `ci`, or `claude`. Leave it out when a change spans several areas.
- End the summary line with the roadmap task's ID in parentheses when the commit finishes or
  advances one.
- Make each commit one logical change, and keep together the changes that belong together: a task's
  code, tests, and ticked checkbox; a change to how Lunite runs a script and the script that
  covers it, with its Lua 5.5 twin if it has one; and an `unsafe` block, its `// SAFETY:` comment,
  and its test.
- Mark a breaking change with a `BREAKING CHANGE:` trailer that names the decision record behind
  it.
- Write messages, comments, and documents as [`writing.md`](.claude/rules/writing.md) describes:
  American English, plain words, and code formatting for names, commands, and paths.

## Documentation

This section is the project's update map: it lists the documents each kind of change updates.
Update them in the same change, in the shape
[`roadmap-and-docs.md`](.claude/rules/roadmap-and-docs.md) gives.

| Change | Update |
| --- | --- |
| A change in behavior or design | The part's spec in `docs/specs/` |
| A decision made or changed | A decision record in `docs/decisions.md` |
| A roadmap task done | `docs/roadmap.md`, the status line in `README.md`, the "Status" section of `CLAUDE.md`, and on the website "Can you use it today?" in `site/index.html`, `site/faq/index.md`, and `site/llms.txt`, then `cargo xtask site` |
| A new command, module, or rule | The "Read before working" table in `CLAUDE.md` |
| A diagnostic code added, or its message or hint changed | The registry in `docs/specs/diagnostics.md`, and the code's page in `crates/cli/pages/codes/`, in the shape that [`docs/specs/cli.md`](docs/specs/cli.md#the-shape-of-a-code-page) gives |
| A change to the language, a library, or an error message that the primer shows, or a new habit from Lua or Python that a tool reports | `crates/cli/pages/primer.md`, the page that `lunite primer` prints, in the shape that [`docs/specs/cli.md`](docs/specs/cli.md#the-shape-of-the-primer) gives, then `cargo xtask site`, which writes the website's copy |
| A change to the language, a library, or the `lunite` command that the agent skill describes | `skills/lunite/`, as [`docs/04-quality.md`](docs/04-quality.md#the-agent-skill) describes |
| A change to the language, a library, or an error message that the website shows, or to how fast Lunite runs | `site/`, as [`docs/04-quality.md`](docs/04-quality.md#the-website) describes |
| A change to the workflow or the checks | This guide, the pull request template, and the issue forms in `.github/` |
| An approved exception to the dependency rule | `docs/02-dependency-policy.md` |
| A goal, budget, milestone, or task changed, once the owner agrees | `docs/00-overview.md` or `docs/roadmap.md` |

## Pull requests

- Open each pull request against `main`. Its template asks what changed and why, how you checked
  it, and what is left for later.
- Every check in "Make a change" must pass. On each pull request, the continuous integration (CI)
  workflow, `.github/workflows/ci.yml`, runs each check as a job of its own, fuzzes each fuzz
  target for 60 s, and tests nested calls in a release build too, as
  [`docs/04-quality.md`](docs/04-quality.md#continuous-integration) describes. CodeQL also scans the
  code. The pull request shows each job's result, and a failed job's log shows the command that
  failed, so you can run it again on your machine.
- [@jabbott-iii](https://github.com/jabbott-iii) reviews each pull request, as
  `.github/CODEOWNERS` assigns.

## Releases

The owner releases Lunite by tagging a commit on `main` with `make release VERSION=v<version>`.
The tag starts the release workflow, `.github/workflows/release.yml`, which publishes the crates on
crates.io, as [`docs/05-release.md`](docs/05-release.md) describes. A contribution needs no release
step.

## Report a problem

- Report a bug or request a feature with the forms on the
  [new issue page](https://github.com/jabbott-iii/Lunite/issues/new/choose).
- Report a security vulnerability privately, as [`SECURITY.md`](SECURITY.md) describes, never in
  an issue.

## Terms

Lunite is released under the [MIT License](LICENSE). By contributing, you agree that your
contribution is released under the same license.

## Coding agents

Coding agents such as Claude Code follow the rules in `.claude/rules/` and can run the skills in
`.claude/skills/`. [`CLAUDE.md`](CLAUDE.md) lists the documents to read before working in each
area, and the checks a task must pass to be done.
