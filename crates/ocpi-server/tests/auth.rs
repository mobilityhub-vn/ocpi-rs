//! Every module router refuses a request that does not carry a token its
//! verifier accepts. A new module router belongs in [`routers`].
#![cfg(feature = "axum")]

use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use ocpi_server::http::*;
use ocpi_server::{CredentialsConfig, VersionsConfig};
use ocpi_types::transport::CredentialToken;
use ocpi_types::v2_2_1::Credentials;
use tower::ServiceExt as _;

/// All the module routers, built with `auth`. The three Credentials routers
/// authenticate inside their handlers and are tested with them.
fn routers(auth: &Auth) -> Vec<(&'static str, Router)> {
    macro_rules! with_default {
        ($($router:ident),+ $(,)?) => {
            vec![$((stringify!($router), $router(Arc::default(), auth.clone()))),+]
        };
    }
    let mut all = with_default![
        sessions_router,
        sessions_2_1_1_router,
        sessions_2_3_0_router,
        cdrs_router,
        cdrs_2_1_1_router,
        cdrs_2_2_router,
        cdrs_2_3_0_router,
        payments_2_3_0_router,
        tariffs_router,
        tariffs_2_1_1_router,
        tariffs_2_3_0_router,
        tokens_router,
        tokens_2_1_1_router,
        tokens_2_3_0_router,
        commands_router,
        commands_2_1_1_router,
        commands_2_2_router,
        commands_2_3_0_router,
        charging_profiles_router,
        charging_profiles_sender_router,
        hub_client_info_router,
        locations_router,
        locations_2_1_1_router,
        locations_2_1_1_sender_router,
        locations_2_2_router,
        locations_2_2_sender_router,
        locations_2_3_0_router,
        locations_2_3_0_sender_router,
    ];
    all.push((
        "versions_router",
        versions_router(VersionsConfig::default(), auth.clone()),
    ));
    all
}

async fn status(router: &Router, method: Method, path: &str, authorization: Option<&str>) -> u16 {
    let mut request = Request::builder().method(method).uri(path);
    if let Some(value) = authorization {
        request = request.header(header::AUTHORIZATION, value);
    }
    router
        .clone()
        .oneshot(request.body(Body::empty()).expect("valid request"))
        .await
        .expect("routers are infallible")
        .status()
        .as_u16()
}

const REFUSED: u16 = 401;

fn good() -> Auth {
    Auth::verifier(StaticTokens::new(["good-token"]))
}

#[tokio::test]
async fn every_router_refuses_a_missing_or_wrong_token() {
    let wrong_encoded = CredentialToken::new("wrong").to_header_value();
    let refused = [
        None,
        Some(""),
        Some("Token "),
        Some("Token wrong"),
        Some(wrong_encoded.as_str()),
        // Right token, wrong scheme.
        Some("Bearer good-token"),
        Some("good-token"),
    ];
    for (name, router) in routers(&good()) {
        for authorization in refused {
            for method in [
                Method::GET,
                Method::PUT,
                Method::POST,
                Method::PATCH,
                Method::DELETE,
            ] {
                assert_eq!(
                    status(&router, method.clone(), "/probe", authorization).await,
                    REFUSED,
                    "{name} {method} with {authorization:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn every_router_admits_the_token_as_sent_and_base64_encoded() {
    let encoded = CredentialToken::new("good-token").to_header_value();
    for (name, router) in routers(&good()) {
        for authorization in ["Token good-token", encoded.as_str()] {
            // `/probe` is no router's path: past the token check it is a plain 404.
            assert_eq!(
                status(&router, Method::GET, "/probe", Some(authorization)).await,
                StatusCode::NOT_FOUND.as_u16(),
                "{name} with {authorization}"
            );
        }
    }
}

#[tokio::test]
async fn a_write_without_a_token_never_reaches_the_handler() {
    // An empty body would be rejected by the handler's JSON extractor with
    // another status, so 401 shows the request stopped at the token check.
    let cases = [
        (cdrs_router(Arc::default(), good()), Method::POST, "/cdrs"),
        (
            tariffs_router(Arc::default(), good()),
            Method::PUT,
            "/tariffs/NL/ABC/1",
        ),
        (
            commands_router(Arc::default(), good()),
            Method::POST,
            "/commands/START_SESSION",
        ),
        // A command the spec does not list reaches a handler in 2.3.0, so it
        // has to be refused at the token check too.
        (
            commands_2_3_0_router(Arc::default(), good()),
            Method::POST,
            "/commands/ACME_PREHEAT",
        ),
    ];
    for (router, method, path) in cases {
        assert_eq!(status(&router, method, path, None).await, REFUSED, "{path}");
    }
}

#[tokio::test]
async fn the_credentials_store_admits_the_parties_it_registered() {
    let own: Credentials = serde_json::from_str(
        r#"{"token":"own","url":"https://example.com/ocpi/versions","roles":[]}"#,
    )
    .expect("credentials");
    let store = Arc::new(CredentialsConfig::new(own.clone()));
    let router = sessions_router(Arc::default(), Auth::verifier(store.clone()));

    let unknown = status(&router, Method::GET, "/sessions", Some("Token peer-token")).await;
    assert_eq!(unknown, REFUSED);

    // Registered after the router was built: the store is shared, not copied.
    store
        .register("peer-token", own)
        .expect("first registration");
    let known = status(&router, Method::GET, "/sessions", Some("Token peer-token")).await;
    assert_ne!(known, REFUSED);
}

#[tokio::test]
async fn disabled_auth_admits_a_request_without_a_header() {
    let router = sessions_router(Arc::default(), Auth::disabled());
    assert_ne!(
        status(&router, Method::GET, "/sessions", None).await,
        REFUSED
    );
}

#[test]
fn static_tokens_drops_empty_entries_and_never_prints_a_token() {
    assert!(!StaticTokens::new([""]).verify(""));
    assert!(!StaticTokens::default().verify("anything"));

    let tokens = StaticTokens::new(["very-secret", ""]);
    assert!(tokens.verify("very-secret"));
    assert!(!tokens.verify("very-secre"));
    let printed = format!("{tokens:?} {:?}", Auth::verifier(tokens.clone()));
    assert!(!printed.contains("very-secret"), "{printed}");
}
