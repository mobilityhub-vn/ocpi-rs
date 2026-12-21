//! OCPI **2.3.0** Commands objects that carry a [`Token`] — milestone **M8**
//! (#276).
//!
//! In 2.3.0 `TokenType` is an `OpenEnum`, so the 2.3.0 [`Token`] is its own
//! type (see `mod tokens`). The two Commands objects that embed a whole Token
//! fork with it, otherwise wire-identical to 2.2.1:
//!
//! - [`StartSession`], for the `START_SESSION` command;
//! - [`ReserveNow`], for the `RESERVE_NOW` command.
//!
//! `CancelReservation`, `StopSession`, `UnlockConnector`, `CommandResponse`
//! and `CommandResult` hold no token and stay re-exports of 2.2.1. A 2.2.1
//! value converts losslessly with `From`.
//!
//! Spec: `specs/ocpi/2.3.0/mod_commands.asciidoc` — StartSession and
//! ReserveNow objects.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::Token;
use crate::common::{CiString36, Url};
use crate::v2_2_1;

// ── ReserveNow ────────────────────────────────────────────────────────────────

/// Request the CPO to reserve an EVSE at a Location for a Token (OCPI 2.3.0).
///
/// The 2.2.1 [`v2_2_1::ReserveNow`] carrying the 2.3.0 [`Token`], whose `type`
/// may be a value the spec does not list.
///
/// The `reservation_id` is eMSP-scoped and **must not** be forwarded directly
/// to the Charge Point — the CPO must use its own unique Charge Point
/// reservation ID.
///
/// Spec: `specs/ocpi/2.3.0/mod_commands.asciidoc` — ReserveNow object.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReserveNow {
    /// URL the `CommandResult` POST should be sent to.
    pub response_url: Url,
    /// Token object for how to reserve this Charge Point (pre-authorized by the eMSP).
    pub token: Token,
    /// When this reservation expires (UTC).
    pub expiry_date: DateTime<Utc>,
    /// Unique reservation ID (eMSP-scoped; CPO must not expose to Charge Point).
    pub reservation_id: CiString36,
    /// `Location.id` of the Location (at the CPO) to reserve.
    pub location_id: CiString36,
    /// Optional `EVSE.uid` to reserve a specific EVSE; if absent the CPO keeps one free.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evse_uid: Option<CiString36>,
    /// eMSP authorization reference included in the resulting Session/CDR when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authorization_reference: Option<CiString36>,
}

impl From<v2_2_1::ReserveNow> for ReserveNow {
    fn from(cmd: v2_2_1::ReserveNow) -> Self {
        Self {
            response_url: cmd.response_url,
            token: cmd.token.into(),
            expiry_date: cmd.expiry_date,
            reservation_id: cmd.reservation_id,
            location_id: cmd.location_id,
            evse_uid: cmd.evse_uid,
            authorization_reference: cmd.authorization_reference,
        }
    }
}

// ── StartSession ──────────────────────────────────────────────────────────────

/// Request the CPO to start a charging session at a Location/EVSE (OCPI 2.3.0).
///
/// The 2.2.1 [`v2_2_1::StartSession`] carrying the 2.3.0 [`Token`], whose
/// `type` may be a value the spec does not list. The Token is pre-authorized
/// by the eMSP; the CPO **must not** re-validate it, and puts its information
/// in the resulting Session and CDR.
///
/// Spec: `specs/ocpi/2.3.0/mod_commands.asciidoc` — StartSession object.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartSession {
    /// URL the `CommandResult` POST should be sent to.
    pub response_url: Url,
    /// Token the Charge Point must use to start the session (pre-authorized by the eMSP).
    pub token: Token,
    /// `Location.id` of the Location (at the CPO) on which to start a session.
    pub location_id: CiString36,
    /// Optional `EVSE.uid` (required when `connector_id` is also set).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evse_uid: Option<CiString36>,
    /// Optional `Connector.id` (required when `START_SESSION_CONNECTOR_REQUIRED` capability is set).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connector_id: Option<CiString36>,
    /// eMSP authorization reference included in the resulting Session/CDR when present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authorization_reference: Option<CiString36>,
}

impl From<v2_2_1::StartSession> for StartSession {
    fn from(cmd: v2_2_1::StartSession) -> Self {
        Self {
            response_url: cmd.response_url,
            token: cmd.token.into(),
            location_id: cmd.location_id,
            evse_uid: cmd.evse_uid,
            connector_id: cmd.connector_id,
            authorization_reference: cmd.authorization_reference,
        }
    }
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    /// A Token as the eMSP sends it in a command; `token_type` is its `type`.
    fn token_json(token_type: &str) -> String {
        format!(
            r#"{{
                "country_code": "DE",
                "party_id": "TNM",
                "uid": "APP-USER-0042",
                "type": "{token_type}",
                "contract_id": "DE8ACC12E46L89",
                "issuer": "TheNewMotion",
                "valid": true,
                "whitelist": "NEVER",
                "last_updated": "2018-12-10T17:16:15Z"
            }}"#
        )
    }

    fn start_session_json(token_type: &str) -> String {
        format!(
            r#"{{
                "response_url": "https://www.server.com/ocpi/emsp/2.3.0/commands/START_SESSION/1234",
                "token": {},
                "location_id": "LOC1",
                "evse_uid": "3256",
                "connector_id": "1",
                "authorization_reference": "AUTH-1"
            }}"#,
            token_json(token_type)
        )
    }

    fn reserve_now_json(token_type: &str) -> String {
        format!(
            r#"{{
                "response_url": "https://www.server.com/ocpi/emsp/2.3.0/commands/RESERVE_NOW/1234",
                "token": {},
                "expiry_date": "2026-12-20T18:00:00Z",
                "reservation_id": "RES-1",
                "location_id": "LOC1",
                "evse_uid": "3256"
            }}"#,
            token_json(token_type)
        )
    }

    #[test]
    fn start_session_keeps_a_token_type_it_does_not_know() {
        let json = start_session_json("ACME_WEARABLE");
        let cmd: StartSession = serde_json::from_str(&json).unwrap();
        assert_eq!(cmd.token.token_type.other(), Some("ACME_WEARABLE"));
        assert_eq!(cmd.connector_id.as_ref().unwrap().as_str(), "1");
        // Serializes back to the same JSON.
        assert_eq!(
            serde_json::to_value(&cmd).unwrap(),
            serde_json::from_str::<serde_json::Value>(&json).unwrap()
        );
        // The 2.2.1 StartSession refuses the same command as a whole.
        assert!(serde_json::from_str::<v2_2_1::StartSession>(&json).is_err());
    }

    #[test]
    fn reserve_now_keeps_a_token_type_it_does_not_know() {
        let json = reserve_now_json("ACME_WEARABLE");
        let cmd: ReserveNow = serde_json::from_str(&json).unwrap();
        assert_eq!(cmd.token.token_type.other(), Some("ACME_WEARABLE"));
        assert_eq!(cmd.authorization_reference, None);
        assert_eq!(
            serde_json::to_value(&cmd).unwrap(),
            serde_json::from_str::<serde_json::Value>(&json).unwrap()
        );
        assert!(serde_json::from_str::<v2_2_1::ReserveNow>(&json).is_err());
    }

    #[test]
    fn commands_from_2_2_1_are_the_same_on_the_wire() {
        let json = start_session_json("APP_USER");
        let old: v2_2_1::StartSession = serde_json::from_str(&json).unwrap();
        let new = StartSession::from(old.clone());
        assert_eq!(new, serde_json::from_str::<StartSession>(&json).unwrap());
        assert_eq!(
            serde_json::to_value(&new).unwrap(),
            serde_json::to_value(&old).unwrap()
        );

        let json = reserve_now_json("RFID");
        let old: v2_2_1::ReserveNow = serde_json::from_str(&json).unwrap();
        let new = ReserveNow::from(old.clone());
        assert_eq!(new, serde_json::from_str::<ReserveNow>(&json).unwrap());
        assert_eq!(
            serde_json::to_value(&new).unwrap(),
            serde_json::to_value(&old).unwrap()
        );
    }

    #[test]
    fn an_empty_token_type_is_rejected() {
        assert!(serde_json::from_str::<StartSession>(&start_session_json("")).is_err());
        assert!(serde_json::from_str::<ReserveNow>(&reserve_now_json("")).is_err());
    }
}
