//! Money and tax rates as exact decimals.
//!
//! Every monetary amount and tax percentage in this crate is a
//! [`rust_decimal::Decimal`] (re-exported as [`crate::Decimal`]), so sums and
//! comparisons made by an application do not pick up binary floating-point
//! error. Physical quantities (energy, power, time, dimensions) stay `f64`.
//!
//! # On the wire
//!
//! OCPI sends these values as JSON numbers, and so does this crate: never as
//! strings. A string is rejected on input.
//!
//! # Precision and range
//!
//! A JSON number is read and written through an IEEE 754 double, the number
//! type of `serde_json` without its `arbitrary_precision` feature. The
//! consequences:
//!
//! - A value of **up to 15 significant digits** survives reading and writing
//!   unchanged (for example `99999999999.9999`), however the sender wrote it
//!   (padding zeros, exponent). This relies on `serde_json`'s
//!   `float_roundtrip` feature, which this crate turns on.
//! - A value with more significant digits is rounded to the nearest double.
//!   That includes a computed `Decimal` such as a division result, which may
//!   carry up to 28 digits in memory: round it to your currency's scale before
//!   sending it.
//! - A number too large for `Decimal` (about `7.9e28`) is rejected.
//!
//! This crate applies no rounding policy of its own.

use std::fmt;
use std::str::FromStr as _;

use rust_decimal::Decimal;
use serde::{de, ser, Deserializer, Serializer};

pub(crate) fn serialize<S: Serializer>(value: &Decimal, serializer: S) -> Result<S::Ok, S::Error> {
    // Through the decimal text, so the double is the correctly rounded one and
    // prints back with the same digits. `Decimal::to_f64` divides in floating
    // point and can be one unit off in the last place.
    let number = f64::from_str(&value.to_string()).map_err(ser::Error::custom)?;
    serializer.serialize_f64(number)
}

pub(crate) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Decimal, D::Error> {
    deserializer.deserialize_f64(NumberVisitor)
}

struct NumberVisitor;

impl de::Visitor<'_> for NumberVisitor {
    type Value = Decimal;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON number")
    }

    fn visit_f64<E: de::Error>(self, value: f64) -> Result<Decimal, E> {
        // `Display` of a double is the shortest text that reads back as the
        // same value: the digits the sender wrote, for up to 15 of them.
        Decimal::from_str(&value.to_string())
            .map_err(|_| E::custom(format_args!("number {value} does not fit a decimal")))
    }

    fn visit_i64<E: de::Error>(self, value: i64) -> Result<Decimal, E> {
        Ok(Decimal::from(value))
    }

    fn visit_u64<E: de::Error>(self, value: u64) -> Result<Decimal, E> {
        Ok(Decimal::from(value))
    }
}

/// The same encoding for `Option<Decimal>`. Pair it with `default`, so an
/// absent field reads as `None`.
pub(crate) mod option {
    use rust_decimal::Decimal;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Serialize, Deserialize)]
    #[serde(transparent)]
    struct Number(#[serde(with = "super")] Decimal);

    pub(crate) fn serialize<S: Serializer>(
        value: &Option<Decimal>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        value.map(Number).serialize(serializer)
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Decimal>, D::Error> {
        Ok(Option::<Number>::deserialize(deserializer)?.map(|number| number.0))
    }
}
