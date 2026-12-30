//! Audius, a free music service whose artists share full songs.

use crate::json::Json;
use crate::{Result, net};
use nj_core::{Art, Source, Track};
use serde_json::Value;

const BASE: &str = "https://api.audius.co/v1";
const APP: (&str, &str) = ("app_name", "Nightjar");

pub fn trending() -> Result<Vec<Track>> {
    trending_at(BASE)
}

pub fn search(query: &str) -> Result<Vec<Track>> {
    search_at(BASE, query)
}

fn trending_at(base: &str) -> Result<Vec<Track>> {
    let answer = ask(&format!("{base}/tracks/trending"), &[APP])?;
    Ok(tracks(&answer))
}

fn search_at(base: &str, query: &str) -> Result<Vec<Track>> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let answer = ask(&format!("{base}/tracks/search"), &[("query", query), APP])?;
    Ok(tracks(&answer))
}

/// Audius has slow spells in which a question is often answered the second time.
fn ask(url: &str, query: &[(&str, &str)]) -> Result<Value> {
    net::get_json(url, query).or_else(|_| net::get_json(url, query))
}

fn tracks(answer: &Value) -> Vec<Track> {
    answer.list("/data").iter().filter_map(track).collect()
}

fn track(song: &Value) -> Option<Track> {
    let id = song.text("/id");
    let title = song.text("/title");
    let known_id = !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric());
    if !known_id || title.is_empty() || !playable(song) {
        return None;
    }
    let artist = match song.text("/user/name") {
        "" => song.text("/user/handle"),
        name => name,
    };
    let art = ["/artwork/480x480", "/artwork/1000x1000", "/artwork/150x150"]
        .iter()
        .map(|size| song.text(size))
        .find(|url| url.starts_with("http"))
        .map(|url| Art::Url(url.to_owned()));
    Some(Track {
        id: format!("audius:{id}"),
        source: Source::Audius,
        title: title.to_owned(),
        artist: artist.to_owned(),
        album: String::new(),
        duration_ms: (song.number("/duration").unwrap_or(0.0).max(0.0) * 1000.0) as u64,
        art,
        media: format!("{BASE}/tracks/{id}/stream?app_name=Nightjar"),
        track_no: 0,
        explicit: false,
    })
}

fn playable(song: &Value) -> bool {
    let is = |field| song.flag(field) == Some(true);
    let is_not = |field| song.flag(field) == Some(false);
    let conditions = song.get("stream_conditions").is_some_and(|c| !c.is_null());
    !is("/is_stream_gated")
        && !conditions
        && !is("/is_delete")
        && !is("/user/is_deactivated")
        && !is_not("/is_streamable")
        && !is_not("/is_available")
        && !is_not("/access/stream")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Reply, Server};
    use serde_json::json;

    #[test]
    fn keeps_only_songs_that_play() {
        let server = Server::start(|_| {
            Reply::json(json!({"data": [
                {"id": "D7KyD", "title": "Paradise", "duration": 215,
                 "artwork": {"150x150": "https://a/150.jpg", "480x480": "https://a/480.jpg"},
                 "user": {"name": "Ada", "handle": "ada"}, "is_streamable": true,
                 "is_stream_gated": false, "stream_conditions": null},
                {"id": "bare1", "title": "Bare", "artwork": null, "user": {"handle": "bo"}},
                {"id": "g1", "title": "Gated", "is_stream_gated": true},
                {"id": "g2", "title": "Paid", "stream_conditions": {"usdc_purchase": {}}},
                {"id": "x1", "title": "Deleted", "is_delete": true},
                {"id": "x2", "title": "Off", "is_streamable": false},
                {"id": "../x", "title": "Odd id"},
                {"id": 5, "title": null},
                null, 3
            ]}))
        });
        let found = search_at(&server.url(""), "night & day").unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].id, "audius:D7KyD");
        assert_eq!(found[0].duration_ms, 215_000);
        assert_eq!(found[0].art, Some(Art::Url("https://a/480.jpg".into())));
        assert_eq!(
            found[0].media,
            "https://api.audius.co/v1/tracks/D7KyD/stream?app_name=Nightjar"
        );
        assert_eq!((found[1].artist.as_str(), &found[1].art), ("bo", &None));

        let request = &server.requests()[0];
        assert_eq!(request.path, "/tracks/search");
        assert_eq!(request.param("query").unwrap(), "night & day");
        assert_eq!(request.param("app_name").unwrap(), "Nightjar");
    }

    #[test]
    fn odd_answers_do_not_break_it() {
        let server = Server::start(|request| match request.path.as_str() {
            "/a/tracks/trending" => Reply::json(json!({"data": null})),
            "/b/tracks/trending" => Reply::new(200, "<html>"),
            _ => Reply::new(503, ""),
        });
        assert_eq!(trending_at(&server.url("/a")).unwrap(), []);
        assert!(trending_at(&server.url("/b")).is_err());
        assert!(
            trending_at(&server.url("/c"))
                .unwrap_err()
                .0
                .contains("503")
        );
        assert_eq!(search_at("http://127.0.0.1:1", "  ").unwrap(), []);
    }

    #[test]
    #[ignore = "needs the internet"]
    fn live_audius() {
        assert!(!trending().unwrap().is_empty());
        assert!(!search("lofi").unwrap().is_empty());
    }
}
