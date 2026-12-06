//! `Debug` output ends up in logs: it must not carry a token.

use ocpi_types::transport::CredentialToken;
use ocpi_types::{v2_1_1, v2_2_1, v2_3_0};
use serde_json::{from_value, json};

const SECRET: &str = "s3cr3t-token";

#[test]
fn debug_output_hides_every_credentials_token() {
    let url = "https://peer.example/versions";
    let flat: v2_1_1::Credentials = from_value(json!({
        "token": SECRET, "url": url, "party_id": "EXA", "country_code": "NL",
        "business_details": { "name": "Example" }
    }))
    .unwrap();
    let roles: v2_2_1::Credentials =
        from_value(json!({ "token": SECRET, "url": url, "roles": [] })).unwrap();
    let hub: v2_3_0::Credentials =
        from_value(json!({ "token": SECRET, "url": url, "roles": [] })).unwrap();

    for printed in [
        format!("{flat:?}"),
        format!("{roles:?}"),
        format!("{hub:?}"),
        format!("{:?}", CredentialToken::new(SECRET)),
    ] {
        assert!(!printed.contains(SECRET), "{printed}");
    }
    // The rest is still there to debug with.
    assert!(format!("{roles:?}").contains("peer.example"));
}
