//! M8 OCPI **2.3.0** Commands transport (#276): the client's `…_2_3_0` command
//! methods against `commands_2_3_0_router`, end-to-end over a loopback socket.
//!
//! Two things change in 2.3.0 (`specs/ocpi/2.3.0/mod_commands.asciidoc`):
//! `CommandType` is an OpenEnum, so a partner may send a command the spec does
//! not list, and the Token in `StartSession` / `ReserveNow` has an open type.
//! A receiver that does not support a command answers `NOT_SUPPORTED`; it does
//! not fail the request.

use std::sync::Arc;

use ocpi_client::OcpiClient;
use ocpi_server::{
    http::{commands_2_3_0_router, commands_router, Auth},
    Commands230Config, CommandsConfig,
};
use ocpi_types::serde_json::{self, json, Value};
use ocpi_types::v2_3_0::{
    CommandResponseType, CommandResult, CommandResultType, CommandType, ReserveNow, StartSession,
};
use ocpi_types::OpenEnum;

const TOKEN: &str = "TOKEN_C_commands_2_3_0";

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

fn client(base: &str) -> OcpiClient {
    OcpiClient::new(url::Url::parse(&format!("{base}/")).unwrap(), TOKEN)
}

/// An app-user Token of a type the spec does not list.
fn wearable_token() -> Value {
    json!({
        "country_code": "DE",
        "party_id": "TNM",
        "uid": "APP-USER-0042",
        "type": "ACME_WEARABLE",
        "contract_id": "DE8ACC12E46L89",
        "issuer": "TheNewMotion",
        "valid": true,
        "whitelist": "NEVER",
        "last_updated": "2018-12-10T17:16:15Z"
    })
}

fn start_session(base: &str) -> StartSession {
    serde_json::from_value(json!({
        "response_url": format!("{base}/emsp/commands/START_SESSION/1"),
        "token": wearable_token(),
        "location_id": "LOC1",
        "evse_uid": "3256",
        "connector_id": "1"
    }))
    .expect("valid 2.3.0 StartSession")
}

#[tokio::test]
async fn commands_with_a_token_of_an_unlisted_type_reach_the_2_3_0_receiver() {
    let base = serve(commands_2_3_0_router(
        Arc::new(Commands230Config::new()),
        Auth::disabled(),
    ))
    .await;
    let client = client(&base);
    let commands_url = format!("{base}/commands");

    // The receiver read the command (a body it could not read would be a 400),
    // and the placeholder answers NOT_SUPPORTED.
    let ack = client
        .start_session_2_3_0(&commands_url, start_session(&base))
        .await
        .expect("START_SESSION acknowledged");
    assert_eq!(ack.result, CommandResponseType::NotSupported);

    let reserve: ReserveNow = serde_json::from_value(json!({
        "response_url": format!("{base}/emsp/commands/RESERVE_NOW/2"),
        "token": wearable_token(),
        "expiry_date": "2026-12-20T18:00:00Z",
        "reservation_id": "RES-1",
        "location_id": "LOC1"
    }))
    .expect("valid 2.3.0 ReserveNow");
    let ack = client
        .reserve_now_2_3_0(&commands_url, reserve)
        .await
        .expect("RESERVE_NOW acknowledged");
    assert_eq!(ack.result, CommandResponseType::NotSupported);

    // A listed command through the open method lands on the same route.
    let ack = client
        .post_command_2_3_0(
            &commands_url,
            &OpenEnum::Known(CommandType::StartSession),
            &start_session(&base),
        )
        .await
        .expect("START_SESSION acknowledged");
    assert_eq!(ack.result, CommandResponseType::NotSupported);
}

#[tokio::test]
async fn an_unlisted_command_is_answered_not_supported_and_its_result_accepted() {
    let base = serve(commands_2_3_0_router(
        Arc::new(Commands230Config::new()),
        Auth::disabled(),
    ))
    .await;
    let client = client(&base);
    let preheat = OpenEnum::Other("ACME_PREHEAT".to_owned());

    let ack = client
        .post_command_2_3_0(
            &format!("{base}/commands"),
            &preheat,
            &json!({ "response_url": format!("{base}/emsp/commands/ACME_PREHEAT/3"), "minutes": 20 }),
        )
        .await
        .expect("an unlisted command is not an error");
    assert_eq!(ack.result, CommandResponseType::NotSupported);

    // The async result for it is accepted too (CommandResult is unchanged in
    // 2.3.0, so the 2.2.1 method sends it).
    client
        .post_command_result(
            &format!("{base}/commands/ACME_PREHEAT/result"),
            CommandResult {
                result: CommandResultType::Accepted,
                message: vec![],
            },
        )
        .await
        .expect("result accepted");
}

#[tokio::test]
async fn the_2_2_1_receiver_cannot_read_either() {
    // The 2.2.1 router has one route per listed command and the closed
    // TokenType: it refuses both, which is why 2.3.0 has its own router.
    let base = serve(commands_router(
        Arc::new(CommandsConfig::new()),
        Auth::disabled(),
    ))
    .await;
    let client = client(&base);
    let commands_url = format!("{base}/commands");

    assert!(client
        .start_session_2_3_0(&commands_url, start_session(&base))
        .await
        .is_err());
    assert!(client
        .post_command_2_3_0(
            &commands_url,
            &OpenEnum::Other("ACME_PREHEAT".to_owned()),
            &json!({}),
        )
        .await
        .is_err());
}
