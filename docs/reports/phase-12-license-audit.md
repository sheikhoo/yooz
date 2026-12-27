# Phase 12 dependency and license audit

Date: 2026-12-24

The YOOZ project license is still deferred. This audit records third-party
licenses only. It does not add a project `LICENSE` file.

## Commands

``` text
cargo metadata --format-version 1 --offline
cargo audit
npm audit
npm audit --omit=dev
```

## Rust

`cargo metadata` reported 244 packages.

| Count | License expression |
| --- | --- |
| 137 | MIT OR Apache-2.0 |
| 49 | MIT |
| 16 | Apache-2.0 OR MIT |
| 12 | MIT/Apache-2.0 |
| 4 | Zlib OR Apache-2.0 OR MIT |
| 4 | missing (`yooz-api`, `yooz-cli`, `yooz-core`, `yooz-manager`) |
| 2 | Unlicense OR MIT |
| 2 | CC0-1.0 OR MIT-0 OR Apache-2.0 |
| 2 | Zlib |
| 2 | Apache-2.0 OR ISC OR MIT |
| 2 | ISC |
| 2 | Apache-2.0 |
| 1 | MIT OR Apache-2.0 OR LGPL-2.1-or-later (`r-efi` 7.2.0) |
| 1 | Apache-2.0 OR BSL-1.0 (`ryu` 1.0.23) |
| remaining | other single-count compound expressions |

The four YOOZ crates have no license field because the project license
has not been chosen.

## Console npm

Installed Console package manifests counted from `yooz-console/node_modules`,
including scoped packages: 425.

| Count | License |
| --- | --- |
| 367 | MIT |
| 21 | Apache-2.0 |
| 15 | ISC |
| 9 | BSD-2-Clause |
| 3 | MPL-2.0 (`axe-core`, `lightningcss`, `lightningcss-win32-x64-msvc`) |
| 3 | BSD-3-Clause |
| 2 | BlueOak-1.0.0 |
| 1 | Apache-2.0 AND LGPL-3.0-or-later (`@img/sharp-win32-x64` 0.35.6) |
| 1 | Python-2.0 |
| 1 | CC-BY-4.0 |
| 1 | CC0-1.0 |
| 1 | 0BSD |

`next` 15.5.31 is MIT. `npm audit` and `npm audit --omit=dev` reported
0 vulnerabilities.

## Java

`jakarta.servlet-api` 6.1.0 is licensed
`EPL-2.0 OR GPL-2.0 WITH Classpath-exception-2.0`. It is shaded into
`yooz-runtime.jar`. This is not a Tomcat or Jetty distribution.

## Result

Third-party licenses were inventoried. The YOOZ license remains
unselected. Redistribution terms for YOOZ itself are therefore still
undefined.
