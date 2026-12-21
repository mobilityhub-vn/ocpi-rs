//! OCPI **2.3.0** types that carry a [`TokenType`] — milestone **M8** (#276).
//!
//! OCPI 2.3.0 makes `TokenType` an `OpenEnum`
//! (`specs/ocpi/2.3.0/mod_tokens.asciidoc`, "TokenType OpenEnum"): a partner may
//! identify a token with a type the spec does not list. Every 2.3.0 object
//! whose `type` field is a `TokenType` therefore forks here, wire-identical to
//! its 2.2.1 counterpart except that the field is an [`OpenEnum<TokenType>`]:
//!
//! - [`CdrToken`], embedded in the 2.3.0 [`Session`](super::Session) and
//!   [`Cdr`](super::Cdr);
//! - [`PublishTokenType`], listed in the 2.3.0 [`Location`](super::Location)'s
//!   `publish_allowed_to`;
//! - [`Token`], the Tokens module object, and [`AuthorizationInfo`], the answer
//!   to a real-time authorization, which embeds it.
//!
//! The 2.1.1, 2.2 and 2.2.1 types keep `TokenType` closed. A 2.2.1 value
//! converts losslessly with `From`.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::common::{CiString2, CiString3, CiString36, DisplayText};
use crate::open_enum::OpenEnum;
use crate::v2_2_1::{
    AllowedType, EnergyContract, LocationReferences, ProfileType, TokenType, WhitelistType,
};

// ── CdrToken ──────────────────────────────────────────────────────────────────

/// Compact token record embedded in a Session or CDR (OCPI 2.3.0).
///
/// The 2.2.1 [`crate::v2_2_1::CdrToken`] with an open `type`.
///
/// Spec: `specs/ocpi/2.3.0/mod_cdrs.asciidoc` — CdrToken class.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CdrToken {
    /// ISO 3166-1 alpha-2 country code of the eMSP that owns this token.
    pub country_code: CiString2,
    /// Party ID of the eMSP that owns this token.
    pub party_id: CiString3,
    /// Unique identifier of the token (e.g. the RFID card UID).
    pub uid: CiString36,
    /// Type of the token: a listed [`TokenType`] or the partner's own value.
    #[serde(rename = "type")]
    pub token_type: OpenEnum<TokenType>,
    /// Contract ID (eMA ID) of the EV driver within the eMSP's platform.
    pub contract_id: CiString36,
}

impl From<crate::v2_2_1::CdrToken> for CdrToken {
    fn from(token: crate::v2_2_1::CdrToken) -> Self {
        Self {
            country_code: token.country_code,
            party_id: token.party_id,
            uid: token.uid,
            token_type: OpenEnum::Known(token.token_type),
            contract_id: token.contract_id,
        }
    }
}

// ── PublishTokenType ──────────────────────────────────────────────────────────

/// Token filter for non-public location visibility (OCPI 2.3.0).
///
/// The 2.2.1 [`crate::v2_2_1::PublishTokenType`] with an open `type`. The spec's
/// rules are unchanged, and, as in 2.2.1, not checked on decode: at least one of
/// `uid`, `visual_number` or `group_id` is set; `uid` comes with a `type`, and
/// `visual_number` with an `issuer`.
///
/// Spec: `specs/ocpi/2.3.0/mod_locations.asciidoc` — PublishTokenType class.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublishTokenType {
    /// Unique token ID.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub uid: Option<CiString36>,
    /// Token type (required when `uid` is set): a listed [`TokenType`] or the
    /// partner's own value.
    #[serde(rename = "type", skip_serializing_if = "Option::is_none", default)]
    pub token_type: Option<OpenEnum<TokenType>>,
    /// Visual number printed on the token.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub visual_number: Option<String>,
    /// Issuing company name.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub issuer: Option<String>,
    /// Group ID linking multiple tokens.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub group_id: Option<CiString36>,
}

impl From<crate::v2_2_1::PublishTokenType> for PublishTokenType {
    fn from(publish: crate::v2_2_1::PublishTokenType) -> Self {
        Self {
            uid: publish.uid,
            token_type: publish.token_type.map(OpenEnum::Known),
            visual_number: publish.visual_number,
            issuer: publish.issuer,
            group_id: publish.group_id,
        }
    }
}

// ── Token ─────────────────────────────────────────────────────────────────────

/// A Token object owned by the eMSP (OCPI 2.3.0).
///
/// The 2.2.1 [`crate::v2_2_1::Token`] with an open `type`. The `uid` + `type`
/// combination is unique per eMSP, so a token with a type the spec does not
/// list is a distinct token, kept and served under that type.
///
/// Spec: `specs/ocpi/2.3.0/mod_tokens.asciidoc` — Token object.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Token {
    /// ISO 3166-1 alpha-2 country code of the eMSP that owns this token.
    pub country_code: CiString2,
    /// Party ID of the eMSP that owns this token.
    pub party_id: CiString3,
    /// Unique ID by which this token (combined with `type`) can be identified.
    pub uid: CiString36,
    /// Type of the token: a listed [`TokenType`] or the partner's own value.
    #[serde(rename = "type")]
    pub token_type: OpenEnum<TokenType>,
    /// Contract ID (eMA ID) within the eMSP's platform.
    pub contract_id: CiString36,
    /// Visual number printed on the token (e.g. RFID card), max 64 chars.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub visual_number: Option<String>,
    /// Issuing company name (max 64 chars).
    pub issuer: String,
    /// Group ID that links multiple tokens belonging to the same EV driver.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub group_id: Option<CiString36>,
    /// Whether this token is currently valid.
    pub valid: bool,
    /// Whitelist policy — when the CPO may authorize without contacting the eMSP.
    pub whitelist: WhitelistType,
    /// ISO 639-1 preferred language of the token owner (max 2 chars).
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub language: Option<String>,
    /// Default smart-charging profile preference for sessions started with this token.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub default_profile_type: Option<ProfileType>,
    /// Energy supplier contract to use at the Charge Point, when supported.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub energy_contract: Option<EnergyContract>,
    /// Timestamp when this token was last updated or created.
    pub last_updated: DateTime<Utc>,
}

impl From<crate::v2_2_1::Token> for Token {
    fn from(token: crate::v2_2_1::Token) -> Self {
        Self {
            country_code: token.country_code,
            party_id: token.party_id,
            uid: token.uid,
            token_type: OpenEnum::Known(token.token_type),
            contract_id: token.contract_id,
            visual_number: token.visual_number,
            issuer: token.issuer,
            group_id: token.group_id,
            valid: token.valid,
            whitelist: token.whitelist,
            language: token.language,
            default_profile_type: token.default_profile_type,
            energy_contract: token.energy_contract,
            last_updated: token.last_updated,
        }
    }
}

// ── AuthorizationInfo ─────────────────────────────────────────────────────────

/// Response to a real-time authorization request (OCPI 2.3.0).
///
/// The 2.2.1 [`crate::v2_2_1::AuthorizationInfo`], embedding the 2.3.0
/// [`Token`].
///
/// Spec: `specs/ocpi/2.3.0/mod_tokens.asciidoc` — AuthorizationInfo object.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorizationInfo {
    /// Whether charging is allowed at the optionally given location.
    pub allowed: AllowedType,
    /// The complete Token object for which authorization was requested.
    pub token: Token,
    /// Filtered location reference (only EVSEs the driver may use), when provided.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub location: Option<LocationReferences>,
    /// Authorization reference returned by the eMSP (echoed in Session/CDR).
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub authorization_reference: Option<CiString36>,
    /// Optional display text with additional information for the EV driver.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub info: Option<DisplayText>,
}

impl From<crate::v2_2_1::AuthorizationInfo> for AuthorizationInfo {
    fn from(info: crate::v2_2_1::AuthorizationInfo) -> Self {
        Self {
            allowed: info.allowed,
            token: info.token.into(),
            location: info.location,
            authorization_reference: info.authorization_reference,
            info: info.info,
        }
    }
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cdr_token_keeps_a_token_type_it_does_not_know() {
        let json = r#"{
            "country_code": "DE",
            "party_id": "EXA",
            "uid": "0123456789",
            "type": "ACME_WEARABLE",
            "contract_id": "DE-EXA-C12345678-9"
        }"#;
        let token: CdrToken = serde_json::from_str(json).unwrap();
        assert_eq!(token.token_type.other(), Some("ACME_WEARABLE"));
        let out = serde_json::to_value(&token).unwrap();
        assert_eq!(out["type"], "ACME_WEARABLE");
        assert_eq!(serde_json::from_value::<CdrToken>(out).unwrap(), token);

        // 2.2.1 keeps the type closed.
        assert!(serde_json::from_str::<crate::v2_2_1::CdrToken>(json).is_err());
    }

    #[test]
    fn cdr_token_knows_the_listed_types_including_emaid() {
        for (wire, known) in [
            ("RFID", TokenType::Rfid),
            ("APP_USER", TokenType::AppUser),
            ("AD_HOC_USER", TokenType::AdHocUser),
            ("OTHER", TokenType::Other),
            ("EMAID", TokenType::Emaid),
        ] {
            let json = format!(
                r#"{{"country_code":"DE","party_id":"EXA","uid":"1","type":"{wire}","contract_id":"C1"}}"#
            );
            let token: CdrToken = serde_json::from_str(&json).unwrap();
            assert_eq!(token.token_type, OpenEnum::Known(known), "{wire}");
        }
    }

    #[test]
    fn cdr_token_without_type_or_with_an_empty_one_is_rejected() {
        let missing = r#"{"country_code":"DE","party_id":"EXA","uid":"1","contract_id":"C1"}"#;
        assert!(serde_json::from_str::<CdrToken>(missing).is_err());
        let empty =
            r#"{"country_code":"DE","party_id":"EXA","uid":"1","type":"","contract_id":"C1"}"#;
        assert!(serde_json::from_str::<CdrToken>(empty).is_err());
    }

    #[test]
    fn cdr_token_from_2_2_1_is_the_same_on_the_wire() {
        let old = crate::v2_2_1::CdrToken {
            country_code: CiString2::try_from("NL").unwrap(),
            party_id: CiString3::try_from("MSP").unwrap(),
            uid: CiString36::try_from("RFID001").unwrap(),
            token_type: TokenType::Rfid,
            contract_id: CiString36::try_from("NL-MSP-0001").unwrap(),
        };
        assert_eq!(
            serde_json::to_value(CdrToken::from(old.clone())).unwrap(),
            serde_json::to_value(&old).unwrap()
        );
    }

    #[test]
    fn publish_token_type_keeps_a_token_type_it_does_not_know() {
        let json = r#"{ "uid": "0123456789", "type": "ACME_WEARABLE" }"#;
        let publish: PublishTokenType = serde_json::from_str(json).unwrap();
        assert_eq!(
            publish.token_type.as_ref().and_then(OpenEnum::other),
            Some("ACME_WEARABLE")
        );
        let back: PublishTokenType =
            serde_json::from_str(&serde_json::to_string(&publish).unwrap()).unwrap();
        assert_eq!(back, publish);

        assert!(serde_json::from_str::<crate::v2_2_1::PublishTokenType>(json).is_err());
    }

    /// The spec's RFID Token example (`mod_tokens.asciidoc`), with `type` given.
    fn token_json(token_type: &str) -> String {
        format!(
            r#"{{
                "country_code": "DE",
                "party_id": "TNM",
                "uid": "012345678",
                "type": "{token_type}",
                "contract_id": "DE8ACC12E46L89",
                "visual_number": "DF000-2001-8999-1",
                "issuer": "TheNewMotion",
                "group_id": "DF000-2001-8999",
                "valid": true,
                "whitelist": "ALLOWED",
                "language": "it",
                "default_profile_type": "GREEN",
                "energy_contract": {{
                    "supplier_name": "Greenpeace Energy eG",
                    "contract_id": "0123456789"
                }},
                "last_updated": "2018-12-10T17:25:10Z"
            }}"#
        )
    }

    #[test]
    fn token_keeps_a_token_type_it_does_not_know() {
        let json = token_json("ACME_WEARABLE");
        let token: Token = serde_json::from_str(&json).unwrap();
        assert_eq!(token.token_type.other(), Some("ACME_WEARABLE"));
        let back: Token = serde_json::from_str(&serde_json::to_string(&token).unwrap()).unwrap();
        assert_eq!(back, token);

        assert!(serde_json::from_str::<crate::v2_2_1::Token>(&json).is_err());
    }

    #[test]
    fn token_from_2_2_1_is_the_same_on_the_wire() {
        let old: crate::v2_2_1::Token = serde_json::from_str(&token_json("RFID")).unwrap();
        let converted = Token::from(old.clone());
        assert_eq!(converted.token_type, OpenEnum::Known(TokenType::Rfid));
        assert_eq!(
            serde_json::to_value(&converted).unwrap(),
            serde_json::to_value(&old).unwrap()
        );
    }

    #[test]
    fn authorization_info_embeds_the_2_3_0_token() {
        let json = format!(
            r#"{{ "allowed": "ALLOWED", "token": {}, "authorization_reference": "REF1" }}"#,
            token_json("ACME_WEARABLE")
        );
        let info: AuthorizationInfo = serde_json::from_str(&json).unwrap();
        assert_eq!(info.allowed, AllowedType::Allowed);
        assert_eq!(info.token.token_type.other(), Some("ACME_WEARABLE"));
        let back: AuthorizationInfo =
            serde_json::from_str(&serde_json::to_string(&info).unwrap()).unwrap();
        assert_eq!(back, info);

        assert!(serde_json::from_str::<crate::v2_2_1::AuthorizationInfo>(&json).is_err());

        let old: crate::v2_2_1::AuthorizationInfo =
            serde_json::from_str(&json.replace("ACME_WEARABLE", "RFID")).unwrap();
        assert_eq!(
            serde_json::to_value(AuthorizationInfo::from(old.clone())).unwrap(),
            serde_json::to_value(&old).unwrap()
        );
    }

    #[test]
    fn publish_token_type_from_2_2_1_is_the_same_on_the_wire() {
        let old = crate::v2_2_1::PublishTokenType {
            uid: None,
            token_type: None,
            visual_number: Some("NL-MSP-000123".into()),
            issuer: Some("Example MSP".into()),
            group_id: None,
        };
        let converted = PublishTokenType::from(old.clone());
        assert_eq!(converted.token_type, None);
        assert_eq!(
            serde_json::to_value(&converted).unwrap(),
            serde_json::to_value(&old).unwrap()
        );
    }
}
