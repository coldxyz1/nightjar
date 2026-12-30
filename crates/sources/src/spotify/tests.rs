use super::*;
use crate::testing::{Reply, Request, Server, TempDir};
use serde_json::json;
use std::sync::Arc;

const ID: &str = "0123456789abcdef0123456789abcdef";

fn endpoints(server: &Server) -> Endpoints {
    Endpoints {
        api: server.url("/v1"),
        accounts: server.url(""),
    }
}

fn granted(access: &str, refresh: Option<&str>) -> Reply {
    Reply::json(
        json!({"access_token": access, "token_type": "Bearer", "expires_in": 3600,
        "refresh_token": refresh, "scope": "user-read-private"}),
    )
}

/// A server that signs everyone in and passes the other requests on.
fn api(answer: impl Fn(&Request) -> Reply + Send + 'static) -> Server {
    Server::start(move |request| match request.path.as_str() {
        "/api/token" => granted("access", None),
        _ => answer(request),
    })
}

fn client(server: &Server, dir: &TempDir) -> Client {
    let store = dir.path().join("spotify");
    let tokens = Tokens {
        refresh: Some("refresh-1".into()),
        access: None,
    };
    let client = Client::new(endpoints(server), ID.into(), store, tokens);
    client.save(&lock(&client.tokens)).unwrap();
    client
}

fn saved_token(dir: &TempDir) -> Option<String> {
    let bytes = secret::load(&dir.path().join("spotify"))?;
    Some(
        serde_json::from_slice::<Saved>(&bytes)
            .unwrap()
            .refresh_token,
    )
}

fn song(id: &str) -> Value {
    json!({"type": "track", "uri": format!("spotify:track:{id}"), "id": id, "name": format!("Song {id}"),
        "duration_ms": 1000, "track_number": 3, "explicit": true,
        "artists": [{"name": "Ada"}, {"name": "Bo"}],
        "album": {"name": "Nights", "images": [
            {"url": "https://i/64", "width": 64}, {"url": "https://i/640", "width": 640},
            {"url": "https://i/300", "width": 300}]}})
}

fn ids(tracks: &[Track]) -> Vec<&str> {
    tracks
        .iter()
        .map(|t| t.id.rsplit(':').next().unwrap())
        .collect()
}

fn open_collection(kind: CollectionKind, id: &str) -> Collection {
    Collection {
        id: id.into(),
        source: Source::Spotify,
        kind,
        title: "x".into(),
        subtitle: String::new(),
        art: None,
        count: None,
        listable: true,
    }
}

#[test]
fn the_challenge_matches_rfc_7636() {
    assert_eq!(
        challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    );
}

fn visit(address: &str, target: &str) -> String {
    let mut stream = TcpStream::connect(address).unwrap();
    write!(
        stream,
        "GET {target} HTTP/1.1\r\nHost: {address}\r\nAccept: text/html\r\n\r\n"
    )
    .unwrap();
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer);
    answer
}

fn query_value(url: &str, name: &str) -> String {
    let query = url.split_once('?').unwrap().1;
    let pair = query
        .split('&')
        .filter_map(|p| p.split_once('='))
        .find(|(n, _)| *n == name);
    net::decode(pair.unwrap().1)
}

fn try_login(
    server: &Server,
    dir: &TempDir,
    timeout: Duration,
    browser: fn(&str, &str),
) -> Result<Client> {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let login = Login {
        endpoints: endpoints(server),
        listener,
        timeout,
    };
    let open = |url: &str| {
        let (url, address) = (url.to_owned(), address.clone());
        std::thread::spawn(move || browser(&url, &address));
    };
    login.run(
        ID,
        dir.path().join("spotify"),
        &open,
        &AtomicBool::new(false),
    )
}

#[test]
fn signs_in_with_pkce() {
    let server = Server::start(|request| match request.path.as_str() {
        "/api/token" => granted("first", Some("refresh-1")),
        "/v1/me" => Reply::json(json!({"id": "ada1", "display_name": "Ada"})),
        _ => Reply::new(404, ""),
    });
    let dir = TempDir::new();
    let client = try_login(&server, &dir, Duration::from_secs(20), |url, address| {
        assert!(url.contains("/authorize?response_type=code"));
        assert_eq!(query_value(url, "code_challenge_method"), "S256");
        assert_eq!(
            query_value(url, "redirect_uri"),
            format!("http://{address}/callback")
        );
        assert_eq!(query_value(url, "scope").split(' ').count(), 8);
        let state = query_value(url, "state");
        // A connection that says nothing, an icon, and a forged answer don't end the sign-in.
        drop(TcpStream::connect(address).unwrap());
        assert!(visit(address, "/favicon.ico").contains("404"));
        assert!(visit(address, "/callback?code=evil&state=nope").contains("400"));
        let page = visit(
            address,
            &format!("/callback?code=good%2Fcode&state={state}"),
        );
        assert!(page.contains("200 OK") && page.contains("close this tab"));
    })
    .unwrap();
    assert_eq!(client.name().unwrap(), "Ada");
    let requests = server.requests();
    let form = &requests[0];
    assert_eq!(form.param("code").unwrap(), "good/code");
    assert_eq!(form.param("client_id").unwrap(), ID);
    assert!(form.param("code_verifier").unwrap().len() >= 43);
    assert_eq!(form.param("client_secret"), None);
    assert_eq!(requests[1].header("authorization"), "Bearer first");
    assert_eq!(requests.len(), 2);
    assert_eq!(saved_token(&dir).unwrap(), "refresh-1");

    let restored = Client::restore(dir.path().join("spotify")).unwrap();
    assert_eq!(restored.client_id, ID);
    client.logout();
    assert_eq!(client.name().unwrap_err().0, EXPIRED);
    assert!(Client::restore(dir.path().join("spotify")).is_none());
}

#[test]
fn a_sign_in_can_fail_in_plain_words() {
    let server = Server::start(|request| match request.path.as_str() {
        "/api/token" => granted("first", Some("refresh-1")),
        _ => Reply::new(
            403,
            r#"{"error":{"status":403,"message":"The user is not registered"}}"#,
        ),
    });
    let dir = TempDir::new();
    let long = Duration::from_secs(20);
    let message = |timeout, browser| try_login(&server, &dir, timeout, browser).err().unwrap().0;
    let denied = message(long, |url, address| {
        visit(
            address,
            &format!(
                "/callback?error=access_denied&state={}",
                query_value(url, "state")
            ),
        );
    });
    assert!(denied.contains("didn't allow"), "{denied}");
    let unlisted = message(long, |url, address| {
        visit(
            address,
            &format!("/callback?code=x&state={}", query_value(url, "state")),
        );
    });
    assert!(unlisted.contains("User Management"), "{unlisted}");
    assert_eq!(saved_token(&dir), None);
    assert!(message(Duration::from_millis(100), |_, _| ()).contains("too long"));

    let cancelled = Client::login(
        "nope",
        dir.path().join("s"),
        &|_| (),
        &AtomicBool::new(true),
    );
    assert!(cancelled.err().unwrap().0.contains("Client ID"));
}

#[test]
fn cancel_ends_the_wait() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let login = Login {
        endpoints: Endpoints::default(),
        listener,
        timeout: LOGIN_TIMEOUT,
    };
    let cancel = AtomicBool::new(false);
    let result = login.run(
        ID,
        PathBuf::from("unused"),
        &|_| cancel.store(true, Ordering::Relaxed),
        &cancel,
    );
    assert!(result.err().unwrap().0.contains("cancelled"));
}

#[test]
fn refresh_tokens_rotate_once_for_parallel_calls() {
    let server = Server::start(|request| {
        if request.path != "/api/token" {
            return Reply::json(json!({"items": [], "total": 0}));
        }
        match request.param("refresh_token").as_deref() {
            Some("refresh-1") => granted("second", Some("refresh-2")),
            _ => Reply::new(
                400,
                r#"{"error":"invalid_grant","error_description":"revoked"}"#,
            ),
        }
    });
    let dir = TempDir::new();
    let client = Arc::new(client(&server, &dir));
    let calls: Vec<_> = (0..4)
        .map(|_| {
            let client = client.clone();
            std::thread::spawn(move || client.recent().unwrap())
        })
        .collect();
    calls
        .into_iter()
        .for_each(|call| assert!(call.join().unwrap().is_empty()));
    assert_eq!(
        server
            .requests()
            .iter()
            .filter(|r| r.path == "/api/token")
            .count(),
        1
    );
    assert_eq!(saved_token(&dir).unwrap(), "refresh-2");

    lock(&client.tokens).access = None;
    assert_eq!(client.recent().unwrap_err().0, EXPIRED);
    assert_eq!(saved_token(&dir), None);
    let asked = server.requests().len();
    assert_eq!(client.recent().unwrap_err().0, EXPIRED);
    assert_eq!(server.requests().len(), asked);
}

#[test]
fn an_outage_keeps_the_sign_in() {
    let server = Server::start(|_| Reply::new(503, ""));
    let dir = TempDir::new();
    let client = client(&server, &dir);
    assert!(client.recent().unwrap_err().0.contains("problem right now"));
    assert_eq!(saved_token(&dir).unwrap(), "refresh-1");
}

#[test]
fn a_rejected_access_token_is_renewed_once() {
    let server = api(|_| Reply::new(401, r#"{"error":{"status":401,"message":"expired"}}"#));
    let dir = TempDir::new();
    let client = client(&server, &dir);
    assert_eq!(client.recent().unwrap_err().0, EXPIRED);
    let paths: Vec<_> = server.requests().iter().map(|r| r.path.clone()).collect();
    let call = "/v1/me/player/recently-played";
    assert_eq!(paths, ["/api/token", call, "/api/token", call]);
}

#[test]
fn waits_out_short_limits_and_reports_long_ones() {
    let count = AtomicBool::new(false);
    let server = api(move |request| {
        if request.path.ends_with("tracks") {
            return Reply::new(429, "").with("Retry-After", "600");
        }
        if count.swap(true, Ordering::SeqCst) {
            Reply::json(json!({"items": []}))
        } else {
            Reply::new(429, "").with("Retry-After", "1")
        }
    });
    let dir = TempDir::new();
    let client = client(&server, &dir);
    let start = Instant::now();
    client.recent().unwrap();
    assert!(start.elapsed() >= Duration::from_millis(900));
    let message = client.liked(0).unwrap_err().0;
    assert!(message.contains("10 minutes"), "{message}");
    let asked = server.requests().len();
    assert!(client.recent().is_err());
    assert_eq!(server.requests().len(), asked);
}

#[test]
fn playlists_in_old_and_new_shapes() {
    let server = api(|request| {
        if request.param("offset").unwrap() == "0" {
            Reply::json(json!({"total": 5, "next": "https://more", "items": [
                {"uri": "spotify:playlist:a", "name": "Mine", "owner": {"id": "ada1", "display_name": "Ada"},
                 "collaborative": false, "images": null, "items": {"total": 12}},
                null,
                {"uri": "spotify:playlist:b", "name": "Theirs", "owner": {"id": "bo"}, "tracks": {"total": 3}}
            ]}))
        } else {
            Reply::json(json!({"total": 5, "next": null, "items": [
                {"uri": "spotify:playlist:c", "name": "Editorial", "owner": {"id": "spotify", "display_name": "Spotify"},
                 "images": [{"url": "https://i/c", "width": null}]},
                {"uri": "spotify:playlist:d", "name": ""}
            ]}))
        }
    });
    let dir = TempDir::new();
    let lists = client(&server, &dir).playlists().unwrap();
    let short: Vec<_> = lists
        .iter()
        .map(|c| (c.title.as_str(), c.subtitle.as_str(), c.count, c.listable))
        .collect();
    assert_eq!(
        short,
        [
            ("Mine", "Ada", Some(12), true),
            ("Theirs", "bo", Some(3), true),
            ("Editorial", "Spotify", None, false)
        ]
    );
    assert_eq!(lists[2].art, Some(Art::Url("https://i/c".into())));
    assert_eq!(server.requests()[2].param("offset").unwrap(), "3");
}

#[test]
fn playlist_songs_skip_what_cannot_play() {
    let server = api(|request| match request.path.as_str() {
        "/v1/playlists/open/items" => Reply::json(json!({"next": null, "items": [
            {"is_local": false, "item": song("new"), "track": true},
            {"track": song("old")},
            {"item": null}, {"item": null, "track": false}, null,
            {"is_local": true, "item": {"uri": "spotify:local:x", "name": "Local"}},
            {"item": {"type": "episode", "uri": "spotify:episode:e", "name": "Talk"}}
        ]})),
        "/v1/playlists/closed/items" => {
            Reply::new(404, r#"{"error":{"status":404,"message":"Not found"}}"#)
        }
        _ => Reply::new(403, ""),
    });
    let dir = TempDir::new();
    let client = client(&server, &dir);
    let list = |id: &str| client.tracks(&open_collection(CollectionKind::Playlist, id));
    let tracks = list("spotify:playlist:open").unwrap();
    assert_eq!(ids(&tracks), ["new", "old"]);
    let first = &tracks[0];
    assert_eq!(
        (first.artist.as_str(), first.album.as_str()),
        ("Ada, Bo", "Nights")
    );
    assert_eq!(first.art, Some(Art::Url("https://i/640".into())));
    assert!(first.explicit && first.track_no == 3 && first.media == "spotify:track:new");
    assert_eq!(list("spotify:playlist:closed").unwrap_err().0, NOT_LISTED);
    assert_eq!(list("spotify:playlist:private").unwrap_err().0, NOT_LISTED);
    assert!(NOT_LISTED.contains("still play the whole playlist"));
    let asked = server.requests().len();
    assert!(list("spotify:playlist:../me").is_err());
    assert_eq!(server.requests().len(), asked);
}

#[test]
fn album_songs_get_the_album_and_its_cover() {
    let bare = |id: &str| {
        let mut song = song(id);
        song.as_object_mut().unwrap().remove("album");
        song
    };
    let server = api(move |request| match request.path.as_str() {
        "/v1/albums/al" => Reply::json(
            json!({"name": "Long", "images": [{"url": "https://i/al", "width": 640}],
            "tracks": {"next": "https://more", "items": [bare("one"), bare("two")]}}),
        ),
        "/v1/albums/al/tracks" => {
            assert_eq!(request.param("offset").unwrap(), "2");
            Reply::json(json!({"next": null, "items": [bare("three")]}))
        }
        _ => Reply::new(500, ""),
    });
    let dir = TempDir::new();
    let tracks = client(&server, &dir)
        .tracks(&open_collection(CollectionKind::Album, "spotify:album:al"))
        .unwrap();
    assert_eq!(ids(&tracks), ["one", "two", "three"]);
    assert!(tracks.iter().all(|t| t.album == "Long"));
    assert!(
        tracks
            .iter()
            .all(|t| t.art == Some(Art::Url("https://i/al".into())))
    );
}

#[test]
fn search_stays_within_ten_a_page() {
    let server = api(|request| {
        assert_eq!(request.param("limit").unwrap(), "10");
        if request.param("offset").as_deref() == Some("10") {
            return Reply::json(json!({"tracks": {"items": [song("one"), song("two")]}}));
        }
        Reply::json(json!({
            "tracks": {"items": [song("one"), null], "next": "https://more"},
            "albums": {"items": [{"uri": "spotify:album:x", "name": "Alb", "artists": [{"name": "Ada"}], "total_tracks": 9}]},
            "artists": {"items": [{"uri": "spotify:artist:x", "name": "Ada"}]},
            "playlists": {"items": [null, {"uri": "spotify:playlist:x", "name": "Mix", "owner": {"id": "spotify"}}]}
        }))
    });
    let dir = TempDir::new();
    let client = client(&server, &dir);
    let found = client.search(" ada & bo ").unwrap();
    assert_eq!(ids(&found.tracks), ["one", "two"]);
    assert_eq!(
        (found.albums[0].subtitle.as_str(), found.albums[0].count),
        ("Ada", Some(9))
    );
    assert_eq!(found.artists[0].kind, CollectionKind::Artist);
    assert_eq!(found.playlists.len(), 1);
    assert_eq!(server.requests()[1].param("q").unwrap(), "ada & bo");
}

#[test]
fn likes_use_the_library_addresses() {
    let server = api(|request| match request.method.as_str() {
        "GET" => Reply::json(json!([true])),
        _ => Reply::new(200, ""),
    });
    let dir = TempDir::new();
    let client = client(&server, &dir);
    assert!(client.is_liked("spotify:track:abc").unwrap());
    client.set_liked("spotify:track:abc", true).unwrap();
    client.set_liked("spotify:album:abc", false).unwrap();
    assert!(client.set_liked("spotify:artist:abc", true).is_err());
    let calls: Vec<_> = server.requests()[1..]
        .iter()
        .map(|r| (r.method.clone(), r.path.clone(), r.param("uris").unwrap()))
        .collect();
    let call = |method: &str, path: &str, uri: &str| (method.into(), path.into(), uri.into());
    assert_eq!(
        calls,
        [
            call("GET", "/v1/me/library/contains", "spotify:track:abc"),
            call("PUT", "/v1/me/library", "spotify:track:abc"),
            call("DELETE", "/v1/me/library", "spotify:album:abc")
        ]
    );
}

#[test]
fn artists_and_history() {
    let server = api(|request| match request.path.as_str() {
        "/v1/artists/ar/albums" => {
            assert_eq!(request.param("limit").unwrap(), "10");
            let album = json!({"uri": "spotify:album:x", "name": "Alb"});
            Reply::json(json!({"next": null, "items": [album, album]}))
        }
        "/v1/me/tracks" => Reply::json(json!({"total": 120, "items": [{"track": song("a")}]})),
        "/v1/me/top/tracks" => Reply::json(json!({"items": [song("a")]})),
        "/v1/me/top/artists" => {
            Reply::json(json!({"items": [{"uri": "spotify:artist:ar", "name": "Ada"}]}))
        }
        "/v1/me/albums" => Reply::json(
            json!({"items": [{"album": {"uri": "spotify:album:x", "name": "Alb"}}, {}]}),
        ),
        _ => Reply::json(
            json!({"items": [{"track": song("a")}, {"track": song("b")}, {"track": song("a")}]}),
        ),
    });
    let dir = TempDir::new();
    let client = client(&server, &dir);
    assert_eq!(client.artist_albums("spotify:artist:ar").unwrap().len(), 1);
    assert_eq!(client.liked(50).unwrap().1, 120);
    assert_eq!(ids(&client.recent().unwrap()), ["a", "b"]);
    assert_eq!(client.top_tracks().unwrap().len(), 1);
    assert_eq!(client.top_artists().unwrap()[0].title, "Ada");
    assert_eq!(client.albums().unwrap().len(), 1);
}

#[test]
fn links_lead_to_the_same_thing_on_spotify() {
    assert_eq!(super::link("spotify:track:4uLU6hMCjMI75M1A2tKUQC").as_deref(), Some("https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC"));
    for bad in ["", "C:\\music\\a.mp3", "spotify:track:", "spotify:local:a:b:c:1", "spotify:track:a/../b", "https://example.com"] {
        assert_eq!(super::link(bad), None, "{bad}");
    }
}
