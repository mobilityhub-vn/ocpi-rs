//! Object ids travel as percent-encoded URL path segments.
//!
//! An OCPI id is a `CiString`: any printable ASCII
//! (`specs/ocpi/2.2.1/types.asciidoc`, *CiString*). Some of those characters
//! end or split a URL path (`#`, `?`, `/`, `%`). This test pushes and authorizes
//! tokens whose uid holds them, against the ready-made 2.2.1 `tokens_router`,
//! and checks that each request reaches the token it names and no other.

use std::sync::Arc;

use ocpi_client::{ClientError, OcpiClient};
use ocpi_server::{http::tokens_router, TokensConfig};
use ocpi_types::serde_json::{self, json};
use ocpi_types::v2_2_1::{AllowedType, Token, TokenType};

/// The spec's Token example (2.2.1 §Tokens) with its `uid` replaced.
fn make_token(uid: &str, contract_id: &str) -> Token {
    serde_json::from_value(json!({
        "country_code": "DE",
        "party_id": "TNM",
        "uid": uid,
        "type": "RFID",
        "contract_id": contract_id,
        "issuer": "TheNewMotion",
        "valid": true,
        "whitelist": "ALLOWED",
        "last_updated": "2018-12-10T17:16:15Z"
    }))
    .expect("valid token")
}

/// Serve `router` on a loopback socket and return its origin URL.
async fn serve(router: axum::Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(listener, router.into_make_service())
            .await
            .unwrap();
    });
    base
}

#[tokio::test]
async fn an_id_with_reserved_characters_reaches_its_own_object() {
    let cfg = Arc::new(TokensConfig::new());
    // Token `A` exists. Sent unencoded, `A#B` and `A?B` would both address it.
    let original = make_token("A", "DE8ACC00000001");
    cfg.put("DE", "TNM", "A", TokenType::Rfid, original.clone());
    let base = serve(tokens_router(
        Arc::clone(&cfg),
        ocpi_server::http::Auth::disabled(),
    ))
    .await;
    let client = OcpiClient::new(url::Url::parse(&format!("{base}/")).unwrap(), "TOKEN_C");
    let tokens_url = format!("{base}/tokens");

    for (uid, contract) in [
        ("A#B", "DE8ACC00000002"),
        ("A?B", "DE8ACC00000003"),
        ("50%", "DE8ACC00000004"),
        ("A B", "DE8ACC00000005"),
    ] {
        let token = make_token(uid, contract);
        client
            .put_token(&tokens_url, "DE", "TNM", uid, TokenType::Rfid, &token)
            .await
            .unwrap_or_else(|e| panic!("PUT {uid:?}: {e}"));
        assert_eq!(
            cfg.get("DE", "TNM", uid, TokenType::Rfid),
            Some(token.clone()),
            "{uid:?} is stored under its own uid"
        );
        let info = client
            .authorize_token(&tokens_url, uid, TokenType::Rfid, None)
            .await
            .unwrap_or_else(|e| panic!("authorize {uid:?}: {e}"));
        assert!(matches!(info.allowed, AllowedType::Allowed));
        assert_eq!(info.token, token, "{uid:?} authorizes itself");
    }

    // Token `A` was not touched by any of them.
    assert_eq!(cfg.get("DE", "TNM", "A", TokenType::Rfid), Some(original));
}

#[tokio::test]
async fn a_dot_segment_is_refused_before_any_request() {
    // Nothing listens here: the call has to fail before it connects.
    let client = OcpiClient::new(url::Url::parse("http://127.0.0.1:9/").unwrap(), "TOKEN_C");
    for uid in ["", ".", ".."] {
        let err = client
            .authorize_token("http://127.0.0.1:9/tokens", uid, TokenType::Rfid, None)
            .await
            .expect_err("refused");
        assert!(
            matches!(&err, ClientError::PathSegment(s) if s == uid),
            "{uid:?}: {err:?}"
        );
    }
}
