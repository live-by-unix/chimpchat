# Installation

## Prebuilt binaries

Prebuilt archives are attached to each
[GitHub Release](https://github.com/live-by-unix/chimpchat/releases).

| Platform | Rust target | Archive |
|---|---|---|
| Windows x86_64 | `x86_64-pc-windows-msvc` | `chimpchat-v<VER>-x86_64-pc-windows-msvc.zip` |
| Windows ARM64 | `aarch64-pc-windows-msvc` | `chimpchat-v<VER>-aarch64-pc-windows-msvc.zip` |
| macOS Intel | `x86_64-apple-darwin` | `chimpchat-v<VER>-x86_64-apple-darwin.tar.gz` |
| macOS Apple Silicon | `aarch64-apple-darwin` | `chimpchat-v<VER>-aarch64-apple-darwin.tar.gz` |
| Linux x86_64 | `x86_64-unknown-linux-gnu` | `chimpchat-v<VER>-x86_64-unknown-linux-gnu.tar.gz` |
| Linux ARM64 | `aarch64-unknown-linux-gnu` | `chimpchat-v<VER>-aarch64-unknown-linux-gnu.tar.gz` |

### Linux notes

The Linux builds target `unknown-linux-gnu` and are built on Ubuntu 22.04,
so they require **glibc >= 2.35** (Ubuntu 22.04+, Debian 12+, Fedora 36+,
recent Alpine via gcompat is not supported — use a gnu userland). Static-musl
builds are not currently published.

Windows builds are MSVC binaries and run in Windows Terminal, PowerShell, and
`cmd.exe`. On Windows, credential storage uses Windows Credential Manager via
the `keyring` crate.

### Verifying downloads

Every release publishes `SHA256SUMS`. Verify before installing:

```sh
sha256sum -c SHA256SUMS --ignore-missing
# or on macOS:
shasum -a 256 -c SHA256SUMS --ignore-missing
```

### Installing

```sh
# Linux / macOS
tar xzf chimpchat-v*-<target>.tar.gz
sudo install -m 0755 chimpchat /usr/local/bin/chimpchat
# or keep it local:
install -m 0755 chimpchat ~/.local/bin/chimpchat
```

On Windows, extract the ZIP and run `chimpchat.exe` from a terminal, or add its
directory to your `PATH`.

## From source

Requirements: Rust 1.85+ (`rustup` recommended), a C toolchain for
dependencies on some platforms.

```sh
git clone https://github.com/live-by-unix/chimpchat
cd chimpchat
cargo build --release
./target/release/chimpchat --version
```

Install system-wide with Cargo:

```sh
cargo install --path . --locked
```

## Post-install checks

```sh
chimpchat --version
chimpchat --doctor
```

`--doctor` validates the config file, credential store availability, provider
connectivity, storage directories, and terminal compatibility. It prints
PASS / WARN / FAIL lines and never prints secrets.

## Troubleshooting

- **TUI won't start over SSH without a TTY** — run inside a real terminal or
  use `chimpchat --prompt "..."` for non-interactive use.
- **Credential store unavailable** (e.g. headless Linux without Secret
  Service) — ChimpChat refuses silent plaintext fallback. See
  [docs/configuration.md](docs/configuration.md#credentials).
- **`--ignorecfg` ignores everything** — expected; it is a clean-room mode for
  debugging and untrusted configs.
