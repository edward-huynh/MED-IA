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
`edward-huynh/homebrew-tap`, copy `packaging/homebrew/opt-media.rb` to
`Formula/opt-media.rb` there, replace `VERSION` and the sha256, push.

Users then run:

```sh
brew install edward-huynh/tap/opt-media
```

The formula builds from source, so it needs `cmake`, `nasm` and `rust`
(declared as build dependencies). It installs `opt-media` and an `optimize`
alias. Prebuilt bottles are a later optimisation.

Test the formula before publishing, in a throw-away local tap:

```sh
brew tap-new --no-git local/test
cp packaging/homebrew/opt-media.rb "$(brew --repository local/test)/Formula/"
# edit url to a file:// tarball, set sha256 and version
brew install --build-from-source local/test/opt-media
brew test local/test/opt-media
brew uninstall opt-media && brew untap local/test
```

## Configuration file

`~/.config/opt-media/config.toml` (or `$XDG_CONFIG_HOME/opt-media/config.toml`):

```toml
level = 30            # 5..=100
lossless_only = false
strip_metadata = false
```

Command-line flags win over the file.

## npm package

The package lives in `crates/opt-media-node` and uses napi-rs v3.

Local build and test (current platform only):

```sh
cd crates/opt-media-node
npm install
npm run build   # writes opt-media.<platform>.node, index.js, index.d.ts
npm test
node bench/vs-sharp.js [DIR] [LEVEL]   # compare with a sharp WebP pipeline
```

Publishing needs one native binary per platform in `package.json` ->
`napi.targets`. The generated loader looks for platform packages named
`opt-media-darwin-arm64`, `opt-media-linux-x64-gnu`, and so on, so those names
must be published too, or `napi.packageName` must be changed to a scope first.
The usual flow is `napi create-npm-dirs`, build each target on its own runner,
`napi artifacts`, then `napi pre-publish` and `npm publish`. None of that has
been run: only darwin-arm64 has been built.
