//! Who may register, and what a Token A opens, for the three credentials
//! routers.
#![cfg(feature = "axum")]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Method, Request};
use axum::Router;
use ocpi_server::http::*;
use ocpi_server::{
    Credentials2111Config, Credentials230Config, CredentialsConfig, FetchError, FetchFuture,
    VersionFetcher, VersionsConfig,
};
use ocpi_types::version::{Version, VersionDetails, VersionNumber};
use serde_json::{json, Value};
use tower::ServiceExt as _;

const TOKEN_A: &str = "token-a-1234";
const TOKEN_C: &str = "token-c-5678";

/// Credentials of a party, in the shape of each version.
fn party(version: &str, token: &str) -> Value {
    let details = json!({ "name": "Example" });
    let base = json!({ "token": token, "url": "https://peer.example/versions" });
    let mut body = base;
    if version == "2.1.1" {
        body["business_details"] = details;
        body["party_id"] = json!("EXA");
        body["country_code"] = json!("NL");
    } else {
        body["roles"] = json!([{
            "role": "CPO", "business_details": details,
            "party_id": "EXA", "country_code": "NL"
        }]);
    }
    body
}

/// The credentials router of one version, with the store's `issue_token_a`.
type Peer = (&'static str, Router, Box<dyn Fn(&str)>, Auth);

fn peers() -> Vec<Peer> {
    macro_rules! peer {
        ($version:literal, $store:ident, $router:ident) => {{
            let own = serde_json::from_value(party($version, TOKEN_C)).expect("credentials");
            let store = Arc::new($store::new(own));
            let issuer = store.clone();
            (
                $version,
                $router(store.clone()),
                Box::new(move |t: &str| issuer.issue_token_a(t)) as Box<dyn Fn(&str)>,
                Auth::verifier(store),
            )
        }};
    }
    vec![
        peer!("2.2.1", CredentialsConfig, credentials_router),
        peer!("2.1.1", Credentials2111Config, credentials_2_1_1_router),
        peer!("2.3.0", Credentials230Config, credentials_2_3_0_router),
    ]
}

async fn call(
    router: &Router,
    method: Method,
    path: &str,
    token: &str,
    body: Option<&Value>,
) -> u16 {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::AUTHORIZATION, format!("Token {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
        .expect("request");
    router
        .clone()
        .oneshot(request)
        .await
        .expect("infallible")
        .status()
        .as_u16()
}

/// Like [`call`], for a `POST` or `PUT` that must succeed: the Token C issued.
async fn issued(router: &Router, method: Method, bearer: &str, body: &Value) -> String {
    let request = Request::builder()
        .method(method)
        .uri("/credentials")
        .header(header::AUTHORIZATION, format!("Token {bearer}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .expect("request");
    let response = router.clone().oneshot(request).await.expect("infallible");
    assert_eq!(response.status().as_u16(), 200);
    let bytes = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("body");
    let envelope: Value = serde_json::from_slice(&bytes).expect("envelope");
    let token = envelope["data"]["token"].as_str().expect("Token C");
    token.to_owned()
}

#[tokio::test]
async fn a_stranger_cannot_register_and_gets_no_token_c() {
    for (version, router, issue, module_auth) in peers() {
        let modules = sessions_router(Arc::default(), module_auth);
        let body = party(version, "stranger-token-b");

        // Nothing was issued: no bearer registers.
        for bearer in ["anything", "YW55dGhpbmc=", TOKEN_C] {
            let status = call(&router, Method::POST, "/credentials", bearer, Some(&body)).await;
            assert_eq!(status, 401, "{version} {bearer}");
        }
        // A Token A was issued, but a different bearer still does not register.
        issue(TOKEN_A);
        let status = call(
            &router,
            Method::POST,
            "/credentials",
            "anything",
            Some(&body),
        )
        .await;
        assert_eq!(status, 401, "{version}");
        // Token C opens nothing while nobody is registered.
        let status = call(&modules, Method::GET, "/sessions", TOKEN_C, None).await;
        assert_eq!(status, 401, "{version}");
    }
}

#[tokio::test]
async fn an_issued_token_a_registers_once() {
    for (version, router, issue, module_auth) in peers() {
        let modules = sessions_router(Arc::default(), module_auth);
        let body = party(version, "peer-token-b");
        issue(TOKEN_A);

        // Token A is for the handshake only.
        let status = call(&modules, Method::GET, "/sessions", TOKEN_A, None).await;
        assert_eq!(status, 401, "{version}: Token A on a module");

        let token_c = issued(&router, Method::POST, TOKEN_A, &body).await;
        // A fresh random token, within the specification's 64 characters; not
        // the one in the server's own credentials.
        assert_eq!(token_c.len(), 64, "{version}");
        assert_ne!(token_c, TOKEN_C, "{version}");
        let status = call(&modules, Method::GET, "/sessions", &token_c, None).await;
        assert_eq!(status, 200, "{version}: Token C");

        // Token C posting again must use PUT.
        let status = call(&router, Method::POST, "/credentials", &token_c, Some(&body)).await;
        assert_eq!(status, 405, "{version}");

        // The raw token works on the credentials router too (2.1.1, 2.2 peers).
        let status = call(&router, Method::GET, "/credentials", &token_c, None).await;
        assert_eq!(status, 200, "{version}");

        // After DELETE the spent Token A does not register again.
        let status = call(&router, Method::DELETE, "/credentials", &token_c, None).await;
        assert_eq!(status, 200, "{version}");
        let status = call(&router, Method::POST, "/credentials", TOKEN_A, Some(&body)).await;
        assert_eq!(status, 401, "{version}: spent Token A");
    }
}

/// A Token C that was revoked, by `DELETE` or by `PUT`, never works again.
#[tokio::test]
async fn a_revoked_token_c_stays_revoked() {
    for (version, router, issue, module_auth) in peers() {
        let modules = sessions_router(Arc::default(), module_auth);
        let body = party(version, "peer-token-b");

        issue(TOKEN_A);
        let first = issued(&router, Method::POST, TOKEN_A, &body).await;
        let status = call(&router, Method::DELETE, "/credentials", &first, None).await;
        assert_eq!(status, 200, "{version}");

        // The next partner registers with the same store.
        issue("token-a-next");
        let second = issued(&router, Method::POST, "token-a-next", &body).await;
        assert_ne!(first, second, "{version}");
        let status = call(&modules, Method::GET, "/sessions", &first, None).await;
        assert_eq!(status, 401, "{version}: the previous partner");
        let status = call(&router, Method::PUT, "/credentials", &first, Some(&body)).await;
        assert_eq!(
            status, 405,
            "{version}: the previous partner cannot overwrite"
        );

        // PUT rotates: the token presented stops working.
        let third = issued(&router, Method::PUT, &second, &body).await;
        assert_ne!(second, third, "{version}");
        let status = call(&modules, Method::GET, "/sessions", &second, None).await;
        assert_eq!(status, 401, "{version}: rotated away");
        let status = call(&modules, Method::GET, "/sessions", &third, None).await;
        assert_eq!(status, 200, "{version}");
    }
}

#[tokio::test]
async fn the_versions_router_takes_token_a_through_handshake_tokens() {
    let own = serde_json::from_value(party("2.2.1", TOKEN_C)).expect("credentials");
    let store = Arc::new(CredentialsConfig::new(own));
    store.issue_token_a(TOKEN_A);

    let versions = versions_router(
        VersionsConfig::default(),
        Auth::verifier(HandshakeTokens(store.clone())),
    );
    let status = call(&versions, Method::GET, "/versions", TOKEN_A, None).await;
    assert_eq!(status, 200);
    let status = call(&versions, Method::GET, "/versions", "anything", None).await;
    assert_eq!(status, 401);

    assert!(store.revoke_token_a(TOKEN_A));
    let status = call(&versions, Method::GET, "/versions", TOKEN_A, None).await;
    assert_eq!(status, 401);
}

/// Counts the requests the server would have made to the URL a peer sent.
struct CountingFetcher(Arc<AtomicUsize>);

impl VersionFetcher for CountingFetcher {
    fn fetch_versions<'a>(&'a self, _: &'a str, _: &'a str) -> FetchFuture<'a, Vec<Version>> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { Err(FetchError::NoMutualVersion) })
    }

    fn fetch_version_details<'a>(
        &'a self,
        _: &'a str,
        _: &'a str,
    ) -> FetchFuture<'a, VersionDetails> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { Err(FetchError::NoMutualVersion) })
    }
}

#[tokio::test]
async fn a_stranger_cannot_make_the_server_request_a_url() {
    let calls = Arc::new(AtomicUsize::new(0));
    let own = serde_json::from_value(party("2.2.1", TOKEN_C)).expect("credentials");
    let store = Arc::new(CredentialsConfig::new_with_fetcher(
        own,
        vec![VersionNumber::V2_2_1],
        Arc::new(CountingFetcher(calls.clone())),
    ));
    store.issue_token_a(TOKEN_A);
    let router = credentials_router(store);
    let body = party("2.2.1", "token-b");

    call(
        &router,
        Method::POST,
        "/credentials",
        "anything",
        Some(&body),
    )
    .await;
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    call(&router, Method::POST, "/credentials", TOKEN_A, Some(&body)).await;
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

/// The wiring the README shows: versions, credentials and two module routers in
/// one application, each with its own rule.
#[tokio::test]
async fn one_application_serves_the_whole_handshake() {
    let own = serde_json::from_value(party("2.2.1", TOKEN_C)).expect("credentials");
    let store = Arc::new(CredentialsConfig::new(own));
    store.issue_token_a(TOKEN_A);
    let app = versions_router(
        VersionsConfig::default(),
        Auth::verifier(HandshakeTokens(store.clone())),
    )
    .merge(credentials_router(store.clone()))
    .merge(sessions_router(
        Arc::default(),
        Auth::verifier(store.clone()),
    ))
    .merge(tariffs_router(Arc::default(), Auth::verifier(store)));

    for (path, expected) in [("/versions", 200), ("/sessions", 401), ("/tariffs", 401)] {
        let status = call(&app, Method::GET, path, TOKEN_A, None).await;
        assert_eq!(status, expected, "{path} with Token A");
    }
    let body = party("2.2.1", "peer-token-b");
    let token_c = issued(&app, Method::POST, TOKEN_A, &body).await;
    for path in ["/versions", "/sessions", "/tariffs"] {
        let status = call(&app, Method::GET, path, &token_c, None).await;
        assert_eq!(status, 200, "{path} with Token C");
    }
    let status = call(&app, Method::GET, "/tariffs", "anything", None).await;
    assert_eq!(status, 401);
}
