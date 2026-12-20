//! M8 OCPI **2.3.0** Tokens transport (#276): `OcpiClient::*_token*_2_3_0`
//! against `tokens_2_3_0_router`, end-to-end over a loopback socket.
//!
//! In 2.3.0 `TokenType` is an OpenEnum (`specs/ocpi/2.3.0/mod_tokens.asciidoc`,
//! *TokenType* enum), so a partner may issue tokens of a type the spec does not
//! list. This test pushes such a token, lists it, patches it and authorizes it,
//! and checks the type survives every hop. It also shows why the 2.3.0 methods
//! are needed: the 2.2.1 `get_tokens` cannot read a page that holds one.

use std::sync::Arc;

use ocpi_client::{ClientError, OcpiClient};
use ocpi_server::{http::tokens_2_3_0_router, Tokens230Config};
use ocpi_types::v2_2_1::AllowedType;
use ocpi_types::v2_3_0::{Token, TokenType};
use ocpi_types::{
    chrono::{Duration, TimeZone as _},
    serde_json::{self, json},
    transport::PaginatedParams,
    DateTime, OpenEnum, Utc,
};

/// The bearer the peer presents on the Tokens exchange.
const TOKEN: &str = "TOKEN_C_tokens_2_3_0";

/// A token type the spec does not list, as a partner might send it.
fn wearable() -> OpenEnum<TokenType> {
    OpenEnum::Other("ACME_WEARABLE".to_owned())
}

fn rfid() -> OpenEnum<TokenType> {
    OpenEnum::Known(TokenType::Rfid)
}

/// The spec's Token example (2.3.0 §Tokens, an RFID card owned by an eMSP),
/// with its `uid`, `type`, `valid` flag and `last_updated` overridden.
fn make_token(uid: &str, token_type: &OpenEnum<TokenType>, ts: DateTime<Utc>) -> Token {
    serde_json::from_value(json!({
        "country_code": "DE",
        "party_id": "TNM",
        "uid": uid,
        "type": token_type,
        "contract_id": "DE8ACC12E46L89",
        "issuer": "TheNewMotion",
        "valid": true,
        "whitelist": "ALLOWED",
        "last_updated": ts
    }))
    .expect("valid 2.3.0 token")
}

/// Bind an ephemeral loopback socket, serve `router` on it, and return its
/// origin URL.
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
async fn a_token_of_an_unlisted_type_survives_put_list_patch_and_authorize() {
    let cfg = Arc::new(Tokens230Config::new());
    let base_ts = Utc
        .with_ymd_and_hms(2026, 1, 1, 0, 0, 0)
        .single()
        .expect("valid timestamp");
    // Two RFID tokens already stored, so the list is paginated.
    cfg.put(
        "DE",
        "TNM",
        "SEED0001",
        &rfid(),
        make_token("SEED0001", &rfid(), base_ts),
    );
    cfg.put(
        "DE",
        "TNM",
        "SEED0002",
        &rfid(),
        make_token("SEED0002", &rfid(), base_ts + Duration::seconds(1)),
    );
    let base = serve(tokens_2_3_0_router(
        cfg,
        ocpi_server::http::Auth::disabled(),
    ))
    .await;
    let client = OcpiClient::new(url::Url::parse(&format!("{base}/")).unwrap(), TOKEN);
    let tokens_url = format!("{base}/tokens");

    // ── PUT a token of an unlisted type. ────────────────────────────────────
    let wristband = make_token("WEAR0003", &wearable(), base_ts + Duration::seconds(2));
    client
        .put_token_2_3_0(
            &tokens_url,
            "DE",
            "TNM",
            "WEAR0003",
            &wearable(),
            &wristband,
        )
        .await
        .expect("PUT of a token with an unlisted type should succeed");

    // ── GET the list over two pages; the token comes back unchanged. ────────
    let (page1, meta) = client
        .get_tokens_2_3_0(
            &tokens_url,
            PaginatedParams {
                limit: Some(2),
                ..Default::default()
            },
        )
        .await
        .expect("GET tokens page 1");
    assert_eq!(page1.len(), 2);
    assert_eq!(meta.total_count, 3);
    assert!(
        meta.next_url.is_some(),
        "a second page should be advertised"
    );
    let (page2, _) = client
        .get_tokens_2_3_0(
            &tokens_url,
            PaginatedParams {
                offset: Some(2),
                limit: Some(2),
                ..Default::default()
            },
        )
        .await
        .expect("GET tokens page 2");
    assert_eq!(page2, vec![wristband.clone()]);
    assert_eq!(page2[0].token_type.other(), Some("ACME_WEARABLE"));

    // The 2.2.1 method cannot read that page: its closed `TokenType` refuses
    // the unlisted value. This is why the 2.3.0 methods exist.
    let via_2_2_1 = client
        .get_tokens(
            &tokens_url,
            PaginatedParams {
                offset: Some(2),
                ..Default::default()
            },
        )
        .await;
    assert!(
        matches!(via_2_2_1, Err(ClientError::Decode(_))),
        "the 2.2.1 Token cannot hold the type: {via_2_2_1:?}"
    );

    // ── Authorize under its own type: allowed, type kept. ───────────────────
    let ok = client
        .authorize_token_2_3_0(&tokens_url, "WEAR0003", &wearable(), None)
        .await
        .expect("authorize of a known valid token");
    assert!(matches!(ok.allowed, AllowedType::Allowed));
    assert_eq!(ok.token, wristband);

    // The type selects the token: the same uid as RFID is another token,
    // which the eMSP does not know (404, OCPI 2004).
    let err = client
        .authorize_token_2_3_0(&tokens_url, "WEAR0003", &rfid(), None)
        .await
        .expect_err("no RFID token has that uid");
    assert!(matches!(err, ClientError::NotFound), "got {err:?}");

    // ── PATCH it invalid; authorize now answers BLOCKED. ────────────────────
    client
        .patch_token_2_3_0(
            &tokens_url,
            "DE",
            "TNM",
            "WEAR0003",
            &wearable(),
            &json!({ "valid": false, "last_updated": base_ts + Duration::seconds(3) }),
        )
        .await
        .expect("PATCH of a known token should succeed");
    let blocked = client
        .authorize_token_2_3_0(&tokens_url, "WEAR0003", &wearable(), None)
        .await
        .expect("authorize of a known invalid token still answers");
    assert!(matches!(blocked.allowed, AllowedType::Blocked));
    assert!(!blocked.token.valid);
    assert_eq!(blocked.token.token_type, wearable());

    // PATCH of a token the CPO does not hold is a 404.
    let err = client
        .patch_token_2_3_0(
            &tokens_url,
            "DE",
            "TNM",
            "NOPE0000",
            &wearable(),
            &json!({ "valid": false }),
        )
        .await
        .expect_err("unknown token");
    assert!(matches!(err, ClientError::NotFound), "got {err:?}");
}

#[tokio::test]
async fn the_type_is_sent_percent_encoded() {
    // A partner's own type may hold characters that are not safe in a query.
    let odd: OpenEnum<TokenType> = OpenEnum::Other("ACME CARD&KEY=1".to_owned());
    let cfg = Arc::new(Tokens230Config::new());
    let ts = Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).single().unwrap();
    let base = serve(tokens_2_3_0_router(
        Arc::clone(&cfg),
        ocpi_server::http::Auth::disabled(),
    ))
    .await;
    let client = OcpiClient::new(url::Url::parse(&format!("{base}/")).unwrap(), TOKEN);
    let tokens_url = format!("{base}/tokens");

    let token = make_token("ODD00001", &odd, ts);
    client
        .put_token_2_3_0(&tokens_url, "DE", "TNM", "ODD00001", &odd, &token)
        .await
        .expect("PUT");
    // Stored under the whole value, not a truncated one.
    assert_eq!(cfg.get("DE", "TNM", "ODD00001", &odd), Some(token.clone()));
    let info = client
        .authorize_token_2_3_0(&tokens_url, "ODD00001", &odd, None)
        .await
        .expect("authorize");
    assert_eq!(info.token, token);
}
