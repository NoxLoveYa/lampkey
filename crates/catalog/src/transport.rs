//! How bytes come from the network. A trait, so the install code is tested with a fake and the daemon, which links
//! this crate without the `download` feature, never builds the HTTP client (`Http`).

use std::io::{Read, Write};

use crate::{FetchError, model::is_https};

pub struct Response {
    /// What the server announced, when it did. A body that grows past the limit is still cut off.
    pub content_length: Option<u64>,
    pub body: Box<dyn Read + Send>,
}

pub trait Transport {
    /// A GET of `url` (already checked to be https by the caller). The body is streamed.
    fn get(&self, url: &str) -> Result<Response, FetchError>;
}

/// Copies the body of `url` into `sink`. `NotHttps` before any request; `TooLarge` as soon as the announced or the
/// streamed size passes `limit`: nothing beyond the limit is read on purpose (at most one more chunk) or written.
/// `progress` gets the byte count after each chunk.
pub fn fetch(
    transport: &dyn Transport,
    url: &str,
    limit: u64,
    sink: &mut dyn Write,
    progress: &mut dyn FnMut(u64),
) -> Result<u64, FetchError> {
    if !is_https(url) {
        return Err(FetchError::NotHttps(url.to_owned()));
    }
    let mut response = transport.get(url)?;
    if response.content_length.is_some_and(|len| len > limit) {
        return Err(FetchError::TooLarge { limit });
    }
    let mut total = 0u64;
    let mut chunk = vec![0u8; 32 * 1024];
    loop {
        let n = match response.body.read(&mut chunk) {
            Ok(0) => return Ok(total),
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(FetchError::Network(e.to_string())),
        };
        if total + n as u64 > limit {
            return Err(FetchError::TooLarge { limit });
        }
        sink.write_all(&chunk[..n])?;
        total += n as u64;
        progress(total);
    }
}

/// [`fetch`] into memory, for the catalog and its signature.
pub(crate) fn fetch_bytes(
    transport: &dyn Transport,
    url: &str,
    limit: u64,
) -> Result<Vec<u8>, FetchError> {
    let mut out = Vec::new();
    fetch(transport, url, limit, &mut out, &mut |_| {})?;
    Ok(out)
}

#[cfg(feature = "download")]
pub use http::Http;

#[cfg(feature = "download")]
mod http {
    use std::time::Duration;

    use super::{FetchError, Response, Transport};

    /// `ureq` with rustls and the webpki roots. Redirects are followed (GitHub release URLs redirect to a CDN);
    /// ureq refuses to follow an https redirect to http.
    pub struct Http {
        agent: ureq::Agent,
    }

    impl Http {
        pub fn new() -> Self {
            let agent: ureq::Agent = ureq::Agent::config_builder()
                .https_only(true)
                // A server that accepts the connection and then says nothing must not hold a job (or the Cancel
                // button's cleanup) for ever: every phase has a limit, and the whole request has one too.
                .timeout_resolve(Some(Duration::from_secs(15)))
                .timeout_connect(Some(Duration::from_secs(15)))
                .timeout_recv_response(Some(Duration::from_secs(30)))
                .timeout_recv_body(Some(Duration::from_secs(120)))
                .timeout_global(Some(Duration::from_secs(180)))
                .user_agent(concat!("led-setter/", env!("CARGO_PKG_VERSION")))
                .build()
                .into();
            Self { agent }
        }
    }

    impl Default for Http {
        fn default() -> Self {
            Self::new()
        }
    }

    impl Transport for Http {
        fn get(&self, url: &str) -> Result<Response, FetchError> {
            let response = self.agent.get(url).call().map_err(map_error)?;
            let content_length = response
                .headers()
                .get("content-length")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse().ok());
            Ok(Response {
                content_length,
                body: Box::new(response.into_body().into_reader()),
            })
        }
    }

    /// A 404 is "not there"; every other failure is the network's.
    fn map_error(e: ureq::Error) -> FetchError {
        match e {
            ureq::Error::StatusCode(404) => FetchError::NotFound,
            e => FetchError::Network(e.to_string()),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_404_is_not_found_and_other_failures_are_the_networks() {
            assert!(matches!(
                map_error(ureq::Error::StatusCode(404)),
                FetchError::NotFound
            ));
            assert!(matches!(
                map_error(ureq::Error::StatusCode(500)),
                FetchError::Network(m) if m.contains("500")
            ));
            assert!(matches!(
                map_error(ureq::Error::ConnectionFailed),
                FetchError::Network(_)
            ));
        }
    }
}
