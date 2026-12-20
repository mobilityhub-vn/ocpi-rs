//! The OCPI 2.3.0 `OpenEnum`: a known set of values that a partner may extend.
//!
//! OCPI 2.3.0 marks some enumerations as `OpenEnum` (`types.asciidoc`,
//! "OpenEnum type"): the listed values should be used where they apply, and an
//! implementation may add its own. A receiver therefore has to keep a value it
//! does not know instead of rejecting the object that carries it.
//!
//! [`OpenEnum`] is used on the OCPI **2.3.0** types only:
//!
//! - `v2_3_0::Connector` (`standard`, `capabilities`)
//! - `v2_3_0::Evse` (`capabilities`, `parking_restrictions`)
//! - `v2_3_0::Location` (`parking_type`, `facilities`)
//! - `v2_3_0::Parking` (`vehicle_types`)
//! - `v2_3_0::EnvironmentalImpact` (`category`), inside the `v2_3_0::EnergyMix`
//!   of a Location or Tariff
//! - `v2_3_0::CdrLocation` (`connector_standard`), so a record for a custom
//!   connector is not lost
//! - `v2_3_0::CdrToken` (`type`), in the 2.3.0 Session and CDR
//! - `v2_3_0::PublishTokenType` (`type`), in a Location's `publish_allowed_to`
//! - `v2_3_0::Token` (`type`), and the `v2_3_0::AuthorizationInfo`,
//!   `v2_3_0::StartSession` and `v2_3_0::ReserveNow` embedding it
//!
//! The 2.1.1, 2.2 and 2.2.1 types stay closed: those versions do not allow
//! other values, so an unknown one is an error there.
//!
//! `CommandType` is an OpenEnum in 2.3.0 too. It names the command in the URL,
//! not a field: the client's `post_command_2_3_0` takes an
//! `&OpenEnum<CommandType>`, and the server's `commands_2_3_0_router` passes a
//! command the spec does not list to its handler, which answers
//! `NOT_SUPPORTED` by default. A `v2_3_0::Token` of any type is carried by the
//! client's `…_token…_2_3_0` methods and the server's `tokens_2_3_0_router`.
//! `ImageCategory` is not checked in any version: `Image::category` is a plain
//! string.

use serde::de::value::{Error as ValueError, StrDeserializer};
use serde::de::{self, DeserializeOwned};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A value of an OCPI 2.3.0 `OpenEnum`: one of the listed values of `T`, or
/// another string kept as it was received.
///
/// ```
/// use ocpi_types::v2_3_0::ConnectorType;
/// use ocpi_types::OpenEnum;
///
/// let known: OpenEnum<ConnectorType> = serde_json::from_str(r#""SAE_J3400""#)?;
/// assert_eq!(known, OpenEnum::Known(ConnectorType::SaeJ3400));
///
/// let custom: OpenEnum<ConnectorType> = serde_json::from_str(r#""ACME_PLUG""#)?;
/// assert_eq!(custom.other(), Some("ACME_PLUG"));
/// assert_eq!(serde_json::to_string(&custom)?, r#""ACME_PLUG""#);
/// # Ok::<(), serde_json::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum OpenEnum<T> {
    /// A value this crate knows.
    Known(T),
    /// A value it does not know, spelled as on the wire. Never empty when it
    /// came from the wire.
    Other(String),
}

impl<T> OpenEnum<T> {
    /// The known value, if it is one.
    pub fn known(&self) -> Option<&T> {
        match self {
            Self::Known(value) => Some(value),
            Self::Other(_) => None,
        }
    }

    /// The unknown value's text, if it is not a known one.
    pub fn other(&self) -> Option<&str> {
        match self {
            Self::Known(_) => None,
            Self::Other(text) => Some(text),
        }
    }
}

impl<T> From<T> for OpenEnum<T> {
    fn from(value: T) -> Self {
        Self::Known(value)
    }
}

impl<T: Serialize> Serialize for OpenEnum<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Known(value) => value.serialize(serializer),
            Self::Other(text) => serializer.serialize_str(text),
        }
    }
}

impl<'de, T: DeserializeOwned> Deserialize<'de> for OpenEnum<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        if text.is_empty() {
            return Err(de::Error::custom("an OpenEnum value must not be empty"));
        }
        Ok(
            match T::deserialize(StrDeserializer::<ValueError>::new(&text)) {
                Ok(value) => Self::Known(value),
                Err(_) => Self::Other(text),
            },
        )
    }
}
