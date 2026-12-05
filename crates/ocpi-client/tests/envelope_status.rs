//! The client reports a rejection that arrives inside the envelope (#254), follows
//! only the `rel="next"` pagination link (#255), and gives up on a partner that
//! stops answering.

use std::time::Duration;

use axum::http::header;
use axum::response::IntoResponse;
use axum::routing::any;
use axum::Router;
use ocpi_client::{ClientError, OcpiClient};
use ocpi_types::transport::PaginatedParams;
use ocpi_types::OcpiStatusCode;

/// A server that answers every path with the same headers and body.
async fn answering(headers: Vec<(header::HeaderName, &'static str)>, body: &'static str) -> String {
    let router = Router::new().fallback(any(move || {
        let headers = headers.clone();
        async move {
            let mut response = body.into_response();
            for (name, value) in headers {
                response
                    .headers_mut()
                    .insert(name, value.parse().expect("header value"));
            }
            response
        }
    }));
    serve(router).await
}

async fn serve(router: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    tokio::spawn(async move {
        axum::serve(listener, router.into_make_service())
            .await
            .expect("serve");
    });
    base
}

fn client(base: &str) -> OcpiClient {
    OcpiClient::new(base.parse().expect("url"), "token")
}

const REJECTED: &str =
    r#"{"status_code":2001,"status_message":"Missing id","timestamp":"2026-01-01T00:00:00Z"}"#;
/// A rejection that also carries `data`, as a non-conforming peer might.
const REJECTED_WITH_DATA: &str =
    r#"{"data":[],"status_code":3000,"timestamp":"2026-01-01T00:00:00Z"}"#;

fn assert_rejected<T: std::fmt::Debug>(result: Result<T, ClientError>, expected: OcpiStatusCode) {
    match result {
        Err(ClientError::Status { code, .. }) => assert_eq!(code, expected),
        other => panic!("expected a status error, got {other:?}"),
    }
}

#[tokio::test]
async fn a_rejection_with_http_200_is_an_error_not_empty_data() {
    let base = answering(vec![], REJECTED).await;
    let error = client(&base)
        .version_details(&format!("{base}/2.2.1"))
        .await
        .unwrap_err();
    assert_eq!(error.to_string(), "OCPI status 2001: Missing id");
    assert_rejected::<()>(Err(error), OcpiStatusCode::InvalidParameters);
}

#[tokio::test]
async fn a_rejection_is_an_error_even_when_it_carries_data() {
    let base = answering(vec![], REJECTED_WITH_DATA).await;
    let result = client(&base)
        .get_sessions(&format!("{base}/sessions"), &PaginatedParams::default())
        .await;
    assert_rejected(result, OcpiStatusCode::ServerError);
}

#[tokio::test]
async fn a_rejected_write_is_an_error() {
    let base = answering(vec![], REJECTED).await;
    let result = client(&base)
        .delete_credentials(&format!("{base}/credentials"))
        .await;
    assert_rejected(result, OcpiStatusCode::InvalidParameters);
}

#[tokio::test]
async fn a_write_accepts_a_success_envelope_or_an_empty_body() {
    for body in [
        "",
        r#"{"status_code":1000,"timestamp":"2026-01-01T00:00:00Z"}"#,
        // Any 1xxx code is a success.
        r#"{"status_code":1900,"timestamp":"2026-01-01T00:00:00Z"}"#,
    ] {
        let base = answering(vec![], body).await;
        client(&base)
            .delete_credentials(&format!("{base}/credentials"))
            .await
            .unwrap_or_else(|e| panic!("{body}: {e}"));
    }
}

#[tokio::test]
async fn a_write_answered_by_something_else_is_an_error() {
    let base = answering(vec![], "<html>maintenance</html>").await;
    let result = client(&base)
        .delete_credentials(&format!("{base}/credentials"))
        .await;
    assert!(matches!(result, Err(ClientError::Decode(_))), "{result:?}");
}

#[tokio::test]
async fn pagination_follows_only_the_next_link() {
    const PAGE: &str = r#"{"data":[],"status_code":1000,"timestamp":"2026-01-01T00:00:00Z"}"#;
    for (link, expected) in [
        (
            r#"<https://x.test/p>; rel="prev", <https://x.test/n>; rel="next""#,
            Some("https://x.test/n"),
        ),
        (r#"<https://x.test/p>; rel="prev""#, None),
    ] {
        // No `X-Total-Count`: the next link is still reported.
        let base = answering(vec![(header::LINK, link)], PAGE).await;
        let (_, meta) = client(&base)
            .get_sessions(&format!("{base}/sessions"), &PaginatedParams::default())
            .await
            .expect("page");
        assert_eq!(meta.next_url.as_deref(), expected, "{link}");
    }
}

#[tokio::test]
async fn a_partner_that_stops_answering_times_out() {
    let router = Router::new().fallback(any(|| async {
        tokio::time::sleep(Duration::from_secs(60)).await;
    }));
    let base = serve(router).await;
    let http = reqwest::Client::builder()
        .timeout(Duration::from_millis(200))
        .build()
        .expect("client");
    let error = client(&base)
        .with_http_client(http)
        .versions()
        .await
        .unwrap_err();
    assert!(
        matches!(&error, ClientError::Http(e) if e.is_timeout()),
        "{error:?}"
    );
}

#[tokio::test]
async fn a_version_the_crate_does_not_know_does_not_hide_the_others() {
    const LIST: &str = r#"{"data":[
        {"version":"2.1","url":"https://p.test/2.1"},
        {"version":"2.2.1","url":"https://p.test/2.2.1"},
        {"version":"9.9.9","url":"https://p.test/9"}],
        "status_code":1000,"timestamp":"2026-01-01T00:00:00Z"}"#;
    let base = answering(vec![], LIST).await;
    let versions = client(&base).versions().await.expect("versions");
    let numbers: Vec<&str> = versions.iter().map(|v| v.version.as_str()).collect();
    assert_eq!(numbers, ["2.2.1"]);

    // A malformed entry is not the same thing, and still fails.
    const BROKEN: &str = r#"{"data":[{"version":"2.2.1"}],
        "status_code":1000,"timestamp":"2026-01-01T00:00:00Z"}"#;
    let base = answering(vec![], BROKEN).await;
    let result = client(&base).versions().await;
    assert!(matches!(result, Err(ClientError::Decode(_))), "{result:?}");
}

#[tokio::test]
async fn a_relative_next_link_is_resolved_against_the_page() {
    const PAGE: &str = r#"{"data":[],"status_code":1000,"timestamp":"2026-01-01T00:00:00Z"}"#;
    for (link, path) in [
        (r#"<?offset=50&limit=50>; rel="next""#, "/ocpi/sessions"),
        (r#"</other?offset=50>; rel="next""#, "/other"),
    ] {
        let base = answering(vec![(header::LINK, link)], PAGE).await;
        let (_, meta) = client(&base)
            .get_sessions(
                &format!("{base}/ocpi/sessions?date_from=2026-01-01T00:00:00Z"),
                &PaginatedParams::default(),
            )
            .await
            .expect("page");
        let next = meta.next_url.expect("next");
        assert!(
            next.starts_with(&format!("{base}{path}?offset=50")),
            "{next}"
        );
    }
}

fn a_cdr() -> ocpi_types::v2_2_1::Cdr {
    ocpi_types::serde_json::from_str(include_str!("../../../conformance/2.2.1/cdrs/cdr.json"))
        .expect("fixture CDR")
}

#[tokio::test]
async fn a_stored_cdr_is_reported_even_if_the_body_is_not_an_envelope() {
    // Sending it again would bill the session twice.
    let base = answering(
        vec![(header::LOCATION, "https://emsp.test/cdrs/1")],
        "Created",
    )
    .await;
    let location = client(&base)
        .post_cdr(&format!("{base}/cdrs"), &a_cdr())
        .await
        .expect("stored");
    assert_eq!(location, "https://emsp.test/cdrs/1");
}

#[tokio::test]
async fn a_refused_cdr_is_an_error_even_with_a_location() {
    let base = answering(
        vec![(header::LOCATION, "https://emsp.test/cdrs/1")],
        REJECTED,
    )
    .await;
    let result = client(&base)
        .post_cdr(&format!("{base}/cdrs"), &a_cdr())
        .await;
    assert_rejected(result, OcpiStatusCode::InvalidParameters);
}

#[test]
fn debug_output_does_not_print_the_client_token() {
    let client = OcpiClient::new("https://p.test/".parse().expect("url"), "s3cr3t-token");
    let printed = format!("{client:?}");
    assert!(!printed.contains("s3cr3t-token"), "{printed}");
}
