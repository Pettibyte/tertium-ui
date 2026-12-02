# Tertium

Tertium v1 will build DOM interfaces on Web and native interfaces on Android and iOS from shared A2UI screens and one Rust app. This repository contains the draft design, a schema check, and development tooling. It does not yet contain the framework or CLI.

## Start here

1. Read [Tertium v1 design](docs/Tertium-Design.md) for scope and release criteria.
2. Read [Getting started](docs/user/getting-started.md) and [Create your first page](docs/user/pages.md) for the proposed developer experience. The [user guides](docs/user/) describe draft CLI commands and APIs, not features you can use today.
3. Read [The session boundary](docs/Multi-Language.md#the-boundary-a-session-contract-not-a-shared-abi) for the split between Rust and the host. Tertium v1 supports only Rust for app logic. Prototype references in that document are historical.
4. Read the [v1 development plan](docs/Plan.md) for the build sequence and release checks. Start with the [shared validation form](docs/Plan.md#milestone-1-shared-validation-form).

