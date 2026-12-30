//! The person's Spotify library through the public Web API, with their own Client ID.
//! Signing in uses Authorization Code with PKCE, so there's no client secret.

use crate::files::random;
use crate::json::Json;
use crate::net::{self, agent, encode, read_body, unreachable};
use crate::{Error, Result, err, secret};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use nj_core::{Art, Collection, CollectionKind, Source, Track};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::sleep;
use std::time::{Duration, Instant};

/// The person adds this address to their app on developer.spotify.com.
pub const REDIRECT_URI: &str = "http://127.0.0.1:43821/callback";
/// The web page of a song, an album, an artist or a playlist.
pub fn link(uri: &str) -> Option<String> {
    let (kind, id) = uri.strip_prefix("spotify:")?.split_once(':')?;
    let known = matches!(kind, "track" | "album" | "artist" | "playlist" | "episode");
    (known && !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric())).then(|| format!("https://open.spotify.com/{kind}/{id}"))
}

const PORT: u16 = 43821;
const API: &str = "https://api.spotify.com/v1";
const ACCOUNTS: &str = "https://accounts.spotify.com";
const SCOPES: &str = "user-read-private playlist-read-private playlist-read-collaborative \
    user-library-read user-library-modify user-read-recently-played user-top-read user-follow-read";
const LOGIN_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// Longer waits than this are reported instead of sat out.
const PATIENCE: Duration = Duration::from_secs(5);
const MAX_PAGES: u32 = 200;

const EXPIRED: &str = "Your Spotify sign-in ran out. Connect again in Settings.";
const NOT_LISTED: &str = "Spotify doesn't share this playlist's songs with other apps. \
    You can still play the whole playlist.";

#[derive(Clone)]
struct Endpoints {
    api: String,
    accounts: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Endpoints {
            api: API.into(),
            accounts: ACCOUNTS.into(),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Saved {
    client_id: String,
    refresh_token: String,
}

#[derive(Default)]
struct Tokens {
    refresh: Option<String>,
    access: Option<(String, Instant)>,
}

/// A signed-in Spotify account. Share it in an `Arc`.
pub struct Client {
    endpoints: Endpoints,
    client_id: String,
    store: PathBuf,
    tokens: Mutex<Tokens>,
    name: Mutex<Option<String>>,
    paused_until: Mutex<Option<Instant>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub tracks: Vec<Track>,
    pub albums: Vec<Collection>,
    pub artists: Vec<Collection>,
    pub playlists: Vec<Collection>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Client {
    /// The sign-in saved in `store`. Doesn't use the network.
    pub fn restore(store: PathBuf) -> Option<Client> {
        let saved: Saved = serde_json::from_slice(&secret::load(&store)?).ok()?;
        let tokens = Tokens {
            refresh: Some(saved.refresh_token),
            access: None,
        };
        Some(Client::new(
            Endpoints::default(),
            saved.client_id,
            store,
            tokens,
        ))
    }

    /// Opens Spotify's sign-in page with `open` and waits until the person is done,
    /// `cancel` is set or five minutes are over.
    pub fn login(
        client_id: &str,
        store: PathBuf,
        open: &dyn Fn(&str),
        cancel: &AtomicBool,
    ) -> Result<Client> {
        let client_id = client_id.trim();
        if client_id.len() != 32 || !client_id.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return err(
                "That isn't a Client ID. Copy the 32 letters and numbers from your app's \
                 page on developer.spotify.com.",
            );
        }
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, PORT)).map_err(|_| {
            Error(format!(
                "Another program is using port {PORT}, which the Spotify sign-in needs. \
                 Close it and try again."
            ))
        })?;
        let login = Login {
            endpoints: Endpoints::default(),
            listener,
            timeout: LOGIN_TIMEOUT,
        };
        login.run(client_id, store, open, cancel)
    }

    fn new(endpoints: Endpoints, client_id: String, store: PathBuf, tokens: Tokens) -> Client {
        Client {
            endpoints,
            client_id,
            store,
            tokens: Mutex::new(tokens),
            name: Mutex::new(None),
            paused_until: Mutex::new(None),
        }
    }

    /// Forgets the sign-in on this computer.
    pub fn logout(&self) {
        *lock(&self.tokens) = Tokens::default();
        *lock(&self.name) = None;
        let _ = std::fs::remove_file(&self.store);
    }

    pub fn name(&self) -> Result<String> {
        if let Some(name) = lock(&self.name).clone() {
            return Ok(name);
        }
        let answer = self.get("/me", &[])?;
        let name = match answer.text("/display_name") {
            "" => answer.text("/id"),
            name => name,
        };
        *lock(&self.name) = Some(name.to_owned());
        Ok(name.to_owned())
    }

    pub fn playlists(&self) -> Result<Vec<Collection>> {
        let rows = self.all("/me/playlists", 50, &[])?;
        Ok(rows.iter().filter_map(playlist).collect())
    }

    pub fn albums(&self) -> Result<Vec<Collection>> {
        let rows = self.all("/me/albums", 50, &[])?;
        Ok(rows
            .iter()
            .filter_map(|row| album(row.get("album")?))
            .collect())
    }

    /// 50 liked songs from `offset` on, and how many there are in total.
    pub fn liked(&self, offset: u32) -> Result<(Vec<Track>, u32)> {
        let offset = offset.to_string();
        let page = self.get("/me/tracks", &[("limit", "50"), ("offset", &offset)])?;
        let tracks = page.list("/items").iter().filter_map(row_track).collect();
        Ok((tracks, page.number("/total").unwrap_or(0.0) as u32))
    }

    pub fn recent(&self) -> Result<Vec<Track>> {
        let page = self.get("/me/player/recently-played", &[("limit", "50")])?;
        let mut seen = HashSet::new();
        let tracks = page.list("/items").iter().filter_map(row_track);
        Ok(tracks
            .filter(|track| seen.insert(track.id.clone()))
            .collect())
    }

    pub fn top_tracks(&self) -> Result<Vec<Track>> {
        let page = self.get("/me/top/tracks", &[("limit", "50")])?;
        Ok(page
            .list("/items")
            .iter()
            .filter_map(|t| track(t, None))
            .collect())
    }

    pub fn top_artists(&self) -> Result<Vec<Collection>> {
        let page = self.get("/me/top/artists", &[("limit", "50")])?;
        Ok(page.list("/items").iter().filter_map(artist).collect())
    }

    /// All songs of a playlist or an album.
    pub fn tracks(&self, collection: &Collection) -> Result<Vec<Track>> {
        match collection.kind {
            CollectionKind::Playlist => self.playlist_tracks(id_of(&collection.id, "playlist")?),
            CollectionKind::Album => self.album_tracks(id_of(&collection.id, "album")?),
            CollectionKind::Artist => err("Open the artist to see their albums."),
        }
    }

    fn playlist_tracks(&self, id: &str) -> Result<Vec<Track>> {
        let path = format!("/playlists/{id}/items");
        let mut tracks = Vec::new();
        self.pages(
            &path,
            50,
            0,
            &[],
            |status, _| matches!(status, 403 | 404).then_some(NOT_LISTED),
            |rows| {
                tracks.extend(rows.iter().filter_map(row_track));
            },
        )?;
        Ok(tracks)
    }

    fn album_tracks(&self, id: &str) -> Result<Vec<Track>> {
        let album = self.get(&format!("/albums/{id}"), &[])?;
        let page = ["tracks", "items"]
            .iter()
            .find_map(|name| album.get(name).filter(|p| p.get("items").is_some()));
        let first = page.map_or(&[][..], |page| page.list("/items"));
        let mut tracks: Vec<Track> = first
            .iter()
            .filter_map(|song| track(song, Some(&album)))
            .collect();
        let more = page.is_none_or(|page| !page.text("/next").is_empty());
        if more {
            let start = first.len() as u32;
            self.pages(
                &format!("/albums/{id}/tracks"),
                50,
                start,
                &[],
                |_, _| None,
                |rows| {
                    tracks.extend(rows.iter().filter_map(|song| track(song, Some(&album))));
                },
            )?;
        }
        Ok(tracks)
    }

    pub fn artist_albums(&self, artist_uri: &str) -> Result<Vec<Collection>> {
        let id = id_of(artist_uri, "artist")?;
        let path = format!("/artists/{id}/albums");
        let rows = self.all(&path, 10, &[("include_groups", "album,single")])?;
        let mut seen = HashSet::new();
        let albums = rows.iter().filter_map(album);
        Ok(albums
            .filter(|album| seen.insert(album.id.clone()))
            .collect())
    }

    pub fn search(&self, query: &str) -> Result<Found> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Found::default());
        }
        let kinds = ("type", "track,album,artist,playlist");
        let first = self.get("/search", &[("q", query), kinds, ("limit", "10")])?;
        let mut found = Found {
            tracks: first
                .list("/tracks/items")
                .iter()
                .filter_map(|t| track(t, None))
                .collect(),
            albums: first
                .list("/albums/items")
                .iter()
                .filter_map(album)
                .collect(),
            artists: first
                .list("/artists/items")
                .iter()
                .filter_map(artist)
                .collect(),
            playlists: first
                .list("/playlists/items")
                .iter()
                .filter_map(playlist)
                .collect(),
        };
        if !first.text("/tracks/next").is_empty() {
            let more = [
                ("q", query),
                ("type", "track"),
                ("limit", "10"),
                ("offset", "10"),
            ];
            // The first page is already worth showing.
            if let Ok(second) = self.get("/search", &more) {
                let seen: HashSet<String> = found.tracks.iter().map(|t| t.id.clone()).collect();
                let more = second
                    .list("/tracks/items")
                    .iter()
                    .filter_map(|t| track(t, None));
                found.tracks.extend(more.filter(|t| !seen.contains(&t.id)));
            }
        }
        Ok(found)
    }

    /// Whether a song or an album is in the person's library.
    pub fn is_liked(&self, uri: &str) -> Result<bool> {
        let answer = self.get("/me/library/contains", &[("uris", likeable(uri)?)])?;
        Ok(answer.flag("/0") == Some(true))
    }

    pub fn set_liked(&self, uri: &str, liked: bool) -> Result<()> {
        let method = if liked { Method::Put } else { Method::Delete };
        self.call(
            method,
            "/me/library",
            &[("uris", likeable(uri)?)],
            |_, _| None,
        )?;
        Ok(())
    }

    fn all(&self, path: &str, limit: u32, query: &[(&str, &str)]) -> Result<Vec<Value>> {
        let mut all = Vec::new();
        self.pages(path, limit, 0, query, |_, _| None, |rows| all.append(rows))?;
        Ok(all)
    }

    /// Hands over one page after the other, so that a long list is never in memory as JSON.
    fn pages(
        &self,
        path: &str,
        limit: u32,
        mut offset: u32,
        query: &[(&str, &str)],
        explain: Explain,
        mut each: impl FnMut(&mut Vec<Value>),
    ) -> Result<()> {
        let size = limit.to_string();
        for _ in 0..MAX_PAGES {
            let start = offset.to_string();
            let query = [query, &[("limit", size.as_str()), ("offset", &start)]].concat();
            let mut page = self.call(Method::Get, path, &query, explain)?;
            let mut rows = match page.get_mut("items").map(Value::take) {
                Some(Value::Array(rows)) => rows,
                _ => break,
            };
            // Spotify may send fewer rows than asked for, so the offset follows what came.
            offset += rows.len() as u32;
            let done = rows.is_empty() || page.text("/next").is_empty();
            each(&mut rows);
            if done {
                break;
            }
        }
        Ok(())
    }

    fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Value> {
        self.call(Method::Get, path, query, |_, _| None)
    }

    /// `explain` may give a better message for a failed status.
    fn call(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, &str)],
        explain: Explain,
    ) -> Result<Value> {
        let url = format!("{}{path}", self.endpoints.api);
        let mut renewed = false;
        let mut tries = 0;
        loop {
            self.wait_if_paused()?;
            let token = self.access_token()?;
            let bearer = format!("Bearer {token}");
            let timeout = Some(Duration::from_secs(30));
            let pairs = query.iter().copied();
            let sent = match method {
                Method::Get | Method::Delete => {
                    let request = if method == Method::Get {
                        agent().get(&url)
                    } else {
                        agent().delete(&url)
                    };
                    let request = request.query_pairs(pairs).header("Authorization", &bearer);
                    request.config().timeout_global(timeout).build().call()
                }
                Method::Put => {
                    let request = agent().put(&url).query_pairs(pairs);
                    let request = request.header("Authorization", &bearer);
                    request
                        .config()
                        .timeout_global(timeout)
                        .build()
                        .send_empty()
                }
            };
            let response = sent.map_err(|e| unreachable("Spotify", &e))?;
            let status = response.status().as_u16();
            let retry_after = response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok()?.trim().parse::<u64>().ok());
            let body = read_body(response, net::JSON_MAX, "Spotify")?;
            tries += 1;
            match status {
                200..=299 if method != Method::Get || body.is_empty() => return Ok(Value::Null),
                200..=299 => return net::parse_json(&body, "Spotify"),
                401 if !renewed => {
                    renewed = true;
                    let mut tokens = lock(&self.tokens);
                    if tokens
                        .access
                        .as_ref()
                        .is_some_and(|(current, _)| *current == token)
                    {
                        tokens.access = None;
                    }
                }
                429 => {
                    let wait = Duration::from_secs(retry_after.unwrap_or(1).clamp(1, 24 * 60 * 60));
                    *lock(&self.paused_until) = Some(Instant::now() + wait);
                    if tries > 3 {
                        return slow_down(wait);
                    }
                }
                500..=599 if tries < 3 => sleep(Duration::from_millis(400 * tries)),
                _ => {
                    let detail: Value = serde_json::from_slice(&body).unwrap_or_default();
                    let detail = detail.text("/error/message");
                    return match explain(status, detail) {
                        Some(message) => err(message),
                        None => err(problem(status, detail)),
                    };
                }
            }
        }
    }

    fn wait_if_paused(&self) -> Result<()> {
        let until = *lock(&self.paused_until);
        let left = until.map_or(Duration::ZERO, |t| {
            t.saturating_duration_since(Instant::now())
        });
        if left > PATIENCE {
            return slow_down(left);
        }
        sleep(left);
        Ok(())
    }

    fn access_token(&self) -> Result<String> {
        // Held while refreshing, so that parallel calls don't use up the same refresh token.
        let mut tokens = lock(&self.tokens);
        if let Some((token, until)) = &tokens.access
            && Instant::now() < *until
        {
            return Ok(token.clone());
        }
        let Some(refresh) = tokens.refresh.clone() else {
            return err(EXPIRED);
        };
        let form = [
            ("grant_type", "refresh_token"),
            ("refresh_token", &refresh),
            ("client_id", &self.client_id),
        ];
        match ask_token(&self.endpoints, &form)? {
            Granted::Yes {
                access,
                until,
                refresh: rotated,
            } => {
                tokens.access = Some((access.clone(), until));
                if let Some(rotated) = rotated.filter(|new| *new != refresh) {
                    tokens.refresh = Some(rotated);
                    // If this fails, the person signs in again next time.
                    let _ = self.save(&tokens);
                }
                Ok(access)
            }
            Granted::Expired => {
                *tokens = Tokens::default();
                let _ = std::fs::remove_file(&self.store);
                err(EXPIRED)
            }
        }
    }

    fn save(&self, tokens: &Tokens) -> io::Result<()> {
        let saved = Saved {
            client_id: self.client_id.clone(),
            refresh_token: tokens.refresh.clone().unwrap_or_default(),
        };
        secret::save(&self.store, &serde_json::to_vec(&saved)?)
    }
}

type Explain = fn(u16, &str) -> Option<&'static str>;

#[derive(Clone, Copy, PartialEq)]
enum Method {
    Get,
    Put,
    Delete,
}

fn slow_down<T>(wait: Duration) -> Result<T> {
    let seconds = wait.as_secs().max(1);
    let wait = match seconds {
        1 => "a second".to_owned(),
        2..=90 => format!("{seconds} seconds"),
        91..=5400 => format!("{} minutes", seconds.div_ceil(60)),
        _ => format!("{} hours", seconds.div_ceil(3600)),
    };
    err(format!(
        "Spotify is getting too many requests. Try again in {wait}."
    ))
}

fn problem(status: u16, detail: &str) -> String {
    let detail = detail.to_ascii_lowercase();
    match status {
        401 => EXPIRED.into(),
        403 if detail.contains("premium") => {
            "Spotify needs the account that owns your Client ID to have Premium.".into()
        }
        403 if detail.contains("scope") => {
            "Nightjar needs a new permission. Connect Spotify again in Settings.".into()
        }
        403 if detail.contains("registered") || detail.contains("developer") => {
            "Your Spotify account isn't on your app's user list. Add it under User Management on \
             developer.spotify.com."
                .into()
        }
        403 => "Spotify doesn't allow this for your account.".into(),
        404 => "Spotify can't find this. It may have been removed.".into(),
        500.. => "Spotify has a problem right now. Try again later.".into(),
        _ => format!("Spotify didn't accept this (error {status})."),
    }
}

enum Granted {
    Yes {
        access: String,
        until: Instant,
        refresh: Option<String>,
    },
    Expired,
}

fn ask_token(endpoints: &Endpoints, form: &[(&str, &str)]) -> Result<Granted> {
    let url = format!("{}/api/token", endpoints.accounts);
    let request = agent()
        .post(&url)
        .config()
        .timeout_global(Some(Duration::from_secs(30)))
        .build();
    let response = request
        .send_form(form.iter().copied())
        .map_err(|e| unreachable("Spotify", &e))?;
    let status = response.status().as_u16();
    let body = read_body(response, 64 * 1024, "Spotify")?;
    let answer: Value = serde_json::from_slice(&body).unwrap_or_default();
    let access = answer.text("/access_token");
    if status == 200 && !access.is_empty() {
        let lifetime = answer
            .number("/expires_in")
            .unwrap_or(3600.0)
            .clamp(0.0, 86_400.0);
        // Renewed a minute early, so that no request leaves with a token that's about to end.
        let lifetime = Duration::from_secs_f64((lifetime - 60.0).max(0.0));
        return Ok(Granted::Yes {
            access: access.to_owned(),
            until: Instant::now() + lifetime,
            refresh: Some(answer.text("/refresh_token"))
                .filter(|token| !token.is_empty())
                .map(str::to_owned),
        });
    }
    match (status, answer.text("/error")) {
        (_, "invalid_grant") => Ok(Granted::Expired),
        (_, "invalid_client") => err(
            "Spotify doesn't know this Client ID. Check it on developer.spotify.com and connect again.",
        ),
        (429 | 500.., _) => err("Spotify has a problem right now. Try again later."),
        _ => err(format!(
            "Spotify didn't accept the sign-in (error {status})."
        )),
    }
}

struct Login {
    endpoints: Endpoints,
    listener: TcpListener,
    timeout: Duration,
}

impl Login {
    fn run(
        self,
        client_id: &str,
        store: PathBuf,
        open: &dyn Fn(&str),
        cancel: &AtomicBool,
    ) -> Result<Client> {
        let broken = |_| Error("Nightjar couldn't start the Spotify sign-in. Try again.".into());
        let verifier = URL_SAFE_NO_PAD.encode(random::<64>().map_err(broken)?);
        let state = URL_SAFE_NO_PAD.encode(random::<24>().map_err(broken)?);
        self.listener.set_nonblocking(true).map_err(broken)?;
        let port = self.listener.local_addr().map_err(broken)?.port();
        let redirect = REDIRECT_URI.replace(&PORT.to_string(), &port.to_string());
        open(&format!(
            "{}/authorize?response_type=code&client_id={client_id}&scope={}&redirect_uri={}\
             &state={state}&code_challenge_method=S256&code_challenge={}",
            self.endpoints.accounts,
            encode(SCOPES),
            encode(&redirect),
            challenge(&verifier),
        ));

        let code = self.wait_for_code(&state, cancel)?;
        drop(self.listener);
        let form = [
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", &redirect),
            ("client_id", client_id),
            ("code_verifier", &verifier),
        ];
        let Granted::Yes {
            access,
            until,
            refresh: Some(refresh),
        } = ask_token(&self.endpoints, &form)?
        else {
            return err("The Spotify sign-in didn't work. Try again.");
        };
        let tokens = Tokens {
            refresh: Some(refresh),
            access: Some((access, until)),
        };
        let client = Client::new(self.endpoints, client_id.to_owned(), store, tokens);
        // Shows right away when the account isn't allowed to use this Client ID.
        client.name()?;
        client.save(&lock(&client.tokens)).map_err(|_| {
            Error(
                "Nightjar couldn't save the Spotify sign-in. Check that the disk isn't full."
                    .into(),
            )
        })?;
        Ok(client)
    }

    fn wait_for_code(&self, state: &str, cancel: &AtomicBool) -> Result<String> {
        let end = Instant::now() + self.timeout;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return err("The Spotify sign-in was cancelled.");
            }
            if Instant::now() >= end {
                return err("The Spotify sign-in took too long. Try again.");
            }
            let Ok((stream, _)) = self.listener.accept() else {
                sleep(Duration::from_millis(50));
                continue;
            };
            // Browsers also open connections that they never use, or ask for an icon.
            if let Ok(Some(answer)) = answer_browser(stream, state) {
                return answer;
            }
        }
    }
}

fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier))
}

/// `None` for requests that aren't the answer to this sign-in.
fn answer_browser(stream: TcpStream, state: &str) -> io::Result<Option<Result<String>>> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    let mut reader = BufReader::new((&stream).take(16 * 1024));
    let mut line = String::new();
    reader.read_line(&mut line)?;
    // Reads the rest too, because closing early can lose the reply.
    let mut header = String::new();
    while reader.read_line(&mut header).is_ok_and(|n| n > 2) {
        header.clear();
    }

    let target = line
        .strip_prefix("GET ")
        .and_then(|l| l.split(' ').next())
        .unwrap_or_default();
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let value = |name: &str| {
        let pairs = query.split('&').filter_map(|pair| pair.split_once('='));
        pairs
            .clone()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| net::decode(v))
    };
    if path != "/callback" {
        reply(&stream, "404 Not Found", "There's nothing here.")?;
        return Ok(None);
    }
    if value("state").as_deref() != Some(state) {
        reply(
            &stream,
            "400 Bad Request",
            "This sign-in is out of date. Start again in Nightjar.",
        )?;
        return Ok(None);
    }
    // The answer counts even when the browser doesn't wait for the page.
    match (value("code"), value("error")) {
        (Some(code), None) => {
            let _ = reply(
                &stream,
                "200 OK",
                "Done. You can close this tab and go back to Nightjar.",
            );
            Ok(Some(Ok(code)))
        }
        (_, error) => {
            let _ = reply(
                &stream,
                "200 OK",
                "Nightjar isn't connected. You can close this tab.",
            );
            Ok(Some(err(if error.as_deref() == Some("access_denied") {
                "You didn't allow Nightjar to use Spotify. Connect again if you change your mind."
            } else {
                "Spotify didn't finish the sign-in. Check the Client ID and the redirect address, then try again."
            })))
        }
    }
}

fn reply(mut stream: &TcpStream, status: &str, text: &str) -> io::Result<()> {
    let page = format!(
        "<!doctype html><meta charset=utf-8><title>Nightjar</title>\
         <body style=\"font:18px system-ui;margin:20vh auto;max-width:28em;text-align:center\">{text}"
    );
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{page}",
        page.len()
    )
}

/// The id in a URI such as `spotify:album:<id>`, checked so that it's safe in an address.
fn id_of<'a>(uri: &'a str, kind: &str) -> Result<&'a str> {
    uri.strip_prefix("spotify:")
        .and_then(|rest| rest.strip_prefix(kind)?.strip_prefix(':'))
        .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric()))
        .ok_or_else(|| Error("Spotify can't find this. It may have been removed.".into()))
}

fn likeable(uri: &str) -> Result<&str> {
    if id_of(uri, "track").is_ok() || id_of(uri, "album").is_ok() {
        Ok(uri)
    } else {
        err("Only songs and albums from Spotify can be liked.")
    }
}

fn names(list: &[Value]) -> String {
    let names: Vec<&str> = list
        .iter()
        .map(|a| a.text("/name"))
        .filter(|n| !n.is_empty())
        .collect();
    names.join(", ")
}

/// The biggest picture, which works for lists and the big player.
fn image(images: &[Value]) -> Option<Art> {
    let width = |image: &Value| image.number("/width").unwrap_or(0.0) as i64;
    let mut best: Option<&Value> = None;
    for image in images.iter().filter(|i| i.text("/url").starts_with("http")) {
        if best.is_none_or(|b| width(image) > width(b)) {
            best = Some(image);
        }
    }
    Some(Art::Url(best?.text("/url").to_owned()))
}

/// The song in a row of a playlist, the liked songs or the history. Since 2026 it's `item`,
/// and `track` may only be a yes or no.
fn row_track(row: &Value) -> Option<Track> {
    if row.flag("/is_local") == Some(true) {
        return None;
    }
    let song = ["item", "track"]
        .iter()
        .find_map(|name| row.get(name).filter(|v| v.is_object()))?;
    track(song, None)
}

/// `album` is given for the songs of an album, which come without it.
fn track(song: &Value, album: Option<&Value>) -> Option<Track> {
    let uri = song.text("/uri");
    let title = song.text("/name");
    let unusable = song.flag("/is_local") == Some(true) || song.flag("/is_playable") == Some(false);
    if id_of(uri, "track").is_err() || title.is_empty() || unusable {
        return None;
    }
    let album = song.get("album").filter(|a| a.is_object()).or(album);
    Some(Track {
        id: uri.to_owned(),
        source: Source::Spotify,
        title: title.to_owned(),
        artist: names(song.list("/artists")),
        album: album.map_or("", |a| a.text("/name")).to_owned(),
        duration_ms: song.number("/duration_ms").unwrap_or(0.0).max(0.0) as u64,
        art: album.and_then(|a| image(a.list("/images"))),
        media: uri.to_owned(),
        track_no: song.number("/track_number").unwrap_or(0.0) as u32,
        explicit: song.flag("/explicit") == Some(true),
    })
}

fn collection(value: &Value, kind: CollectionKind, subtitle: String) -> Option<Collection> {
    let uri = value.text("/uri");
    let title = value.text("/name");
    if !uri.starts_with("spotify:") || title.is_empty() {
        return None;
    }
    Some(Collection {
        id: uri.to_owned(),
        source: Source::Spotify,
        kind,
        title: title.to_owned(),
        subtitle,
        art: image(value.list("/images")),
        count: None,
        listable: true,
    })
}

fn playlist(value: &Value) -> Option<Collection> {
    let owner = match value.text("/owner/display_name") {
        "" => value.text("/owner/id"),
        name => name,
    };
    let mut out = collection(value, CollectionKind::Playlist, owner.to_owned())?;
    let total = value
        .number("/items/total")
        .or_else(|| value.number("/tracks/total"));
    out.count = total.map(|n| n as u32);
    out.listable = is_listable(value);
    Some(out)
}

/// Only Spotify's own playlists stay closed, per the December 2026 Web API changelog
/// (<https://developer.spotify.com/documentation/web-api/references/changes/december-2026>).
fn is_listable(playlist: &Value) -> bool {
    playlist.text("/owner/id") != "spotify" || playlist.flag("/collaborative") == Some(true)
}

fn album(value: &Value) -> Option<Collection> {
    let mut out = collection(value, CollectionKind::Album, names(value.list("/artists")))?;
    out.count = value.number("/total_tracks").map(|n| n as u32);
    Some(out)
}

fn artist(value: &Value) -> Option<Collection> {
    collection(value, CollectionKind::Artist, "Artist".into())
}

#[cfg(test)]
mod tests;
