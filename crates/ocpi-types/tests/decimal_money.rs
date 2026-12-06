//! Money and tax rates are exact decimals that travel as JSON numbers.

use ocpi_types::common::Price;
use ocpi_types::v2_3_0::{Price as Price230, TaxAmount};
use ocpi_types::Decimal;
use rust_decimal::dec;

fn price(json: &str) -> Price {
    serde_json::from_str(json).expect(json)
}

#[test]
fn amounts_read_from_json_add_up_exactly() {
    // The failure this type removes: the same sum in binary floating point.
    assert_ne!(0.1_f64 + 0.2_f64, 0.3_f64);

    let a = price(r#"{"excl_vat":0.1}"#).excl_vat;
    let b = price(r#"{"excl_vat":0.2}"#).excl_vat;
    assert_eq!(a + b, dec!(0.3));
}

#[test]
fn the_digits_on_the_wire_are_the_digits_in_memory_and_back() {
    // Fractions, four-decimal amounts, large amounts, a negative value.
    for text in [
        "0.1",
        "0.25",
        "4.84",
        "9.975",
        "0.0001",
        "1234567.8912",
        "99999999999.9999",
        "-12.5",
        "999999999999999.0",
    ] {
        let json = format!(r#"{{"excl_vat":{text},"incl_vat":{text}}}"#);
        let parsed = price(&json);
        let expected: Decimal = text.parse().expect(text);
        assert_eq!(parsed.excl_vat, expected, "{text}");
        assert_eq!(parsed.incl_vat, Some(expected), "{text}");
        assert_eq!(serde_json::to_string(&parsed).unwrap(), json);
    }
}

#[test]
fn every_amount_of_up_to_fifteen_digits_round_trips() {
    // A spread of four-decimal amounts from 0 up to 15 significant digits.
    let largest = 999_999_999_999_999_i64;
    let steps = 100_000_i64;
    let stride = largest / steps;
    for step in 0..=steps {
        let amount = Decimal::new(step * stride + step % 9973, 4);
        let sent = Price {
            excl_vat: amount,
            incl_vat: None,
        };
        let wire = serde_json::to_string(&sent).unwrap();
        assert_eq!(price(&wire).excl_vat, amount, "{wire}");
    }
}

#[test]
fn integers_are_accepted_and_come_out_as_numbers() {
    let parsed = price(r#"{"excl_vat":4}"#);
    assert_eq!(parsed.excl_vat, dec!(4));
    assert!(serde_json::to_value(&parsed).unwrap()["excl_vat"].is_number());
}

#[test]
fn an_absent_or_null_optional_amount_is_none_and_is_left_out() {
    for json in [r#"{"excl_vat":1.5}"#, r#"{"excl_vat":1.5,"incl_vat":null}"#] {
        let parsed = price(json);
        assert_eq!(parsed.incl_vat, None, "{json}");
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            r#"{"excl_vat":1.5}"#
        );
    }
}

#[test]
fn a_string_or_an_oversized_number_is_rejected() {
    for json in [
        r#"{"excl_vat":"4.00"}"#,
        r#"{"excl_vat":null}"#,
        r#"{"excl_vat":1e40}"#,
        r#"{"excl_vat":1.0,"incl_vat":"4.84"}"#,
    ] {
        assert!(serde_json::from_str::<Price>(json).is_err(), "{json}");
    }
}

#[test]
fn a_value_decoded_through_serde_json_value_keeps_its_digits() {
    // The server's PATCH handlers merge into a `Value` before decoding.
    let value: serde_json::Value = serde_json::from_str(r#"{"excl_vat":1234567.8912}"#).unwrap();
    let parsed: Price = serde_json::from_value(value).unwrap();
    assert_eq!(parsed.excl_vat, dec!(1234567.8912));
}

#[test]
fn a_tax_breakdown_sums_to_the_cent() {
    let json = r#"{"before_taxes":100.1,"taxes":[
        {"name":"GST","percentage":5.0,"amount":5.01},
        {"name":"QST","percentage":9.975,"amount":9.98}]}"#;
    let parsed: Price230 = serde_json::from_str(json).unwrap();
    let taxes: Decimal = parsed.taxes.iter().map(|t: &TaxAmount| t.amount).sum();
    assert_eq!(parsed.before_taxes + taxes, dec!(115.09));
    assert_eq!(parsed.taxes[1].percentage, Some(dec!(9.975)));

    let again: Price230 = serde_json::from_str(&serde_json::to_string(&parsed).unwrap()).unwrap();
    assert_eq!(again, parsed);
}

#[test]
fn the_way_a_peer_writes_a_number_does_not_change_its_value() {
    // Padding zeros push the digit string past 2^53, and a large exponent is
    // outside the exact powers of ten: both need correctly rounded parsing.
    for (written, value) in [
        ("1234567890.12345000", "1234567890.12345"),
        ("999999999999999.000000", "999999999999999"),
        ("0.100000000000000000000", "0.1"),
        ("4.84000000000000000000", "4.84"),
        ("1.5e-23", "0.000000000000000000000015"),
        ("123456789012345e-27", "0.000000000000123456789012345"),
    ] {
        let parsed = price(&format!(r#"{{"excl_vat":{written}}}"#));
        let expected: Decimal = value.parse().expect(value);
        assert_eq!(parsed.excl_vat, expected, "{written}");
    }
    // Every padded form of many four-decimal amounts.
    for step in 0..20_000_i64 {
        let amount = Decimal::new(step * 4_999_999_999 + step, 4);
        let written = format!("{amount}00000000");
        let parsed = price(&format!(r#"{{"excl_vat":{written}}}"#));
        assert_eq!(parsed.excl_vat, amount, "{written}");
    }
}
