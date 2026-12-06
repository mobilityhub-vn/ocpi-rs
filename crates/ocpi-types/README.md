# mobilityhub-ocpi-types

Typed OCPI protocol models: response envelope, status codes, common data types, version
negotiation, and one module per OCPI version (2.1.1, 2.2, 2.2.1, 2.3.0). Money is
`rust_decimal::Decimal`.

```toml
[dependencies]
mobilityhub-ocpi-types = "0.1"
```

Before 1.0: the API can still change between minor releases.

The package is `mobilityhub-ocpi-types`; the code imports it as `ocpi_types`.

Part of [ocpi-rs](https://github.com/mobilityhub-vn/ocpi-rs). MIT licensed.
