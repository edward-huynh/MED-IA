# Releasing the command-line tool

GitHub Actions is not used for releases at the moment, so everything below runs
on a maintainer machine.

## Cut a version

1. Set `version` in the workspace `Cargo.toml`, run `cargo test --workspace --release`.
2. Commit, then `git tag vX.Y.Z && git push --tags`.
3. GitHub serves the source tarball at
   `https://github.com/edward-huynh/MED-IA/archive/refs/tags/vX.Y.Z.tar.gz`.
4. `curl -L <tarball url> | shasum -a 256` gives the checksum.

## Homebrew tap

Homebrew taps are repositories named `homebrew-<name>`. Create
`edward-huynh/homebrew-tap`, copy `packaging/homebrew/med-ia.rb` to
`Formula/med-ia.rb` there, replace `VERSION` and the sha256, push.

Users then run:

```sh
brew install edward-huynh/tap/med-ia
```

The formula builds from source, so it needs `cmake`, `nasm` and `rust`
(declared as build dependencies). It installs `med-ia` and an `optimize`
alias. Prebuilt bottles are a later optimisation.

Test the formula before publishing, in a throw-away local tap:

```sh
brew tap-new --no-git local/test
cp packaging/homebrew/med-ia.rb "$(brew --repository local/test)/Formula/"
# edit url to a file:// tarball, set sha256 and version
brew install --build-from-source local/test/med-ia
brew test local/test/med-ia
brew uninstall med-ia && brew untap local/test
```

## Configuration file

`~/.config/med-ia/config.toml` (or `$XDG_CONFIG_HOME/med-ia/config.toml`):

```toml
level = 30            # 5..=100
lossless_only = false
strip_metadata = false
```

Command-line flags win over the file.

## npm package

The package lives in `crates/med-ia-node` and uses napi-rs v3.

Local build and test (current platform only):

```sh
cd crates/med-ia-node
npm install
npm run build   # writes med-ia.<platform>.node, index.js, index.d.ts
npm test
node bench/vs-sharp.js [DIR] [LEVEL]   # compare with a sharp WebP pipeline
```

Publishing needs one native binary per platform in `package.json` ->
`napi.targets`. The generated loader looks for platform packages named
`med-ia-darwin-arm64`, `med-ia-linux-x64-gnu`, and so on, so those names
must be published too, or `napi.packageName` must be changed to a scope first.
The usual flow is `napi create-npm-dirs`, build each target on its own runner,
`napi artifacts`, then `napi pre-publish` and `npm publish`. None of that has
been run: only darwin-arm64 has been built.

## Desktop app

`apps/desktop` builds with `cargo build --release` inside that directory. On
macOS it needs full Xcode with the Metal toolchain (the Command Line Tools alone
are not enough). Its licence check is separate: `cargo deny check` from
`apps/desktop` uses the `deny.toml` there, which is a copy of the repository's.
Keep the two in step.

Nothing packages it yet: no `.app` bundle, code signing, notarisation, icon or
installer, and no Homebrew cask. Those are the steps before it can be given to
other people.
