use std::fmt;

use serde::{Deserialize, Serialize};

/// Something the user has entered that nobody else is to read, such as an API key or the value of
/// a secret variable. It goes one way, into the keyring, and cannot be printed, stored or logged.
#[derive(PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    /// Only for the keyring, the environment of an agent that is started, or a call to a provider.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Secret(…)")
    }
}

/// Why the keyring could not be used.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("{0}")]
pub struct KeyringError(pub String);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_output_never_reveals_a_secret() {
        let secret = Secret::new("sk-QZQZ");
        assert_eq!(secret.expose(), "sk-QZQZ");
        let shown = format!("{secret:?}");
        assert!(!shown.contains("QZQZ"), "{shown}");
    }
}
