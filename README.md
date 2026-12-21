# ocpi-rs

*OCPI (Open Charge Point Interface) in Rust: typed models, an async client, and server routers.*

[![CI](https://github.com/mobilityhub-vn/ocpi-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/mobilityhub-vn/ocpi-rs/actions/workflows/ci.yml)
[![Security](https://github.com/mobilityhub-vn/ocpi-rs/actions/workflows/security.yml/badge.svg)](https://github.com/mobilityhub-vn/ocpi-rs/actions/workflows/security.yml)
[![crates.io](https://img.shields.io/crates/v/mobilityhub-ocpi-types.svg)](https://crates.io/crates/mobilityhub-ocpi-types)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.86%2B-orange.svg)](https://www.rust-lang.org)

OCPI is the protocol that lets EV charging networks roam: a Charge Point Operator (CPO) and an
e-Mobility Service Provider (eMSP) exchange Locations, Sessions, CDRs, Tariffs, Tokens and remote
Commands over a versioned REST/JSON API with a token-based credentials handshake.

`ocpi-rs` covers OCPI **2.1.1, 2.2, 2.2.1 and 2.3.0**. A 2.0-only partner is recognised and refused
with `UnsupportedVersion`; 3.0 is recognised, not implemented.

**Status: before 1.0.** The API can still change between minor releases. Read
[Known limitations](#known-limitations) before you rely on it.

## Crates

| Package on crates.io | Import as | What it is |
|---|---|---|
| [`mobilityhub-ocpi-types`](crates/ocpi-types) | `ocpi_types` | Wire types, envelope, status codes, version negotiation, one module per version. |
| [`mobilityhub-ocpi-client`](crates/ocpi-client) | `ocpi_client` | Async HTTP client for the sender role (`reqwest`, `rustls`). |
| [`mobilityhub-ocpi-server`](crates/ocpi-server) | `ocpi_server` | Receiver-side handler traits and, with the `axum` feature, ready-made routers. |
| [`mobilityhub-ocpi-cli`](crates/ocpi-cli) | the `ocpi` command | List a party's versions, validate an envelope. |

```toml
[dependencies]
mobilityhub-ocpi-types = "0.1"
mobilityhub-ocpi-client = "0.1"
mobilityhub-ocpi-server = { version = "0.1", features = ["axum"] }
```

## Client

```rust,ignore
use ocpi_client::OcpiClient;

let client = OcpiClient::new("https://partner.example/ocpi/".parse()?, token);
let versions = client.versions().await?;
```

- Every response's OCPI `status_code` is checked. A rejection is `ClientError::Status { code, message }`,
  even when it arrives with HTTP 200; an HTTP 4xx or 5xx is `ClientError::Http`.
- Requests time out after 30 s (10 s to connect). `OcpiClient::with_http_client` takes your own
  `reqwest::Client` for other limits, a proxy or client certificates.
- Talking to a 2.1.1 or 2.2 partner that expects the token without Base64:
  `with_compat_raw_token(true)`.

## Server

```rust,ignore
use std::sync::Arc;
use ocpi_server::http::{cdrs_router, Auth, StaticTokens};
use ocpi_server::CdrsConfig;

let auth = Auth::verifier(StaticTokens::new([token]));
let app = cdrs_router(Arc::new(CdrsConfig::new("https://emsp.example/ocpi/2.2.1")), auth);
```

Every module router takes an `Auth` and refuses a request without a token its verifier accepts.
Verifiers: `StaticTokens`, the credentials stores filled by the registration handshake, or your own
`TokenVerifier`. `Auth::disabled()` turns the check off, for tests and for a server that something in
front already authenticates.

### Registration

A credentials store accepts a registration only from a Token A that you issued. One store serves one
partner. The handshake answers with a Token C it generates (256 random bits), and a new one on every
`PUT`; the `token` field of `own_credentials` is ignored.

```rust,ignore
use ocpi_server::http::{credentials_router, versions_router, Auth, HandshakeTokens};

let store = Arc::new(CredentialsConfig::new(own_credentials));
store.issue_token_a(token_a); // hand it to the partner out of band

let app = versions_router(versions, Auth::verifier(HandshakeTokens(store.clone())))
    .merge(credentials_router(store.clone()))
    .merge(cdrs_router(cdrs, Auth::verifier(store)));
```

`HandshakeTokens` lets Token A read `/versions`; module routers given the store itself refuse it.
A successful registration spends Token A. Use a long random value for it. The stores are in memory:
save `store.registrations()` and restore with `register_with_endpoints` to survive a restart.
If the answer to a partner's `PUT` is lost, they hold a dead token: `delete` the registration and
issue a new Token A.

**A verifier tells who is calling, not what they may touch.** A caller with a valid token can name any
`{country_code}/{party_id}` in a path. A server for more than one party has to check that itself.

## Money

Amounts and tax rates are `rust_decimal::Decimal` (re-exported as `ocpi_types::Decimal`); on the
wire they are ordinary JSON numbers. Values of up to 15 significant digits are exact. See the
[`decimal` module](crates/ocpi-types/src/decimal.rs). Energy, power and other physical quantities
are `f64`.

## Values a partner adds (2.3.0)

OCPI 2.3.0 lets a partner extend some enumerations. The 2.3.0 Location, Tariff and CDR types hold those
as `OpenEnum<T>`: a known value, or the partner's string as received. 2.1.1, 2.2 and 2.2.1 reject unknown
values. See the [`open_enum` module](crates/ocpi-types/src/open_enum.rs).

## Support matrix

Legend: ☐ planned · ◑ in progress · ☑ done

| Module | 2.1.1 | 2.2 | 2.2.1 | 2.3.0 |
|---|:--:|:--:|:--:|:--:|
| Versions | ☑ | ☑ | ☑ | ☑ |
| Credentials | ☑ | ☑ | ☑ | ☑ |
| Locations | ☑ | ☑ | ☑ | ☑ |
| Sessions | ☑ | ☑ | ☑ | ☑ |
| CDRs | ☑ | ☑ | ☑ | ☑ |
| Tariffs | ☑ | ☑ | ☑ | ☑ |
| Tokens | ☑ | ☑ | ☑ | ☑ |
| Commands | ☑ | ☑ | ☑ | ☑ |
| ChargingProfiles | — | ☑ | ☑ | ☑ |
| HubClientInfo | — | ☑ | ☑ | ☑ |
| Payments | — | — | — | ☑ |

☑ = types, client methods and server router.

## Known limitations

- **The ready-made routers serve in-memory stores.** Each takes a built-in `…Config` that keeps its
  data in memory and loses it on restart. They suit tests, demos and reference behaviour. For a
  database, write your own routes on the types and handler traits.
- The server does not read the `OCPI-to-*` / `OCPI-from-*` routing headers (#253), so a Hub has to
  read them itself.
- The server's `rel="next"` links are relative (`<?offset=50&limit=50>`); a client has to resolve
  them against the page URL (RFC 3986), as this one does.
- Unknown JSON fields are ignored, not preserved: relaying an object drops a partner's extensions (#271).
- In 2.3.0, `CommandType` stays closed, and so does `TokenType` in `StartSession` and `ReserveNow`.
  `v2_3_0::Token` accepts any type and `tokens_2_3_0_router` serves it, but the client has no 2.3.0
  Tokens methods yet: its 2.2.1 ones take only listed types (#276). `Image::category` is a plain string in every version,
  so an image category is not checked at all.
- Timestamps use `chrono`, which is marked unmaintained (RUSTSEC-2026-0543). It is part of the public
  API, so replacing it will be a breaking release.

## Compatibility

Until 1.0.0, a breaking change raises the minor version (0.2.0) and anything else the patch version
(0.1.1), so a `"0.1"` requirement does not pull in a breaking change. Public enums are
`#[non_exhaustive]`, so match them with a wildcard arm. The structs of a version module follow that
version of the specification and are built field by field; a new version of OCPI gets a new module.
The minimum Rust version is 1.86.

## Command line

```bash
cargo install mobilityhub-ocpi-cli
ocpi versions https://partner.example/ocpi/versions-base/ --token <TOKEN>
ocpi validate ./response.json
```

## Roadmap

- [x] **M0** — Bootstrap: CI, security, governance, docs, vendored specs
- [x] **M1** — Core foundation: envelope, status codes, transport headers, pagination, common types
- [x] **M2** — Versions + Credentials/Registration handshake (2.2.1)
- [x] **M3** — Locations (2.2.1)
- [x] **M4** — Sessions + CDRs (2.2.1)
- [x] **M5** — Tariffs + Tokens (2.2.1)
- [x] **M6** — Commands + ChargingProfiles + HubClientInfo → **OCPI 2.2.1 complete** ✅
- [x] **M7** — OCPI 2.1.1 (+ 2.2 / 2.0 back-coverage)
- [ ] **M8** — OCPI 2.3.0 (Payments, terminals, new fields)
- [ ] **M9** — Conformance, fuzzing, docs site, 3.0 forward-scaffold
  - [x] Conformance corpus, fuzz harness

## Development

See [CONTRIBUTING.md](CONTRIBUTING.md). Releases follow [RELEASING.md](RELEASING.md); changes are in
the [CHANGELOG](CHANGELOG.md). Report a vulnerability privately: [SECURITY.md](SECURITY.md).

## Specifications

The OCPI specifications are vendored under [`specs/`](specs/) for reference. They are © EV Roaming
Foundation and are **not** covered by this project's MIT license: see [`specs/NOTICE.md`](specs/NOTICE.md).
OCPP (charger to CSMS) is the sibling project
[`mobilityhub-vn/ocpp-rs`](https://github.com/mobilityhub-vn/ocpp-rs).

## License

MIT: see [LICENSE](LICENSE).
