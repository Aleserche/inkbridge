//! Strict command-line configuration for the plaintext diagnostic server.

use std::net::SocketAddr;
use std::time::Duration;

use axum::http::{HeaderValue, uri::Authority};

const DEFAULT_PAIRING_TTL_SECS: u64 = 120;
const MIN_PAIRING_TTL_SECS: u64 = 15;
const MAX_PAIRING_TTL_SECS: u64 = 600;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpOrigin(String);

impl HttpOrigin {
    pub fn parse(value: &str) -> Result<Self, ConfigError> {
        let authority = value
            .strip_prefix("http://")
            .filter(|authority| {
                !authority.is_empty()
                    && !authority
                        .chars()
                        .any(|character| matches!(character, '/' | '?' | '#' | '@'))
            })
            .ok_or_else(|| ConfigError::InvalidOrigin(value.to_owned()))?;
        let parsed_authority: Authority = authority
            .parse()
            .map_err(|_| ConfigError::InvalidOrigin(value.to_owned()))?;
        if parsed_authority.host().is_empty() {
            return Err(ConfigError::InvalidOrigin(value.to_owned()));
        }
        value
            .parse::<HeaderValue>()
            .map_err(|_| ConfigError::InvalidOrigin(value.to_owned()))?;
        Ok(Self(value.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn matches(&self, origin: &HeaderValue) -> bool {
        origin.as_bytes() == self.0.as_bytes()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerConfig {
    pub bind: SocketAddr,
    pub origin: HttpOrigin,
    pub pairing_lifetime: Duration,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ConfigError {
    MissingValue(&'static str),
    MissingRequired(&'static str),
    InvalidValue(&'static str, String),
    InvalidOrigin(String),
    UnknownArgument(String),
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingValue(option) => write!(formatter, "{option} requires a value"),
            Self::MissingRequired(option) => {
                write!(formatter, "required option {option} is missing")
            }
            Self::InvalidValue(option, value) => {
                write!(formatter, "invalid value for {option}: {value}")
            }
            Self::InvalidOrigin(value) => write!(
                formatter,
                "origin must be an HTTP origin without a path: {value}"
            ),
            Self::UnknownArgument(argument) => write!(formatter, "unknown argument: {argument}"),
        }
    }
}

impl std::error::Error for ConfigError {}

impl ServerConfig {
    /// Parse command-line arguments including argv[0].
    pub fn parse_from<I, S>(arguments: I) -> Result<Option<Self>, ConfigError>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut arguments = arguments.into_iter().map(Into::into);
        let _program = arguments.next();
        let mut bind = None;
        let mut origin = None;
        let mut pairing_lifetime = Duration::from_secs(DEFAULT_PAIRING_TTL_SECS);

        while let Some(argument) = arguments.next() {
            if argument == "--help" || argument == "-h" {
                return Ok(None);
            }
            let value = arguments
                .next()
                .ok_or_else(|| ConfigError::MissingValue(option_name(&argument)))?;
            match argument.as_str() {
                "--bind" => {
                    bind = Some(
                        value
                            .parse()
                            .map_err(|_| ConfigError::InvalidValue("--bind", value.clone()))?,
                    )
                }
                "--origin" => origin = Some(HttpOrigin::parse(&value)?),
                "--pairing-ttl-seconds" => {
                    let seconds = value.parse::<u64>().map_err(|_| {
                        ConfigError::InvalidValue("--pairing-ttl-seconds", value.clone())
                    })?;
                    if !(MIN_PAIRING_TTL_SECS..=MAX_PAIRING_TTL_SECS).contains(&seconds) {
                        return Err(ConfigError::InvalidValue("--pairing-ttl-seconds", value));
                    }
                    pairing_lifetime = Duration::from_secs(seconds);
                }
                _ => return Err(ConfigError::UnknownArgument(argument)),
            }
        }

        let bind = bind.ok_or(ConfigError::MissingRequired("--bind"))?;
        let origin = origin.ok_or(ConfigError::MissingRequired("--origin"))?;

        Ok(Some(Self {
            bind,
            origin,
            pairing_lifetime,
        }))
    }
}

fn option_name(argument: &str) -> &'static str {
    match argument {
        "--bind" => "--bind",
        "--origin" => "--origin",
        "--pairing-ttl-seconds" => "--pairing-ttl-seconds",
        _ => "--option",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_args() -> Vec<&'static str> {
        vec![
            "inkbridge",
            "--bind",
            "0.0.0.0:8443",
            "--origin",
            "http://inkbridge.example:8443",
        ]
    }

    #[test]
    fn parses_plaintext_origin_configuration_without_tls_material() {
        let config = ServerConfig::parse_from(valid_args())
            .unwrap()
            .expect("not help");
        assert_eq!(config.bind, "0.0.0.0:8443".parse().unwrap());
        assert_eq!(config.origin.as_str(), "http://inkbridge.example:8443");
        assert_eq!(config.pairing_lifetime, Duration::from_secs(120));
    }

    #[test]
    fn requires_an_explicit_http_origin_and_rejects_other_schemes_or_paths() {
        let args = vec!["inkbridge", "--bind", "127.0.0.1:8443"];
        assert_eq!(
            ServerConfig::parse_from(args).unwrap_err(),
            ConfigError::MissingRequired("--origin")
        );

        for value in [
            "ws://localhost:8443",
            "http://localhost:8443/",
            "http://user@localhost:8443",
            "http://localhost:8443/path",
        ] {
            assert!(HttpOrigin::parse(value).is_err(), "{value}");
        }
    }

    #[test]
    fn rejects_pairing_lifetimes_outside_the_short_lived_range() {
        for seconds in ["0", "14", "601", "not-a-number"] {
            let mut args = valid_args();
            args.extend(["--pairing-ttl-seconds", seconds]);
            assert!(
                ServerConfig::parse_from(args).is_err(),
                "{seconds} must fail"
            );
        }
    }
}
