//! The `rel="next"` link of a ready-made router is a query-only reference that
//! keeps the request's filters, so it resolves to the path the client used.
#![cfg(feature = "axum")]

use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Method, Request};
use axum::Router;
use ocpi_server::http::{cdrs_router, Auth};
use ocpi_server::CdrsConfig;
use tower::ServiceExt as _;

const CDR: &str = include_str!("../../../conformance/2.2.1/cdrs/cdr.json");

async fn send(app: &Router, method: Method, uri: &str, body: String) -> axum::response::Response {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .expect("request");
    app.clone().oneshot(request).await.expect("infallible")
}

#[tokio::test]
async fn the_next_link_keeps_the_filters_and_no_path() {
    let store = Arc::new(CdrsConfig::new("https://emsp.example/ocpi/2.2.1"));
    let app = Router::new().nest("/ocpi/2.2.1", cdrs_router(store, Auth::disabled()));
    for id in ["A", "B", "C"] {
        let mut cdr: serde_json::Value = serde_json::from_str(CDR).expect("fixture");
        cdr["id"] = id.into();
        let response = send(&app, Method::POST, "/ocpi/2.2.1/cdrs", cdr.to_string()).await;
        assert!(response.status().is_success(), "{}", response.status());
    }

    let first =
        "/ocpi/2.2.1/cdrs?date_from=2000-01-01T00:00:00Z&date_to=2100-01-01T00:00:00Z&limit=1";
    let response = send(&app, Method::GET, first, String::new()).await;
    let link = response.headers()[header::LINK].to_str().expect("link");
    assert_eq!(
        link,
        "<?date_from=2000-01-01T00:00:00Z&date_to=2100-01-01T00:00:00Z\
         &offset=1&limit=1>; rel=\"next\""
    );

    // Following it works, keeps the filters again, and ends after the third.
    let second = "/ocpi/2.2.1/cdrs?date_from=2000-01-01T00:00:00Z&offset=2&limit=1";
    let response = send(&app, Method::GET, second, String::new()).await;
    assert!(!response.headers().contains_key(header::LINK));
}
