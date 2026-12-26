# Changelog

All notable changes to this project are documented here. The format is based on
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- `FromStr` for `CiString<N>` and `Url`, so `"NL".parse::<CiString3>()` works. It is the same rule as
  `TryFrom<&str>`, which stays: the same inputs are accepted, with the same `OcpiError`.
- `tokens_2_3_0_router`, `Tokens230Config` and `Tokens230Handler`: the OCPI 2.3.0 Tokens module on the
  server. A token's `type`, and the `?type=` that selects it, may be a value the spec does not list
  (#276). An unknown token answers HTTP 404 with OCPI status 2004.
- `OcpiClient::{get_tokens_2_3_0, put_token_2_3_0, patch_token_2_3_0, authorize_token_2_3_0}`: the
  client side, carrying `v2_3_0::Token`. They take the token type as `&OpenEnum<TokenType>`, so a
  token of a type the spec does not list can be pushed, listed and authorized (#276).
- `commands_2_3_0_router`, `Commands230Config` and `Commands230Handler`: the OCPI 2.3.0 Commands
  module on the server. `START_SESSION` and `RESERVE_NOW` carry the 2.3.0 Token. `CommandType` is an
  OpenEnum in 2.3.0, so a command the spec does not list goes to `handle_other_command`, and the
  placeholder answers `NOT_SUPPORTED`. A body that is not the listed command's object gets HTTP 400
  with OCPI status 2001 (#276).
- `OcpiClient::{start_session_2_3_0, reserve_now_2_3_0, post_command_2_3_0}`: the client side.
  `post_command_2_3_0` takes the command as `&OpenEnum<CommandType>`, so a command the spec does not
  list can be sent (#276).

### Changed

- **`v2_3_0::Location::energy_mix` and `v2_3_0::Tariff::energy_mix` are the new `v2_3_0::EnergyMix`**,
  whose `EnvironmentalImpact::category` is an `OpenEnum<EnvironmentalImpactCategory>`. OCPI 2.3.0 lets a
  partner add impact categories; a Location or Tariff carrying one used to fail as a whole. Convert a
  2.2.1 mix with `v2_3_0::EnergyMix::from`. Breaking.
- **`v2_3_0::CdrToken` and `v2_3_0::PublishTokenType` are their own types**, with
  `token_type: OpenEnum<TokenType>`; the 2.3.0 `Session`, `Cdr` (`cdr_token`) and `Location`
  (`publish_allowed_to`) use them. A 2.3.0 Session, CDR or Location whose token has a type the
  spec does not list used to fail as a whole. Convert the 2.2.1 types with `From`. Breaking.
- **`v2_3_0::Token` and `v2_3_0::AuthorizationInfo` are their own types**, with an open token
  `type`; they were re-exports of the 2.2.1 types. Convert with `From`. Breaking.
- **`v2_3_0::StartSession` and `v2_3_0::ReserveNow` are their own types**, embedding the 2.3.0
  `Token`, so a command whose token has a type the spec does not list no longer fails as a whole.
  They were re-exports of the 2.2.1 types. Convert with `From`. Breaking.

### Fixed

- **Object ids are percent-encoded in URLs.** An OCPI id is a `CiString`, which allows any printable
  ASCII. The client joined ids into request paths unencoded, so a uid like `A#B` was sent as `…/A`
  and could overwrite token `A`; `?`, `/` and `%` misrouted the same way. Every client method now
  sends each id as one encoded path segment. The server encodes ids the same way in the URLs it
  hands out: a CDR's `Location` and the Payments retrieval URLs.
- An empty, `.` or `..` id is refused with the new `ClientError::PathSegment` before any request is
  sent: URL normalisation would remove that segment and reach another resource.

## [0.1.0] - 2026-12-06

First release, before 1.0: the API can still change between minor versions. Published on crates.io as `mobilityhub-ocpi-types`, `mobilityhub-ocpi-client`,
`mobilityhub-ocpi-server` and `mobilityhub-ocpi-cli`; code imports `ocpi_types`, `ocpi_client` and
`ocpi_server`.

### Added

- OCPI **2.1.1, 2.2, 2.2.1 and 2.3.0**: types, client requests and server routers for every module of
  each version (2.3.0 includes Payments). 2.0-only partners are refused with `UnsupportedVersion`;
  3.0 is recognised only.
- Response envelope, status codes, pagination, message-routing headers and the credentials handshake.
- The `ocpi` command line tool (`versions`, `validate`).
- Conformance payloads from the specification, and a fuzz harness for decoding untrusted JSON.
- Server authentication: `Auth`, `TokenVerifier`, `StaticTokens`, `HandshakeTokens`, and
  `issue_token_a` / `revoke_token_a` / `is_token_a` on the credentials stores.
- `OpenEnum<T>` for values a partner adds on the 2.3.0 Location and CDR types.
- Per-crate `LICENSE` and `README`, a publish dry run in CI, and RELEASING.md.

### Changed

For anyone who used the repository before this release (it had no tags):

- **Packages are renamed** to `mobilityhub-ocpi-*`. Change the dependency name in `Cargo.toml`; imports
  stay.
- **Every module router takes an `Auth`.**
- **A credentials router registers only a Token A issued with `issue_token_a`.** Without that call
  every `POST /credentials` is refused.
- The credentials routers accept the token as sent as well as Base64-encoded.
- **The credentials routers issue a new random Token C** on every `POST` and `PUT`, as the
  specification requires; the token in your own credentials is ignored. `registrations()` lists them.
- `Debug` of credentials, tokens and the client prints `***` in place of the token.
- **Money and tax rates are `rust_decimal::Decimal`**, not `f64`. The JSON is unchanged.
- **The 2.3.0 open enum fields are `OpenEnum<T>`**, and `v2_3_0::CdrLocation` is its own type.
- Public enums are `#[non_exhaustive]`.
- The client reports a non-`1xxx` OCPI status as `ClientError::Status`, and an unreadable body as
  `ClientError::Decode`, where it used to return `EmptyData`, `Http` or success.
- Requests have timeouts: 10 s to connect, 30 s in total.
- The minimum Rust version is 1.86.

### Fixed

- Six values of OCPI 2.3.0 were missing, and a payload using one failed as a whole: `MCS`, `SAE_J3400`,
  `EMAID`, `EMPLOYEES`, `TAXIS`, `TENANTS`.
- A rejected write, including `post_cdr`, could be reported as success (#254).
- `get_sessions` followed any `Link` entry, not only `rel="next"`; a missing `X-Total-Count` dropped the
  next link (#255).
- A `/versions` list with a version this crate does not know no longer fails as a whole.
- The server's next link keeps the request's filters and is a query-only reference, so it works under
  a nested router or a path-rewriting proxy; the client resolves a relative next link.
- An amount written with padding zeros or a large exponent could be read one unit off.

### Security

- 27 of the 30 server routers accepted requests without checking `Authorization`.
- `POST /credentials` accepted any bearer: anyone could register, receive Token C, and make the
  server request a URL of their choosing.
- Token C was one fixed value per store: after a `DELETE`, the previous partner's token worked again
  for the next registration.
- `url` 2.5.9 (RUSTSEC-2026-0592) and `quinn-udp` 0.5.16 (RUSTSEC-2026-0538); `pin-project-lite`
  moved off a yanked version.
- Known: `chrono` is marked unmaintained (RUSTSEC-2026-0543) and stays in the public API for now.

[Unreleased]: https://github.com/mobilityhub-vn/ocpi-rs/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/mobilityhub-vn/ocpi-rs/releases/tag/v0.1.0
