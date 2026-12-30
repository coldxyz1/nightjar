//! Web streams: seekable downloads and live radio.

use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use symphonia::core::io::MediaSource;
use ureq::ResponseExt;
use ureq::http::Uri;

const AGENT: &str = concat!("Nightjar/", env!("CARGO_PKG_VERSION"));
const MAX_PLAYLIST: u64 = 64 * 1024;
const MAX_HEADERS: u64 = 16 * 1024;
const MAX_HOPS: u32 = 3;
/// Reading on is cheaper than a new request up to here.
const SHORT_SKIP: u64 = 128 * 1024;
const READ_TIMEOUT: Duration = Duration::from_secs(12);

pub type Body = Box<dyn Read + Send + Sync>;
pub type OnTitle = Arc<dyn Fn(String) + Send + Sync>;

struct Reply {
    body: Body,
    url: String,
    kind: String,
    /// Length of the whole thing, when the server says it.
    total: Option<u64>,
    /// Where `body` starts.
    start: u64,
    ranges: bool,
    metaint: usize,
}

fn agent() -> &'static ureq::Agent {
    static AGENT_CELL: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT_CELL.get_or_init(|| {
        ureq::Agent::config_builder()
            .user_agent(AGENT)
            .accept_encoding("identity")
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_recv_response(Some(Duration::from_secs(15)))
            .timeout_per_read(Some(READ_TIMEOUT))
            .input_buffer_size(16 * 1024)
            .output_buffer_size(4 * 1024)
            .max_idle_connections(1)
            .max_idle_connections_per_host(1)
            .build()
            .new_agent()
    })
}

fn check(url: &str) -> Result<Uri, String> {
    let uri: Uri = url
        .parse()
        .map_err(|_| "This isn't a valid web address.".to_string())?;
    match uri.scheme_str() {
        Some("http" | "https") if uri.host().is_some() => Ok(uri),
        _ => Err("Only http and https addresses can be played.".into()),
    }
}

fn explain(error: &ureq::Error) -> String {
    match error {
        ureq::Error::StatusCode(code) => format!("The server answered with error {code}."),
        ureq::Error::HostNotFound => {
            "The server can't be found. Check the internet connection.".into()
        }
        ureq::Error::Timeout(_) => "The server took too long to answer.".into(),
        other => format!("Can't connect: {other}"),
    }
}

fn request(url: &str, from: u64, live: bool) -> Result<Reply, String> {
    let uri = check(url)?;
    let request = agent().get(url);
    let request = if live {
        request.header("Icy-MetaData", "1")
    } else {
        request.header("Range", format!("bytes={from}-"))
    };
    let response = match request.call() {
        Ok(response) => response,
        Err(ureq::Error::Protocol(_)) if live && uri.scheme_str() == Some("http") => {
            return old_shoutcast(&uri);
        }
        Err(error) => return Err(explain(&error)),
    };
    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
    };
    let partial = response.status().as_u16() == 206;
    let (start, total) = if partial {
        parse_range(header("content-range"))
            .ok_or("The server sent a part of the file that wasn't asked for.")?
    } else {
        (0, header("content-length").parse().ok())
    };
    Ok(Reply {
        url: response.get_uri().to_string(),
        kind: header("content-type").to_ascii_lowercase(),
        total: total.filter(|_| !live),
        start,
        ranges: partial || header("accept-ranges").contains("bytes"),
        metaint: header("icy-metaint").trim().parse().unwrap_or(0),
        body: Box::new(response.into_body().into_reader()),
    })
}

/// `bytes 0-99/1000`
fn parse_range(value: &str) -> Option<(u64, Option<u64>)> {
    let (span, total) = value.strip_prefix("bytes")?.trim().split_once('/')?;
    let start = span.split_once('-')?.0.trim().parse().ok()?;
    Some((start, total.trim().parse().ok()))
}

/// Old Shoutcast servers answer with `ICY 200 OK`, which HTTP clients refuse.
fn old_shoutcast(uri: &Uri) -> Result<Reply, String> {
    let fail = |error: io::Error| format!("Can't connect: {error}");
    let host = uri.host().unwrap_or_default();
    let port = uri.port_u16().unwrap_or(80);
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    let mut last = io::Error::from(io::ErrorKind::NotFound);
    let addresses = (bare, port).to_socket_addrs().map_err(fail)?;
    let stream = addresses.take(4).find_map(|address| {
        TcpStream::connect_timeout(&address, Duration::from_secs(10))
            .map_err(|error| last = error)
            .ok()
    });
    let Some(mut stream) = stream else {
        return Err(fail(last));
    };
    stream.set_read_timeout(Some(READ_TIMEOUT)).map_err(fail)?;
    let path = uri.path_and_query().map_or("/", |path| path.as_str());
    let ask = format!(
        "GET {path} HTTP/1.0\r\nHost: {host}:{port}\r\nUser-Agent: {AGENT}\r\nIcy-MetaData: 1\r\n\r\n"
    );
    stream.write_all(ask.as_bytes()).map_err(fail)?;

    let mut body = BufReader::new(stream);
    let mut head = Vec::new();
    let mut lines = (&mut body).take(MAX_HEADERS);
    loop {
        let from = head.len();
        if lines.read_until(b'\n', &mut head).map_err(fail)? == 0 {
            return Err("The server's answer makes no sense.".into());
        }
        if head[from..].trim_ascii().is_empty() {
            break;
        }
    }
    let head = String::from_utf8_lossy(&head);
    let mut lines = head.lines();
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("0");
    if status != "200" {
        return Err(format!("The server answered with error {status}."));
    }
    let header = |name: &str| {
        let found = head
            .lines()
            .filter_map(|line| line.split_once(':'))
            .find(|(key, _)| key.trim().eq_ignore_ascii_case(name));
        found
            .map(|(_, value)| value.trim().to_ascii_lowercase())
            .unwrap_or_default()
    };
    Ok(Reply {
        url: uri.to_string(),
        kind: header("content-type"),
        total: None,
        start: 0,
        ranges: false,
        metaint: header("icy-metaint").parse().unwrap_or(0),
        body: Box::new(body),
    })
}

fn is_playlist(reply: &Reply) -> bool {
    if ["mpegurl", "scpls", "pls+xml"]
        .iter()
        .any(|kind| reply.kind.contains(kind))
    {
        return true;
    }
    let path = reply
        .url
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let named = [".pls", ".m3u", ".m3u8"]
        .iter()
        .any(|end| path.ends_with(end));
    named && !reply.kind.starts_with("audio/") && !reply.kind.contains("ogg")
}

fn first_entry(text: &str, base: &str) -> Result<String, String> {
    if text.contains("#EXT-X-") {
        return Err("This station only offers an HLS stream, which can't be played yet.".into());
    }
    let pls = text
        .trim_start_matches('\u{feff}')
        .trim_start()
        .to_ascii_lowercase()
        .starts_with("[playlist]");
    let entry = text.lines().map(str::trim).find_map(|line| {
        if pls {
            let (key, value) = line.split_once('=')?;
            key.trim()
                .to_ascii_lowercase()
                .starts_with("file")
                .then(|| value.trim())
        } else {
            let line = line.trim_start_matches('\u{feff}');
            (!line.is_empty() && !line.starts_with('#')).then_some(line)
        }
    });
    let entry = entry
        .filter(|entry| !entry.is_empty())
        .ok_or("The playlist is empty.")?;
    if entry.contains("://") {
        return Ok(entry.to_string());
    }
    let base = base.split(['?', '#']).next().unwrap_or_default();
    let host_end = base.find("://").map_or(0, |i| i + 3);
    let host_end = base[host_end..]
        .find('/')
        .map_or(base.len(), |i| host_end + i);
    let folder = if entry.starts_with('/') {
        host_end
    } else {
        base.rfind('/')
            .filter(|i| *i >= host_end)
            .unwrap_or(host_end)
    };
    Ok(format!(
        "{}/{}",
        &base[..folder],
        entry.trim_start_matches('/')
    ))
}

/// Follows playlists to the real stream.
fn resolve(url: &str, live: bool) -> Result<(String, Reply), String> {
    let mut url = url.trim().to_string();
    for _ in 0..=MAX_HOPS {
        let reply = request(&url, 0, live)?;
        if !is_playlist(&reply) {
            return Ok((url, reply));
        }
        let mut text = Vec::new();
        // A stream that's called a playlist by mistake never ends, so an error after the start is fine.
        let read = reply.body.take(MAX_PLAYLIST).read_to_end(&mut text);
        if let (Err(error), true) = (read, text.is_empty()) {
            return Err(format!("Can't read the playlist: {error}"));
        }
        url = first_entry(&String::from_utf8_lossy(&text), &reply.url)?;
    }
    Err("The playlist only leads to more playlists.".into())
}

pub fn open(
    url: &str,
    live: bool,
    cancel: &Arc<AtomicBool>,
    on_title: OnTitle,
) -> Result<Box<dyn MediaSource>, String> {
    let (url, reply) = resolve(url, live)?;
    if live {
        let body = match reply.metaint {
            0 => reply.body,
            every => Box::new(Icy::new(reply.body, every, on_title)),
        };
        return Ok(Box::new(Live {
            body: Mutex::new(body),
            cancel: cancel.clone(),
        }));
    }
    Ok(Box::new(Download {
        ranges: reply.ranges && reply.total.is_some(),
        total: reply.total,
        body: Mutex::new((reply.start == 0).then_some(reply.body)),
        url,
        body_at: 0,
        at: 0,
        cancel: cancel.clone(),
    }))
}

fn cancelled() -> io::Error {
    io::Error::new(io::ErrorKind::ConnectionAborted, "stopped")
}

struct Live {
    body: Mutex<Body>,
    cancel: Arc<AtomicBool>,
}

impl Read for Live {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.cancel.load(Relaxed) {
            return Err(cancelled());
        }
        self.body.get_mut().map_err(|_| cancelled())?.read(buf)
    }
}

impl Seek for Live {
    fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

impl MediaSource for Live {
    fn is_seekable(&self) -> bool {
        false
    }

    fn byte_len(&self) -> Option<u64> {
        None
    }
}

/// Takes the song titles out of a radio stream.
struct Icy {
    body: Body,
    every: usize,
    left: usize,
    last: String,
    on_title: OnTitle,
}

impl Icy {
    fn new(body: Body, every: usize, on_title: OnTitle) -> Self {
        Self {
            body,
            every,
            left: every,
            last: String::new(),
            on_title,
        }
    }

    fn read_title(&mut self) -> io::Result<()> {
        let mut size = [0];
        self.body.read_exact(&mut size)?;
        let mut block = [0; 255 * 16];
        let block = &mut block[..usize::from(size[0]) * 16];
        self.body.read_exact(block)?;
        if let Some(title) = parse_title(block)
            && title != self.last
        {
            self.last.clone_from(&title);
            (self.on_title)(title);
        }
        Ok(())
    }
}

impl Read for Icy {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.left == 0 {
            self.read_title()?;
            self.left = self.every;
        }
        let n = buf.len().min(self.left);
        let n = self.body.read(&mut buf[..n])?;
        self.left -= n;
        Ok(n)
    }
}

/// `StreamTitle='Someone - It's a song';StreamUrl='';`
fn parse_title(block: &[u8]) -> Option<String> {
    let end = block.iter().rposition(|byte| *byte != 0)? + 1;
    let text = match std::str::from_utf8(&block[..end]) {
        Ok(text) => text.to_string(),
        Err(_) => block[..end].iter().map(|byte| char::from(*byte)).collect(),
    };
    let rest = &text[text.find("StreamTitle='")? + "StreamTitle='".len()..];
    let title = rest
        .find("';")
        .or_else(|| rest.rfind('\''))
        .map_or(rest, |end| &rest[..end])
        .trim();
    (!title.is_empty()).then(|| title.to_string())
}

/// A file on a server. Asks again from where it was when the connection drops.
struct Download {
    url: String,
    total: Option<u64>,
    ranges: bool,
    body: Mutex<Option<Body>>,
    body_at: u64,
    at: u64,
    cancel: Arc<AtomicBool>,
}

impl Download {
    fn read_once(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let body = self.body.get_mut().map_err(|_| cancelled())?;
        if self.body_at > self.at || self.at - self.body_at > SHORT_SKIP && self.ranges {
            *body = None;
        }
        if body.is_none() {
            let reply = request(&self.url, self.at, false).map_err(io::Error::other)?;
            if self.total.is_some() && reply.total != self.total || reply.start > self.at {
                return Err(io::Error::other("The file on the server has changed."));
            }
            self.body_at = reply.start;
            *body = Some(reply.body);
        }
        let Some(body) = body else {
            return Err(cancelled());
        };
        while self.body_at < self.at {
            if self.cancel.load(Relaxed) {
                return Err(cancelled());
            }
            let mut skip = [0; 4096];
            let n = (self.at - self.body_at).min(skip.len() as u64) as usize;
            match body.read(&mut skip[..n])? {
                0 => return Err(io::ErrorKind::UnexpectedEof.into()),
                n => self.body_at += n as u64,
            }
        }
        let n = body.read(buf)?;
        if n == 0 && self.total.is_some_and(|total| self.at < total) {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.at += n as u64;
        self.body_at = self.at;
        Ok(n)
    }
}

impl Read for Download {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() || self.total.is_some_and(|total| self.at >= total) {
            return Ok(0);
        }
        let mut wait = Duration::from_millis(250);
        let mut tries = 0;
        loop {
            if self.cancel.load(Relaxed) {
                return Err(cancelled());
            }
            match self.read_once(buf) {
                Ok(n) => return Ok(n),
                Err(error) if tries == 4 => {
                    // Not UnexpectedEof, which would pass for the end of the file.
                    return Err(io::Error::other(format!(
                        "The connection was lost: {error}"
                    )));
                }
                Err(_) => {
                    self.body = Mutex::new(None);
                    tries += 1;
                    std::thread::sleep(wait);
                    wait *= 2;
                }
            }
        }
    }
}

impl Seek for Download {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
            SeekFrom::End(by) => self.total.and_then(|total| total.checked_add_signed(by)),
        };
        self.at = at.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

impl MediaSource for Download {
    fn is_seekable(&self) -> bool {
        self.ranges
    }

    fn byte_len(&self) -> Option<u64> {
        self.total
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles() {
        let title = |text: &[u8]| parse_title(text);
        assert_eq!(
            title(b"StreamTitle='A - It's B';StreamUrl='';\0\0").as_deref(),
            Some("A - It's B")
        );
        assert_eq!(
            title(b"StreamTitle='Caf\xe9'\0").as_deref(),
            Some("Caf\u{e9}")
        );
        assert_eq!(
            title("StreamTitle='Björk - Jóga';".as_bytes()).as_deref(),
            Some("Björk - Jóga")
        );
        assert_eq!(title(b"StreamTitle='';\0"), None);
        assert_eq!(title(b""), None);
        assert_eq!(title(b"\0\0"), None);
    }

    #[test]
    fn playlists() {
        let base = "http://a.example/radio/list.m3u?x=/1";
        assert_eq!(
            first_entry("[playlist]\nNumberOfEntries=1\nFile1=http://b/x\n", base).unwrap(),
            "http://b/x"
        );
        assert_eq!(
            first_entry("#EXTM3U\n#EXTINF:-1,Name\nhttp://b/y\r\n", base).unwrap(),
            "http://b/y"
        );
        assert_eq!(
            first_entry("live.mp3", base).unwrap(),
            "http://a.example/radio/live.mp3"
        );
        assert_eq!(
            first_entry("/live.mp3", base).unwrap(),
            "http://a.example/live.mp3"
        );
        assert_eq!(
            first_entry("live.mp3", "http://a.example").unwrap(),
            "http://a.example/live.mp3"
        );
        assert!(first_entry("#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\na.m3u8", base).is_err());
        assert!(first_entry("", base).is_err());
    }

    #[test]
    fn only_web_addresses() {
        for url in [
            "file:///etc/passwd",
            "ftp://a/b",
            "a.mp3",
            "",
            "http://",
            "C:\\music\\a.mp3",
        ] {
            assert!(check(url).is_err(), "{url}");
        }
        assert!(check("https://a.example/b?c=d").is_ok());
    }
}
