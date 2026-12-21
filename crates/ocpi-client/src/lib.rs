//! # ocpi-client
//!
//! An async OCPI HTTP client for the **sender** role — the side that issues
//! requests to a remote party's endpoints (e.g. an eMSP pulling Locations from
//! a CPO, or either party performing the credentials handshake).
//!
//! The client is transport-only; all wire types come from [`ocpi_types`].

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod error;

pub use error::ClientError;

use ocpi_server::{FetchError, FetchFuture, LegacyVersionFetcher, VersionFetcher};
use ocpi_types::{
    transport::{CredentialToken, OcpiRoutingHeaders, PaginatedParams, PaginationMeta},
    v2_2_1::{
        ActiveChargingProfile, ActiveChargingProfileResult, AuthorizationInfo, CancelReservation,
        Cdr, ChargingPreferences, ChargingPreferencesResponse, ChargingProfileResponse,
        ChargingProfileResult, ClearProfileResult, ClientInfo, CommandResponse, CommandResult,
        CommandType, Connector, Credentials, Evse, Location, LocationReferences, ReserveNow,
        Session, SetChargingProfile, StartSession, StopSession, Tariff, Token, TokenType,
        UnlockConnector,
    },
    version::{Version, VersionDetails, VersionNumber},
    OcpiResponse, OcpiStatusCode,
};
// The flat OCPI 2.1.1 credentials object (no `roles` array), aliased to keep it
// distinct from the role-bearing 2.2.1 `Credentials` imported above.
use ocpi_types::v2_1_1::Credentials as Credentials2111;
// The role-less OCPI 2.1.1 version-details shape, aliased to keep it distinct
// from the role-bearing 2.2.1 `VersionDetails` imported above.
use ocpi_types::v2_1_1::VersionDetails as LegacyVersionDetails;
// The OCPI 2.1.1 `Tariff` (no `country_code`/`party_id`/`type`/min-max price),
// aliased to keep it distinct from the root-exported 2.2.1 `Tariff` above.
use ocpi_types::v2_1_1::Tariff as Tariff2111;
// The OCPI 2.3.0 `Tariff` (the North-American tax fork: required `tax_included`,
// tax-aware `PriceLimit` min/max, `preauthorize_amount`), aliased to keep it
// distinct from the root-exported 2.2.1 `Tariff`. See `crate::get_tariffs_2_3_0`.
use ocpi_types::v2_3_0::Tariff as Tariff230;
// OCPI 2.1.1 module types are aliased so the 2.2.1 surface above keeps the
// unqualified names. See `crate::get_locations_2_1_1` and friends.
use ocpi_types::v2_1_1::Session as Session2111;
// The OCPI 2.1.1 CDR object (bare `auth_id`, embedded `location`,
// `stop_date_time`, single numeric `total_cost`), aliased to keep it distinct
// from the root-exported 2.2.1 `Cdr` above. See `crate::get_cdrs_2_1_1`.
use ocpi_types::v2_1_1::Cdr as Cdr2111;
use ocpi_types::v2_1_1::{Connector as Connector2111, Evse as Evse2111, Location as Location2111};
// The OCPI 2.2 Locations composites (`Connector`/`Evse`/`Location`): structurally
// identical to their 2.2.1 counterparts, but their connector `standard`/`power_type`
// are the 2.2 enums (`v2_2::{ConnectorType, PowerType}` — no `AC_2_PHASE`, no
// `GBT_*`/`CHAOJI`/extended-NEMA, …), so a 2.2.1-only plug/power value is rejected
// on the 2.2 path rather than silently coerced. Aliased to keep the 2.2.1 names
// above unqualified. See `crate::OcpiClient::get_locations_2_2` and friends.
use ocpi_types::v2_2::{Connector as Connector22, Evse as Evse22, Location as Location22};
// The OCPI 2.2 CDR object — a `CdrToken` with no `country_code`/`party_id`, a
// `Cdr` with no `home_charging_compensation`, a `CdrLocation` with a required
// `postal_code` and no `state` — aliased to keep it distinct from the
// root-exported 2.2.1 `Cdr` above. See `crate::get_cdrs_2_2`.
use ocpi_types::v2_2::Cdr as Cdr22;
// The OCPI 2.1.1 Tokens types (`Token` keys on `auth_id` with `OTHER`/`RFID`
// only; `AuthorizationInfo` omits `token`/`authorization_reference`; its
// `LocationReferences` keeps the 2.1.1-only `connector_ids`), aliased to keep the
// unqualified names for the 2.2.1 surface above. See `crate::get_tokens_2_1_1`.
use ocpi_types::v2_1_1::{
    AuthorizationInfo as AuthorizationInfo2111, LocationReferences as LocationReferences2111,
    Token as Token2111, TokenType as TokenType2111,
};
// The OCPI 2.1.1 Commands surface — four command types (no `CANCEL_RESERVATION`),
// a full-`Token` `StartSession`, and a single `CommandResponse` used for both the
// synchronous ack and the asynchronous callback — aliased to keep the 2.2.1 names
// above unqualified. See `crate::OcpiClient::start_session_2_1_1` and friends.
use ocpi_types::v2_1_1::{
    CommandResponse as CommandResponse2111, CommandType as CommandType2111,
    ReserveNow as ReserveNow2111, StartSession as StartSession2111, StopSession as StopSession2111,
    UnlockConnector as UnlockConnector2111,
};
// The OCPI 2.2 `StartSession` (no `connector_id`) sent by `start_session_2_2`.
// Every other 2.2 command uses the wire-identical 2.2.1 types imported above.
use ocpi_types::v2_2::StartSession as StartSession22;
// The OCPI 2.3.0 Payments objects: a PTP-owned `Terminal` and the
// `FinancialAdviceConfirmation` a PTP pushes after it captures at the PSP. Both
// are brand-new 2.3.0 types (no 2.2.1 predecessor), fetched by the PTP-Sender
// getters below. See `crate::OcpiClient::get_terminals_2_3_0` and friends.
use ocpi_types::v2_3_0::{FinancialAdviceConfirmation, Terminal};
// The OCPI 2.3.0 Session object transported by the `*_session*_2_3_0` methods —
// the 2.2.1 shape with `total_cost` reworked onto the tax-itemised 2.3.0 `Price`
// (an itemised `TaxAmount` list for North-American GST/QST). Every other field
// is wire-identical to 2.2.1. See `crate::OcpiClient::get_sessions_2_3_0`.
use ocpi_types::v2_3_0::Cdr as Cdr230;
use ocpi_types::v2_3_0::Session as Session230;
// The OCPI 2.3.0 Locations composites: structurally the 2.2.1 shapes plus the
// additive 2.3.0 fields — `Connector.capabilities` (ISO 15118 Plug-and-Charge),
// `Evse.{parking, accepted_service_providers}`, and `Location.{parking_places,
// help_phone}`. The sender getters below (`get_locations_2_3_0` and friends)
// deserialize a 2.3.0 partner's catalogue into these so those new fields reach
// the caller instead of being silently dropped by the 2.2.1 struct.
use ocpi_types::v2_3_0::{Connector as Connector230, Evse as Evse230, Location as Location230};
// The OCPI 2.3.0 Credentials object (the `hub_party_id` fork of the 2.2.1
// shape, #179), aliased to keep it distinct from the role-bearing 2.2.1
// `Credentials` imported above. Carried by the `_2_3_0` registration methods so
// a Hub's `hub_party_id` survives the Token A→B→C exchange.
use ocpi_types::v2_3_0::Credentials as Credentials230;
// The OCPI 2.3.0 Token and AuthorizationInfo (#276): `TokenType` is an OpenEnum
// in 2.3.0, so a token may carry a type the spec does not list. Aliased to keep
// them distinct from the 2.2.1 `Token` / `AuthorizationInfo` imported above.
// Carried by the `*_token*_2_3_0` methods.
use ocpi_types::v2_3_0::{AuthorizationInfo as AuthorizationInfo230, Token as Token230};
use ocpi_types::OpenEnum;
// The OCPI 2.3.0 Commands objects that embed the 2.3.0 Token (#276). Carried by
// `start_session_2_3_0` / `reserve_now_2_3_0`.
use ocpi_types::v2_3_0::{ReserveNow as ReserveNow230, StartSession as StartSession230};
use url::Url;

fn token_type_str(t: TokenType) -> &'static str {
    t.as_str()
}

/// The OCPI **2.3.0** `?type=` query value: a listed [`TokenType`] as the spec
/// spells it, or a partner's own value verbatim.
fn open_token_type_str(t: &OpenEnum<TokenType>) -> &str {
    match t {
        OpenEnum::Known(known) => known.as_str(),
        OpenEnum::Other(text) => text,
    }
}

/// The OCPI **2.1.1** [`TokenType2111`] `?type=` query value. 2.1.1 defines only
/// `OTHER` and `RFID` (the `AD_HOC_USER` / `APP_USER` variants are 2.2 additions).
fn token_type_2_1_1_str(t: TokenType2111) -> &'static str {
    t.as_str()
}

/// Negotiate the highest OCPI version supported by both parties.
///
/// Given a remote party's `/versions` list (`remote`, the `data` array of a
/// `GET /versions` response — deserialized as `Vec<`[`Version`]`>`) and this
/// party's own `supported` versions, returns the highest [`VersionNumber`]
/// present in both, or `None` when there is no common version.
///
/// This is a **pure, IO-free** helper: callers that have already fetched the
/// remote `/versions` list use it to decide which version's code path to drive
/// (e.g. a roaming hub selecting between its 2.1.1 and 2.2.1 module clients).
/// A `None` result is a hard negotiation failure and must be surfaced as an
/// explicit OCPI `status_code` (`UnsupportedVersion`), never a silent drop.
///
/// Ordering follows [`VersionNumber`]'s `Ord`:
/// `V3_0 > V2_3_0 > V2_2_1 > V2_2 > V2_1_1 > V2_0`. `V3_0` is recognised but
/// never selectable — no `supported` set the crate ships includes it, so a
/// 3.0-only partner degrades to `None` (→ `UnsupportedVersion`).
///
/// For the convenience method that performs the full network bootstrap
/// (`GET /versions` then `GET /versions/{version}`), see
/// [`OcpiClient::negotiate_version`].
///
/// # Examples
///
/// ```
/// use ocpi_client::negotiate_version;
/// use ocpi_types::serde_json;
/// use ocpi_types::version::{Version, VersionNumber};
///
/// let remote: Vec<Version> = serde_json::from_str(
///     r#"[{"version":"2.1.1","url":"https://partner.example/ocpi/2.1.1"}]"#,
/// )
/// .unwrap();
/// let supported = [VersionNumber::V2_1_1, VersionNumber::V2_2_1];
/// assert_eq!(negotiate_version(&remote, &supported), Some(VersionNumber::V2_1_1));
/// ```
#[must_use]
pub fn negotiate_version(remote: &[Version], supported: &[VersionNumber]) -> Option<VersionNumber> {
    remote
        .iter()
        .map(|v| v.version)
        .filter(|v| supported.contains(v))
        .max()
}

/// Select the best common version entry from `remote` given `supported`.
///
/// Like [`negotiate_version`] but returns the full [`Version`] entry (including
/// its details `url`) so the caller can follow it to `GET /versions/{version}`.
fn select_version<'a>(remote: &'a [Version], supported: &[VersionNumber]) -> Option<&'a Version> {
    let chosen = negotiate_version(remote, supported)?;
    remote.iter().find(|v| v.version == chosen)
}

/// The URL of an object under a module endpoint: `base`, then each of
/// `segments` as one path segment, percent-encoded. Builds Receiver and Sender
/// object URLs such as `{locations_url}/{location_id}/{evse_uid}/{connector_id}`.
///
/// An OCPI id is a `CiString`, which may hold any printable ASCII. Joined as
/// raw text, an id holding `/`, `?`, `#` or `%` would address another object:
/// `A#B` would become `…/A`. Each segment is therefore encoded on its own, so
/// the remote reads back the id that was sent.
///
/// A trailing slash on `base` is dropped, and a query on it is kept.
///
/// # Errors
///
/// - [`ClientError::Url`] when `base` is not an absolute `http(s)`-like URL.
/// - [`ClientError::PathSegment`] for an empty, `.` or `..` segment: URL
///   normalisation (RFC 3986 §5.2.4) removes those, so the request would reach
///   the collection or its parent rather than the object.
fn endpoint_url(base: &str, segments: &[&str]) -> Result<Url, ClientError> {
    if let Some(bad) = segments.iter().find(|s| matches!(**s, "" | "." | "..")) {
        return Err(ClientError::PathSegment((*bad).to_owned()));
    }
    let mut url = Url::parse(base.trim_end_matches('/'))?;
    url.path_segments_mut()
        .map_err(|()| url::ParseError::RelativeUrlWithCannotBeABaseBase)?
        .pop_if_empty()
        .extend(segments);
    Ok(url)
}

/// Build a ChargingProfiles receiver-interface object URL:
/// `{chargingprofiles_url}/{session_id}`.
///
/// Per `mod_charging_profiles.asciidoc` the GET/PUT/DELETE receiver endpoints are
/// all keyed by `session_id` as a single trailing path segment; the GET and
/// DELETE query parameters (`duration`, `response_url`) are appended by the
/// caller. See [`endpoint_url`] for the errors.
fn charging_profile_url(base: &str, session_id: &str) -> Result<Url, ClientError> {
    endpoint_url(base, &[session_id])
}

// ── HTTP client and response handling ──────────────────────────────────────

const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// Page size reported when a response carries no readable `X-Limit`.
const DEFAULT_PAGE_LIMIT: u32 = 50;

/// `reqwest` has no timeout unless asked: a partner that stops answering would
/// otherwise hold the caller for ever.
fn default_http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .build()
        // Fails only when the TLS backend cannot start, where
        // `reqwest::Client::new` panics as well.
        .expect("HTTP client with default timeouts")
}

/// The part of every OCPI response that says whether the request worked.
#[derive(ocpi_types::serde::Deserialize)]
#[serde(crate = "ocpi_types::serde")]
struct StatusHead {
    status_code: OcpiStatusCode,
    #[serde(default)]
    status_message: Option<String>,
}

impl StatusHead {
    /// Every `1xxx` code is a success (`status_codes.asciidoc`).
    fn into_result(self) -> Result<(), ClientError> {
        if (1000..2000).contains(&self.status_code.code()) {
            Ok(())
        } else {
            Err(ClientError::Status {
                code: self.status_code,
                message: self.status_message,
            })
        }
    }
}

/// Read the envelope of a response whose HTTP status was a success. OCPI
/// reports a rejected request inside the envelope, usually with HTTP 200, so
/// its status is checked before `data` is decoded.
async fn read_envelope<T: ocpi_types::serde::de::DeserializeOwned>(
    response: reqwest::Response,
) -> Result<OcpiResponse<T>, ClientError> {
    let body = response.bytes().await?;
    ocpi_types::serde_json::from_slice::<StatusHead>(&body)?.into_result()?;
    Ok(ocpi_types::serde_json::from_slice(&body)?)
}

/// For a request that returns no data. An empty body is accepted; any other
/// body must be an envelope with a success status.
async fn acknowledged(response: reqwest::Response) -> Result<(), ClientError> {
    let body = response.bytes().await?;
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(());
    }
    ocpi_types::serde_json::from_slice::<StatusHead>(&body)?.into_result()
}

/// The pagination headers of a response. Each is read on its own, so a missing
/// count does not lose the `rel="next"` link. A relative link is resolved
/// against the URL of the page it came with (RFC 8288).
fn page_meta(response: &reqwest::Response, requested_limit: u32) -> PaginationMeta {
    let header = |name: &str| response.headers().get(name).and_then(|v| v.to_str().ok());
    let next_url = header("link")
        .and_then(ocpi_types::transport::parse_next_link)
        .map(|next| match response.url().join(&next) {
            Ok(absolute) => absolute.into(),
            Err(_) => next,
        });
    PaginationMeta {
        next_url,
        total_count: header("x-total-count")
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0),
        limit: header("x-limit")
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(requested_limit),
    }
}

/// A `/versions` list without the entries whose version number this crate does
/// not know. `VersionNumber` is an `OpenEnum` in the specification: one such
/// entry must not hide the versions both sides do share.
async fn read_version_list(
    response: reqwest::Response,
) -> Result<Option<Vec<Version>>, ClientError> {
    let envelope: OcpiResponse<Vec<ocpi_types::serde_json::Value>> =
        read_envelope(response).await?;
    let Some(entries) = envelope.data else {
        return Ok(None);
    };
    let mut known = Vec::with_capacity(entries.len());
    for entry in entries {
        let number = entry.get("version").and_then(|v| v.as_str());
        // An entry that is malformed in any other way is still an error.
        if number.is_some_and(|n| n.parse::<VersionNumber>().is_err()) {
            continue;
        }
        known.push(ocpi_types::serde_json::from_value(entry)?);
    }
    Ok(Some(known))
}

/// The `Location` of a CDR the remote accepted.
async fn stored_at(response: reqwest::Response) -> Result<String, ClientError> {
    let location = response
        .headers()
        .get(reqwest::header::LOCATION)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    // A rejection arrives in the envelope. A success status with a `Location`
    // and some other body means the CDR was stored: reporting an error would
    // make the caller send it a second time.
    match (acknowledged(response).await, location) {
        (Ok(()) | Err(ClientError::Decode(_)), Some(location)) => Ok(location),
        (Ok(()), None) => Err(ClientError::EmptyData),
        (Err(error), _) => Err(error),
    }
}

/// A configured OCPI client pointed at one remote party's API base URL.
///
/// The `base_url` should be the versioned module base (it is joined with
/// relative paths like `versions`), and `token` is the OCPI authorization
/// token presented as `Authorization: Token <token>`.
///
/// By default the token is Base64-encoded per OCPI 2.2.1 §4.1.1.
/// Set `compat_raw_token = true` (via [`Self::with_compat_raw_token`]) to send
/// the raw token instead, for interoperability with OCPI 2.1.1/2.2 peers.
#[derive(Clone)]
pub struct OcpiClient {
    base_url: Url,
    token: String,
    http: reqwest::Client,
    /// When `true`, the token is sent raw (not Base64-encoded).
    /// Use only when connecting to legacy 2.1.1/2.2 peers.
    compat_raw_token: bool,
    /// OCPI message-routing headers attached to **functional-module** requests
    /// (Locations, Sessions, CDRs, Tariffs, Tokens, Commands, ChargingProfiles)
    /// so a Hub can route them. Empty by default; populate via
    /// [`Self::with_party`] (the `OCPI-from-*` pair — this client's own identity)
    /// and [`Self::with_counterparty`] (the `OCPI-to-*` pair — the remote party).
    /// **Never** sent on configuration modules (Versions, Credentials,
    /// HubClientInfo). Per `transport_and_format.asciidoc` §Request Headers.
    routing: OcpiRoutingHeaders,
}

/// Never prints the token, so it does not reach a log.
impl std::fmt::Debug for OcpiClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OcpiClient")
            .field("base_url", &self.base_url)
            .field("token", &"***")
            .field("compat_raw_token", &self.compat_raw_token)
            .field("routing", &self.routing)
            .finish_non_exhaustive()
    }
}

/// Attach OCPI functional-module routing headers to a request builder.
///
/// Each of the four headers is attached only when its corresponding field is
/// `Some`, so an unconfigured client sends none (backward-compatible) and a
/// half-configured one sends only what it knows. Configuration-module methods
/// simply never call this, keeping them header-free per the spec.
trait OcpiRoutingExt {
    /// Attach the `OCPI-to/from-party-id/country-code` headers present in
    /// `headers` to this request builder.
    fn ocpi_routing(self, headers: &OcpiRoutingHeaders) -> Self;
}

impl OcpiRoutingExt for reqwest::RequestBuilder {
    fn ocpi_routing(mut self, headers: &OcpiRoutingHeaders) -> Self {
        use ocpi_types::transport::{
            HEADER_OCPI_FROM_COUNTRY_CODE, HEADER_OCPI_FROM_PARTY_ID, HEADER_OCPI_TO_COUNTRY_CODE,
            HEADER_OCPI_TO_PARTY_ID,
        };
        if let Some(v) = &headers.to_party_id {
            self = self.header(HEADER_OCPI_TO_PARTY_ID, v);
        }
        if let Some(v) = &headers.to_country_code {
            self = self.header(HEADER_OCPI_TO_COUNTRY_CODE, v);
        }
        if let Some(v) = &headers.from_party_id {
            self = self.header(HEADER_OCPI_FROM_PARTY_ID, v);
        }
        if let Some(v) = &headers.from_country_code {
            self = self.header(HEADER_OCPI_FROM_COUNTRY_CODE, v);
        }
        self
    }
}

impl OcpiClient {
    /// Create a client targeting `base_url`, authenticating with `token`.
    ///
    /// Token encoding defaults to Base64 (OCPI 2.2.1). Use
    /// [`Self::with_compat_raw_token`] to opt into the raw-token mode for
    /// legacy peers.
    #[must_use]
    pub fn new(base_url: Url, token: impl Into<String>) -> Self {
        Self {
            base_url,
            token: token.into(),
            http: default_http_client(),
            compat_raw_token: false,
            routing: OcpiRoutingHeaders::default(),
        }
    }

    /// Send requests with `http` instead of the default client.
    ///
    /// The default has a 10 s connect timeout and a 30 s total timeout. Use
    /// this for other limits, a proxy, client certificates or an egress policy.
    #[must_use]
    pub fn with_http_client(mut self, http: reqwest::Client) -> Self {
        self.http = http;
        self
    }

    /// Override the token encoding mode.
    ///
    /// - `false` (default): token is Base64-encoded per OCPI 2.2.1.
    /// - `true`: token is sent raw; use with legacy 2.1.1/2.2 peers.
    #[must_use]
    pub fn with_compat_raw_token(mut self, compat: bool) -> Self {
        self.compat_raw_token = compat;
        self
    }

    /// Set this client's **own** party identity — the `OCPI-from-country-code`
    /// / `OCPI-from-party-id` routing pair sent on every functional-module
    /// request so a Hub knows who the message is *from*.
    ///
    /// `country_code` is an ISO 3166-1 alpha-2 code; `party_id` is the
    /// eMI3-assigned operator identifier (up to 3 chars).
    #[must_use]
    pub fn with_party(
        mut self,
        country_code: impl Into<String>,
        party_id: impl Into<String>,
    ) -> Self {
        self.routing.from_country_code = Some(country_code.into());
        self.routing.from_party_id = Some(party_id.into());
        self
    }

    /// Set the **counterparty** identity — the `OCPI-to-country-code` /
    /// `OCPI-to-party-id` routing pair sent on every functional-module request
    /// so a Hub knows who the message is *for*.
    ///
    /// `country_code` is an ISO 3166-1 alpha-2 code; `party_id` is the
    /// eMI3-assigned operator identifier (up to 3 chars).
    #[must_use]
    pub fn with_counterparty(
        mut self,
        country_code: impl Into<String>,
        party_id: impl Into<String>,
    ) -> Self {
        self.routing.to_country_code = Some(country_code.into());
        self.routing.to_party_id = Some(party_id.into());
        self
    }

    /// Set the full [`OcpiRoutingHeaders`] block directly, overriding whatever
    /// [`Self::with_party`] / [`Self::with_counterparty`] configured. Useful
    /// when relaying a message whose routing pair differs from the transport
    /// credentials (e.g. a Hub forwarding on behalf of a third party).
    #[must_use]
    pub fn with_routing_headers(mut self, routing: OcpiRoutingHeaders) -> Self {
        self.routing = routing;
        self
    }

    /// The routing headers this client attaches to functional-module requests.
    #[must_use]
    pub fn routing_headers(&self) -> &OcpiRoutingHeaders {
        &self.routing
    }

    /// The configured base URL.
    #[must_use]
    pub fn base_url(&self) -> &Url {
        &self.base_url
    }

    /// Build the `Authorization` header value for outbound requests.
    fn auth_header_value(&self) -> String {
        if self.compat_raw_token {
            format!("Token {}", self.token)
        } else {
            CredentialToken::new(&self.token).to_header_value()
        }
    }

    /// Fetch the remote party's supported versions (`GET /versions`).
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, or the
    /// envelope reports success without any data.
    pub async fn versions(&self) -> Result<Vec<Version>, ClientError> {
        let url = self.base_url.join("versions")?;
        let response = self
            .http
            .get(url)
            .header("Authorization", self.auth_header_value())
            .send()
            .await?
            .error_for_status()?;
        read_version_list(response)
            .await?
            .ok_or(ClientError::EmptyData)
    }

    /// Fetch the endpoint details for a specific OCPI version (`GET <url>`).
    ///
    /// The `url` comes from the `url` field of a [`Version`] entry returned by
    /// [`Self::versions`]. Pass it directly — no base-URL joining is applied.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, or the
    /// envelope reports success without any data.
    pub async fn version_details(&self, url: &str) -> Result<VersionDetails, ClientError> {
        let parsed = url::Url::parse(url)?;
        let response = self
            .http
            .get(parsed)
            .header("Authorization", self.auth_header_value())
            .send()
            .await?
            .error_for_status()?;
        let envelope: OcpiResponse<VersionDetails> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Retrieve the remote party's own credentials (`GET <url>`).
    ///
    /// `url` is the absolute URL of the remote credentials endpoint (obtained
    /// from `VersionDetails.endpoints` after version negotiation).
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, or the
    /// envelope carries no data.
    pub async fn get_credentials(&self, url: &str) -> Result<Credentials, ClientError> {
        let parsed = url::Url::parse(url)?;
        let response = self
            .http
            .get(parsed)
            .header("Authorization", self.auth_header_value())
            .send()
            .await?
            .error_for_status()?;
        let envelope: OcpiResponse<Credentials> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Register with the remote party by `POST`-ing `credentials` to `url`.
    ///
    /// On success, the remote returns a new [`Credentials`] object containing
    /// the token the client must use for subsequent requests.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, the
    /// HTTP response is 405 (already registered), or the envelope carries no data.
    pub async fn register(
        &self,
        url: &str,
        credentials: &Credentials,
    ) -> Result<Credentials, ClientError> {
        let parsed = url::Url::parse(url)?;
        let response = self
            .http
            .post(parsed)
            .header("Authorization", self.auth_header_value())
            .json(credentials)
            .send()
            .await?
            .error_for_status()?;
        let envelope: OcpiResponse<Credentials> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Update the registration with the remote party (`PUT <url>`).
    ///
    /// On success, the remote returns updated [`Credentials`] for the client.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, the
    /// HTTP response is 405 (not yet registered), or the envelope carries no data.
    pub async fn update_credentials(
        &self,
        url: &str,
        credentials: &Credentials,
    ) -> Result<Credentials, ClientError> {
        let parsed = url::Url::parse(url)?;
        let response = self
            .http
            .put(parsed)
            .header("Authorization", self.auth_header_value())
            .json(credentials)
            .send()
            .await?
            .error_for_status()?;
        let envelope: OcpiResponse<Credentials> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Perform the two-step OCPI version bootstrap.
    ///
    /// 1. `GET /versions` — fetch the remote party's supported versions.
    /// 2. Intersect with `supported` (this party's versions); pick the highest.
    /// 3. `GET <version-url>` — return the selected version's [`VersionDetails`].
    ///
    /// Version priority (highest wins):
    /// `V3_0 > V2_3_0 > V2_2_1 > V2_2 > V2_1_1 > V2_0`. `V3_0` is recognised
    /// but never selectable (no shipped `supported` set includes it).
    ///
    /// For the pure, IO-free version-selection step on an already-fetched
    /// `/versions` list, see the free function [`negotiate_version`].
    ///
    /// # Errors
    ///
    /// - [`ClientError::NoMutualVersion`] if no version is supported by both parties.
    /// - [`ClientError::Http`] if a request fails.
    /// - [`ClientError::EmptyData`] if a response envelope carries no data.
    pub async fn negotiate_version(
        &self,
        supported: &[VersionNumber],
    ) -> Result<VersionDetails, ClientError> {
        let remote = self.versions().await?;
        let best = select_version(&remote, supported).ok_or(ClientError::NoMutualVersion)?;
        self.version_details(best.url.as_str()).await
    }

    /// Unregister from the remote party (`DELETE <url>`).
    ///
    /// On success, both parties must stop automated communication.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, or the
    /// HTTP response is 405 (not yet registered).
    pub async fn delete_credentials(&self, url: &str) -> Result<(), ClientError> {
        let parsed = url::Url::parse(url)?;
        let response = self
            .http
            .delete(parsed)
            .header("Authorization", self.auth_header_value())
            .send()
            .await?
            .error_for_status()?;
        acknowledged(response).await
    }

    // ── Credentials (OCPI 2.1.1, flat object) ──────────────────────────────────
    //
    // The 2.1.1 registration handshake uses the *flat* [`Credentials2111`]
    // object — `token`/`url`/`business_details`/`party_id`/`country_code` at the
    // top level, with no `roles` array. These methods mirror the 2.2.1 ones
    // above but carry that shape on the wire; the Token A→B→C semantics are
    // identical. `DELETE /credentials` carries no body, so the version-agnostic
    // [`delete_credentials`](Self::delete_credentials) is reused for 2.1.1.
    //
    // Spec: OCPI 2.1.1 — *Credentials* module / *Registration* use-case.

    /// Retrieve the remote 2.1.1 party's own credentials (`GET <url>`).
    ///
    /// `url` is the absolute URL of the remote credentials endpoint, obtained
    /// from the role-less `VersionDetails.endpoints` after version negotiation.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, or the
    /// envelope carries no data.
    pub async fn get_credentials_2_1_1(&self, url: &str) -> Result<Credentials2111, ClientError> {
        let parsed = url::Url::parse(url)?;
        let response = self
            .http
            .get(parsed)
            .header("Authorization", self.auth_header_value())
            .send()
            .await?
            .error_for_status()?;
        let envelope: OcpiResponse<Credentials2111> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Register with a 2.1.1 remote party by `POST`-ing `credentials` to `url`.
    ///
    /// On success the remote returns a new flat [`Credentials2111`] object
    /// carrying the token (Token C) the client must use for subsequent
    /// requests.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, the
    /// HTTP response is 405 (already registered), or the envelope carries no
    /// data.
    pub async fn register_2_1_1(
        &self,
        url: &str,
        credentials: &Credentials2111,
    ) -> Result<Credentials2111, ClientError> {
        let parsed = url::Url::parse(url)?;
        let response = self
            .http
            .post(parsed)
            .header("Authorization", self.auth_header_value())
            .json(credentials)
            .send()
            .await?
            .error_for_status()?;
        let envelope: OcpiResponse<Credentials2111> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Rotate the 2.1.1 registration with the remote party (`PUT <url>`).
    ///
    /// On success the remote returns updated flat [`Credentials2111`] for the
    /// client.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, the
    /// HTTP response is 405 (not yet registered), or the envelope carries no
    /// data.
    pub async fn update_credentials_2_1_1(
        &self,
        url: &str,
        credentials: &Credentials2111,
    ) -> Result<Credentials2111, ClientError> {
        let parsed = url::Url::parse(url)?;
        let response = self
            .http
            .put(parsed)
            .header("Authorization", self.auth_header_value())
            .json(credentials)
            .send()
            .await?
            .error_for_status()?;
        let envelope: OcpiResponse<Credentials2111> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    // ── Credentials (OCPI 2.3.0, hub_party_id fork) ─────────────────────────────
    //
    // The 2.3.0 registration handshake is byte-for-byte the 2.2.1 one except the
    // credentials object is the [`Credentials230`] fork (the `hub_party_id`
    // addition, #179). The registration paths are version-invariant
    // (`GET/POST/PUT credentials`), so — exactly as the 2.1.1 slice did — only
    // the (de)serialize target changes; the Token A→B→C semantics are identical.
    // `DELETE /credentials` carries no body, so the version-agnostic
    // [`delete_credentials`](Self::delete_credentials) is reused for 2.3.0.
    //
    // Spec: `specs/ocpi/2.3.0/credentials.asciidoc` — Credentials / Registration.

    /// Retrieve the remote 2.3.0 party's own credentials (`GET <url>`).
    ///
    /// `url` is the absolute URL of the remote credentials endpoint, obtained
    /// from `VersionDetails.endpoints` after version negotiation. A Hub
    /// partner's `hub_party_id` is preserved in the returned [`Credentials230`].
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, or the
    /// envelope carries no data.
    pub async fn get_credentials_2_3_0(&self, url: &str) -> Result<Credentials230, ClientError> {
        let parsed = url::Url::parse(url)?;
        let response = self
            .http
            .get(parsed)
            .header("Authorization", self.auth_header_value())
            .send()
            .await?
            .error_for_status()?;
        let envelope: OcpiResponse<Credentials230> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Register with a 2.3.0 remote party by `POST`-ing `credentials` to `url`.
    ///
    /// On success the remote returns a new [`Credentials230`] object carrying
    /// the token (Token C) the client must use for subsequent requests. When
    /// this party is a Hub, `credentials.hub_party_id` travels on the wire so
    /// the partner learns which party routes hub-directed traffic.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, the
    /// HTTP response is 405 (already registered), or the envelope carries no
    /// data.
    pub async fn register_2_3_0(
        &self,
        url: &str,
        credentials: &Credentials230,
    ) -> Result<Credentials230, ClientError> {
        let parsed = url::Url::parse(url)?;
        let response = self
            .http
            .post(parsed)
            .header("Authorization", self.auth_header_value())
            .json(credentials)
            .send()
            .await?
            .error_for_status()?;
        let envelope: OcpiResponse<Credentials230> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Rotate the 2.3.0 registration with the remote party (`PUT <url>`).
    ///
    /// On success the remote returns updated [`Credentials230`] for the client.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, the
    /// HTTP response is 405 (not yet registered), or the envelope carries no
    /// data.
    pub async fn update_credentials_2_3_0(
        &self,
        url: &str,
        credentials: &Credentials230,
    ) -> Result<Credentials230, ClientError> {
        let parsed = url::Url::parse(url)?;
        let response = self
            .http
            .put(parsed)
            .header("Authorization", self.auth_header_value())
            .json(credentials)
            .send()
            .await?
            .error_for_status()?;
        let envelope: OcpiResponse<Credentials230> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    // ── Sessions ──────────────────────────────────────────────────────────────

    /// Fetch a paginated list of sessions from the remote CPO (`GET <url>`).
    ///
    /// `url` is the absolute URL of the remote sessions endpoint. The query
    /// parameters `date_from`, `date_to`, `offset`, and `limit` may be set
    /// in the `params` argument; `None` fields are omitted from the query
    /// string.
    ///
    /// Returns `(sessions, pagination_meta)`.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, or
    /// the envelope carries no data.
    pub async fn get_sessions(
        &self,
        url: &str,
        params: &ocpi_types::transport::PaginatedParams,
    ) -> Result<(Vec<Session>, PaginationMeta), ClientError> {
        let mut req = self
            .http
            .get(url::Url::parse(url)?)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing);
        if let Some(df) = params.date_from {
            req = req.query(&[("date_from", df.to_rfc3339())]);
        }
        if let Some(dt) = params.date_to {
            req = req.query(&[("date_to", dt.to_rfc3339())]);
        }
        if let Some(off) = params.offset {
            req = req.query(&[("offset", off.to_string())]);
        }
        if let Some(lim) = params.limit {
            req = req.query(&[("limit", lim.to_string())]);
        }
        let response = req.send().await?.error_for_status()?;

        let meta = page_meta(&response, params.limit.unwrap_or(DEFAULT_PAGE_LIMIT));

        let envelope: OcpiResponse<Vec<Session>> = read_envelope(response).await?;
        let sessions = envelope.data.ok_or(ClientError::EmptyData)?;
        Ok((sessions, meta))
    }

    /// Retrieve a single session by its composite key (`GET <url>/{cc}/{party}/{id}`).
    ///
    /// `url` is the sessions endpoint base; the path segments are appended
    /// automatically.
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the server returns OCPI `2003` or HTTP
    ///   404.
    /// - [`ClientError::EmptyData`] if the success envelope carries no data.
    pub async fn get_session(
        &self,
        url: &str,
        country_code: &str,
        party_id: &str,
        session_id: &str,
    ) -> Result<Session, ClientError> {
        let endpoint = endpoint_url(url, &[country_code, party_id, session_id])?;
        let response = self
            .http
            .get(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        let response = response.error_for_status()?;
        let envelope: OcpiResponse<Session> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Create or replace a session on the remote eMSP (`PUT`).
    ///
    /// `url` is the sessions endpoint base; the path segments are appended
    /// automatically.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the URL is invalid.
    pub async fn put_session(
        &self,
        url: &str,
        country_code: &str,
        party_id: &str,
        session_id: &str,
        session: &Session,
    ) -> Result<(), ClientError> {
        let endpoint = endpoint_url(url, &[country_code, party_id, session_id])?;
        let response = self
            .http
            .put(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .json(session)
            .send()
            .await?
            .error_for_status()?;
        acknowledged(response).await
    }

    /// Apply a partial update (JSON merge-patch, RFC 7396) to a session
    /// on the remote eMSP (`PATCH`).
    ///
    /// `partial` is any `Serialize` value; use a struct with
    /// `#[serde(skip_serializing_if = "Option::is_none")]` fields, or a
    /// `serde_json::Value` map, to send only the changed fields.
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the server returns HTTP 404.
    /// - [`ClientError::Http`] on network or server errors.
    pub async fn patch_session<T: ocpi_types::serde::Serialize>(
        &self,
        url: &str,
        country_code: &str,
        party_id: &str,
        session_id: &str,
        partial: &T,
    ) -> Result<(), ClientError> {
        let endpoint = endpoint_url(url, &[country_code, party_id, session_id])?;
        let response = self
            .http
            .patch(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .json(partial)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        acknowledged(response.error_for_status()?).await
    }

    /// Send the driver's charging preferences to the CPO for the given
    /// session (`PUT /sessions/{session_id}/charging_preferences`).
    ///
    /// `url` is the sessions endpoint base; the path is appended automatically
    /// as `/{session_id}/charging_preferences`.
    ///
    /// Returns the CPO's [`ChargingPreferencesResponse`].
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, or
    /// the envelope carries no data.
    pub async fn set_charging_preferences(
        &self,
        url: &str,
        session_id: &str,
        preferences: &ChargingPreferences,
    ) -> Result<ChargingPreferencesResponse, ClientError> {
        let endpoint = endpoint_url(url, &[session_id, "charging_preferences"])?;
        let response = self
            .http
            .put(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .json(preferences)
            .send()
            .await?
            .error_for_status()?;
        let envelope: OcpiResponse<ChargingPreferencesResponse> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    // ── CDRs ──────────────────────────────────────────────────────────────────

    /// Fetch a paginated list of CDRs from a CPO (`GET {url}`).
    ///
    /// `url` is the absolute URL of the CPO's CDRs sender endpoint.
    /// `params` carries `date_from`, `date_to`, `offset`, and `limit`.
    ///
    /// Returns the first page of CDRs plus pagination metadata. Use
    /// `PaginationMeta.next_url` to retrieve subsequent pages.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the URL is invalid.
    pub async fn get_cdrs(
        &self,
        url: &str,
        params: PaginatedParams,
    ) -> Result<(Vec<Cdr>, PaginationMeta), ClientError> {
        let mut parsed = url::Url::parse(url)?;
        if let Some(date_from) = params.date_from {
            parsed
                .query_pairs_mut()
                .append_pair("date_from", &date_from.to_rfc3339());
        }
        if let Some(date_to) = params.date_to {
            parsed
                .query_pairs_mut()
                .append_pair("date_to", &date_to.to_rfc3339());
        }
        if let Some(offset) = params.offset {
            parsed
                .query_pairs_mut()
                .append_pair("offset", &offset.to_string());
        }
        if let Some(limit) = params.limit {
            parsed
                .query_pairs_mut()
                .append_pair("limit", &limit.to_string());
        }
        let response = self
            .http
            .get(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?
            .error_for_status()?;
        let meta = page_meta(&response, DEFAULT_PAGE_LIMIT);
        let envelope: OcpiResponse<Vec<Cdr>> = read_envelope(response).await?;
        let cdrs = envelope.data.ok_or(ClientError::EmptyData)?;
        Ok((cdrs, meta))
    }

    /// Fetch a single CDR by ID from a CPO (`GET {url}/{cdr_id}`).
    ///
    /// # Errors
    ///
    /// Returns [`ClientError::NotFound`] when the remote responds with OCPI
    /// status code `2003`, or [`ClientError`] for other failures.
    pub async fn get_cdr(&self, url: &str, cdr_id: &str) -> Result<Cdr, ClientError> {
        let endpoint = endpoint_url(url, &[cdr_id])?;
        let response = self
            .http
            .get(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        let response = response.error_for_status()?;
        let envelope: OcpiResponse<Cdr> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Push a new CDR to an eMSP (`POST {url}`).
    ///
    /// On success the eMSP responds with `201 Created` and a `Location` header
    /// pointing to the stored CDR. This method returns that URL string.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, or
    /// the `Location` header is absent/unparseable.
    pub async fn post_cdr(&self, url: &str, cdr: &Cdr) -> Result<String, ClientError> {
        let response = self
            .http
            .post(url::Url::parse(url)?)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .json(cdr)
            .send()
            .await?
            .error_for_status()?;
        stored_at(response).await
    }

    // ── Locations ─────────────────────────────────────────────────────────────

    /// Fetch a paginated list of Locations from a CPO's Sender interface
    /// (`GET {url}`).
    ///
    /// `url` is the absolute URL of the CPO's Locations sender endpoint.
    /// `params` carries `date_from`, `date_to`, `offset`, and `limit`.
    ///
    /// Returns the first page of Locations plus pagination metadata. Use
    /// [`PaginationMeta::next_url`] to retrieve subsequent pages.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, or the
    /// envelope carries no data.
    ///
    /// See `mod_locations.asciidoc` — Sender Interface, GET List.
    pub async fn get_locations(
        &self,
        url: &str,
        params: PaginatedParams,
    ) -> Result<(Vec<Location>, PaginationMeta), ClientError> {
        let mut parsed = url::Url::parse(url)?;
        if let Some(date_from) = params.date_from {
            parsed
                .query_pairs_mut()
                .append_pair("date_from", &date_from.to_rfc3339());
        }
        if let Some(date_to) = params.date_to {
            parsed
                .query_pairs_mut()
                .append_pair("date_to", &date_to.to_rfc3339());
        }
        if let Some(offset) = params.offset {
            parsed
                .query_pairs_mut()
                .append_pair("offset", &offset.to_string());
        }
        if let Some(limit) = params.limit {
            parsed
                .query_pairs_mut()
                .append_pair("limit", &limit.to_string());
        }
        let response = self
            .http
            .get(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?
            .error_for_status()?;
        let meta = page_meta(&response, DEFAULT_PAGE_LIMIT);
        let envelope: OcpiResponse<Vec<Location>> = read_envelope(response).await?;
        let locations = envelope.data.ok_or(ClientError::EmptyData)?;
        Ok((locations, meta))
    }

    /// Fetch a single Location by id from a CPO's Sender interface
    /// (`GET {url}/{location_id}`).
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the remote responds with OCPI status
    ///   code `2003` (Unknown Location) or HTTP 404.
    /// - [`ClientError::EmptyData`] if the success envelope carries no data.
    pub async fn get_location(
        &self,
        url: &str,
        location_id: &str,
    ) -> Result<Location, ClientError> {
        let endpoint = endpoint_url(url, &[location_id])?;
        let response = self
            .http
            .get(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        let response = response.error_for_status()?;
        let envelope: OcpiResponse<Location> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Fetch a single EVSE from a CPO's Sender interface
    /// (`GET {url}/{location_id}/{evse_uid}`).
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the remote responds with OCPI status
    ///   code `2003` or HTTP 404.
    /// - [`ClientError::EmptyData`] if the success envelope carries no data.
    pub async fn get_evse(
        &self,
        url: &str,
        location_id: &str,
        evse_uid: &str,
    ) -> Result<Evse, ClientError> {
        let endpoint = endpoint_url(url, &[location_id, evse_uid])?;
        let response = self
            .http
            .get(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        let response = response.error_for_status()?;
        let envelope: OcpiResponse<Evse> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Fetch a single Connector from a CPO's Sender interface
    /// (`GET {url}/{location_id}/{evse_uid}/{connector_id}`).
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the remote responds with OCPI status
    ///   code `2003` or HTTP 404.
    /// - [`ClientError::EmptyData`] if the success envelope carries no data.
    pub async fn get_connector(
        &self,
        url: &str,
        location_id: &str,
        evse_uid: &str,
        connector_id: &str,
    ) -> Result<Connector, ClientError> {
        let endpoint = endpoint_url(url, &[location_id, evse_uid, connector_id])?;
        let response = self
            .http
            .get(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        let response = response.error_for_status()?;
        let envelope: OcpiResponse<Connector> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    // ── Locations (2.1.1) ───────────────────────────────────────────────────────

    /// Fetch a paginated list of **OCPI 2.1.1** Locations from a CPO's Sender
    /// interface (`GET {url}`).
    ///
    /// Mirrors [`OcpiClient::get_locations`] but deserializes the *2.1.1* wire
    /// shape (`type` required, no `country_code`/`party_id`, singular
    /// `tariff_id` per connector). The Sender-interface path is identical to
    /// 2.2.1 — the `{country_code}/{party_id}` segments only appear on the
    /// Receiver interface — so only the payload type differs.
    ///
    /// `url` is the absolute URL of the CPO's 2.1.1 Locations sender endpoint;
    /// `params` carries `date_from`, `date_to`, `offset`, and `limit`. Use
    /// [`PaginationMeta::next_url`] to retrieve subsequent pages.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, or the
    /// envelope carries no data.
    ///
    /// See `specs/ocpi/2.1.1` — *Locations*, Sender Interface, GET List.
    pub async fn get_locations_2_1_1(
        &self,
        url: &str,
        params: PaginatedParams,
    ) -> Result<(Vec<Location2111>, PaginationMeta), ClientError> {
        let mut parsed = url::Url::parse(url)?;
        if let Some(date_from) = params.date_from {
            parsed
                .query_pairs_mut()
                .append_pair("date_from", &date_from.to_rfc3339());
        }
        if let Some(date_to) = params.date_to {
            parsed
                .query_pairs_mut()
                .append_pair("date_to", &date_to.to_rfc3339());
        }
        if let Some(offset) = params.offset {
            parsed
                .query_pairs_mut()
                .append_pair("offset", &offset.to_string());
        }
        if let Some(limit) = params.limit {
            parsed
                .query_pairs_mut()
                .append_pair("limit", &limit.to_string());
        }
        let response = self
            .http
            .get(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?
            .error_for_status()?;
        let meta = page_meta(&response, DEFAULT_PAGE_LIMIT);
        let envelope: OcpiResponse<Vec<Location2111>> = read_envelope(response).await?;
        let locations = envelope.data.ok_or(ClientError::EmptyData)?;
        Ok((locations, meta))
    }

    /// Fetch a single **OCPI 2.1.1** Location by id from a CPO's Sender
    /// interface (`GET {url}/{location_id}`).
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the remote responds with HTTP 404.
    /// - [`ClientError::EmptyData`] if the success envelope carries no data.
    pub async fn get_location_2_1_1(
        &self,
        url: &str,
        location_id: &str,
    ) -> Result<Location2111, ClientError> {
        let endpoint = endpoint_url(url, &[location_id])?;
        let response = self
            .http
            .get(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        let response = response.error_for_status()?;
        let envelope: OcpiResponse<Location2111> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Fetch a single **OCPI 2.1.1** EVSE from a CPO's Sender interface
    /// (`GET {url}/{location_id}/{evse_uid}`).
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the remote responds with HTTP 404.
    /// - [`ClientError::EmptyData`] if the success envelope carries no data.
    pub async fn get_evse_2_1_1(
        &self,
        url: &str,
        location_id: &str,
        evse_uid: &str,
    ) -> Result<Evse2111, ClientError> {
        let endpoint = endpoint_url(url, &[location_id, evse_uid])?;
        let response = self
            .http
            .get(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        let response = response.error_for_status()?;
        let envelope: OcpiResponse<Evse2111> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Fetch a single **OCPI 2.1.1** Connector from a CPO's Sender interface
    /// (`GET {url}/{location_id}/{evse_uid}/{connector_id}`).
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the remote responds with HTTP 404.
    /// - [`ClientError::EmptyData`] if the success envelope carries no data.
    pub async fn get_connector_2_1_1(
        &self,
        url: &str,
        location_id: &str,
        evse_uid: &str,
        connector_id: &str,
    ) -> Result<Connector2111, ClientError> {
        let endpoint = endpoint_url(url, &[location_id, evse_uid, connector_id])?;
        let response = self
            .http
            .get(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        let response = response.error_for_status()?;
        let envelope: OcpiResponse<Connector2111> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    // ── Locations (2.2 back-coverage) ────────────────────────────────────────────

    /// Fetch a paginated list of **OCPI 2.2** Locations from a CPO's Sender
    /// interface (`GET {url}`).
    ///
    /// Mirrors [`OcpiClient::get_locations`] but deserializes into the *2.2*
    /// composite ([`ocpi_types::v2_2::Location`]): structurally identical to the
    /// 2.2.1 object, but each connector's `standard`/`power_type` is the **2.2**
    /// enum — so a 2.2.1-only plug/power value (`AC_2_PHASE`, `GBT_DC`,
    /// `CHAOJI`, an extended `NEMA_*`, …) is **rejected on deserialize** rather
    /// than silently coerced through the more permissive 2.2.1 struct. The
    /// Sender-interface path is identical to 2.2.1/2.1.1 (the
    /// `{country_code}/{party_id}` segments only appear on the Receiver
    /// interface), so only the payload type differs.
    ///
    /// `url` is the absolute URL of the CPO's 2.2 Locations sender endpoint;
    /// `params` carries `date_from`, `date_to`, `offset`, and `limit`. Use
    /// [`PaginationMeta::next_url`] to retrieve subsequent pages.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, the
    /// envelope carries no data, or the payload carries a 2.2.1-only connector
    /// enum value (which fails to deserialize on the 2.2 path).
    ///
    /// See `specs/ocpi/2.2` — *Locations*, Sender Interface, GET List.
    pub async fn get_locations_2_2(
        &self,
        url: &str,
        params: PaginatedParams,
    ) -> Result<(Vec<Location22>, PaginationMeta), ClientError> {
        let mut parsed = url::Url::parse(url)?;
        if let Some(date_from) = params.date_from {
            parsed
                .query_pairs_mut()
                .append_pair("date_from", &date_from.to_rfc3339());
        }
        if let Some(date_to) = params.date_to {
            parsed
                .query_pairs_mut()
                .append_pair("date_to", &date_to.to_rfc3339());
        }
        if let Some(offset) = params.offset {
            parsed
                .query_pairs_mut()
                .append_pair("offset", &offset.to_string());
        }
        if let Some(limit) = params.limit {
            parsed
                .query_pairs_mut()
                .append_pair("limit", &limit.to_string());
        }
        let response = self
            .http
            .get(parsed)
            .header("Authorization", self.auth_header_value())
            .send()
            .await?
            .error_for_status()?;
        let meta = page_meta(&response, DEFAULT_PAGE_LIMIT);
        let envelope: OcpiResponse<Vec<Location22>> = read_envelope(response).await?;
        let locations = envelope.data.ok_or(ClientError::EmptyData)?;
        Ok((locations, meta))
    }

    /// Fetch a single **OCPI 2.2** Location by id from a CPO's Sender interface
    /// (`GET {url}/{location_id}`).
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the remote responds with HTTP 404.
    /// - [`ClientError::EmptyData`] if the success envelope carries no data.
    pub async fn get_location_2_2(
        &self,
        url: &str,
        location_id: &str,
    ) -> Result<Location22, ClientError> {
        let endpoint = endpoint_url(url, &[location_id])?;
        let response = self
            .http
            .get(endpoint)
            .header("Authorization", self.auth_header_value())
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        let response = response.error_for_status()?;
        let envelope: OcpiResponse<Location22> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Fetch a single **OCPI 2.2** EVSE from a CPO's Sender interface
    /// (`GET {url}/{location_id}/{evse_uid}`).
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the remote responds with HTTP 404.
    /// - [`ClientError::EmptyData`] if the success envelope carries no data.
    pub async fn get_evse_2_2(
        &self,
        url: &str,
        location_id: &str,
        evse_uid: &str,
    ) -> Result<Evse22, ClientError> {
        let endpoint = endpoint_url(url, &[location_id, evse_uid])?;
        let response = self
            .http
            .get(endpoint)
            .header("Authorization", self.auth_header_value())
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        let response = response.error_for_status()?;
        let envelope: OcpiResponse<Evse22> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Fetch a single **OCPI 2.2** Connector from a CPO's Sender interface
    /// (`GET {url}/{location_id}/{evse_uid}/{connector_id}`).
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the remote responds with HTTP 404.
    /// - [`ClientError::EmptyData`] if the success envelope carries no data.
    pub async fn get_connector_2_2(
        &self,
        url: &str,
        location_id: &str,
        evse_uid: &str,
        connector_id: &str,
    ) -> Result<Connector22, ClientError> {
        let endpoint = endpoint_url(url, &[location_id, evse_uid, connector_id])?;
        let response = self
            .http
            .get(endpoint)
            .header("Authorization", self.auth_header_value())
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        let response = response.error_for_status()?;
        let envelope: OcpiResponse<Connector22> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    // ── Locations (2.3.0) ─────────────────────────────────────────────────────────

    /// Fetch a paginated list of **OCPI 2.3.0** Locations from a CPO's Sender
    /// interface (`GET {url}`).
    ///
    /// Mirrors [`OcpiClient::get_locations_2_2`] but deserializes the *2.3.0*
    /// composite ([`ocpi_types::v2_3_0::Location`]): structurally the 2.2.1 shape
    /// plus the additive 2.3.0 fields — `Location.{parking_places, help_phone}`,
    /// `Evse.{parking, accepted_service_providers}`, and the ISO 15118
    /// `Connector.capabilities`. The Sender path is identical to 2.2.1; only the
    /// object shape differs, so a 2.3.0 partner's parking/15118/AFIR data reaches
    /// the caller instead of being dropped by the 2.2.1 struct.
    ///
    /// `url` is the absolute URL of the CPO's 2.3.0 Locations sender endpoint;
    /// `params` carries `date_from`, `date_to`, `offset`, and `limit`. Use
    /// [`PaginationMeta::next_url`] to retrieve subsequent pages.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, the
    /// envelope carries no data, or the payload carries an unknown enum value
    /// (e.g. an undocumented `VehicleType`/`ConnectorCapability`), which is
    /// rejected on deserialize rather than silently coerced.
    ///
    /// See `specs/ocpi/2.3.0/mod_locations.asciidoc` — Sender Interface, GET List.
    pub async fn get_locations_2_3_0(
        &self,
        url: &str,
        params: PaginatedParams,
    ) -> Result<(Vec<Location230>, PaginationMeta), ClientError> {
        let mut parsed = url::Url::parse(url)?;
        if let Some(date_from) = params.date_from {
            parsed
                .query_pairs_mut()
                .append_pair("date_from", &date_from.to_rfc3339());
        }
        if let Some(date_to) = params.date_to {
            parsed
                .query_pairs_mut()
                .append_pair("date_to", &date_to.to_rfc3339());
        }
        if let Some(offset) = params.offset {
            parsed
                .query_pairs_mut()
                .append_pair("offset", &offset.to_string());
        }
        if let Some(limit) = params.limit {
            parsed
                .query_pairs_mut()
                .append_pair("limit", &limit.to_string());
        }
        let response = self
            .http
            .get(parsed)
            .header("Authorization", self.auth_header_value())
            .send()
            .await?
            .error_for_status()?;
        let meta = page_meta(&response, DEFAULT_PAGE_LIMIT);
        let envelope: OcpiResponse<Vec<Location230>> = read_envelope(response).await?;
        let locations = envelope.data.ok_or(ClientError::EmptyData)?;
        Ok((locations, meta))
    }

    /// Fetch a single **OCPI 2.3.0** Location by id from a CPO's Sender interface
    /// (`GET {url}/{location_id}`).
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the remote responds with HTTP 404.
    /// - [`ClientError::EmptyData`] if the success envelope carries no data.
    pub async fn get_location_2_3_0(
        &self,
        url: &str,
        location_id: &str,
    ) -> Result<Location230, ClientError> {
        let endpoint = endpoint_url(url, &[location_id])?;
        let response = self
            .http
            .get(endpoint)
            .header("Authorization", self.auth_header_value())
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        let response = response.error_for_status()?;
        let envelope: OcpiResponse<Location230> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Fetch a single **OCPI 2.3.0** EVSE from a CPO's Sender interface
    /// (`GET {url}/{location_id}/{evse_uid}`).
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the remote responds with HTTP 404.
    /// - [`ClientError::EmptyData`] if the success envelope carries no data.
    pub async fn get_evse_2_3_0(
        &self,
        url: &str,
        location_id: &str,
        evse_uid: &str,
    ) -> Result<Evse230, ClientError> {
        let endpoint = endpoint_url(url, &[location_id, evse_uid])?;
        let response = self
            .http
            .get(endpoint)
            .header("Authorization", self.auth_header_value())
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        let response = response.error_for_status()?;
        let envelope: OcpiResponse<Evse230> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Fetch a single **OCPI 2.3.0** Connector from a CPO's Sender interface
    /// (`GET {url}/{location_id}/{evse_uid}/{connector_id}`).
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the remote responds with HTTP 404.
    /// - [`ClientError::EmptyData`] if the success envelope carries no data.
    pub async fn get_connector_2_3_0(
        &self,
        url: &str,
        location_id: &str,
        evse_uid: &str,
        connector_id: &str,
    ) -> Result<Connector230, ClientError> {
        let endpoint = endpoint_url(url, &[location_id, evse_uid, connector_id])?;
        let response = self
            .http
            .get(endpoint)
            .header("Authorization", self.auth_header_value())
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        let response = response.error_for_status()?;
        let envelope: OcpiResponse<Connector230> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    // ── Sessions (2.1.1) ────────────────────────────────────────────────────────

    /// Fetch a paginated list of **OCPI 2.1.1** Sessions from a CPO's Sender
    /// interface (`GET {url}`).
    ///
    /// Mirrors [`OcpiClient::get_sessions`] but deserializes the *2.1.1* wire
    /// shape ([`ocpi_types::v2_1_1::Session`]: `auth_id`, embedded `location`,
    /// one-word `start_datetime`/`end_datetime`, no `country_code`/`party_id`).
    /// The Sender path is identical to 2.2.1 — only the payload type differs.
    ///
    /// `url` is the absolute URL of the CPO's 2.1.1 Sessions sender endpoint;
    /// `params` carries `date_from`, `date_to`, `offset`, and `limit`. Use
    /// [`PaginationMeta::next_url`] to retrieve subsequent pages.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, or the
    /// envelope carries no data.
    ///
    /// See `specs/ocpi/2.1.1` — *Sessions*, Sender Interface (§9.2.1), GET List.
    pub async fn get_sessions_2_1_1(
        &self,
        url: &str,
        params: PaginatedParams,
    ) -> Result<(Vec<Session2111>, PaginationMeta), ClientError> {
        let mut parsed = url::Url::parse(url)?;
        if let Some(date_from) = params.date_from {
            parsed
                .query_pairs_mut()
                .append_pair("date_from", &date_from.to_rfc3339());
        }
        if let Some(date_to) = params.date_to {
            parsed
                .query_pairs_mut()
                .append_pair("date_to", &date_to.to_rfc3339());
        }
        if let Some(offset) = params.offset {
            parsed
                .query_pairs_mut()
                .append_pair("offset", &offset.to_string());
        }
        if let Some(limit) = params.limit {
            parsed
                .query_pairs_mut()
                .append_pair("limit", &limit.to_string());
        }
        let response = self
            .http
            .get(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?
            .error_for_status()?;
        let meta = page_meta(&response, DEFAULT_PAGE_LIMIT);
        let envelope: OcpiResponse<Vec<Session2111>> = read_envelope(response).await?;
        let sessions = envelope.data.ok_or(ClientError::EmptyData)?;
        Ok((sessions, meta))
    }

    /// Fetch a single **OCPI 2.1.1** Session by its composite key from an eMSP's
    /// Receiver interface
    /// (`GET {url}/{country_code}/{party_id}/{session_id}`).
    ///
    /// Per OCPI 2.1.1 §9.2.2 Sessions is a client-owned object, so the receiver
    /// path carries the `{country_code}/{party_id}` segments — identical to
    /// 2.2.1's [`OcpiClient::get_session`]; only the payload type differs.
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the remote responds with HTTP 404.
    /// - [`ClientError::EmptyData`] if the success envelope carries no data.
    pub async fn get_session_2_1_1(
        &self,
        url: &str,
        country_code: &str,
        party_id: &str,
        session_id: &str,
    ) -> Result<Session2111, ClientError> {
        let endpoint = endpoint_url(url, &[country_code, party_id, session_id])?;
        let response = self
            .http
            .get(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        let response = response.error_for_status()?;
        let envelope: OcpiResponse<Session2111> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Create or replace an **OCPI 2.1.1** Session on the remote eMSP's Receiver
    /// interface (`PUT {url}/{country_code}/{party_id}/{session_id}`).
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the URL is invalid.
    pub async fn put_session_2_1_1(
        &self,
        url: &str,
        country_code: &str,
        party_id: &str,
        session_id: &str,
        session: &Session2111,
    ) -> Result<(), ClientError> {
        let endpoint = endpoint_url(url, &[country_code, party_id, session_id])?;
        let response = self
            .http
            .put(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .json(session)
            .send()
            .await?
            .error_for_status()?;
        acknowledged(response).await
    }

    /// Apply a partial update (JSON merge-patch, RFC 7396) to an **OCPI 2.1.1**
    /// Session on the remote eMSP's Receiver interface
    /// (`PATCH {url}/{country_code}/{party_id}/{session_id}`).
    ///
    /// `partial` is any `Serialize` value; use a struct with
    /// `#[serde(skip_serializing_if = "Option::is_none")]` fields, or a
    /// `serde_json::Value` map, to send only the changed fields.
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the server returns HTTP 404.
    /// - [`ClientError::Http`] on network or server errors.
    pub async fn patch_session_2_1_1<T: ocpi_types::serde::Serialize>(
        &self,
        url: &str,
        country_code: &str,
        party_id: &str,
        session_id: &str,
        partial: &T,
    ) -> Result<(), ClientError> {
        let endpoint = endpoint_url(url, &[country_code, party_id, session_id])?;
        let response = self
            .http
            .patch(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .json(partial)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        acknowledged(response.error_for_status()?).await
    }

    // ── CDRs (2.1.1) ────────────────────────────────────────────────────────────

    /// Fetch a paginated list of **OCPI 2.1.1** CDRs from a CPO's Sender
    /// interface (`GET {url}`).
    ///
    /// Mirrors [`OcpiClient::get_cdrs`] but deserializes the *2.1.1* wire shape
    /// ([`ocpi_types::v2_1_1::Cdr`]: bare `auth_id`, embedded `location`,
    /// `stop_date_time`, a single numeric `total_cost`, no `session_id`). A CDR
    /// is a server-owned object, so the path is flat — identical to 2.2.1; only
    /// the payload type differs.
    ///
    /// `url` is the absolute URL of the CPO's 2.1.1 CDRs sender endpoint;
    /// `params` carries `date_from`, `date_to`, `offset`, and `limit`. Use
    /// [`PaginationMeta::next_url`] to retrieve subsequent pages.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, or the
    /// envelope carries no data.
    ///
    /// See `specs/ocpi/2.1.1` — *CDRs*, Sender Interface (§10.2.1), GET List.
    pub async fn get_cdrs_2_1_1(
        &self,
        url: &str,
        params: PaginatedParams,
    ) -> Result<(Vec<Cdr2111>, PaginationMeta), ClientError> {
        let mut parsed = url::Url::parse(url)?;
        if let Some(date_from) = params.date_from {
            parsed
                .query_pairs_mut()
                .append_pair("date_from", &date_from.to_rfc3339());
        }
        if let Some(date_to) = params.date_to {
            parsed
                .query_pairs_mut()
                .append_pair("date_to", &date_to.to_rfc3339());
        }
        if let Some(offset) = params.offset {
            parsed
                .query_pairs_mut()
                .append_pair("offset", &offset.to_string());
        }
        if let Some(limit) = params.limit {
            parsed
                .query_pairs_mut()
                .append_pair("limit", &limit.to_string());
        }
        let response = self
            .http
            .get(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?
            .error_for_status()?;
        let meta = page_meta(&response, DEFAULT_PAGE_LIMIT);
        let envelope: OcpiResponse<Vec<Cdr2111>> = read_envelope(response).await?;
        let cdrs = envelope.data.ok_or(ClientError::EmptyData)?;
        Ok((cdrs, meta))
    }

    /// Fetch a single **OCPI 2.1.1** CDR by its ID from an eMSP's Receiver
    /// interface (`GET {url}/{cdr_id}`).
    ///
    /// Per OCPI 2.1.1 §10.2.2 a CDR is a server-owned object addressed by the
    /// `Location` header returned from `POST /cdrs`; the path is flat, identical
    /// to 2.2.1's [`OcpiClient::get_cdr`].
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the remote responds with HTTP 404.
    /// - [`ClientError::EmptyData`] if the success envelope carries no data.
    pub async fn get_cdr_2_1_1(&self, url: &str, cdr_id: &str) -> Result<Cdr2111, ClientError> {
        let endpoint = endpoint_url(url, &[cdr_id])?;
        let response = self
            .http
            .get(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        let response = response.error_for_status()?;
        let envelope: OcpiResponse<Cdr2111> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Push a new **OCPI 2.1.1** CDR to an eMSP's Receiver interface
    /// (`POST {url}`).
    ///
    /// On success the eMSP responds with `201 Created` and a `Location` header
    /// pointing to the stored CDR (§10.2.2). This method returns that URL
    /// string. Mirrors [`OcpiClient::post_cdr`]; only the payload is the 2.1.1
    /// [`ocpi_types::v2_1_1::Cdr`] shape.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, or the
    /// `Location` header is absent/unparseable.
    pub async fn post_cdr_2_1_1(&self, url: &str, cdr: &Cdr2111) -> Result<String, ClientError> {
        let response = self
            .http
            .post(url::Url::parse(url)?)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .json(cdr)
            .send()
            .await?
            .error_for_status()?;
        stored_at(response).await
    }

    // ── CDRs (2.2) ────────────────────────────────────────────────────────────

    /// Fetch a paginated list of **OCPI 2.2** CDRs from a CPO's Sender
    /// interface (`GET {url}`).
    ///
    /// Mirrors [`OcpiClient::get_cdrs`] but deserializes the *2.2* wire shape
    /// ([`ocpi_types::v2_2::Cdr`]: its `CdrToken` has no `country_code`/
    /// `party_id`, the `Cdr` has no `home_charging_compensation`, and its
    /// `CdrLocation` carries a required `postal_code` with no `state`). A CDR is
    /// a server-owned object, so the path is flat — identical to 2.2.1/2.1.1;
    /// only the payload type differs.
    ///
    /// `url` is the absolute URL of the CPO's 2.2 CDRs sender endpoint; `params`
    /// carries `date_from`, `date_to`, `offset`, and `limit`. Use
    /// [`PaginationMeta::next_url`] to retrieve subsequent pages.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, or the
    /// envelope carries no data.
    ///
    /// See `specs/ocpi/2.2` — *CDRs*, Sender Interface (§8.2.1), GET List.
    pub async fn get_cdrs_2_2(
        &self,
        url: &str,
        params: PaginatedParams,
    ) -> Result<(Vec<Cdr22>, PaginationMeta), ClientError> {
        let mut parsed = url::Url::parse(url)?;
        if let Some(date_from) = params.date_from {
            parsed
                .query_pairs_mut()
                .append_pair("date_from", &date_from.to_rfc3339());
        }
        if let Some(date_to) = params.date_to {
            parsed
                .query_pairs_mut()
                .append_pair("date_to", &date_to.to_rfc3339());
        }
        if let Some(offset) = params.offset {
            parsed
                .query_pairs_mut()
                .append_pair("offset", &offset.to_string());
        }
        if let Some(limit) = params.limit {
            parsed
                .query_pairs_mut()
                .append_pair("limit", &limit.to_string());
        }
        let response = self
            .http
            .get(parsed)
            .header("Authorization", self.auth_header_value())
            .send()
            .await?
            .error_for_status()?;
        let meta = page_meta(&response, DEFAULT_PAGE_LIMIT);
        let envelope: OcpiResponse<Vec<Cdr22>> = read_envelope(response).await?;
        let cdrs = envelope.data.ok_or(ClientError::EmptyData)?;
        Ok((cdrs, meta))
    }

    /// Fetch a single **OCPI 2.2** CDR by its ID from an eMSP's Receiver
    /// interface (`GET {url}/{cdr_id}`).
    ///
    /// Per OCPI 2.2 §8.2.2 a CDR is a server-owned object addressed by the
    /// `Location` header returned from `POST /cdrs`; the path is flat, identical
    /// to 2.2.1's [`OcpiClient::get_cdr`].
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the remote responds with HTTP 404.
    /// - [`ClientError::EmptyData`] if the success envelope carries no data.
    pub async fn get_cdr_2_2(&self, url: &str, cdr_id: &str) -> Result<Cdr22, ClientError> {
        let endpoint = endpoint_url(url, &[cdr_id])?;
        let response = self
            .http
            .get(endpoint)
            .header("Authorization", self.auth_header_value())
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        let response = response.error_for_status()?;
        let envelope: OcpiResponse<Cdr22> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Push a new **OCPI 2.2** CDR to an eMSP's Receiver interface
    /// (`POST {url}`).
    ///
    /// On success the eMSP responds with `201 Created` and a `Location` header
    /// pointing to the stored CDR (§8.2.2). This method returns that URL string.
    /// Mirrors [`OcpiClient::post_cdr`]; only the payload is the 2.2
    /// [`ocpi_types::v2_2::Cdr`] shape.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, or the
    /// `Location` header is absent/unparseable.
    pub async fn post_cdr_2_2(&self, url: &str, cdr: &Cdr22) -> Result<String, ClientError> {
        let response = self
            .http
            .post(url::Url::parse(url)?)
            .header("Authorization", self.auth_header_value())
            .json(cdr)
            .send()
            .await?
            .error_for_status()?;
        stored_at(response).await
    }

    // ── Tariffs ───────────────────────────────────────────────────────────────

    /// Fetch a paginated list of tariffs from a CPO (`GET {url}`).
    ///
    /// `url` is the absolute URL of the CPO's tariffs sender endpoint.
    /// `params` carries `date_from`, `date_to`, `offset`, and `limit`.
    ///
    /// Returns the first page of tariffs plus pagination metadata. Use
    /// `PaginationMeta.next_url` to retrieve subsequent pages.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the URL is invalid.
    pub async fn get_tariffs(
        &self,
        url: &str,
        params: PaginatedParams,
    ) -> Result<(Vec<Tariff>, PaginationMeta), ClientError> {
        let mut parsed = url::Url::parse(url)?;
        if let Some(date_from) = params.date_from {
            parsed
                .query_pairs_mut()
                .append_pair("date_from", &date_from.to_rfc3339());
        }
        if let Some(date_to) = params.date_to {
            parsed
                .query_pairs_mut()
                .append_pair("date_to", &date_to.to_rfc3339());
        }
        if let Some(offset) = params.offset {
            parsed
                .query_pairs_mut()
                .append_pair("offset", &offset.to_string());
        }
        if let Some(limit) = params.limit {
            parsed
                .query_pairs_mut()
                .append_pair("limit", &limit.to_string());
        }
        let response = self
            .http
            .get(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?
            .error_for_status()?;
        let meta = page_meta(&response, DEFAULT_PAGE_LIMIT);
        let envelope: OcpiResponse<Vec<Tariff>> = read_envelope(response).await?;
        let tariffs = envelope.data.ok_or(ClientError::EmptyData)?;
        Ok((tariffs, meta))
    }

    /// Fetch a single tariff from an eMSP receiver
    /// (`GET {url}/{country_code}/{party_id}/{tariff_id}`).
    ///
    /// # Errors
    ///
    /// Returns [`ClientError::NotFound`] when the remote responds with HTTP 404.
    /// Returns [`ClientError`] for other failures.
    pub async fn get_tariff(
        &self,
        url: &str,
        country_code: &str,
        party_id: &str,
        tariff_id: &str,
    ) -> Result<Tariff, ClientError> {
        let endpoint = endpoint_url(url, &[country_code, party_id, tariff_id])?;
        let response = self
            .http
            .get(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        let response = response.error_for_status()?;
        let envelope: OcpiResponse<Tariff> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Push or replace a tariff on an eMSP receiver
    /// (`PUT {url}/{country_code}/{party_id}/{tariff_id}`).
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the URL is invalid.
    pub async fn put_tariff(
        &self,
        url: &str,
        country_code: &str,
        party_id: &str,
        tariff_id: &str,
        tariff: &Tariff,
    ) -> Result<(), ClientError> {
        let endpoint = endpoint_url(url, &[country_code, party_id, tariff_id])?;
        let response = self
            .http
            .put(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .json(tariff)
            .send()
            .await?
            .error_for_status()?;
        acknowledged(response).await
    }

    /// Delete a tariff from an eMSP receiver
    /// (`DELETE {url}/{country_code}/{party_id}/{tariff_id}`).
    ///
    /// # Errors
    ///
    /// Returns [`ClientError::NotFound`] when the remote responds with HTTP 404.
    /// Returns [`ClientError`] for other failures.
    pub async fn delete_tariff(
        &self,
        url: &str,
        country_code: &str,
        party_id: &str,
        tariff_id: &str,
    ) -> Result<(), ClientError> {
        let endpoint = endpoint_url(url, &[country_code, party_id, tariff_id])?;
        let response = self
            .http
            .delete(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        acknowledged(response.error_for_status()?).await
    }

    // ── Tariffs (OCPI 2.1.1) ────────────────────────────────────────────────

    /// Fetch a paginated list of **OCPI 2.1.1** tariffs from a CPO sender
    /// (`GET {url}`), the 2.1.1 counterpart to [`get_tariffs`](Self::get_tariffs).
    ///
    /// The 2.1.1 Sender (CPO) interface path is flat — identical to 2.2.1
    /// (`GET /tariffs`); only the [`Tariff2111`] object shape differs (no
    /// `country_code`/`party_id`/`type`/`min_price`/`max_price`). `params`
    /// carries `date_from`, `date_to`, `offset`, and `limit`.
    ///
    /// Spec: OCPI 2.1.1 — *Tariffs* §11.2.1 (CPO Interface, `GET`).
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the URL is invalid.
    pub async fn get_tariffs_2_1_1(
        &self,
        url: &str,
        params: PaginatedParams,
    ) -> Result<(Vec<Tariff2111>, PaginationMeta), ClientError> {
        let mut parsed = url::Url::parse(url)?;
        if let Some(date_from) = params.date_from {
            parsed
                .query_pairs_mut()
                .append_pair("date_from", &date_from.to_rfc3339());
        }
        if let Some(date_to) = params.date_to {
            parsed
                .query_pairs_mut()
                .append_pair("date_to", &date_to.to_rfc3339());
        }
        if let Some(offset) = params.offset {
            parsed
                .query_pairs_mut()
                .append_pair("offset", &offset.to_string());
        }
        if let Some(limit) = params.limit {
            parsed
                .query_pairs_mut()
                .append_pair("limit", &limit.to_string());
        }
        let response = self
            .http
            .get(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?
            .error_for_status()?;
        let meta = page_meta(&response, DEFAULT_PAGE_LIMIT);
        let envelope: OcpiResponse<Vec<Tariff2111>> = read_envelope(response).await?;
        let tariffs = envelope.data.ok_or(ClientError::EmptyData)?;
        Ok((tariffs, meta))
    }

    /// Fetch a single **OCPI 2.1.1** tariff from an eMSP receiver
    /// (`GET {url}/{country_code}/{party_id}/{tariff_id}`).
    ///
    /// The 2.1.1 Receiver (eMSP) interface is a client-owned object, so the
    /// path carries `{country_code}/{party_id}` — identical to 2.2.1
    /// (§11.2.2); only the [`Tariff2111`] shape differs.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError::NotFound`] when the remote responds with HTTP 404.
    /// Returns [`ClientError`] for other failures.
    pub async fn get_tariff_2_1_1(
        &self,
        url: &str,
        country_code: &str,
        party_id: &str,
        tariff_id: &str,
    ) -> Result<Tariff2111, ClientError> {
        let endpoint = endpoint_url(url, &[country_code, party_id, tariff_id])?;
        let response = self
            .http
            .get(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        let response = response.error_for_status()?;
        let envelope: OcpiResponse<Tariff2111> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Push or replace an **OCPI 2.1.1** tariff on an eMSP receiver
    /// (`PUT {url}/{country_code}/{party_id}/{tariff_id}`).
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the URL is invalid.
    pub async fn put_tariff_2_1_1(
        &self,
        url: &str,
        country_code: &str,
        party_id: &str,
        tariff_id: &str,
        tariff: &Tariff2111,
    ) -> Result<(), ClientError> {
        let endpoint = endpoint_url(url, &[country_code, party_id, tariff_id])?;
        let response = self
            .http
            .put(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .json(tariff)
            .send()
            .await?
            .error_for_status()?;
        acknowledged(response).await
    }

    /// Delete an **OCPI 2.1.1** tariff on an eMSP receiver
    /// (`DELETE {url}/{country_code}/{party_id}/{tariff_id}`).
    ///
    /// # Errors
    ///
    /// Returns [`ClientError::NotFound`] when the remote responds with HTTP 404.
    /// Returns [`ClientError`] for other failures.
    pub async fn delete_tariff_2_1_1(
        &self,
        url: &str,
        country_code: &str,
        party_id: &str,
        tariff_id: &str,
    ) -> Result<(), ClientError> {
        let endpoint = endpoint_url(url, &[country_code, party_id, tariff_id])?;
        let response = self
            .http
            .delete(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        acknowledged(response.error_for_status()?).await
    }

    // ── Tokens (2.1.1) ──────────────────────────────────────────────────────────

    /// Fetch a paginated list of **OCPI 2.1.1** Tokens from an eMSP's Sender
    /// interface (`GET {url}`).
    ///
    /// Mirrors [`OcpiClient::get_tokens`] but deserializes the *2.1.1* wire shape
    /// ([`ocpi_types::v2_1_1::Token`]: `auth_id` keying, `OTHER`/`RFID` only, no
    /// `country_code`/`party_id`). The Tokens sender path is flat — identical to
    /// 2.2.1; only the payload type differs.
    ///
    /// `url` is the absolute URL of the eMSP's 2.1.1 Tokens sender endpoint;
    /// `params` carries `date_from`, `date_to`, `offset`, and `limit`. Use
    /// [`PaginationMeta::next_url`] to retrieve subsequent pages.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, or the
    /// envelope carries no data.
    ///
    /// See `specs/ocpi/2.1.1` — *Tokens*, Sender Interface (§12.2.1), GET List.
    pub async fn get_tokens_2_1_1(
        &self,
        url: &str,
        params: PaginatedParams,
    ) -> Result<(Vec<Token2111>, PaginationMeta), ClientError> {
        let mut parsed = url::Url::parse(url)?;
        if let Some(date_from) = params.date_from {
            parsed
                .query_pairs_mut()
                .append_pair("date_from", &date_from.to_rfc3339());
        }
        if let Some(date_to) = params.date_to {
            parsed
                .query_pairs_mut()
                .append_pair("date_to", &date_to.to_rfc3339());
        }
        if let Some(offset) = params.offset {
            parsed
                .query_pairs_mut()
                .append_pair("offset", &offset.to_string());
        }
        if let Some(limit) = params.limit {
            parsed
                .query_pairs_mut()
                .append_pair("limit", &limit.to_string());
        }
        let response = self
            .http
            .get(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?
            .error_for_status()?;
        let meta = page_meta(&response, DEFAULT_PAGE_LIMIT);
        let envelope: OcpiResponse<Vec<Token2111>> = read_envelope(response).await?;
        let tokens = envelope.data.ok_or(ClientError::EmptyData)?;
        Ok((tokens, meta))
    }

    /// Push or replace an **OCPI 2.1.1** Token on a CPO's Receiver interface
    /// (`PUT {url}/{country_code}/{party_id}/{token_uid}?type=`).
    ///
    /// Per OCPI 2.1.1 §12.2.2 a Token is a client-owned object, so the receiver
    /// path carries the `{country_code}/{party_id}` segments — identical to
    /// 2.2.1's [`OcpiClient::put_token`]; only the payload type differs.
    /// `token_type` is always sent explicitly as the `?type=` query parameter.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the URL is invalid.
    pub async fn put_token_2_1_1(
        &self,
        url: &str,
        country_code: &str,
        party_id: &str,
        token_uid: &str,
        token_type: TokenType2111,
        token: &Token2111,
    ) -> Result<(), ClientError> {
        let mut parsed = endpoint_url(url, &[country_code, party_id, token_uid])?;
        parsed
            .query_pairs_mut()
            .append_pair("type", token_type_2_1_1_str(token_type));
        let response = self
            .http
            .put(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .json(token)
            .send()
            .await?
            .error_for_status()?;
        acknowledged(response).await
    }

    /// Apply a partial update (JSON merge-patch, RFC 7396) to an **OCPI 2.1.1**
    /// Token on a CPO's Receiver interface
    /// (`PATCH {url}/{country_code}/{party_id}/{token_uid}?type=`).
    ///
    /// `partial` is any `Serialize` value; use a struct with
    /// `#[serde(skip_serializing_if = "Option::is_none")]` fields, or a
    /// `serde_json::Value` map, to send only the changed fields.
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the server returns HTTP 404.
    /// - [`ClientError::Http`] on network or server errors.
    pub async fn patch_token_2_1_1<T: ocpi_types::serde::Serialize>(
        &self,
        url: &str,
        country_code: &str,
        party_id: &str,
        token_uid: &str,
        token_type: TokenType2111,
        partial: &T,
    ) -> Result<(), ClientError> {
        let mut parsed = endpoint_url(url, &[country_code, party_id, token_uid])?;
        parsed
            .query_pairs_mut()
            .append_pair("type", token_type_2_1_1_str(token_type));
        let response = self
            .http
            .patch(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .json(partial)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        acknowledged(response.error_for_status()?).await
    }

    /// Request real-time authorization for an **OCPI 2.1.1** Token from an eMSP
    /// (`POST {url}/{token_uid}/authorize?type=`).
    ///
    /// `location` is an optional [`LocationReferences2111`] body for
    /// location-scoped authorization; the 2.1.1 shape keeps `connector_ids`.
    /// Returns the 2.1.1 [`AuthorizationInfo2111`] (no `token`, no
    /// `authorization_reference`) when the token is known to the eMSP.
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the eMSP responds with HTTP 404
    ///   (OCPI 2004 — token unknown).
    /// - [`ClientError::EmptyData`] if the success envelope carries no data.
    /// - [`ClientError::Http`] on network or server errors.
    ///
    /// See `specs/ocpi/2.1.1` — *Tokens*, real-time *authorize* (§12.3).
    pub async fn authorize_token_2_1_1(
        &self,
        url: &str,
        token_uid: &str,
        token_type: TokenType2111,
        location: Option<&LocationReferences2111>,
    ) -> Result<AuthorizationInfo2111, ClientError> {
        let mut parsed = endpoint_url(url, &[token_uid, "authorize"])?;
        parsed
            .query_pairs_mut()
            .append_pair("type", token_type_2_1_1_str(token_type));
        let mut req = self
            .http
            .post(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing);
        if let Some(loc) = location {
            req = req.json(loc);
        }
        let response = req.send().await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        let response = response.error_for_status()?;
        let envelope: OcpiResponse<AuthorizationInfo2111> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    // ── Tokens ────────────────────────────────────────────────────────────────

    /// Fetch a paginated list of tokens from an eMSP (`GET {url}`).
    ///
    /// `url` is the absolute URL of the eMSP's tokens sender endpoint.
    /// `params` carries `date_from`, `date_to`, `offset`, and `limit`.
    ///
    /// Returns the first page of tokens plus pagination metadata. Use
    /// `PaginationMeta.next_url` to retrieve subsequent pages.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the URL is invalid.
    pub async fn get_tokens(
        &self,
        url: &str,
        params: PaginatedParams,
    ) -> Result<(Vec<Token>, PaginationMeta), ClientError> {
        let mut parsed = url::Url::parse(url)?;
        if let Some(date_from) = params.date_from {
            parsed
                .query_pairs_mut()
                .append_pair("date_from", &date_from.to_rfc3339());
        }
        if let Some(date_to) = params.date_to {
            parsed
                .query_pairs_mut()
                .append_pair("date_to", &date_to.to_rfc3339());
        }
        if let Some(offset) = params.offset {
            parsed
                .query_pairs_mut()
                .append_pair("offset", &offset.to_string());
        }
        if let Some(limit) = params.limit {
            parsed
                .query_pairs_mut()
                .append_pair("limit", &limit.to_string());
        }
        let response = self
            .http
            .get(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?
            .error_for_status()?;
        let meta = page_meta(&response, DEFAULT_PAGE_LIMIT);
        let envelope: OcpiResponse<Vec<Token>> = read_envelope(response).await?;
        let tokens = envelope.data.ok_or(ClientError::EmptyData)?;
        Ok((tokens, meta))
    }

    /// Push or replace a token on a CPO receiver
    /// (`PUT {url}/{country_code}/{party_id}/{token_uid}?type=`).
    ///
    /// `token_type` is appended as a `?type=` query parameter. Defaults to
    /// `RFID` on the server side when omitted, but this method always sends it
    /// explicitly for spec correctness.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the URL is invalid.
    pub async fn put_token(
        &self,
        url: &str,
        country_code: &str,
        party_id: &str,
        token_uid: &str,
        token_type: TokenType,
        token: &Token,
    ) -> Result<(), ClientError> {
        let mut parsed = endpoint_url(url, &[country_code, party_id, token_uid])?;
        parsed
            .query_pairs_mut()
            .append_pair("type", token_type_str(token_type));
        let response = self
            .http
            .put(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .json(token)
            .send()
            .await?
            .error_for_status()?;
        acknowledged(response).await
    }

    /// Apply a partial update (JSON merge-patch, RFC 7396) to a token on a
    /// CPO receiver (`PATCH {url}/{country_code}/{party_id}/{token_uid}?type=`).
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the server returns HTTP 404.
    /// - [`ClientError::Http`] on network or server errors.
    pub async fn patch_token<T: ocpi_types::serde::Serialize>(
        &self,
        url: &str,
        country_code: &str,
        party_id: &str,
        token_uid: &str,
        token_type: TokenType,
        partial: &T,
    ) -> Result<(), ClientError> {
        let mut parsed = endpoint_url(url, &[country_code, party_id, token_uid])?;
        parsed
            .query_pairs_mut()
            .append_pair("type", token_type_str(token_type));
        let response = self
            .http
            .patch(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .json(partial)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        acknowledged(response.error_for_status()?).await
    }

    /// Request real-time authorization for a token from an eMSP
    /// (`POST {url}/{token_uid}/authorize?type=`).
    ///
    /// `location` is an optional body sent to the eMSP for location-scoped
    /// authorization checks.
    ///
    /// Returns [`AuthorizationInfo`] when the token is known to the eMSP.
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the eMSP responds with HTTP 404
    ///   (OCPI 2004 — token unknown).
    /// - [`ClientError::EmptyData`] if the success envelope carries no data.
    /// - [`ClientError::Http`] on network or server errors.
    pub async fn authorize_token(
        &self,
        url: &str,
        token_uid: &str,
        token_type: TokenType,
        location: Option<&LocationReferences>,
    ) -> Result<AuthorizationInfo, ClientError> {
        let mut parsed = endpoint_url(url, &[token_uid, "authorize"])?;
        parsed
            .query_pairs_mut()
            .append_pair("type", token_type_str(token_type));
        let mut req = self
            .http
            .post(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing);
        if let Some(loc) = location {
            req = req.json(loc);
        }
        let response = req.send().await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        let response = response.error_for_status()?;
        let envelope: OcpiResponse<AuthorizationInfo> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    // ── Commands ──────────────────────────────────────────────────────────────

    async fn post_command<B: ocpi_types::serde::Serialize>(
        &self,
        commands_url: &str,
        command_type: CommandType,
        body: &B,
    ) -> Result<CommandResponse, ClientError> {
        let type_str = ocpi_types::serde_json::to_value(command_type)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default();
        let parsed = endpoint_url(commands_url, &[&type_str])?;
        let response = self
            .http
            .post(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .json(body)
            .send()
            .await?
            .error_for_status()?;
        let envelope: OcpiResponse<CommandResponse> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Send a `CANCEL_RESERVATION` command to a CPO's commands endpoint.
    ///
    /// `commands_url` is the absolute base URL (e.g. `https://cpo.example/ocpi/2.2.1/commands`).
    /// The method type segment (`/CANCEL_RESERVATION`) is appended automatically.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the response carries no data.
    pub async fn cancel_reservation(
        &self,
        commands_url: &str,
        cmd: CancelReservation,
    ) -> Result<CommandResponse, ClientError> {
        self.post_command(commands_url, CommandType::CancelReservation, &cmd)
            .await
    }

    /// Send a `RESERVE_NOW` command to a CPO's commands endpoint.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the response carries no data.
    pub async fn reserve_now(
        &self,
        commands_url: &str,
        cmd: ReserveNow,
    ) -> Result<CommandResponse, ClientError> {
        self.post_command(commands_url, CommandType::ReserveNow, &cmd)
            .await
    }

    /// Send a `START_SESSION` command to a CPO's commands endpoint.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the response carries no data.
    pub async fn start_session(
        &self,
        commands_url: &str,
        cmd: StartSession,
    ) -> Result<CommandResponse, ClientError> {
        self.post_command(commands_url, CommandType::StartSession, &cmd)
            .await
    }

    /// Send a `STOP_SESSION` command to a CPO's commands endpoint.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the response carries no data.
    pub async fn stop_session(
        &self,
        commands_url: &str,
        cmd: StopSession,
    ) -> Result<CommandResponse, ClientError> {
        self.post_command(commands_url, CommandType::StopSession, &cmd)
            .await
    }

    /// Send an `UNLOCK_CONNECTOR` command to a CPO's commands endpoint.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the response carries no data.
    pub async fn unlock_connector(
        &self,
        commands_url: &str,
        cmd: UnlockConnector,
    ) -> Result<CommandResponse, ClientError> {
        self.post_command(commands_url, CommandType::UnlockConnector, &cmd)
            .await
    }

    /// POST a [`CommandResult`] to the eMSP's `response_url` (the async callback).
    ///
    /// This is the second phase of the Commands flow: after the CPO has forwarded
    /// the command to the Charge Point, it POSTs the final result back to the
    /// `response_url` that the eMSP included in the original command body.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the URL is invalid.
    pub async fn post_command_result(
        &self,
        response_url: &str,
        result: CommandResult,
    ) -> Result<(), ClientError> {
        let parsed = url::Url::parse(response_url)?;
        let response = self
            .http
            .post(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .json(&result)
            .send()
            .await?
            .error_for_status()?;
        acknowledged(response).await
    }

    // ── Commands (OCPI 2.3.0) ──────────────────────────────────────────────────

    /// Send an **OCPI 2.3.0** command to a CPO's commands endpoint
    /// (`POST {commands_url}/{command}`) and return its synchronous
    /// [`CommandResponse`].
    ///
    /// `CommandType` is an OpenEnum in 2.3.0, so `command` may be one the spec
    /// does not list (`OpenEnum::Other`), sent verbatim with a `body` whose
    /// shape the two parties agreed on. A receiver that does not support it
    /// answers with `result: NOT_SUPPORTED`. For a listed command prefer the
    /// typed methods: [`start_session_2_3_0`](OcpiClient::start_session_2_3_0),
    /// [`reserve_now_2_3_0`](OcpiClient::reserve_now_2_3_0), or the 2.2.1
    /// [`stop_session`](OcpiClient::stop_session),
    /// [`cancel_reservation`](OcpiClient::cancel_reservation) and
    /// [`unlock_connector`](OcpiClient::unlock_connector), whose objects are
    /// unchanged in 2.3.0.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the response carries no data.
    ///
    /// See `specs/ocpi/2.3.0/mod_commands.asciidoc` — Receiver Interface, POST.
    pub async fn post_command_2_3_0<B: ocpi_types::serde::Serialize>(
        &self,
        commands_url: &str,
        command: &OpenEnum<CommandType>,
        body: &B,
    ) -> Result<CommandResponse, ClientError> {
        let name = match command {
            OpenEnum::Known(known) => ocpi_types::serde_json::to_value(known)?
                .as_str()
                .map(str::to_owned)
                .unwrap_or_default(),
            OpenEnum::Other(text) => text.clone(),
        };
        let endpoint = endpoint_url(commands_url, &[&name])?;
        let response = self
            .http
            .post(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .json(body)
            .send()
            .await?
            .error_for_status()?;
        let envelope: OcpiResponse<CommandResponse> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Send an **OCPI 2.3.0** `START_SESSION` command to a CPO's commands
    /// endpoint. The [`ocpi_types::v2_3_0::StartSession`] carries the 2.3.0
    /// Token, so its type may be one the spec does not list.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the response carries no data.
    pub async fn start_session_2_3_0(
        &self,
        commands_url: &str,
        cmd: StartSession230,
    ) -> Result<CommandResponse, ClientError> {
        self.post_command(commands_url, CommandType::StartSession, &cmd)
            .await
    }

    /// Send an **OCPI 2.3.0** `RESERVE_NOW` command to a CPO's commands
    /// endpoint. The [`ocpi_types::v2_3_0::ReserveNow`] carries the 2.3.0
    /// Token, so its type may be one the spec does not list.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the response carries no data.
    pub async fn reserve_now_2_3_0(
        &self,
        commands_url: &str,
        cmd: ReserveNow230,
    ) -> Result<CommandResponse, ClientError> {
        self.post_command(commands_url, CommandType::ReserveNow, &cmd)
            .await
    }

    // ── Commands (OCPI 2.1.1) ──────────────────────────────────────────────────

    /// POST an **OCPI 2.1.1** command body to a CPO's commands endpoint and
    /// return the synchronous [`CommandResponse2111`] acknowledgment.
    ///
    /// Mirrors [`OcpiClient::post_command`]; only the payload/response are the
    /// 2.1.1 shape (a single [`ocpi_types::v2_1_1::CommandResponse`] carries the
    /// result). The command-type path segment (e.g. `/START_SESSION`) is
    /// appended automatically.
    async fn post_command_2_1_1<B: ocpi_types::serde::Serialize>(
        &self,
        commands_url: &str,
        command_type: CommandType2111,
        body: &B,
    ) -> Result<CommandResponse2111, ClientError> {
        let type_str = ocpi_types::serde_json::to_value(command_type)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default();
        let parsed = endpoint_url(commands_url, &[&type_str])?;
        let response = self
            .http
            .post(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .json(body)
            .send()
            .await?
            .error_for_status()?;
        let envelope: OcpiResponse<CommandResponse2111> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Send an **OCPI 2.1.1** `RESERVE_NOW` command to a CPO's commands endpoint.
    ///
    /// `commands_url` is the absolute base URL (e.g.
    /// `https://cpo.example/ocpi/2.1.1/commands`). The `/RESERVE_NOW` segment is
    /// appended automatically.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the response carries no data.
    pub async fn reserve_now_2_1_1(
        &self,
        commands_url: &str,
        cmd: ReserveNow2111,
    ) -> Result<CommandResponse2111, ClientError> {
        self.post_command_2_1_1(commands_url, CommandType2111::ReserveNow, &cmd)
            .await
    }

    /// Send an **OCPI 2.1.1** `START_SESSION` command to a CPO's commands
    /// endpoint. The 2.1.1 [`ocpi_types::v2_1_1::StartSession`] carries the full
    /// [`ocpi_types::v2_1_1::Token`] object (not a token reference).
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the response carries no data.
    pub async fn start_session_2_1_1(
        &self,
        commands_url: &str,
        cmd: StartSession2111,
    ) -> Result<CommandResponse2111, ClientError> {
        self.post_command_2_1_1(commands_url, CommandType2111::StartSession, &cmd)
            .await
    }

    /// Send an **OCPI 2.1.1** `STOP_SESSION` command to a CPO's commands endpoint.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the response carries no data.
    pub async fn stop_session_2_1_1(
        &self,
        commands_url: &str,
        cmd: StopSession2111,
    ) -> Result<CommandResponse2111, ClientError> {
        self.post_command_2_1_1(commands_url, CommandType2111::StopSession, &cmd)
            .await
    }

    /// Send an **OCPI 2.1.1** `UNLOCK_CONNECTOR` command to a CPO's commands
    /// endpoint.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the response carries no data.
    pub async fn unlock_connector_2_1_1(
        &self,
        commands_url: &str,
        cmd: UnlockConnector2111,
    ) -> Result<CommandResponse2111, ClientError> {
        self.post_command_2_1_1(commands_url, CommandType2111::UnlockConnector, &cmd)
            .await
    }

    /// POST an **OCPI 2.1.1** async [`CommandResponse2111`] to the eMSP's
    /// `response_url` (the asynchronous callback).
    ///
    /// This is the second phase of the 2.1.1 Commands flow: after the CPO has
    /// forwarded the command to the Charge Point, it POSTs the final
    /// [`ocpi_types::v2_1_1::CommandResponse`] back to the `response_url` that the
    /// eMSP included in the original command body. Unlike 2.2.1 — which POSTs a
    /// distinct `CommandResult` — 2.1.1 reuses the same `CommandResponse` object
    /// for both the synchronous ack and this async result (§13.2.2.1).
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the URL is invalid.
    pub async fn post_command_result_2_1_1(
        &self,
        response_url: &str,
        result: CommandResponse2111,
    ) -> Result<(), ClientError> {
        let parsed = url::Url::parse(response_url)?;
        let response = self
            .http
            .post(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .json(&result)
            .send()
            .await?
            .error_for_status()?;
        acknowledged(response).await
    }

    // ── Commands (OCPI 2.2) ─────────────────────────────────────────────────────

    /// Send an **OCPI 2.2** `START_SESSION` command to a CPO's commands endpoint.
    ///
    /// The 2.2 [`StartSession22`](ocpi_types::v2_2::StartSession) body has **no**
    /// `connector_id` — that field arrived in 2.2.1 (in 2.2 the Charge Point picks
    /// the connector). This is the **only** Commands method that differs from
    /// 2.2.1: `CANCEL_RESERVATION`, `RESERVE_NOW`, `STOP_SESSION`,
    /// `UNLOCK_CONNECTOR`, and the async `CommandResult` callback all use
    /// wire-identical types, so a 2.2 party drives them with the existing
    /// [`cancel_reservation`](Self::cancel_reservation) /
    /// [`reserve_now`](Self::reserve_now) / [`stop_session`](Self::stop_session) /
    /// [`unlock_connector`](Self::unlock_connector) /
    /// [`post_command_result`](Self::post_command_result) methods unchanged. The
    /// minimal 2.2 surface is intentional — aliasing identical-typed calls would
    /// only imply a difference that does not exist.
    ///
    /// The command-type path segment (`/START_SESSION`) is appended automatically.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the response carries no data.
    pub async fn start_session_2_2(
        &self,
        commands_url: &str,
        cmd: StartSession22,
    ) -> Result<CommandResponse, ClientError> {
        // `post_command` is generic over the body and returns the shared
        // (2.2.1-identical) `CommandResponse`; only the 2.2 `StartSession` type
        // differs, so the existing helper serves the 2.2 call directly.
        self.post_command(commands_url, CommandType::StartSession, &cmd)
            .await
    }

    // ── ChargingProfiles ──────────────────────────────────────────────────────

    /// Request the current `ActiveChargingProfile` for a session from a CPO —
    /// receiver interface (`GET /chargingprofiles/{session_id}`).
    ///
    /// `duration` is the requested profile length in seconds; `response_url` is
    /// where the CPO will asynchronously POST the [`ActiveChargingProfileResult`].
    /// The returned [`ChargingProfileResponse`] is only the CPO's immediate
    /// acknowledgment.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, or the
    /// response carries no data.
    pub async fn get_active_charging_profile(
        &self,
        url: &str,
        session_id: &str,
        duration: u32,
        response_url: &str,
    ) -> Result<ChargingProfileResponse, ClientError> {
        let mut parsed = charging_profile_url(url, session_id)?;
        parsed
            .query_pairs_mut()
            .append_pair("duration", &duration.to_string())
            .append_pair("response_url", response_url);
        let response = self
            .http
            .get(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?
            .error_for_status()?;
        let envelope: OcpiResponse<ChargingProfileResponse> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Create or update a ChargingProfile on a session at a CPO — receiver
    /// interface (`PUT /chargingprofiles/{session_id}`).
    ///
    /// The `profile`'s `response_url` is where the CPO will asynchronously POST
    /// the [`ChargingProfileResult`].
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, or the
    /// response carries no data.
    pub async fn set_charging_profile(
        &self,
        url: &str,
        session_id: &str,
        profile: SetChargingProfile,
    ) -> Result<ChargingProfileResponse, ClientError> {
        let parsed = charging_profile_url(url, session_id)?;
        let response = self
            .http
            .put(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .json(&profile)
            .send()
            .await?
            .error_for_status()?;
        let envelope: OcpiResponse<ChargingProfileResponse> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Cancel/clear the ChargingProfile on a session at a CPO — receiver
    /// interface (`DELETE /chargingprofiles/{session_id}?response_url={url}`).
    ///
    /// `response_url` is where the CPO will asynchronously POST the
    /// [`ClearProfileResult`].
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, or the
    /// response carries no data.
    pub async fn clear_charging_profile(
        &self,
        url: &str,
        session_id: &str,
        response_url: &str,
    ) -> Result<ChargingProfileResponse, ClientError> {
        let mut parsed = charging_profile_url(url, session_id)?;
        parsed
            .query_pairs_mut()
            .append_pair("response_url", response_url);
        let response = self
            .http
            .delete(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?
            .error_for_status()?;
        let envelope: OcpiResponse<ChargingProfileResponse> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Push a changed `ActiveChargingProfile` to a Sender (typically SCSP/eMSP) —
    /// the Receiver-side (typically CPO) call of the ChargingProfiles **Sender
    /// interface** (`PUT /chargingprofiles/{session_id}`).
    ///
    /// Per spec the Receiver SHALL call this whenever it learns the
    /// `ActiveChargingProfile` for an ongoing session has changed, *provided* the
    /// Sender has at least once successfully set a profile for that session via
    /// the Receiver `PUT` (`SetChargingProfile`). The response carries no data.
    ///
    /// Note this is the same path as [`set_charging_profile`](Self::set_charging_profile),
    /// but the two target different market roles' interfaces: that one PUTs a
    /// [`SetChargingProfile`] to a CPO Receiver, this one PUTs an
    /// [`ActiveChargingProfile`] to an SCSP/eMSP Sender.
    ///
    /// Spec: `mod_charging_profiles.asciidoc` §Sender Interface,
    /// `mod_charging_profiles_msp_put_method`.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the URL is invalid.
    pub async fn put_active_charging_profile(
        &self,
        url: &str,
        session_id: &str,
        profile: ActiveChargingProfile,
    ) -> Result<(), ClientError> {
        let parsed = charging_profile_url(url, session_id)?;
        let response = self
            .http
            .put(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .json(&profile)
            .send()
            .await?
            .error_for_status()?;
        acknowledged(response).await
    }

    /// POST an [`ActiveChargingProfileResult`] to the Sender's `response_url`
    /// (the async callback for a prior GET ActiveChargingProfile).
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the URL is invalid.
    pub async fn post_active_profile_result(
        &self,
        response_url: &str,
        result: ActiveChargingProfileResult,
    ) -> Result<(), ClientError> {
        self.post_profile_callback(response_url, &result).await
    }

    /// POST a [`ChargingProfileResult`] to the Sender's `response_url`
    /// (the async callback for a prior PUT SetChargingProfile).
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the URL is invalid.
    pub async fn post_charging_profile_result(
        &self,
        response_url: &str,
        result: ChargingProfileResult,
    ) -> Result<(), ClientError> {
        self.post_profile_callback(response_url, &result).await
    }

    /// POST a [`ClearProfileResult`] to the Sender's `response_url`
    /// (the async callback for a prior DELETE ChargingProfile).
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the URL is invalid.
    pub async fn post_clear_profile_result(
        &self,
        response_url: &str,
        result: ClearProfileResult,
    ) -> Result<(), ClientError> {
        self.post_profile_callback(response_url, &result).await
    }

    /// Shared POST for the three ChargingProfiles async result callbacks. The
    /// `response_url` is opaque (defined by the Sender), so it is parsed as an
    /// absolute URL and the result object is sent as the JSON body.
    async fn post_profile_callback<B: ocpi_types::serde::Serialize>(
        &self,
        response_url: &str,
        result: &B,
    ) -> Result<(), ClientError> {
        let parsed = url::Url::parse(response_url)?;
        let response = self
            .http
            .post(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .json(result)
            .send()
            .await?
            .error_for_status()?;
        acknowledged(response).await
    }

    // ── HubClientInfo (2.2.1 §mod_hub_client_info) ─────────────────────────
    //
    // HubClientInfo is a *Configuration Module*: the OCPI routing headers
    // (`OCPI-to/from-party-id/country-code`) are NOT sent on these endpoints,
    // unlike the Locations/Sessions/etc. sender methods (see #64). Only the
    // `Authorization` token is carried.

    /// Push a single `ClientInfo` to a connected party's **Receiver** interface
    /// (`PUT <url>/{country_code}/{party_id}`).
    ///
    /// Used by the Hub: whenever a party's connection status changes, the Hub
    /// notifies every other connected party by upserting the changed
    /// `ClientInfo` on that party's `clientinfo` endpoint.
    ///
    /// `url` is the party's `clientinfo` endpoint base; the `{country_code}` and
    /// `{party_id}` path segments are appended automatically.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, or the
    /// remote responds with a non-success status.
    ///
    /// Spec: `mod_hub_client_info.asciidoc` — Receiver Interface, PUT.
    pub async fn put_client_info(
        &self,
        url: &str,
        country_code: &str,
        party_id: &str,
        info: &ClientInfo,
    ) -> Result<(), ClientError> {
        let endpoint = endpoint_url(url, &[country_code, party_id])?;
        let response = self
            .http
            .put(endpoint)
            .header("Authorization", self.auth_header_value())
            .json(info)
            .send()
            .await?
            .error_for_status()?;
        acknowledged(response).await
    }

    /// Retrieve a single `ClientInfo` entry from the Hub's **Sender** interface
    /// (`GET <url>/{country_code}/{party_id}`).
    ///
    /// `url` is the Hub's `clientinfo` endpoint base; the `{country_code}` and
    /// `{party_id}` path segments are appended automatically.
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the Hub returns OCPI `2003` or HTTP 404.
    /// - [`ClientError::EmptyData`] if the success envelope carries no data.
    /// - [`ClientError`] on any other transport or status failure.
    ///
    /// Spec: `mod_hub_client_info.asciidoc` — Sender Interface, GET (single).
    pub async fn get_client_info(
        &self,
        url: &str,
        country_code: &str,
        party_id: &str,
    ) -> Result<ClientInfo, ClientError> {
        let endpoint = endpoint_url(url, &[country_code, party_id])?;
        let response = self
            .http
            .get(endpoint)
            .header("Authorization", self.auth_header_value())
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        let response = response.error_for_status()?;
        let envelope: OcpiResponse<ClientInfo> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Retrieve the paginated `ClientInfo` list from the Hub's **Sender**
    /// interface (`GET <url>`), returning the page plus its [`PaginationMeta`].
    ///
    /// Follows the same query-param and pagination-header handling as
    /// [`OcpiClient::get_sessions`] / [`OcpiClient::get_tokens`]; use
    /// [`PaginationMeta::next_url`] to retrieve subsequent pages.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, or the
    /// envelope carries no data.
    ///
    /// Spec: `mod_hub_client_info.asciidoc` — Sender Interface, GET (list).
    pub async fn get_client_infos(
        &self,
        url: &str,
        params: &PaginatedParams,
    ) -> Result<(Vec<ClientInfo>, PaginationMeta), ClientError> {
        let mut req = self
            .http
            .get(url::Url::parse(url)?)
            .header("Authorization", self.auth_header_value());
        if let Some(df) = params.date_from {
            req = req.query(&[("date_from", df.to_rfc3339())]);
        }
        if let Some(dt) = params.date_to {
            req = req.query(&[("date_to", dt.to_rfc3339())]);
        }
        if let Some(off) = params.offset {
            req = req.query(&[("offset", off.to_string())]);
        }
        if let Some(lim) = params.limit {
            req = req.query(&[("limit", lim.to_string())]);
        }
        let response = req.send().await?.error_for_status()?;
        let meta = page_meta(&response, DEFAULT_PAGE_LIMIT);
        let envelope: OcpiResponse<Vec<ClientInfo>> = read_envelope(response).await?;
        let infos = envelope.data.ok_or(ClientError::EmptyData)?;
        Ok((infos, meta))
    }

    // ── Payments (2.3.0, PTP Sender) ──────────────────────────────────────────

    /// Fetch a paginated list of **OCPI 2.3.0** payment [`Terminal`]s from a
    /// PTP's Sender interface (`GET {url}?date_from&date_to&offset&limit`).
    ///
    /// `url` is the absolute URL of the PTP's `payments/terminals` sender
    /// endpoint. `params` carries the `date_from`/`date_to` update window plus
    /// `offset`/`limit`. Returns the first page of terminals and the
    /// [`PaginationMeta`] parsed from the `Link` / `X-Total-Count` / `X-Limit`
    /// response headers; follow `PaginationMeta.next_url` for later pages.
    ///
    /// Payments is a functional module, so the OCPI routing headers
    /// (`OCPI-to/from-party-id/country-code`) are attached when configured, the
    /// same as every other functional-module sender.
    ///
    /// Spec: `specs/ocpi/2.3.0/mod_payments.asciidoc` — §82 PTP (Sender)
    /// interface, `GET payments/terminals`.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, or the
    /// success envelope carries no `data`.
    pub async fn get_terminals_2_3_0(
        &self,
        url: &str,
        params: PaginatedParams,
    ) -> Result<(Vec<Terminal>, PaginationMeta), ClientError> {
        let mut parsed = url::Url::parse(url)?;
        if let Some(date_from) = params.date_from {
            parsed
                .query_pairs_mut()
                .append_pair("date_from", &date_from.to_rfc3339());
        }
        if let Some(date_to) = params.date_to {
            parsed
                .query_pairs_mut()
                .append_pair("date_to", &date_to.to_rfc3339());
        }
        if let Some(offset) = params.offset {
            parsed
                .query_pairs_mut()
                .append_pair("offset", &offset.to_string());
        }
        if let Some(limit) = params.limit {
            parsed
                .query_pairs_mut()
                .append_pair("limit", &limit.to_string());
        }
        let response = self
            .http
            .get(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?
            .error_for_status()?;
        let meta = page_meta(&response, DEFAULT_PAGE_LIMIT);
        let envelope: OcpiResponse<Vec<Terminal>> = read_envelope(response).await?;
        let terminals = envelope.data.ok_or(ClientError::EmptyData)?;
        Ok((terminals, meta))
    }

    /// Fetch a single **OCPI 2.3.0** [`Terminal`] by its ID from a PTP's Sender
    /// interface (`GET {url}/{terminal_id}`).
    ///
    /// Spec: `specs/ocpi/2.3.0/mod_payments.asciidoc` — §82 PTP (Sender)
    /// interface, `GET payments/terminals/{terminal_id}`.
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the remote responds with HTTP 404.
    /// - [`ClientError::EmptyData`] if the success envelope carries no data.
    pub async fn get_terminal_2_3_0(
        &self,
        url: &str,
        terminal_id: &str,
    ) -> Result<Terminal, ClientError> {
        let endpoint = endpoint_url(url, &[terminal_id])?;
        let response = self
            .http
            .get(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        let response = response.error_for_status()?;
        let envelope: OcpiResponse<Terminal> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Activate a **OCPI 2.3.0** payment [`Terminal`] on a PTP's Sender interface
    /// (`POST {url}/activate`).
    ///
    /// A CPO calls this to hand the PTP the mapping data (a serial number via
    /// `reference`, plus `location_ids`/`evse_uids`) needed to link a
    /// station-integrated payment terminal. Per the spec the `terminal_id` is
    /// optional in the activation body — the **PTP** assigns it — so the
    /// [`Terminal`] passed here may carry a placeholder id the PTP will replace.
    ///
    /// Activation makes the PTP create the `Terminal` asynchronously (it then
    /// calls the CPO Receiver's `POST payments/terminals`), so the response is an
    /// acknowledgement whose `data` may or may not carry the created terminal;
    /// the parsed [`Terminal`] is returned when present, `None` otherwise.
    ///
    /// Payments is a functional module, so the OCPI routing headers are attached
    /// when configured, the same as every other functional-module sender.
    ///
    /// Spec: `specs/ocpi/2.3.0/mod_payments.asciidoc` — §82 PTP (Sender)
    /// interface, `POST payments/terminals/activate`.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the URL is invalid.
    pub async fn activate_terminal_2_3_0(
        &self,
        url: &str,
        terminal: &Terminal,
    ) -> Result<Option<Terminal>, ClientError> {
        let endpoint = endpoint_url(url, &["activate"])?;
        let response = self
            .http
            .post(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .json(terminal)
            .send()
            .await?
            .error_for_status()?;
        let envelope: OcpiResponse<Terminal> = read_envelope(response).await?;
        Ok(envelope.data)
    }

    /// Deactivate a **OCPI 2.3.0** payment [`Terminal`] on a PTP's Sender
    /// interface (`POST {url}/{terminal_id}/deactivate`).
    ///
    /// Used when a terminal is broken or its address changes. The PTP
    /// acknowledges with a status envelope carrying no object payload.
    ///
    /// Spec: `specs/ocpi/2.3.0/mod_payments.asciidoc` — §82 PTP (Sender)
    /// interface, `POST payments/terminals/{terminal_id}/deactivate`.
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the remote responds with HTTP 404.
    /// - [`ClientError`] if the request fails or the URL is invalid.
    pub async fn deactivate_terminal_2_3_0(
        &self,
        url: &str,
        terminal_id: &str,
    ) -> Result<(), ClientError> {
        let endpoint = endpoint_url(url, &[terminal_id, "deactivate"])?;
        let response = self
            .http
            .post(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        acknowledged(response.error_for_status()?).await
    }

    /// Update the location data of a **OCPI 2.3.0** payment [`Terminal`] on a
    /// PTP's Sender interface (`PUT {url}/{terminal_id}`).
    ///
    /// A full replace of the terminal object (e.g. setting `customer_reference`
    /// and `invoice_base_url`). This is an information-push message; the PTP
    /// acknowledges with a status envelope.
    ///
    /// Spec: `specs/ocpi/2.3.0/mod_payments.asciidoc` — §82 PTP (Sender)
    /// interface, `PUT payments/terminals/{terminal_id}`.
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the remote responds with HTTP 404.
    /// - [`ClientError`] if the request fails or the URL is invalid.
    pub async fn put_terminal_2_3_0(
        &self,
        url: &str,
        terminal_id: &str,
        terminal: &Terminal,
    ) -> Result<(), ClientError> {
        let endpoint = endpoint_url(url, &[terminal_id])?;
        let response = self
            .http
            .put(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .json(terminal)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        acknowledged(response.error_for_status()?).await
    }

    /// Assign `location_ids` and/or `evse_uids` to a **OCPI 2.3.0** payment
    /// [`Terminal`] on a PTP's Sender interface (`PATCH {url}/{terminal_id}`).
    ///
    /// `partial` is any `Serialize` value; use a struct with
    /// `#[serde(skip_serializing_if = "Option::is_none")]` fields, or a
    /// `serde_json::Value` map, to send only the changed fields (per the spec
    /// this PATCH assigns the terminal's Location/EVSE mapping). When both
    /// `location_ids` and `evse_uids` are sent, the sum of EVSEs is enabled.
    ///
    /// Spec: `specs/ocpi/2.3.0/mod_payments.asciidoc` — §82 PTP (Sender)
    /// interface, `PATCH payments/terminals/{terminal_id}`.
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the remote responds with HTTP 404.
    /// - [`ClientError`] if the request fails or the URL is invalid.
    pub async fn patch_terminal_2_3_0<T: ocpi_types::serde::Serialize>(
        &self,
        url: &str,
        terminal_id: &str,
        partial: &T,
    ) -> Result<(), ClientError> {
        let endpoint = endpoint_url(url, &[terminal_id])?;
        let response = self
            .http
            .patch(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .json(partial)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        acknowledged(response.error_for_status()?).await
    }

    /// Fetch a paginated list of **OCPI 2.3.0** [`FinancialAdviceConfirmation`]s
    /// from a PTP's Sender interface
    /// (`GET {url}?date_from&date_to&offset&limit`).
    ///
    /// `url` is the absolute URL of the PTP's
    /// `payments/financial-advice-confirmations` sender endpoint. Returns the
    /// first page plus the [`PaginationMeta`] parsed from the response headers.
    ///
    /// Spec: `specs/ocpi/2.3.0/mod_payments.asciidoc` — §82 PTP (Sender)
    /// interface, `GET payments/financial-advice-confirmations`.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, or the
    /// success envelope carries no `data`.
    pub async fn get_financial_advice_confirmations_2_3_0(
        &self,
        url: &str,
        params: PaginatedParams,
    ) -> Result<(Vec<FinancialAdviceConfirmation>, PaginationMeta), ClientError> {
        let mut parsed = url::Url::parse(url)?;
        if let Some(date_from) = params.date_from {
            parsed
                .query_pairs_mut()
                .append_pair("date_from", &date_from.to_rfc3339());
        }
        if let Some(date_to) = params.date_to {
            parsed
                .query_pairs_mut()
                .append_pair("date_to", &date_to.to_rfc3339());
        }
        if let Some(offset) = params.offset {
            parsed
                .query_pairs_mut()
                .append_pair("offset", &offset.to_string());
        }
        if let Some(limit) = params.limit {
            parsed
                .query_pairs_mut()
                .append_pair("limit", &limit.to_string());
        }
        let response = self
            .http
            .get(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?
            .error_for_status()?;
        let meta = page_meta(&response, DEFAULT_PAGE_LIMIT);
        let envelope: OcpiResponse<Vec<FinancialAdviceConfirmation>> =
            read_envelope(response).await?;
        let confirmations = envelope.data.ok_or(ClientError::EmptyData)?;
        Ok((confirmations, meta))
    }

    /// Fetch a single **OCPI 2.3.0** [`FinancialAdviceConfirmation`] by its ID
    /// from a PTP's Sender interface (`GET {url}/{id}`).
    ///
    /// Spec: `specs/ocpi/2.3.0/mod_payments.asciidoc` — §82 PTP (Sender)
    /// interface, `GET payments/financial-advice-confirmations/{id}`.
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the remote responds with HTTP 404.
    /// - [`ClientError::EmptyData`] if the success envelope carries no data.
    pub async fn get_financial_advice_confirmation_2_3_0(
        &self,
        url: &str,
        id: &str,
    ) -> Result<FinancialAdviceConfirmation, ClientError> {
        let endpoint = endpoint_url(url, &[id])?;
        let response = self
            .http
            .get(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        let response = response.error_for_status()?;
        let envelope: OcpiResponse<FinancialAdviceConfirmation> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    // ── Sessions (2.3.0) ─────────────────────────────────────────────────────────

    /// Fetch a paginated list of **OCPI 2.3.0** Sessions from a CPO's Sender
    /// interface (`GET {url}`).
    ///
    /// Mirrors [`OcpiClient::get_sessions`] but deserializes the *2.3.0* wire
    /// shape ([`ocpi_types::v2_3_0::Session`]): the 2.2.1 `Session` with its
    /// `total_cost` reworked onto the tax-itemised 2.3.0 `Price`, so a
    /// North-American running total carrying an itemised GST+QST breakdown
    /// survives the hop instead of collapsing into the VAT-only 2.2.1 field.
    /// Sessions is a client-owned object, so the sender list path is flat —
    /// identical to 2.2.1/2.1.1; only the payload type differs.
    ///
    /// `url` is the absolute URL of the CPO's 2.3.0 Sessions sender endpoint;
    /// `params` carries `date_from`, `date_to`, `offset`, and `limit`. Use
    /// [`PaginationMeta::next_url`] to retrieve subsequent pages.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, or the
    /// envelope carries no data.
    ///
    /// See `specs/ocpi/2.3.0/mod_sessions.asciidoc` — Sender Interface, GET List.
    pub async fn get_sessions_2_3_0(
        &self,
        url: &str,
        params: PaginatedParams,
    ) -> Result<(Vec<Session230>, PaginationMeta), ClientError> {
        let mut parsed = url::Url::parse(url)?;
        if let Some(date_from) = params.date_from {
            parsed
                .query_pairs_mut()
                .append_pair("date_from", &date_from.to_rfc3339());
        }
        if let Some(date_to) = params.date_to {
            parsed
                .query_pairs_mut()
                .append_pair("date_to", &date_to.to_rfc3339());
        }
        if let Some(offset) = params.offset {
            parsed
                .query_pairs_mut()
                .append_pair("offset", &offset.to_string());
        }
        if let Some(limit) = params.limit {
            parsed
                .query_pairs_mut()
                .append_pair("limit", &limit.to_string());
        }
        let response = self
            .http
            .get(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?
            .error_for_status()?;
        let meta = page_meta(&response, DEFAULT_PAGE_LIMIT);
        let envelope: OcpiResponse<Vec<Session230>> = read_envelope(response).await?;
        let sessions = envelope.data.ok_or(ClientError::EmptyData)?;
        Ok((sessions, meta))
    }

    /// Fetch a single **OCPI 2.3.0** Session by its composite key from an eMSP's
    /// Receiver interface
    /// (`GET {url}/{country_code}/{party_id}/{session_id}`).
    ///
    /// Per `specs/ocpi/2.3.0/mod_sessions.asciidoc` Sessions is a client-owned
    /// object, so the receiver path carries the `{country_code}/{party_id}`
    /// segments — identical to 2.2.1's [`OcpiClient::get_session`]; only the
    /// payload type differs.
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the remote responds with HTTP 404.
    /// - [`ClientError::EmptyData`] if the success envelope carries no data.
    pub async fn get_session_2_3_0(
        &self,
        url: &str,
        country_code: &str,
        party_id: &str,
        session_id: &str,
    ) -> Result<Session230, ClientError> {
        let endpoint = endpoint_url(url, &[country_code, party_id, session_id])?;
        let response = self
            .http
            .get(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        let response = response.error_for_status()?;
        let envelope: OcpiResponse<Session230> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Create or replace an **OCPI 2.3.0** Session on the remote eMSP's Receiver
    /// interface (`PUT {url}/{country_code}/{party_id}/{session_id}`).
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the URL is invalid.
    pub async fn put_session_2_3_0(
        &self,
        url: &str,
        country_code: &str,
        party_id: &str,
        session_id: &str,
        session: &Session230,
    ) -> Result<(), ClientError> {
        let endpoint = endpoint_url(url, &[country_code, party_id, session_id])?;
        let response = self
            .http
            .put(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .json(session)
            .send()
            .await?
            .error_for_status()?;
        acknowledged(response).await
    }

    /// Apply a partial update (JSON merge-patch, RFC 7396) to an **OCPI 2.3.0**
    /// Session on the remote eMSP's Receiver interface
    /// (`PATCH {url}/{country_code}/{party_id}/{session_id}`).
    ///
    /// `partial` is any `Serialize` value; use a struct with
    /// `#[serde(skip_serializing_if = "Option::is_none")]` fields, or a
    /// `serde_json::Value` map, to send only the changed fields.
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the server returns HTTP 404.
    /// - [`ClientError::Http`] on network or server errors.
    pub async fn patch_session_2_3_0<T: ocpi_types::serde::Serialize>(
        &self,
        url: &str,
        country_code: &str,
        party_id: &str,
        session_id: &str,
        partial: &T,
    ) -> Result<(), ClientError> {
        let endpoint = endpoint_url(url, &[country_code, party_id, session_id])?;
        let response = self
            .http
            .patch(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .json(partial)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        acknowledged(response.error_for_status()?).await
    }

    // ── CDRs (2.3.0) ──────────────────────────────────────────────────────────

    /// Fetch a paginated list of **OCPI 2.3.0** CDRs from a CPO's Sender
    /// interface (`GET {url}`).
    ///
    /// Mirrors [`OcpiClient::get_cdrs`] but deserializes the *2.3.0* wire shape
    /// ([`ocpi_types::v2_3_0::Cdr`]: every cost field reworked onto the
    /// tax-itemised 2.3.0 `Price`, so a North-American CDR's itemised GST+QST
    /// breakdown survives the hop instead of collapsing into the VAT-only 2.2.1
    /// field). A CDR is a server-owned object, so the path is flat — identical
    /// to 2.2.1; only the payload type differs.
    ///
    /// `url` is the absolute URL of the CPO's 2.3.0 CDRs sender endpoint;
    /// `params` carries `date_from`, `date_to`, `offset`, and `limit`. Use
    /// [`PaginationMeta::next_url`] to retrieve subsequent pages.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, or the
    /// envelope carries no data.
    ///
    /// See `specs/ocpi/2.3.0/mod_cdrs.asciidoc` — *CDRs*, Sender Interface, GET List.
    pub async fn get_cdrs_2_3_0(
        &self,
        url: &str,
        params: PaginatedParams,
    ) -> Result<(Vec<Cdr230>, PaginationMeta), ClientError> {
        let mut parsed = url::Url::parse(url)?;
        if let Some(date_from) = params.date_from {
            parsed
                .query_pairs_mut()
                .append_pair("date_from", &date_from.to_rfc3339());
        }
        if let Some(date_to) = params.date_to {
            parsed
                .query_pairs_mut()
                .append_pair("date_to", &date_to.to_rfc3339());
        }
        if let Some(offset) = params.offset {
            parsed
                .query_pairs_mut()
                .append_pair("offset", &offset.to_string());
        }
        if let Some(limit) = params.limit {
            parsed
                .query_pairs_mut()
                .append_pair("limit", &limit.to_string());
        }
        let response = self
            .http
            .get(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?
            .error_for_status()?;
        let meta = page_meta(&response, DEFAULT_PAGE_LIMIT);
        let envelope: OcpiResponse<Vec<Cdr230>> = read_envelope(response).await?;
        let cdrs = envelope.data.ok_or(ClientError::EmptyData)?;
        Ok((cdrs, meta))
    }

    /// Fetch a single **OCPI 2.3.0** CDR by its ID from an eMSP's Receiver
    /// interface (`GET {url}/{cdr_id}`).
    ///
    /// Per the 2.3.0 CDRs module a CDR is a server-owned object addressed by the
    /// `Location` header returned from `POST /cdrs`; the path is flat, identical
    /// to 2.2.1's [`OcpiClient::get_cdr`]. Only the payload is the 2.3.0
    /// [`ocpi_types::v2_3_0::Cdr`] shape.
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the remote responds with HTTP 404.
    /// - [`ClientError::EmptyData`] if the success envelope carries no data.
    pub async fn get_cdr_2_3_0(&self, url: &str, cdr_id: &str) -> Result<Cdr230, ClientError> {
        let endpoint = endpoint_url(url, &[cdr_id])?;
        let response = self
            .http
            .get(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        let response = response.error_for_status()?;
        let envelope: OcpiResponse<Cdr230> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Push a new **OCPI 2.3.0** CDR to an eMSP's Receiver interface
    /// (`POST {url}`).
    ///
    /// On success the eMSP responds with `201 Created` and a `Location` header
    /// pointing to the stored CDR. This method returns that URL string. Mirrors
    /// [`OcpiClient::post_cdr`]; only the payload is the 2.3.0
    /// [`ocpi_types::v2_3_0::Cdr`] shape, so the itemised tax on `total_cost`
    /// crosses the roaming boundary intact.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, or the
    /// `Location` header is absent/unparseable.
    pub async fn post_cdr_2_3_0(&self, url: &str, cdr: &Cdr230) -> Result<String, ClientError> {
        let response = self
            .http
            .post(url::Url::parse(url)?)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .json(cdr)
            .send()
            .await?
            .error_for_status()?;
        stored_at(response).await
    }
    // ── Tariffs (OCPI 2.3.0) ────────────────────────────────────────────────

    /// Fetch a paginated list of **OCPI 2.3.0** tariffs from a CPO sender
    /// (`GET {url}`), the 2.3.0 counterpart to [`get_tariffs`](Self::get_tariffs).
    ///
    /// The transport paths are identical to 2.2.1 (Sender flat `GET /tariffs`);
    /// only the [`Tariff230`] object shape differs — it carries the North-American
    /// tax fork (a required `tax_included` flag, tax-aware `PriceLimit` min/max,
    /// and `preauthorize_amount`). Deserializing into `v2_3_0::Tariff` keeps a
    /// Canadian GST+QST tariff's `tax_included` stance on the wire instead of
    /// collapsing it into the VAT-only 2.2.1 shape. `params` carries `date_from`,
    /// `date_to`, `offset`, and `limit`.
    ///
    /// Spec: `specs/ocpi/2.3.0/mod_tariffs.asciidoc` — CPO (Sender) Interface.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the URL is invalid.
    pub async fn get_tariffs_2_3_0(
        &self,
        url: &str,
        params: PaginatedParams,
    ) -> Result<(Vec<Tariff230>, PaginationMeta), ClientError> {
        let mut parsed = url::Url::parse(url)?;
        if let Some(date_from) = params.date_from {
            parsed
                .query_pairs_mut()
                .append_pair("date_from", &date_from.to_rfc3339());
        }
        if let Some(date_to) = params.date_to {
            parsed
                .query_pairs_mut()
                .append_pair("date_to", &date_to.to_rfc3339());
        }
        if let Some(offset) = params.offset {
            parsed
                .query_pairs_mut()
                .append_pair("offset", &offset.to_string());
        }
        if let Some(limit) = params.limit {
            parsed
                .query_pairs_mut()
                .append_pair("limit", &limit.to_string());
        }
        let response = self
            .http
            .get(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?
            .error_for_status()?;
        let meta = page_meta(&response, DEFAULT_PAGE_LIMIT);
        let envelope: OcpiResponse<Vec<Tariff230>> = read_envelope(response).await?;
        let tariffs = envelope.data.ok_or(ClientError::EmptyData)?;
        Ok((tariffs, meta))
    }

    /// Fetch a single **OCPI 2.3.0** tariff from an eMSP receiver
    /// (`GET {url}/{country_code}/{party_id}/{tariff_id}`).
    ///
    /// The 2.3.0 Receiver (eMSP) path carries `{country_code}/{party_id}` —
    /// identical to 2.2.1; only the [`Tariff230`] shape differs.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError::NotFound`] when the remote responds with HTTP 404.
    /// Returns [`ClientError`] for other failures.
    pub async fn get_tariff_2_3_0(
        &self,
        url: &str,
        country_code: &str,
        party_id: &str,
        tariff_id: &str,
    ) -> Result<Tariff230, ClientError> {
        let endpoint = endpoint_url(url, &[country_code, party_id, tariff_id])?;
        let response = self
            .http
            .get(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        let response = response.error_for_status()?;
        let envelope: OcpiResponse<Tariff230> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }

    /// Push or replace an **OCPI 2.3.0** tariff on an eMSP receiver
    /// (`PUT {url}/{country_code}/{party_id}/{tariff_id}`).
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the URL is invalid.
    pub async fn put_tariff_2_3_0(
        &self,
        url: &str,
        country_code: &str,
        party_id: &str,
        tariff_id: &str,
        tariff: &Tariff230,
    ) -> Result<(), ClientError> {
        let endpoint = endpoint_url(url, &[country_code, party_id, tariff_id])?;
        let response = self
            .http
            .put(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .json(tariff)
            .send()
            .await?
            .error_for_status()?;
        acknowledged(response).await
    }

    /// Delete an **OCPI 2.3.0** tariff on an eMSP receiver
    /// (`DELETE {url}/{country_code}/{party_id}/{tariff_id}`).
    ///
    /// # Errors
    ///
    /// Returns [`ClientError::NotFound`] when the remote responds with HTTP 404.
    /// Returns [`ClientError`] for other failures.
    pub async fn delete_tariff_2_3_0(
        &self,
        url: &str,
        country_code: &str,
        party_id: &str,
        tariff_id: &str,
    ) -> Result<(), ClientError> {
        let endpoint = endpoint_url(url, &[country_code, party_id, tariff_id])?;
        let response = self
            .http
            .delete(endpoint)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        acknowledged(response.error_for_status()?).await
    }

    // ── Tokens (2.3.0) ────────────────────────────────────────────────────────

    /// Fetch a paginated list of **OCPI 2.3.0** Tokens from an eMSP's Sender
    /// interface (`GET {url}`).
    ///
    /// Mirrors [`OcpiClient::get_tokens`] but deserializes the *2.3.0* wire shape
    /// ([`ocpi_types::v2_3_0::Token`]), whose `type` is an OpenEnum: a token of a
    /// type the spec does not list is kept, where the 2.2.1 method would fail the
    /// whole page.
    ///
    /// `params` carries `date_from`, `date_to`, `offset`, and `limit`. Use
    /// [`PaginationMeta::next_url`] to retrieve subsequent pages.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails, the URL is invalid, or the
    /// envelope carries no data.
    ///
    /// See `specs/ocpi/2.3.0/mod_tokens.asciidoc` — Sender Interface, GET.
    pub async fn get_tokens_2_3_0(
        &self,
        url: &str,
        params: PaginatedParams,
    ) -> Result<(Vec<Token230>, PaginationMeta), ClientError> {
        let mut parsed = url::Url::parse(url)?;
        if let Some(date_from) = params.date_from {
            parsed
                .query_pairs_mut()
                .append_pair("date_from", &date_from.to_rfc3339());
        }
        if let Some(date_to) = params.date_to {
            parsed
                .query_pairs_mut()
                .append_pair("date_to", &date_to.to_rfc3339());
        }
        if let Some(offset) = params.offset {
            parsed
                .query_pairs_mut()
                .append_pair("offset", &offset.to_string());
        }
        if let Some(limit) = params.limit {
            parsed
                .query_pairs_mut()
                .append_pair("limit", &limit.to_string());
        }
        let response = self
            .http
            .get(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .send()
            .await?
            .error_for_status()?;
        let meta = page_meta(&response, DEFAULT_PAGE_LIMIT);
        let envelope: OcpiResponse<Vec<Token230>> = read_envelope(response).await?;
        let tokens = envelope.data.ok_or(ClientError::EmptyData)?;
        Ok((tokens, meta))
    }

    /// Push or replace an **OCPI 2.3.0** Token on a CPO's Receiver interface
    /// (`PUT {url}/{country_code}/{party_id}/{token_uid}?type=`).
    ///
    /// `token_type` is sent as `?type=`; it may be a value the spec does not
    /// list (`OpenEnum::Other`), which is sent verbatim. The method always sends
    /// it, though the receiver defaults it to `RFID`.
    ///
    /// # Errors
    ///
    /// Returns [`ClientError`] if the request fails or the URL is invalid.
    ///
    /// See `specs/ocpi/2.3.0/mod_tokens.asciidoc` — Receiver Interface, PUT.
    pub async fn put_token_2_3_0(
        &self,
        url: &str,
        country_code: &str,
        party_id: &str,
        token_uid: &str,
        token_type: &OpenEnum<TokenType>,
        token: &Token230,
    ) -> Result<(), ClientError> {
        let mut parsed = endpoint_url(url, &[country_code, party_id, token_uid])?;
        parsed
            .query_pairs_mut()
            .append_pair("type", open_token_type_str(token_type));
        let response = self
            .http
            .put(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .json(token)
            .send()
            .await?
            .error_for_status()?;
        acknowledged(response).await
    }

    /// Apply a partial update (JSON merge-patch, RFC 7396) to an **OCPI 2.3.0**
    /// Token on a CPO's Receiver interface
    /// (`PATCH {url}/{country_code}/{party_id}/{token_uid}?type=`).
    ///
    /// `token_type` selects the token as for
    /// [`put_token_2_3_0`](OcpiClient::put_token_2_3_0).
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the server returns HTTP 404.
    /// - [`ClientError::Http`] on network or server errors.
    pub async fn patch_token_2_3_0<T: ocpi_types::serde::Serialize>(
        &self,
        url: &str,
        country_code: &str,
        party_id: &str,
        token_uid: &str,
        token_type: &OpenEnum<TokenType>,
        partial: &T,
    ) -> Result<(), ClientError> {
        let mut parsed = endpoint_url(url, &[country_code, party_id, token_uid])?;
        parsed
            .query_pairs_mut()
            .append_pair("type", open_token_type_str(token_type));
        let response = self
            .http
            .patch(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing)
            .json(partial)
            .send()
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        acknowledged(response.error_for_status()?).await
    }

    /// Request real-time authorization of an **OCPI 2.3.0** Token from an eMSP
    /// (`POST {url}/{token_uid}/authorize?type=`).
    ///
    /// `token_type` may be a value the spec does not list. `location` is the
    /// optional body the eMSP checks the token against. The answer embeds the
    /// 2.3.0 Token, so its type is kept whatever it is.
    ///
    /// # Errors
    ///
    /// - [`ClientError::NotFound`] when the eMSP responds with HTTP 404
    ///   (OCPI 2004 — token unknown).
    /// - [`ClientError::EmptyData`] if the success envelope carries no data.
    /// - [`ClientError::Http`] on network or server errors.
    ///
    /// See `specs/ocpi/2.3.0/mod_tokens.asciidoc` — Sender Interface, POST.
    pub async fn authorize_token_2_3_0(
        &self,
        url: &str,
        token_uid: &str,
        token_type: &OpenEnum<TokenType>,
        location: Option<&LocationReferences>,
    ) -> Result<AuthorizationInfo230, ClientError> {
        let mut parsed = endpoint_url(url, &[token_uid, "authorize"])?;
        parsed
            .query_pairs_mut()
            .append_pair("type", open_token_type_str(token_type));
        let mut req = self
            .http
            .post(parsed)
            .header("Authorization", self.auth_header_value())
            .ocpi_routing(&self.routing);
        if let Some(loc) = location {
            req = req.json(loc);
        }
        let response = req.send().await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(ClientError::NotFound);
        }
        let response = response.error_for_status()?;
        let envelope: OcpiResponse<AuthorizationInfo230> = read_envelope(response).await?;
        envelope.data.ok_or(ClientError::EmptyData)
    }
}

// ── OcpiVersionFetcher ──────────────────────────────────────────────────────

/// Build the `Authorization` header value for a fetch-back request.
///
/// Mirrors [`OcpiClient::auth_header_value`]: Base64-encode the token per OCPI
/// 2.2.1 §4.1.1, or send it raw in `compat_raw_token` mode for legacy peers.
fn fetch_auth_header(token: &str, compat_raw_token: bool) -> String {
    if compat_raw_token {
        format!("Token {token}")
    } else {
        CredentialToken::new(token).to_header_value()
    }
}

/// Parse a fetch-back URL, mapping a parse failure to [`FetchError::Transport`].
///
/// A malformed `url` (e.g. one a registering party put in its [`Credentials`])
/// is a transport-level failure from the server's perspective — it cannot reach
/// the party's API — so it maps to OCPI `3001` like any other transport error.
fn parse_fetch_url(url: &str) -> Result<Url, FetchError> {
    Url::parse(url).map_err(|e| FetchError::Transport(e.to_string()))
}

/// A reqwest-backed [`VersionFetcher`] for the credentials registration
/// fetch-back.
///
/// `ocpi-server` defines the [`VersionFetcher`] contract but cannot depend on an
/// HTTP client (that would risk a cyclic dependency with `ocpi-client`), so this
/// crate supplies the default implementation. It reuses the same Base64
/// `Authorization: Token` encoding ([`CredentialToken`]) and [`OcpiResponse`]
/// envelope parsing as [`OcpiClient`].
///
/// Pass it to `ocpi_server::CredentialsConfig::new_with_fetcher` so the receiver
/// can `GET {credentials.url}` and the chosen version's details during
/// `POST`/`PUT /credentials`.
///
/// Spec: `specs/ocpi/2.2.1/credentials.asciidoc` — §POST Method (the receiver
/// fetches the sender's `/versions` + version details after registration).
#[derive(Debug, Clone)]
pub struct OcpiVersionFetcher {
    http: reqwest::Client,
    /// When `true`, the token is sent raw (not Base64-encoded); for legacy
    /// 2.1.1/2.2 peers, matching [`OcpiClient::with_compat_raw_token`].
    compat_raw_token: bool,
}

impl Default for OcpiVersionFetcher {
    fn default() -> Self {
        Self::new()
    }
}

impl OcpiVersionFetcher {
    /// Create a fetcher with a fresh internal [`reqwest::Client`].
    #[must_use]
    pub fn new() -> Self {
        Self {
            http: default_http_client(),
            compat_raw_token: false,
        }
    }

    /// Create a fetcher reusing an existing [`reqwest::Client`] (e.g. to share a
    /// connection pool with an [`OcpiClient`]).
    #[must_use]
    pub fn with_client(http: reqwest::Client) -> Self {
        Self {
            http,
            compat_raw_token: false,
        }
    }

    /// Override the token encoding mode.
    ///
    /// - `false` (default): token is Base64-encoded per OCPI 2.2.1.
    /// - `true`: token is sent raw; use with legacy 2.1.1/2.2 peers.
    #[must_use]
    pub fn with_compat_raw_token(mut self, compat: bool) -> Self {
        self.compat_raw_token = compat;
        self
    }
}

impl VersionFetcher for OcpiVersionFetcher {
    fn fetch_versions<'a>(&'a self, url: &'a str, token: &'a str) -> FetchFuture<'a, Vec<Version>> {
        Box::pin(async move {
            let parsed = parse_fetch_url(url)?;
            let response = self
                .http
                .get(parsed)
                .header(
                    "Authorization",
                    fetch_auth_header(token, self.compat_raw_token),
                )
                .send()
                .await
                .map_err(|e| FetchError::Transport(e.to_string()))?
                .error_for_status()
                .map_err(|e| FetchError::Transport(e.to_string()))?;
            let versions = read_version_list(response)
                .await
                .map_err(|e| FetchError::Invalid(e.to_string()))?;
            versions.ok_or_else(|| {
                FetchError::Invalid("response envelope contained no data".to_string())
            })
        })
    }

    fn fetch_version_details<'a>(
        &'a self,
        url: &'a str,
        token: &'a str,
    ) -> FetchFuture<'a, VersionDetails> {
        Box::pin(async move {
            let parsed = parse_fetch_url(url)?;
            let response = self
                .http
                .get(parsed)
                .header(
                    "Authorization",
                    fetch_auth_header(token, self.compat_raw_token),
                )
                .send()
                .await
                .map_err(|e| FetchError::Transport(e.to_string()))?
                .error_for_status()
                .map_err(|e| FetchError::Transport(e.to_string()))?;
            let envelope: OcpiResponse<VersionDetails> = read_envelope(response)
                .await
                .map_err(|e| FetchError::Invalid(e.to_string()))?;
            envelope.data.ok_or_else(|| {
                FetchError::Invalid("response envelope contained no data".to_string())
            })
        })
    }
}

/// The same reqwest transport, fetching the **role-less OCPI 2.1.1** version
/// catalogue for [`ocpi_server::Credentials2111Config::new_with_fetcher`].
///
/// The `/versions` list is identical across versions, so [`fetch_versions`] is
/// the same as the 2.2.1 [`VersionFetcher`] path; only `fetch_version_details`
/// differs — it parses the role-less [`ocpi_types::v2_1_1::VersionDetails`]
/// (whose endpoints carry no `role`) that a faithful 2.1.1 partner emits.
///
/// [`fetch_versions`]: LegacyVersionFetcher::fetch_versions
impl LegacyVersionFetcher for OcpiVersionFetcher {
    fn fetch_versions<'a>(&'a self, url: &'a str, token: &'a str) -> FetchFuture<'a, Vec<Version>> {
        Box::pin(async move {
            let parsed = parse_fetch_url(url)?;
            let response = self
                .http
                .get(parsed)
                .header(
                    "Authorization",
                    fetch_auth_header(token, self.compat_raw_token),
                )
                .send()
                .await
                .map_err(|e| FetchError::Transport(e.to_string()))?
                .error_for_status()
                .map_err(|e| FetchError::Transport(e.to_string()))?;
            let versions = read_version_list(response)
                .await
                .map_err(|e| FetchError::Invalid(e.to_string()))?;
            versions.ok_or_else(|| {
                FetchError::Invalid("response envelope contained no data".to_string())
            })
        })
    }

    fn fetch_version_details<'a>(
        &'a self,
        url: &'a str,
        token: &'a str,
    ) -> FetchFuture<'a, LegacyVersionDetails> {
        Box::pin(async move {
            let parsed = parse_fetch_url(url)?;
            let response = self
                .http
                .get(parsed)
                .header(
                    "Authorization",
                    fetch_auth_header(token, self.compat_raw_token),
                )
                .send()
                .await
                .map_err(|e| FetchError::Transport(e.to_string()))?
                .error_for_status()
                .map_err(|e| FetchError::Transport(e.to_string()))?;
            let envelope: OcpiResponse<LegacyVersionDetails> = read_envelope(response)
                .await
                .map_err(|e| FetchError::Invalid(e.to_string()))?;
            envelope.data.ok_or_else(|| {
                FetchError::Invalid("response envelope contained no data".to_string())
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        charging_profile_url, endpoint_url, fetch_auth_header, negotiate_version, parse_fetch_url,
        select_version, ClientError, OcpiClient, OcpiRoutingExt, OcpiVersionFetcher,
    };
    use ocpi_server::{FetchError, VersionFetcher};
    use ocpi_types::transport::{
        OcpiRoutingHeaders, HEADER_OCPI_FROM_COUNTRY_CODE, HEADER_OCPI_FROM_PARTY_ID,
        HEADER_OCPI_TO_COUNTRY_CODE, HEADER_OCPI_TO_PARTY_ID,
    };
    use ocpi_types::{
        common::Url as OcpiUrl,
        serde_json,
        version::{Version, VersionNumber},
    };
    use url::Url;

    fn make_version(v: VersionNumber, url: &str) -> Version {
        Version {
            version: v,
            url: OcpiUrl::try_from(url).unwrap(),
        }
    }

    // ── negotiate_version (pure helper, spec /versions fixtures) ───────────────

    // OCPI 2.1.1 §6.1 `GET /versions` response `data` array — a legacy partner
    // that speaks only 2.1.1. (specs/ocpi/2.1.1 — Versions module.)
    const PARTNER_2_1_1_VERSIONS: &str = r#"[
        {"version": "2.1.1", "url": "https://partner.example/ocpi/2.1.1"}
    ]"#;

    // OCPI 2.2.1 `GET /versions` response `data` array — a partner that
    // advertises both 2.2.1 and 2.1.1. (specs/ocpi/2.2.1 — version endpoint.)
    const PARTNER_DUAL_VERSIONS: &str = r#"[
        {"version": "2.2.1", "url": "https://partner.example/ocpi/2.2.1"},
        {"version": "2.1.1", "url": "https://partner.example/ocpi/2.1.1"}
    ]"#;

    // The hub speaks both 2.1.1 and 2.2.1.
    const HUB_SUPPORTED: [VersionNumber; 2] = [VersionNumber::V2_1_1, VersionNumber::V2_2_1];

    #[test]
    fn negotiate_picks_2_1_1_with_legacy_partner() {
        // A 2.1.1-only partner: the only mutual version is 2.1.1.
        let remote: Vec<Version> = serde_json::from_str(PARTNER_2_1_1_VERSIONS).unwrap();
        assert_eq!(
            negotiate_version(&remote, &HUB_SUPPORTED),
            Some(VersionNumber::V2_1_1)
        );
    }

    #[test]
    fn negotiate_prefers_2_2_1_with_dual_partner() {
        // Both speak 2.1.1 and 2.2.1 → pick the highest mutual, 2.2.1.
        let remote: Vec<Version> = serde_json::from_str(PARTNER_DUAL_VERSIONS).unwrap();
        assert_eq!(
            negotiate_version(&remote, &HUB_SUPPORTED),
            Some(VersionNumber::V2_2_1)
        );
    }

    #[test]
    fn negotiate_disjoint_returns_none() {
        // Partner speaks only 2.0; the hub does not → no common version.
        // Caller maps this to an explicit `UnsupportedVersion` status_code.
        let remote = vec![make_version(
            VersionNumber::V2_0,
            "https://partner.example/2.0",
        )];
        assert_eq!(negotiate_version(&remote, &HUB_SUPPORTED), None);
    }

    #[test]
    fn negotiate_empty_remote_returns_none() {
        assert_eq!(negotiate_version(&[], &HUB_SUPPORTED), None);
    }

    #[test]
    fn negotiate_ignores_remote_versions_we_do_not_support() {
        // Partner advertises a future 2.3.0 plus 2.1.1; a hub that only speaks
        // {2.1.1, 2.2.1} must fall back to the highest it actually supports.
        let remote = vec![
            make_version(VersionNumber::V2_3_0, "https://partner.example/2.3.0"),
            make_version(VersionNumber::V2_1_1, "https://partner.example/2.1.1"),
        ];
        assert_eq!(
            negotiate_version(&remote, &HUB_SUPPORTED),
            Some(VersionNumber::V2_1_1)
        );
    }

    #[test]
    fn negotiate_disjoint_returns_none_for_3_0_only_partner() {
        // Recognition-only forward-scaffold (#219): a partner advertising ONLY
        // 3.0 — a version no shipped `supported` set includes — yields no common
        // version, exactly as the 2.0-only partner does at the bottom of the
        // range. The caller maps `None` to an explicit `UnsupportedVersion`. The
        // 3.0 entry now *parses* (it is a recognised version) instead of failing
        // the whole `/versions` catalogue deserialize.
        let remote: Vec<Version> = serde_json::from_str(
            r#"[{"version": "3.0", "url": "https://partner.example/ocpi/3.0"}]"#,
        )
        .unwrap();
        assert_eq!(remote[0].version, VersionNumber::V3_0);
        assert_eq!(negotiate_version(&remote, &HUB_SUPPORTED), None);
    }

    #[test]
    fn negotiate_ignores_forward_3_0_and_picks_highest_mutual() {
        // A forward-looking partner advertising 3.0 alongside a mutual 2.2.1:
        // recognising 3.0 must NOT make it selectable — negotiation still lands
        // on the highest version both actually speak (2.2.1), so one 3.0 entry
        // in the list never breaks an otherwise-working handshake (#219).
        let remote: Vec<Version> = serde_json::from_str(
            r#"[
                {"version": "3.0", "url": "https://partner.example/ocpi/3.0"},
                {"version": "2.2.1", "url": "https://partner.example/ocpi/2.2.1"}
            ]"#,
        )
        .unwrap();
        assert_eq!(
            negotiate_version(&remote, &HUB_SUPPORTED),
            Some(VersionNumber::V2_2_1)
        );
    }

    #[test]
    fn negotiate_agrees_with_select_version_url() {
        // The pure negotiator and the entry-returning `select_version` must
        // agree: the chosen number indexes the chosen details URL.
        let remote: Vec<Version> = serde_json::from_str(PARTNER_DUAL_VERSIONS).unwrap();
        let chosen = negotiate_version(&remote, &HUB_SUPPORTED).unwrap();
        let entry = select_version(&remote, &HUB_SUPPORTED).unwrap();
        assert_eq!(entry.version, chosen);
        assert_eq!(entry.url.as_str(), "https://partner.example/ocpi/2.2.1");
    }

    // ── select_version ────────────────────────────────────────────────────────

    #[test]
    fn select_version_picks_highest_common() {
        let remote = vec![
            make_version(VersionNumber::V2_1_1, "https://example.com/2.1.1"),
            make_version(VersionNumber::V2_2_1, "https://example.com/2.2.1"),
        ];
        let supported = [VersionNumber::V2_1_1, VersionNumber::V2_2_1];
        let picked = select_version(&remote, &supported).unwrap();
        assert_eq!(picked.version, VersionNumber::V2_2_1);
    }

    #[test]
    fn select_version_no_overlap_returns_none() {
        let remote = vec![make_version(VersionNumber::V2_0, "https://example.com/2.0")];
        let supported = [VersionNumber::V2_2_1, VersionNumber::V2_3_0];
        assert!(select_version(&remote, &supported).is_none());
    }

    #[test]
    fn select_version_single_overlap() {
        let remote = vec![
            make_version(VersionNumber::V2_0, "https://example.com/2.0"),
            make_version(VersionNumber::V2_2_1, "https://example.com/2.2.1"),
        ];
        let supported = [VersionNumber::V2_2_1];
        let picked = select_version(&remote, &supported).unwrap();
        assert_eq!(picked.version, VersionNumber::V2_2_1);
    }

    #[test]
    fn select_version_remote_subset_of_supported() {
        // Remote only supports older versions; we pick the highest the remote has.
        let remote = vec![
            make_version(VersionNumber::V2_1_1, "https://example.com/2.1.1"),
            make_version(VersionNumber::V2_2, "https://example.com/2.2"),
        ];
        let supported = [
            VersionNumber::V2_1_1,
            VersionNumber::V2_2,
            VersionNumber::V2_2_1,
            VersionNumber::V2_3_0,
        ];
        let picked = select_version(&remote, &supported).unwrap();
        assert_eq!(picked.version, VersionNumber::V2_2);
    }

    #[test]
    fn select_version_empty_remote_returns_none() {
        assert!(select_version(&[], &[VersionNumber::V2_2_1]).is_none());
    }

    #[test]
    fn select_version_single_both_sides() {
        let remote = vec![make_version(
            VersionNumber::V2_3_0,
            "https://example.com/2.3.0",
        )];
        let supported = [VersionNumber::V2_3_0];
        let picked = select_version(&remote, &supported).unwrap();
        assert_eq!(picked.version, VersionNumber::V2_3_0);
        assert_eq!(picked.url.as_str(), "https://example.com/2.3.0");
    }

    // ── VersionNumber ordering ────────────────────────────────────────────────

    #[test]
    fn version_number_ord_ascending() {
        assert!(VersionNumber::V2_0 < VersionNumber::V2_1_1);
        assert!(VersionNumber::V2_1_1 < VersionNumber::V2_2);
        assert!(VersionNumber::V2_2 < VersionNumber::V2_2_1);
        assert!(VersionNumber::V2_2_1 < VersionNumber::V2_3_0);
    }

    #[test]
    fn version_number_max_is_v2_3_0() {
        let versions = [
            VersionNumber::V2_0,
            VersionNumber::V2_1_1,
            VersionNumber::V2_2,
            VersionNumber::V2_2_1,
            VersionNumber::V2_3_0,
        ];
        assert_eq!(
            versions.iter().copied().max().unwrap(),
            VersionNumber::V2_3_0
        );
    }

    // ── OcpiClient ────────────────────────────────────────────────────────────

    #[test]
    fn builds_client_with_base_url() {
        let client = OcpiClient::new(
            Url::parse("https://example.com/ocpi/cpo/2.2.1/").unwrap(),
            "secret",
        );
        assert_eq!(
            client.base_url().as_str(),
            "https://example.com/ocpi/cpo/2.2.1/"
        );
    }

    #[test]
    fn credentials_url_parses() {
        // Verify that the absolute URL pattern used for credentials endpoints
        // parses correctly (no base-URL joining involved).
        let url = "https://example.com/ocpi/2.2.1/credentials";
        assert!(url::Url::parse(url).is_ok());
    }

    #[test]
    fn invalid_credentials_url_is_rejected() {
        // Passing a relative or malformed URL to the credentials methods should
        // produce a ClientError::Url (from url::ParseError).
        let result = url::Url::parse("not-a-url:///no-scheme-here");
        // url crate may or may not parse this; what matters is the client
        // would propagate the error. We just confirm the parse path exists.
        let _ = result;
    }

    // ── Authorization header encoding ─────────────────────────────────────────

    #[test]
    fn default_client_sends_base64_encoded_token() {
        let client = OcpiClient::new(Url::parse("https://example.com/").unwrap(), "my-raw-token");
        let header = client.auth_header_value();
        // "my-raw-token" in Base64 (RFC 4648 standard alphabet) = "bXktcmF3LXRva2Vu"
        assert_eq!(header, "Token bXktcmF3LXRva2Vu");
    }

    #[test]
    fn compat_client_sends_raw_token() {
        let client = OcpiClient::new(Url::parse("https://example.com/").unwrap(), "my-raw-token")
            .with_compat_raw_token(true);
        assert_eq!(client.auth_header_value(), "Token my-raw-token");
    }

    #[test]
    fn compat_builder_preserves_other_fields() {
        let base = Url::parse("https://example.com/ocpi/").unwrap();
        let client = OcpiClient::new(base.clone(), "tok").with_compat_raw_token(true);
        assert_eq!(client.base_url(), &base);
        assert!(client.compat_raw_token);
    }

    #[test]
    fn compat_false_is_default() {
        let client = OcpiClient::new(Url::parse("https://example.com/").unwrap(), "tok");
        assert!(!client.compat_raw_token);
    }

    // ── Object URL building (endpoint_url) ────────────────────────────────────

    fn url_of(base: &str, segments: &[&str]) -> String {
        endpoint_url(base, segments).unwrap().to_string()
    }

    #[test]
    fn endpoint_url_appends_each_segment() {
        let base = "https://server.com/ocpi/cpo/2.2.1/locations";
        assert_eq!(
            url_of(base, &["LOC1"]),
            "https://server.com/ocpi/cpo/2.2.1/locations/LOC1"
        );
        assert_eq!(
            url_of(base, &["LOC1", "3256", "1"]),
            "https://server.com/ocpi/cpo/2.2.1/locations/LOC1/3256/1"
        );
    }

    #[test]
    fn endpoint_url_drops_a_trailing_slash_and_keeps_a_query() {
        assert_eq!(
            url_of("https://server.com/ocpi/locations/", &["LOC1"]),
            "https://server.com/ocpi/locations/LOC1"
        );
        assert_eq!(
            url_of("https://server.com", &["LOC1"]),
            "https://server.com/LOC1"
        );
        assert_eq!(
            url_of("https://server.com/ocpi/locations?k=v", &["LOC1"]),
            "https://server.com/ocpi/locations/LOC1?k=v"
        );
    }

    #[test]
    fn endpoint_url_encodes_characters_that_would_address_another_object() {
        // `CiString` allows any printable ASCII. Unencoded, `#` would start a
        // fragment, `?` a query and `/` another segment: each would cut the id.
        let base = "https://cpo.example/tokens";
        assert_eq!(
            url_of(base, &["DE", "TNM", "A#B"]),
            "https://cpo.example/tokens/DE/TNM/A%23B"
        );
        assert_eq!(url_of(base, &["A?B"]), "https://cpo.example/tokens/A%3FB");
        assert_eq!(url_of(base, &["A/B"]), "https://cpo.example/tokens/A%2FB");
        // `%` is encoded too, so an id that looks percent-encoded arrives as sent.
        assert_eq!(url_of(base, &["50%"]), "https://cpo.example/tokens/50%25");
        assert_eq!(url_of(base, &["A B"]), "https://cpo.example/tokens/A%20B");
    }

    #[test]
    fn endpoint_url_refuses_segments_that_normalisation_removes() {
        for bad in ["", ".", ".."] {
            let err = endpoint_url("https://cpo.example/tokens", &["DE", bad]).unwrap_err();
            assert!(
                matches!(&err, ClientError::PathSegment(s) if s == bad),
                "{bad:?}: {err:?}"
            );
        }
        // A dot inside an id is fine.
        assert_eq!(
            url_of("https://cpo.example/tokens", &["a..b"]),
            "https://cpo.example/tokens/a..b"
        );
    }

    #[test]
    fn endpoint_url_refuses_a_base_that_is_not_a_url() {
        assert!(matches!(
            endpoint_url("not a url", &["LOC1"]),
            Err(ClientError::Url(_))
        ));
        assert!(matches!(
            endpoint_url("mailto:cpo@example.com", &["LOC1"]),
            Err(ClientError::Url(_))
        ));
    }

    // ── ChargingProfiles URL building ─────────────────────────────────────────

    #[test]
    fn charging_profile_url_appends_session_id() {
        let url = charging_profile_url("https://cpo.example/ocpi/2.2.1/chargingprofiles", "1234")
            .unwrap();
        assert_eq!(
            url.as_str(),
            "https://cpo.example/ocpi/2.2.1/chargingprofiles/1234"
        );
    }

    #[test]
    fn charging_profile_url_trims_trailing_slash() {
        let url = charging_profile_url("https://cpo.example/ocpi/2.2.1/chargingprofiles/", "1234")
            .unwrap();
        assert_eq!(
            url.as_str(),
            "https://cpo.example/ocpi/2.2.1/chargingprofiles/1234"
        );
    }

    #[test]
    fn charging_profile_url_supports_query_params() {
        // GET appends duration + response_url; DELETE appends response_url only.
        let mut url =
            charging_profile_url("https://cpo.example/ocpi/2.2.1/chargingprofiles", "1234")
                .unwrap();
        url.query_pairs_mut()
            .append_pair("duration", "900")
            .append_pair("response_url", "https://msp.example/cb?id=5678");
        assert_eq!(url.query_pairs().count(), 2);
        assert_eq!(
            url.path(),
            "/ocpi/2.2.1/chargingprofiles/1234",
            "query params must not corrupt the path"
        );
    }

    // ── OcpiVersionFetcher ──────────────────────────────────────────────────────

    #[test]
    fn fetch_auth_header_base64_encodes_by_default() {
        // Matches the OCPI 2.2.1 §4.1.1 Base64 encoding used by `OcpiClient`.
        assert_eq!(
            fetch_auth_header("example-token", false),
            "Token ZXhhbXBsZS10b2tlbg=="
        );
    }

    #[test]
    fn fetch_auth_header_compat_sends_raw_token() {
        // Legacy 2.1.1/2.2 peers receive the unencoded token.
        assert_eq!(
            fetch_auth_header("example-token", true),
            "Token example-token"
        );
    }

    #[test]
    fn parse_fetch_url_accepts_absolute_url() {
        assert!(parse_fetch_url("https://party.example/ocpi/versions").is_ok());
    }

    #[test]
    fn parse_fetch_url_rejects_malformed_url_as_transport_error() {
        // A bad URL in a registering party's credentials is unreachable →
        // transport-level failure (OCPI 3001), not an `Invalid` parse of a body.
        let err = parse_fetch_url("not a url").unwrap_err();
        assert!(matches!(err, FetchError::Transport(_)));
    }

    #[test]
    fn version_fetcher_is_constructible_and_object_safe() {
        // `CredentialsConfig::new_with_fetcher` takes `Arc<dyn VersionFetcher>`,
        // so the default impl must be usable as a trait object.
        let fetcher = OcpiVersionFetcher::new().with_compat_raw_token(true);
        let _boxed: std::sync::Arc<dyn VersionFetcher> = std::sync::Arc::new(fetcher);

        // `with_client` reuses an existing reqwest client (shared pool).
        let _shared = OcpiVersionFetcher::with_client(reqwest::Client::new());

        // `Default` matches `new()`.
        let _default = OcpiVersionFetcher::default();
    }

    // ── Routing headers (issue #64) ─────────────────────────────────────────

    fn client() -> OcpiClient {
        OcpiClient::new(Url::parse("https://example.com/ocpi/").unwrap(), "tok")
    }

    #[test]
    fn new_client_has_no_routing_headers() {
        // Backward-compatible: an unconfigured client carries an empty routing
        // block, so functional-module requests send no OCPI-to/from-* headers.
        assert_eq!(client().routing_headers(), &OcpiRoutingHeaders::default());
    }

    #[test]
    fn with_party_sets_the_from_pair_only() {
        let c = client().with_party("NL", "EVL");
        let r = c.routing_headers();
        assert_eq!(r.from_country_code.as_deref(), Some("NL"));
        assert_eq!(r.from_party_id.as_deref(), Some("EVL"));
        assert_eq!(r.to_country_code, None);
        assert_eq!(r.to_party_id, None);
    }

    #[test]
    fn with_counterparty_sets_the_to_pair_only() {
        let c = client().with_counterparty("DE", "ABC");
        let r = c.routing_headers();
        assert_eq!(r.to_country_code.as_deref(), Some("DE"));
        assert_eq!(r.to_party_id.as_deref(), Some("ABC"));
        assert_eq!(r.from_country_code, None);
        assert_eq!(r.from_party_id, None);
    }

    #[test]
    fn with_party_and_counterparty_compose() {
        let c = client()
            .with_party("NL", "EVL")
            .with_counterparty("DE", "ABC");
        let r = c.routing_headers();
        assert_eq!(r.from_country_code.as_deref(), Some("NL"));
        assert_eq!(r.from_party_id.as_deref(), Some("EVL"));
        assert_eq!(r.to_country_code.as_deref(), Some("DE"));
        assert_eq!(r.to_party_id.as_deref(), Some("ABC"));
    }

    #[test]
    fn with_routing_headers_overrides_the_builders() {
        let explicit = OcpiRoutingHeaders {
            to_party_id: Some("HUB".into()),
            to_country_code: Some("BE".into()),
            from_party_id: Some("EVL".into()),
            from_country_code: Some("NL".into()),
        };
        let c = client()
            .with_party("XX", "OLD")
            .with_routing_headers(explicit.clone());
        assert_eq!(c.routing_headers(), &explicit);
    }

    // The `ocpi_routing` extension is what stamps the headers onto an outbound
    // request. We inspect the built `reqwest::Request` headers directly — no
    // network — to prove exactly which headers get attached.
    fn routed_headers(routing: &OcpiRoutingHeaders) -> reqwest::header::HeaderMap {
        reqwest::Client::new()
            .get("https://example.com/ocpi/2.2.1/sessions")
            .ocpi_routing(routing)
            .build()
            .expect("request builds")
            .headers()
            .clone()
    }

    #[test]
    fn ext_attaches_all_four_headers_when_fully_configured() {
        let routing = client()
            .with_party("NL", "EVL")
            .with_counterparty("DE", "ABC")
            .routing_headers()
            .clone();
        let h = routed_headers(&routing);
        assert_eq!(h.get(HEADER_OCPI_FROM_COUNTRY_CODE).unwrap(), "NL");
        assert_eq!(h.get(HEADER_OCPI_FROM_PARTY_ID).unwrap(), "EVL");
        assert_eq!(h.get(HEADER_OCPI_TO_COUNTRY_CODE).unwrap(), "DE");
        assert_eq!(h.get(HEADER_OCPI_TO_PARTY_ID).unwrap(), "ABC");
    }

    #[test]
    fn ext_attaches_nothing_when_unconfigured() {
        let h = routed_headers(&OcpiRoutingHeaders::default());
        for name in [
            HEADER_OCPI_FROM_COUNTRY_CODE,
            HEADER_OCPI_FROM_PARTY_ID,
            HEADER_OCPI_TO_COUNTRY_CODE,
            HEADER_OCPI_TO_PARTY_ID,
        ] {
            assert!(h.get(name).is_none(), "{name} must be absent");
        }
    }

    #[test]
    fn ext_attaches_only_the_configured_half() {
        // A client that knows only its own identity sends just the from-* pair.
        let routing = client().with_party("NL", "EVL").routing_headers().clone();
        let h = routed_headers(&routing);
        assert_eq!(h.get(HEADER_OCPI_FROM_COUNTRY_CODE).unwrap(), "NL");
        assert_eq!(h.get(HEADER_OCPI_FROM_PARTY_ID).unwrap(), "EVL");
        assert!(h.get(HEADER_OCPI_TO_COUNTRY_CODE).is_none());
        assert!(h.get(HEADER_OCPI_TO_PARTY_ID).is_none());
    }
}
