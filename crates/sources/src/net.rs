//! HTTP with one shared, small connection pool.

use crate::{Error, Result, err};
use serde_json::Value;
use std::io::Read;
use std::sync::OnceLock;
use std::time::Duration;
use ureq::Agent;
use ureq::http::{Response, Uri};

pub(crate) const USER_AGENT: &str = concat!(
    "Nightjar/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/coldxyz1/nightjar)"
);
pub(crate) const JSON_MAX: usize = 8 * 1024 * 1024;
const API_TIMEOUT: Duration = Duration::from_secs(30);

pub(crate) fn agent() -> &'static Agent {
    static AGENT: OnceLock<Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        Agent::config_builder()
            .user_agent(USER_AGENT)
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_recv_response(Some(Duration::from_secs(20)))
            .timeout_per_read(Some(Duration::from_secs(20)))
            .input_buffer_size(16 * 1024)
            .output_buffer_size(8 * 1024)
            .max_idle_connections(4)
            .max_idle_connections_per_host(2)
            .max_idle_age(Duration::from_secs(20))
            .build()
            .new_agent()
    })
}

/// Downloads a picture or another small file. Fails when it's bigger than `max` bytes.
pub fn get_bytes(url: &str, max: usize) -> Result<Vec<u8>> {
    let host = host(url);
    let response = agent()
        .get(url)
        .config()
        .timeout_global(Some(Duration::from_secs(60)))
        .build()
        .call()
        .map_err(|e| unreachable(&host, &e))?;
    if !response.status().is_success() {
        return err(format!(
            "{host} didn't send the file (error {}).",
            response.status().as_u16()
        ));
    }
    read_body(response, max, &host)
}

/// The status and body of a GET, whatever the status is.
pub(crate) fn get(url: &str, query: &[(&str, &str)], max: usize) -> Result<(u16, Vec<u8>)> {
    let host = host(url);
    let response = agent()
        .get(url)
        .query_pairs(query.iter().copied())
        .config()
        .timeout_global(Some(API_TIMEOUT))
        .build()
        .call()
        .map_err(|e| unreachable(&host, &e))?;
    let status = response.status().as_u16();
    Ok((status, read_body(response, max, &host)?))
}

pub(crate) fn get_json(url: &str, query: &[(&str, &str)]) -> Result<Value> {
    let (status, body) = get(url, query, JSON_MAX)?;
    let host = host(url);
    match status {
        200..=299 => parse_json(&body, &host),
        429 => err(format!("{host} is busy. Try again in a minute.")),
        _ => err(format!(
            "{host} has a problem (error {status}). Try again later."
        )),
    }
}

pub(crate) fn parse_json(body: &[u8], host: &str) -> Result<Value> {
    serde_json::from_slice(body).map_err(|_| {
        Error(format!(
            "{host} sent an answer Nightjar can't read. Try again later."
        ))
    })
}

pub(crate) fn read_body(response: Response<ureq::Body>, max: usize, host: &str) -> Result<Vec<u8>> {
    let mut body = response.into_body();
    let expected = body.content_length().unwrap_or(0).min(max as u64) as usize;
    let mut bytes = Vec::with_capacity(expected);
    body.as_reader()
        .take(max as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error(format!("The connection to {host} broke. Try again.")))?;
    if bytes.len() > max {
        return err(format!("{host} sent a file that's too big."));
    }
    Ok(bytes)
}

pub(crate) fn unreachable(host: &str, error: &ureq::Error) -> Error {
    Error(match error {
        ureq::Error::Timeout(_) => format!("{host} took too long to answer. Try again."),
        ureq::Error::BadUri(_) | ureq::Error::Http(_) => "That web address doesn't work.".into(),
        _ => format!("Couldn't reach {host}. Check your internet connection."),
    })
}

/// The host name for messages. The rest of an address can hold private details.
pub(crate) fn host(url: &str) -> String {
    url.parse::<Uri>()
        .ok()
        .and_then(|u| u.host().map(str::to_owned))
        .unwrap_or_else(|| "The site".into())
}

pub(crate) fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub(crate) fn decode(text: &str) -> String {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let [first, tail @ ..] = rest {
        rest = tail;
        let escaped = (*first == b'%')
            .then(|| std::str::from_utf8(tail.get(..2)?).ok())
            .flatten()
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        match escaped {
            Some(byte) => {
                out.push(byte);
                rest = &tail[2..];
            }
            None => out.push(if *first == b'+' { b' ' } else { *first }),
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Reply, Server};

    #[test]
    fn get_bytes_checks_size_and_status() {
        let server = Server::start(|request| match request.path.as_str() {
            "/ok" => Reply::new(200, vec![7; 1000]),
            _ => Reply::new(404, "secret detail"),
        });
        assert_eq!(get_bytes(&server.url("/ok"), 1000).unwrap().len(), 1000);
        assert!(
            get_bytes(&server.url("/ok"), 999)
                .unwrap_err()
                .0
                .contains("too big")
        );
        let missing = get_bytes(&server.url("/gone?token=abc"), 10).unwrap_err().0;
        assert!(
            missing.contains("404") && !missing.contains("abc"),
            "{missing}"
        );
        assert_eq!(server.requests()[0].header("user-agent"), USER_AGENT);
    }

    #[test]
    fn an_unreachable_host_gives_a_plain_message() {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let message = get_bytes(&format!("http://127.0.0.1:{port}/x"), 10)
            .unwrap_err()
            .0;
        assert_eq!(
            message,
            "Couldn't reach 127.0.0.1. Check your internet connection."
        );
    }

    #[test]
    fn percent_encoding_round_trips() {
        let text = "Gösta & 100% \u{1F3B5}+a/b";
        assert_eq!(decode(&encode(text)), text);
        assert_eq!(decode("a+b%2"), "a b%2");
        assert_eq!(decode("%zz%é"), "%zz%é");
    }
}
