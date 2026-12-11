# Tertium

Tertium v1 will build DOM interfaces on Web and native interfaces on Android and iOS from shared A2UI screens and one Rust app. The development CLI builds and previews Web apps. It also builds iOS Simulator apps on a Mac with Xcode. The Android host and signed iOS device checks remain open.

## Start here

1. Read [Tertium v1 design](docs/Tertium-Design.md) for scope and release criteria.
2. Read [Getting started](docs/user/getting-started.md) and [Create your first page](docs/user/pages.md) for the proposed developer experience. The [user guides](docs/user/) describe draft CLI commands and APIs, not features you can use today.
3. Read [The session boundary](docs/Multi-Language.md#the-boundary-a-session-contract-not-a-shared-abi) for the split between Rust and the host. Tertium v1 supports only Rust for app logic. Prototype references in that document are historical.
4. Read the [v1 development plan](docs/Plan.md) for the build sequence and release checks. Start with the [shared validation form](docs/Plan.md#milestone-1-shared-validation-form).

## Try the development CLI

In the [devcontainer](.devcontainer/README.md), install the CLI from the Tertium checkout. Then create the app in a separate directory:

```sh
cargo install --locked --path crates/tertium-cli
mkdir -p /tmp/tertium-apps
cd /tmp/tertium-apps
ttm new my-app
cd my-app
ttm check
ttm build web
ttm dev web
```

If another tool uses `ttm`, use the full path to the Tertium executable or add a shell alias:

```sh
alias tertium="$HOME/.cargo/bin/ttm"
```

If Cargo installs binaries in a different directory, use that path in the alias.

The app references the local checkout. `build web` writes static files to `dist/web/`. `dev web` serves the app on port `3000`. A valid label edit refreshes preview without rebuilding WASM. Keep generated files under `.tertium/` out of source control.

## Run the Milestone 1 Web example

From the repository root in the [devcontainer](.devcontainer/README.md), run:

```sh
npm --prefix hosts/web ci
npm --prefix hosts/web run dev
```

Open `http://localhost:3000`. Enter `AB` and select **Check code**. The error appears without clearing the field. Add `C` and submit again. The status changes to **Code accepted.**

Run `cargo test --workspace --locked` for the Rust tests. Run `npm --prefix hosts/web test` to build the example and test it in Chromium and Firefox. The [sample notes](samples/validation-form/README.md) explain the wiring and the remaining accessibility check.

## Run the iOS examples

See [iOS renderer checks](hosts/ios/README.md) for build and test commands on a Mac. The [iOS status log](docs/iOS-Status.md) records results, screenshots, and open checks.

## Connect to the macOS test VM

The Docker host runs a macOS Tahoe VM with QEMU/KVM (OSX-KVM). The [devcontainer](.devcontainer/README.md) reaches the VM over SSH. QEMU user-net forwards host port 2222 to guest port 22.

Connect with:

```sh
ssh macvm
```

The `macvm` alias lives in [.devcontainer/ssh_config](.devcontainer/ssh_config). A post-create command links this file to `~/.ssh/config` on every container creation, so the alias survives rebuilds. The alias authenticates with the key `.mac/id_ed25519_macvm`. This key is gitignored. Keep the key in place, and do not copy it.

The image includes the OpenSSH client. Containers created before this change do not. If `ssh` is missing, rebuild the image or run this Dev Containers command on the Docker host:

```sh
devcontainer build --workspace-folder .
```

If the connection is refused or times out, the VM on the Docker host is not running. Start the VM on the host in tmux:

```sh
cd /workspaces/OSX-KVM && ./OpenCore-Boot.sh
```

At the OpenCore picker, select "Macintosh HD".

To check the connection, run:

```sh
ssh -o BatchMode=yes macvm 'sw_vers; hostname'
```

The guest reports `macOS 26.7.3` on `builds-iMac.local`.

