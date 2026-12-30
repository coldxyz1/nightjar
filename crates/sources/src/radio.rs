//! Internet radio stations from the community list at radio-browser.info.

use crate::json::Json;
use crate::{Error, Result, net};
use nj_core::{Art, Source, Track};
use serde_json::Value;
use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};

const SERVERS: [&str; 5] = [
    "https://all.api.radio-browser.info",
    "https://de1.api.radio-browser.info",
    "https://de2.api.radio-browser.info",
    "https://nl1.api.radio-browser.info",
    "https://at1.api.radio-browser.info",
];
const CODECS: [&str; 6] = ["MP3", "AAC", "AAC+", "OGG", "VORBIS", "FLAC"];
const BEST_FIRST: [(&str, &str); 3] = [
    ("order", "clickcount"),
    ("reverse", "true"),
    ("hidebroken", "true"),
];

/// `country` is an ISO 3166-1 alpha-2 code such as "HU". `None` means worldwide.
pub fn popular(country: Option<&str>) -> Result<Vec<Track>> {
    popular_at(&SERVERS, country)
}

pub fn search(query: &str) -> Result<Vec<Track>> {
    search_at(&SERVERS, query)
}

fn popular_at(servers: &[&str], country: Option<&str>) -> Result<Vec<Track>> {
    let country = country
        .map(|code| code.trim().to_ascii_uppercase())
        .filter(|code| code.len() == 2 && code.bytes().all(|b| b.is_ascii_uppercase()));
    match country {
        Some(code) => {
            let path = format!("/json/stations/bycountrycodeexact/{code}");
            stations(
                servers,
                &path,
                &[&BEST_FIRST[..], &[("limit", "60")]].concat(),
            )
        }
        None => {
            let query = [("limit", "100"), ("hidebroken", "true")];
            stations(servers, "/json/stations/topclick", &query)
        }
    }
}

fn search_at(servers: &[&str], query: &str) -> Result<Vec<Track>> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let params = [&[("name", query), ("limit", "100")], &BEST_FIRST[..]].concat();
    stations(servers, "/json/stations/search", &params)
}

fn stations(servers: &[&str], path: &str, query: &[(&str, &str)]) -> Result<Vec<Track>> {
    static LAST_GOOD: AtomicUsize = AtomicUsize::new(0);
    let first = LAST_GOOD.load(Ordering::Relaxed);
    for turn in 0..servers.len() {
        let index = (first + turn) % servers.len();
        let answer = net::get_json(&format!("{}{path}", servers[index]), query);
        if let Ok(Value::Array(list)) = answer {
            LAST_GOOD.store(index, Ordering::Relaxed);
            let mut seen = HashSet::new();
            return Ok(list
                .iter()
                .filter_map(station)
                .filter(|station| seen.insert(station.media.clone()))
                .collect());
        }
    }
    Err(Error(
        "Couldn't reach the radio list. Check your internet connection.".into(),
    ))
}

fn station(station: &Value) -> Option<Track> {
    let id = station.text("/stationuuid");
    let title = station.text("/name");
    let url = match station.text("/url_resolved") {
        "" => station.text("/url"),
        resolved => resolved,
    };
    let codec = station.text("/codec").to_ascii_uppercase();
    let playable = url.starts_with("http")
        && station.flag("/hls") != Some(true)
        && CODECS.contains(&codec.as_str());
    if id.is_empty() || title.is_empty() || !playable {
        return None;
    }
    let tags: Vec<&str> = station
        .text("/tags")
        .split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .take(3)
        .collect();
    let icon = station.text("/favicon");
    Some(Track {
        id: format!("radio:{id}"),
        source: Source::Radio,
        title: title.to_owned(),
        artist: station.text("/country").to_owned(),
        album: tags.join(", "),
        duration_ms: 0,
        art: icon.starts_with("http").then(|| Art::Url(icon.to_owned())),
        media: url.to_owned(),
        track_no: 0,
        explicit: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Reply, Server};
    use serde_json::json;

    #[test]
    fn skips_stations_the_engine_cannot_play() {
        let good = Server::start(|_| {
            Reply::json(json!([
                {"stationuuid": "u1", "name": " Radio One ", "url_resolved": "http://s/1",
                 "favicon": "https://s/1.png", "tags": "pop,,rock, 80s,news", "country": "Hungary",
                 "codec": "MP3", "bitrate": 128, "hls": 0},
                {"stationuuid": "u2", "name": "HLS", "url_resolved": "http://s/2", "codec": "AAC", "hls": 1},
                {"stationuuid": "u3", "name": "Video", "url_resolved": "http://s/3", "codec": "AAC,H.264"},
                {"stationuuid": "u4", "name": "Plus", "url": "http://s/4", "url_resolved": "", "codec": "aac+"},
                {"stationuuid": "u5", "name": "Same", "url_resolved": "http://s/1", "codec": "MP3"},
                {"stationuuid": "u6", "name": "No address", "codec": "MP3"}
            ]))
        });
        let broken = Server::start(|_| Reply::new(502, ""));
        let (bad, ok) = (broken.url(""), good.url(""));
        let list = popular_at(&[&bad, &ok], Some("hu")).unwrap();
        assert_eq!(
            list.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(),
            ["Radio One", "Plus"]
        );
        assert_eq!(list[0].id, "radio:u1");
        assert_eq!(list[0].artist, "Hungary");
        assert_eq!(list[0].album, "pop, rock, 80s");
        assert_eq!(list[1].media, "http://s/4");
        let request = &good.requests()[0];
        assert_eq!(request.path, "/json/stations/bycountrycodeexact/HU");
        assert_eq!(request.param("limit").unwrap(), "60");

        search_at(&[&ok], "jazz fm").unwrap();
        assert_eq!(good.requests()[1].param("name").unwrap(), "jazz fm");
        popular_at(&[&ok], Some("../x")).unwrap();
        assert_eq!(good.requests()[2].path, "/json/stations/topclick");
        assert!(popular_at(&[&bad], None).is_err());
    }

    #[test]
    #[ignore = "needs the internet"]
    fn live_radio_browser() {
        assert!(!popular(None).unwrap().is_empty());
        assert!(!popular(Some("HU")).unwrap().is_empty());
        assert!(!search("jazz").unwrap().is_empty());
    }
}
