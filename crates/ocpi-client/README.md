# mobilityhub-ocpi-client

Async OCPI HTTP client for the sender role: version negotiation, the credentials handshake and
typed module requests. Every response's OCPI `status_code` is checked.

```toml
[dependencies]
mobilityhub-ocpi-client = "0.1"
```

Before 1.0: the API can still change between minor releases.

The package is `mobilityhub-ocpi-client`; the code imports it as `ocpi_client`.

Part of [ocpi-rs](https://github.com/mobilityhub-vn/ocpi-rs). MIT licensed.
