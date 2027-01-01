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
pub use http::{Http, post_json};

#[cfg(feature = "download")]
mod http {
    use std::time::Duration;

    use ureq::http::{Uri, header::LOCATION};

    use super::{FetchError, Response, Transport};

    /// So many redirects within one host are followed.
    const SAME_HOST_REDIRECTS: usize = 3;

    /// `ureq` with rustls and the webpki roots.
    pub struct Http {
        agent: ureq::Agent,
        /// A redirect is followed only to the host that was asked.
        same_host: bool,
    }

    impl Http {
        /// For the vendor's SDK: redirects are followed to any host (GitHub release URLs redirect to a CDN); ureq
        /// refuses to follow an https redirect to http. What arrives is checked against the signed catalog.
        pub fn new() -> Self {
            Self::with(true, false)
        }

        /// For the lists and presets the project publishes: they are where their address says. A redirect to
        /// another host is not followed, so that host learns nothing of who asks.
        pub fn same_host() -> Self {
            Self::with(true, true)
        }

        /// For a file of the size of the app: the body has half an hour, enough for 25 MB at 120 kbit/s. What arrives
        /// is checked against the owner's signature.
        pub fn for_large_files() -> Self {
            Self::with_body(true, false, Duration::from_secs(30 * 60))
        }

        fn with(https_only: bool, same_host: bool) -> Self {
            Self::with_body(https_only, same_host, Duration::from_secs(120))
        }

        fn with_body(https_only: bool, same_host: bool, body: Duration) -> Self {
            let mut config = ureq::Agent::config_builder();
            if same_host {
                // Followed here, one by one.
                config = config.max_redirects(0);
            }
            let agent: ureq::Agent = config
                .https_only(https_only)
                // A server that accepts the connection and then says nothing must not hold a job (or the Cancel
                // button's cleanup) for ever: every phase has a limit, and the whole request has one too.
                .timeout_resolve(Some(Duration::from_secs(15)))
                .timeout_connect(Some(Duration::from_secs(15)))
                .timeout_recv_response(Some(Duration::from_secs(30)))
                .timeout_recv_body(Some(body))
                .timeout_global(Some(body + Duration::from_secs(60)))
                .user_agent(concat!("lampkey/", env!("CARGO_PKG_VERSION")))
                .build()
                .into();
            Self { agent, same_host }
        }
    }

    /// Sends `json` and gives the status of the answer. `http` only to this PC, for a test.
    pub fn post_json(url: &str, json: &str) -> Result<u16, FetchError> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .https_only(!url.starts_with("http://127.0.0.1:"))
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(12)))
            .user_agent(concat!("lampkey/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        let request = agent.post(url).content_type("application/json");
        let response = request.send(json).map_err(map_error)?;
        Ok(response.status().as_u16())
    }

    impl Default for Http {
        fn default() -> Self {
            Self::new()
        }
    }

    impl Transport for Http {
        fn get(&self, url: &str) -> Result<Response, FetchError> {
            let mut url = url.to_owned();
            let mut followed = 0;
            let response = loop {
                let response = self.agent.get(&url).call().map_err(map_error)?;
                if !self.same_host || !response.status().is_redirection() {
                    break response;
                }
                let to = response.headers().get(LOCATION);
                let to = to.and_then(|v| v.to_str().ok());
                url = to
                    .and_then(|to| on_same_host(&url, to))
                    .filter(|_| followed < SAME_HOST_REDIRECTS)
                    .ok_or_else(|| {
                        FetchError::Network("the server sent the request elsewhere".into())
                    })?;
                followed += 1;
            };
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

    /// The address `location` leads to from `url`, when it is on the same host, with the same scheme and port.
    fn on_same_host(url: &str, location: &str) -> Option<String> {
        let from: Uri = url.parse().ok()?;
        let (scheme, host) = (from.scheme_str()?, from.authority()?.as_str());
        if location.starts_with('/') && !location.starts_with("//") {
            return Some(format!("{scheme}://{host}{location}"));
        }
        let to: Uri = location.parse().ok()?;
        let same = to.scheme_str() == Some(scheme)
            && to
                .authority()
                .is_some_and(|a| a.as_str().eq_ignore_ascii_case(host));
        same.then(|| location.to_owned())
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
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
            thread,
        };

        use super::*;

        /// Answers one request per connection with what `answer` gives for its path, on a port of this computer.
        fn serve(answer: impl Fn(&str) -> String + Send + 'static) -> String {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            thread::spawn(move || {
                for stream in listener.incoming() {
                    let mut stream = stream.unwrap();
                    let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                    let first = lines.next().unwrap().unwrap();
                    while lines.next().is_some_and(|l| !l.unwrap().is_empty()) {}
                    let path = first.split(' ').nth(1).unwrap();
                    stream.write_all(answer(path).as_bytes()).unwrap();
                }
            });
            url
        }

        fn ok(body: &str) -> String {
            let length = body.len();
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}"
            )
        }

        fn moved(to: &str) -> String {
            format!(
                "HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
        }

        fn body_of(http: &Http, url: &str) -> Result<String, FetchError> {
            let mut body = String::new();
            std::io::Read::read_to_string(&mut http.get(url)?.body, &mut body).unwrap();
            Ok(body)
        }

        /// What the project publishes comes from the host that was asked, and no other hears of the request. The
        /// SDK download goes where the vendor sends it.
        #[test]
        fn only_the_download_of_an_sdk_follows_a_redirect_to_another_host() {
            let (heard, asked) = std::sync::mpsc::channel();
            let other = serve(move |path| {
                heard.send(path.to_owned()).unwrap();
                ok("elsewhere")
            });
            let away = format!("{other}/file");
            let host = serve(move |path| match path {
                "/away" => moved(&away),
                "/near" => moved("/file"),
                _ => ok("here"),
            });
            // The two differ in their port alone: the same rule as for another name.
            let strict = Http::with(false, true);
            assert_eq!(body_of(&strict, &format!("{host}/near")).unwrap(), "here");
            assert!(matches!(
                body_of(&strict, &format!("{host}/away")),
                Err(FetchError::Network(_))
            ));
            assert!(asked.try_recv().is_err(), "the other host was asked");
            let any = Http::with(false, false);
            assert_eq!(body_of(&any, &format!("{host}/away")).unwrap(), "elsewhere");
        }

        #[test]
        fn a_redirect_that_only_looks_like_the_same_host_is_another() {
            let url = "https://raw.example.com/a/index.json";
            for (to, goes) in [
                ("/b", true),
                ("https://RAW.example.com/b", true),
                ("//evil.example/b", false),
                ("https://raw.example.com.evil.example/b", false),
                ("https://raw.example.com@evil.example/b", false),
                ("https://raw.example.com:444/b", false),
                ("http://raw.example.com/b", false),
                ("b", false),
            ] {
                assert_eq!(on_same_host(url, to).is_some(), goes, "{to}");
            }
        }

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
