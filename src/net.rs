//! What everything that downloads shares: the web clients, and the digest of what came.

use std::{sync::Arc, time::Duration};

use sha2::{Digest, Sha256};

const TIMEOUT: Duration = Duration::from_secs(60);
/// Downloads have no limit on the whole request, only on connecting and on each silence.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const STALL_TIMEOUT: Duration = Duration::from_secs(60);

/// Neither an address nor a redirect may leave https.
fn builder() -> Result<ureq::AgentBuilder, String> {
    let tls = native_tls::TlsConnector::new().map_err(|e| format!("TLS unavailable: {e}"))?;
    Ok(ureq::AgentBuilder::new()
        .tls_connector(Arc::new(tls))
        .https_only(true))
}

/// For small requests, which get a minute in all.
pub fn agent() -> Result<ureq::Agent, String> {
    Ok(builder()?.timeout(TIMEOUT).build())
}

/// For large files, which a slow connection may take many minutes over.
pub fn download_agent() -> Result<ureq::Agent, String> {
    Ok(builder()?
        .timeout_connect(CONNECT_TIMEOUT)
        .timeout_read(STALL_TIMEOUT)
        .timeout_write(STALL_TIMEOUT)
        .build())
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_http_is_refused() {
        for agent in [agent().unwrap(), download_agent().unwrap()] {
            // Refused before anything is sent, so this needs no network.
            let error = agent.get("http://127.0.0.1:9/").call().unwrap_err();
            assert!(error.to_string().contains("https"), "{error}");
        }
    }

    #[test]
    fn sha256_matches_known_value() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
