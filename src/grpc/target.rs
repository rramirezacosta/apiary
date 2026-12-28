//! gRPC server targets: `host:port`, `grpc://`, `grpcs://`, `http://` and `https://` forms.

use std::time::Duration;

use tonic::transport::{Channel, ClientTlsConfig, Endpoint};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrpcScheme {
    /// HTTP/2 without TLS (`grpc://`, `http://` or a bare authority).
    Http,
    /// HTTP/2 over TLS (`grpcs://`, `https://`).
    Https,
}

impl GrpcScheme {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Https => "https",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrpcTarget {
    pub scheme: GrpcScheme,
    /// `host` or `host:port`.
    pub authority: String,
}

impl GrpcTarget {
    pub fn uri(&self) -> String {
        format!("{}://{}", self.scheme.as_str(), self.authority)
    }

    pub fn is_tls(&self) -> bool {
        self.scheme == GrpcScheme::Https
    }
}

/// Parses user input into a target. A bare authority is treated as plaintext HTTP/2.
pub fn parse_target(input: &str) -> Result<GrpcTarget, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err("Enter a gRPC server address, e.g. localhost:50051".to_string());
    }
    let (scheme, rest) = if let Some(rest) = input.strip_prefix("grpcs://") {
        (GrpcScheme::Https, rest)
    } else if let Some(rest) = input.strip_prefix("grpc://") {
        (GrpcScheme::Http, rest)
    } else if let Some(rest) = input.strip_prefix("https://") {
        (GrpcScheme::Https, rest)
    } else if let Some(rest) = input.strip_prefix("http://") {
        (GrpcScheme::Http, rest)
    } else {
        (GrpcScheme::Http, input)
    };
    let authority = rest.trim_end_matches('/');
    if authority.is_empty() || authority.contains('/') || authority.contains(char::is_whitespace) {
        return Err(format!("Invalid gRPC target `{input}`"));
    }
    Ok(GrpcTarget {
        scheme,
        authority: authority.to_string(),
    })
}

/// Opens a channel to the target, negotiating HTTP/2 (with TLS when the scheme requires it).
pub async fn connect(target: &GrpcTarget) -> Result<Channel, String> {
    let mut endpoint = Endpoint::from_shared(target.uri())
        .map_err(|error| format!("Invalid gRPC target `{}`: {error}", target.uri()))?
        .connect_timeout(Duration::from_secs(10));
    if target.is_tls() {
        crate::graphql::subscription::ensure_tls_provider();
        endpoint = endpoint
            .tls_config(ClientTlsConfig::new().with_native_roots())
            .map_err(|error| format!("Could not configure TLS: {error}"))?;
    }
    endpoint
        .connect()
        .await
        .map_err(|error| format!("Could not connect to {}: {error}", target.authority))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_schemes_and_bare_authorities() {
        let target = parse_target("localhost:50051").unwrap();
        assert_eq!(target.scheme, GrpcScheme::Http);
        assert_eq!(target.authority, "localhost:50051");
        assert_eq!(target.uri(), "http://localhost:50051");

        let target = parse_target("grpcs://api.example.com:443/").unwrap();
        assert!(target.is_tls());
        assert_eq!(target.authority, "api.example.com:443");

        assert_eq!(
            parse_target("https://api.example.com").unwrap().scheme,
            GrpcScheme::Https
        );
        assert_eq!(
            parse_target("http://127.0.0.1:8080").unwrap().scheme,
            GrpcScheme::Http
        );
    }

    #[test]
    fn rejects_empty_and_malformed_targets() {
        assert!(parse_target("   ").is_err());
        assert!(parse_target("http://").is_err());
        assert!(parse_target("grpc://host with space").is_err());
        assert!(parse_target("grpc://host/path").is_err());
    }
}
