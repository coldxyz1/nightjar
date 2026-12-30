# Nightjar

A light music player for Windows, written in Rust. It plays your own files with Spotify Premium, or with Audius and internet radio, and has full-screen scenes to watch while you listen.

It draws everything itself instead of running a web browser inside. With its window open it takes about 35 MB of memory. While it plays Spotify, Nightjar and Spotify's own player take about 60 MB together. The whole program is one 10 MB file.

![Home](docs/pictures/home.webp)

| | |
| --- | --- |
| ![Lyrics](docs/pictures/lyrics.webp) | ![Full-screen turntable](docs/pictures/turntable.webp) |

## Download

Get **Nightjar.exe** from the [releases page](https://github.com/coldxyz1/nightjar/releases) and open it. There's nothing to install. You need 64-bit Windows 10 or 11.

The program isn't signed, so Windows may say it protected your PC. Click **More info**, then **Run anyway**.

If something doesn't work, [tell us](https://github.com/coldxyz1/nightjar/issues). Nightjar updates itself from this page. You can turn that off in Settings → About.

## What it plays

| | |
| --- | --- |
| **Your own files** | MP3, FLAC, M4A, AAC, OGG, Opus and WAV, from any folders you pick |
| **Spotify** | Your playlists, albums, liked songs and search. Needs Premium |
| **Audius** | Full songs that independent artists share for free. No account |
| **Radio** | Thousands of live stations from [radio-browser.info](https://www.radio-browser.info) |

Spotify's rules don't let an app mix it with other streaming services. So while Spotify is connected, Audius and radio step aside, and they come back when you disconnect it. Your own files are always there.

For your own files, Audius and radio there's also an equalizer, crossfade and playing without gaps.

## What else it does

- **Eight player looks**, from vinyl and cassette to a paper print, and **sixteen full-screen scenes**
- **Lyrics that light up word by word**, in four styles, for your own files and Audius
- **Nightbook**, your year in music, made from the files, Audius songs and stations you play here. It never leaves your computer
- **Colours from the cover** or your own, and a setting for less motion
- A mini player, a sleep timer, and a quick search with Ctrl+K

![Nightbook](docs/pictures/nightbook.webp)

## Setting up Spotify

Nightjar only uses Spotify's own, official ways in: its Web API for your library, and Soloist, the player Spotify makes for other apps. So it asks you for a few things once. Settings → Spotify shows each step.

1. **Your library.** On [Spotify's dashboard](https://developer.spotify.com/dashboard), create an app. Paste `http://127.0.0.1:43821/callback` as its Redirect URI, press Add, and save. Copy the Client ID into Nightjar and sign in.
2. **The player.** Press Download. It comes straight from Spotify.
3. **The player's key.** Create a "Soloist API Key" on the same dashboard and paste it in. Nightjar hands it to Soloist and doesn't keep it.
4. **Pairing.** Open the Spotify app, tap the device icon and pick "Nightjar".

The Spotify app is only needed for the pairing, once, and the one on your phone will do.

Spotify doesn't allow other apps to play for free accounts, to show lyrics next to its songs, or to count what you play there. So those things don't work with Spotify songs.

## Keys

| | |
| --- | --- |
| Space | Play or pause |
| ← → | Back or forward in the song |
| Ctrl+← Ctrl+→ | Previous or next song |
| M | Mute |
| L | Lyrics |
| F, F11 | Full screen |
| Ctrl+K | Search |

The media keys on your keyboard work too.

## Your data

There are no accounts, ads or tracking. Settings and your listening history stay on your computer, and your Spotify sign-in is stored encrypted with Windows' own protection. Disconnecting Spotify in Settings removes that sign-in from your computer. To find lyrics for your own files and Audius songs, the title, artist, album and length go to [lrclib.net](https://lrclib.net). To find updates, it asks GitHub for the newest version every few hours.

## Build it

You need [Rust](https://rustup.rs).

```sh
git clone https://github.com/coldxyz1/nightjar
cd nightjar
cargo run --release
```

To look around with made-up songs, without an account or any music:

```sh
cargo run --release -- --demo
```

## License

[MIT](LICENSE). The work of others that it's built with is listed in [THIRD-PARTY.txt](THIRD-PARTY.txt).

Nightjar isn't made by, or connected to, Spotify or Audius.
