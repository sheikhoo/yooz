# Supported platforms

YOOZ is developed and verified on Windows x86_64 with Java 21. Linux
x86_64 is a packaging and isolation target. Capability differences are
intentional.

| Platform | Current status |
| --- | --- |
| Windows x86_64 | Primary verification host for this workspace |
| Linux x86_64 | Packaging scripts exist; not executed on the Windows host |
| Linux aarch64 | Not validated |
| macOS | Not a documented target |

## Shared requirements

- Rust stable toolchain pinned in `rust-toolchain.toml`
- Java 21 for child applications
- SQLite bundled through `rusqlite`

## Platform differences

- Windows required isolation uses Job Objects for lifetime, committed
  memory, and optional CPU caps. It does not launch children under a
  dedicated account.
- Linux required isolation can change uid/gid, disable core dumps, and
  attach a writable cgroup v2 directory. Those controls need host
  permissions.
- Filesystem permission semantics are not identical across Windows and
  Linux.
- Service registration is not implemented.

Do not treat Windows Job Objects as equivalent to Linux dedicated-user
isolation.
