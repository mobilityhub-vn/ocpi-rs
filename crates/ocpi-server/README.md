# mobilityhub-ocpi-server

Receiver-side OCPI handler traits and, with the `axum` feature, ready-made routers that require a
token. The built-in stores behind the routers are in memory: see the limitations in the main README.

```toml
[dependencies]
mobilityhub-ocpi-server = { version = "0.1", features = ["axum"] }
```

Before 1.0: the API can still change between minor releases.

The package is `mobilityhub-ocpi-server`; the code imports it as `ocpi_server`.

Part of [ocpi-rs](https://github.com/mobilityhub-vn/ocpi-rs). MIT licensed.
