//! Errors produced by the OCPI client.

/// Something went wrong while talking to a remote OCPI party.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ClientError {
    /// The underlying HTTP request failed, including an HTTP 4xx or 5xx status.
    #[error(transparent)]
    Http(#[from] reqwest::Error),

    /// A URL could not be constructed.
    #[error("invalid URL: {0}")]
    Url(#[from] url::ParseError),

    /// An id cannot be sent as a URL path segment. URL normalisation removes an
    /// empty, `.` or `..` segment, so the request would reach another resource.
    #[error("{0:?} cannot be sent as a URL path segment")]
    PathSegment(String),

    /// The remote answered with an HTTP success status and an OCPI status code
    /// outside the `1xxx` (success) range.
    #[error("OCPI status {code}: {message}", code = .code.code(), message = .message.as_deref().unwrap_or(.code.message()))]
    Status {
        /// The `status_code` of the envelope.
        code: ocpi_types::OcpiStatusCode,
        /// The `status_message` of the envelope, if the remote sent one.
        message: Option<String>,
    },

    /// The response body was not a readable OCPI envelope.
    #[error("invalid OCPI response: {0}")]
    Decode(#[from] ocpi_types::serde_json::Error),

    /// The response envelope reported success but carried no `data`.
    #[error("response envelope contained no data")]
    EmptyData,

    /// An OCPI protocol error raised by `ocpi-types`. A rejection sent by the
    /// remote is [`ClientError::Status`].
    #[error(transparent)]
    Ocpi(#[from] ocpi_types::OcpiError),

    /// The requested operation is not yet implemented.
    #[error("not yet implemented: {0}")]
    NotImplemented(&'static str),

    /// No OCPI version is supported by both parties; negotiation failed.
    ///
    /// Corresponds to OCPI status code `3002` (`UnsupportedVersion`).
    #[error("no mutual OCPI version: remote and local version sets do not overlap")]
    NoMutualVersion,

    /// The requested resource was not found on the remote party.
    ///
    /// Returned for HTTP 404. A rejection that arrives as an OCPI status code,
    /// `2003` (`UnknownLocation`) among them, is [`ClientError::Status`].
    #[error("resource not found on remote")]
    NotFound,
}

#[cfg(test)]
mod tests {
    use super::ClientError;

    #[test]
    fn no_mutual_version_displays_correctly() {
        let err = ClientError::NoMutualVersion;
        assert!(err.to_string().contains("no mutual OCPI version"));
    }

    #[test]
    fn not_found_displays_correctly() {
        let err = ClientError::NotFound;
        assert!(err.to_string().contains("not found"));
    }
}
