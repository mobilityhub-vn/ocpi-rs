//! OCPI 2.3.0 values this crate did not know about, and values a partner made
//! up, do not cost the object that carries them. Earlier versions stay closed.

use ocpi_types::v2_3_0::{
    self, ConnectorType, EnvironmentalImpactCategory, ParkingRestriction, TokenType,
};
use ocpi_types::{v2_2_1, OpenEnum};
use serde_json::{json, Value};

const LOCATION: &str = include_str!("../../../conformance/2.3.0/locations/location.json");
const CDR: &str = include_str!("../../../conformance/2.3.0/cdrs/na_taxed.json");
const TARIFF: &str = include_str!("../../../conformance/2.3.0/tariffs/tax_included.json");

/// The 2.3.0 fixture Location with one EVSE and connector that use values this
/// crate does not list.
fn location_with_custom_values() -> Value {
    let mut location: Value = serde_json::from_str(LOCATION).unwrap();
    location["parking_type"] = json!("ACME_ROOFTOP");
    location["facilities"] = json!(["HOTEL", "ACME_LOUNGE"]);
    location["evses"] = json!([{
        "uid": "EVSE-1",
        "status": "AVAILABLE",
        "capabilities": ["RFID_READER", "ACME_ROBOT_ARM"],
        "parking_restrictions": ["TAXIS", "ACME_ONLY"],
        "last_updated": "2026-01-01T00:00:00Z",
        "connectors": [{
            "id": "1",
            "standard": "ACME_PLUG",
            "format": "CABLE",
            "power_type": "DC",
            "max_voltage": 1000,
            "max_amperage": 500,
            "capabilities": ["ACME_HANDSHAKE"],
            "last_updated": "2026-01-01T00:00:00Z"
        }]
    }]);
    location
}

#[test]
fn a_2_3_0_location_keeps_values_it_does_not_know() {
    let sent = location_with_custom_values();
    let location: v2_3_0::Location = serde_json::from_value(sent.clone()).unwrap();

    let evse = &location.evses[0];
    assert_eq!(evse.connectors[0].standard.other(), Some("ACME_PLUG"));
    assert_eq!(
        evse.connectors[0].capabilities[0].other(),
        Some("ACME_HANDSHAKE")
    );
    assert_eq!(evse.capabilities[1].other(), Some("ACME_ROBOT_ARM"));
    assert_eq!(
        evse.parking_restrictions[0],
        OpenEnum::Known(ParkingRestriction::Taxis)
    );
    assert_eq!(location.facilities[1].other(), Some("ACME_LOUNGE"));

    // Relaying the object keeps the spelling.
    let relayed = serde_json::to_value(&location).unwrap();
    for pointer in [
        "/parking_type",
        "/facilities",
        "/evses/0/capabilities",
        "/evses/0/parking_restrictions",
        "/evses/0/connectors/0/standard",
        "/evses/0/connectors/0/capabilities",
    ] {
        assert_eq!(relayed.pointer(pointer), sent.pointer(pointer), "{pointer}");
    }
}

#[test]
fn a_2_2_1_location_rejects_the_same_connector_type() {
    let connector = location_with_custom_values()["evses"][0]["connectors"][0].clone();
    let error = serde_json::from_value::<v2_2_1::Connector>(connector).unwrap_err();
    assert!(error.to_string().contains("ACME_PLUG"), "{error}");
}

#[test]
fn a_2_3_0_cdr_for_a_custom_connector_is_not_lost() {
    let mut cdr: Value = serde_json::from_str(CDR).unwrap();
    cdr["cdr_location"]["connector_standard"] = json!("ACME_PLUG");

    let decoded: v2_3_0::Cdr = serde_json::from_value(cdr.clone()).unwrap();
    assert_eq!(
        decoded.cdr_location.connector_standard.other(),
        Some("ACME_PLUG")
    );
    assert_eq!(
        serde_json::to_value(&decoded).unwrap()["cdr_location"]["connector_standard"],
        "ACME_PLUG"
    );

    let location = cdr["cdr_location"].clone();
    assert!(serde_json::from_value::<v2_2_1::CdrLocation>(location).is_err());
}

/// An energy mix with one impact category the spec lists and one it does not.
fn energy_mix_with_custom_impact() -> Value {
    json!({
        "is_green_energy": false,
        "environ_impact": [
            { "category": "CARBON_DIOXIDE", "amount": 372.0 },
            { "category": "ACME_WATER_USE", "amount": 1.5 }
        ]
    })
}

#[test]
fn a_2_3_0_location_and_tariff_keep_an_impact_category_they_do_not_know() {
    let mut location: Value = serde_json::from_str(LOCATION).unwrap();
    location["energy_mix"] = energy_mix_with_custom_impact();
    let mut tariff: Value = serde_json::from_str(TARIFF).unwrap();
    tariff["energy_mix"] = energy_mix_with_custom_impact();

    let decoded: v2_3_0::Location = serde_json::from_value(location.clone()).unwrap();
    let impact = &decoded.energy_mix.as_ref().unwrap().environ_impact;
    assert_eq!(
        impact[0].category,
        OpenEnum::Known(EnvironmentalImpactCategory::CarbonDioxide)
    );
    assert_eq!(impact[1].category.other(), Some("ACME_WATER_USE"));
    assert_eq!(
        serde_json::to_value(&decoded).unwrap()["energy_mix"],
        location["energy_mix"]
    );

    let decoded: v2_3_0::Tariff = serde_json::from_value(tariff.clone()).unwrap();
    assert_eq!(
        decoded.energy_mix.as_ref().unwrap().environ_impact[1]
            .category
            .other(),
        Some("ACME_WATER_USE")
    );
    assert_eq!(
        serde_json::to_value(&decoded).unwrap()["energy_mix"],
        tariff["energy_mix"]
    );
}

#[test]
fn a_2_2_1_location_rejects_the_same_impact_category() {
    let mut location: Value = serde_json::from_str(LOCATION).unwrap();
    location["energy_mix"] = energy_mix_with_custom_impact();
    let error = serde_json::from_value::<v2_2_1::Location>(location).unwrap_err();
    assert!(error.to_string().contains("ACME_WATER_USE"), "{error}");
}

#[test]
fn the_values_2_3_0_added_are_known_by_their_wire_names() {
    for (wire, value) in [
        ("MCS", ConnectorType::Mcs),
        ("SAE_J3400", ConnectorType::SaeJ3400),
    ] {
        let decoded: OpenEnum<ConnectorType> = serde_json::from_value(json!(wire)).unwrap();
        assert_eq!(decoded, OpenEnum::Known(value));
        assert_eq!(serde_json::to_value(value).unwrap(), wire);
    }
    for (wire, value) in [
        ("EMPLOYEES", ParkingRestriction::Employees),
        ("TAXIS", ParkingRestriction::Taxis),
        ("TENANTS", ParkingRestriction::Tenants),
    ] {
        assert_eq!(
            serde_json::from_value::<ParkingRestriction>(json!(wire)).unwrap(),
            value
        );
        assert_eq!(serde_json::to_value(value).unwrap(), wire);
    }
    assert_eq!(
        serde_json::from_value::<TokenType>(json!("EMAID")).unwrap(),
        TokenType::Emaid
    );
    assert_eq!(TokenType::Emaid.as_str(), "EMAID");
}

#[test]
fn an_empty_or_non_string_value_is_still_an_error() {
    for value in [json!(""), json!(3), json!(null), json!(["MCS"])] {
        assert!(
            serde_json::from_value::<OpenEnum<ConnectorType>>(value.clone()).is_err(),
            "{value}"
        );
    }
}

#[test]
fn a_2_3_0_session_cdr_and_location_keep_a_token_type_they_do_not_know() {
    const SESSION: &str = include_str!("../../../conformance/2.3.0/sessions/na_taxed.json");

    let mut session: Value = serde_json::from_str(SESSION).unwrap();
    session["cdr_token"]["type"] = json!("ACME_WEARABLE");
    let decoded: v2_3_0::Session = serde_json::from_value(session.clone()).unwrap();
    assert_eq!(decoded.cdr_token.token_type.other(), Some("ACME_WEARABLE"));
    assert_eq!(
        serde_json::to_value(&decoded).unwrap()["cdr_token"],
        session["cdr_token"]
    );
    assert!(serde_json::from_value::<v2_2_1::CdrToken>(session["cdr_token"].clone()).is_err());

    let mut cdr: Value = serde_json::from_str(CDR).unwrap();
    cdr["cdr_token"]["type"] = json!("ACME_WEARABLE");
    let decoded: v2_3_0::Cdr = serde_json::from_value(cdr.clone()).unwrap();
    assert_eq!(decoded.cdr_token.token_type.other(), Some("ACME_WEARABLE"));
    assert_eq!(
        serde_json::to_value(&decoded).unwrap()["cdr_token"],
        cdr["cdr_token"]
    );

    let mut location: Value = serde_json::from_str(LOCATION).unwrap();
    location["publish"] = json!(false);
    location["publish_allowed_to"] = json!([
        { "uid": "0123456789", "type": "ACME_WEARABLE" },
        { "uid": "9876543210", "type": "RFID" }
    ]);
    let decoded: v2_3_0::Location = serde_json::from_value(location.clone()).unwrap();
    let allowed = &decoded.publish_allowed_to;
    assert_eq!(
        allowed[0].token_type.as_ref().and_then(OpenEnum::other),
        Some("ACME_WEARABLE")
    );
    assert_eq!(
        allowed[1].token_type,
        Some(OpenEnum::Known(TokenType::Rfid))
    );
    assert_eq!(
        serde_json::to_value(&decoded).unwrap()["publish_allowed_to"],
        location["publish_allowed_to"]
    );
    let error = serde_json::from_value::<v2_2_1::Location>(location).unwrap_err();
    assert!(error.to_string().contains("ACME_WEARABLE"), "{error}");
}
