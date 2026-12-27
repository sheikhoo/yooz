# Third-party dependency and license inventory

Date: 2026-12-27

This inventory records third-party licenses. It does not license YOOZ.
The YOOZ crates have no license field because the project license is
still deferred.

## Commands

``` text
cargo metadata --format-version 1 --offline
cargo audit
npm audit
npm audit --omit=dev
```

Rust license counts were produced by grouping `packages[].license` from
`cargo metadata`. npm counts include every `package.json` with a `name`
under `yooz-console/node_modules`.

## Rust

`cargo metadata` reported 257 packages.

| Count | License expression |
| --- | --- |
| 144 | MIT OR Apache-2.0 |
| 50 | MIT |
| 19 | Apache-2.0 OR MIT |
| 12 | MIT/Apache-2.0 |
| 5 | missing (`yooz-api`, `yooz-cli`, `yooz-core`, `yooz-isolate`, `yooz-manager`) |
| 4 | Zlib OR Apache-2.0 OR MIT |
| 2 | Unlicense OR MIT |
| 2 | CC0-1.0 OR MIT-0 OR Apache-2.0 |
| 2 | Zlib |
| 2 | Apache-2.0 OR ISC OR MIT |
| 2 | ISC |
| 2 | Apache-2.0 |
| 1 | MIT OR Apache-2.0 OR LGPL-2.1-or-later |
| 1 | Apache-2.0 OR BSL-1.0 |
| remaining | other single-count compound expressions |

`cargo audit` scanned 257 crate dependencies and reported one warning:
`rustls-pemfile` 2.2.0 is unmaintained (`RUSTSEC-2025-0134`). No fixed
upgrade is published.

## Console npm

612 named `package.json` files were counted under
`yooz-console/node_modules`, including nested and vendored manifests.

| Count | License |
| --- | --- |
| 501 | MIT |
| 30 | ISC |
| 30 | Apache-2.0 |
| 19 | missing |
| 10 | BSD-2-Clause |
| 6 | BSD-3-Clause |
| 4 | BlueOak-1.0.0 |
| 4 | MPL-2.0 |
| 3 | CC0-1.0 |
| 2 | 0BSD |
| 1 | Apache-2.0 AND LGPL-3.0-or-later |
| 1 | Python-2.0 |
| 1 | CC-BY-4.0 |

The 19 missing license fields are vendored `next/dist/compiled/*`
manifests and `resolve` test fixtures. They are not separate YOOZ
runtime products.

`npm audit` and `npm audit --omit=dev` reported 0 vulnerabilities.

## Java

`jakarta.servlet-api` 6.1.0 is licensed
`EPL-2.0 OR GPL-2.0 WITH Classpath-exception-2.0`. It is shaded into
`yooz-runtime.jar`. This is not a Tomcat or Jetty distribution.

## Redistribution

Before publication, a NOTICE covering shaded and redistributed
third-party components is required. That NOTICE cannot grant rights to
YOOZ itself until the owner selects a project license.
