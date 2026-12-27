# Phase 0 --- Repository Foundation

## Objective

Create a clean, reproducible monorepo without implementing product
behavior.

## Instructions to Cursor

Inspect the environment and repository first. Do not assume tools or
package managers are installed. Create only the minimal workspace
required for Rust development. Do not create dozens of empty files.

## Tasks

1.  Create root Cargo workspace.
2.  Pin stable Rust toolchain in `rust-toolchain.toml`.
3.  Create initial crates:
    -   `yooz-core`
    -   `yooz-manager`
    -   `yooz-cli`
4.  Add workspace-level dependency management.
5.  Add rustfmt and clippy configuration.
6.  Add a minimal CLI `--version` command.
7.  Add CI workflow for formatting, clippy and tests.
8.  Document local build commands.

## Out of scope

-   HTTP server
-   Database
-   Java process management
-   Console
-   Servlet container

## Acceptance

-   Clean checkout builds.
-   All CI checks pass.
-   No unused dependency bloat.
-   README instructions are accurate.
