# nj-sources: the functions the window calls

library
  pub fn scan(folders: &[PathBuf], cache: &Path, progress: &dyn Fn(usize)) -> Vec<Track>
  pub fn load_cached(cache: &Path) -> Vec<Track>
  pub fn embedded_art(path: &Path) -> Option<Vec<u8>>          // picture bytes
lyrics
  pub fn find(track: &Track, cache_dir: &Path) -> Result<Option<Lyrics>>   // .lrc next to the file, tags, then lrclib.net
  pub fn parse_lrc(text: &str, duration_ms: u64) -> Lyrics
net
  pub fn get_bytes(url: &str, max: usize) -> Result<Vec<u8>>
audius
  pub fn trending() -> Result<Vec<Track>>
  pub fn search(query: &str) -> Result<Vec<Track>>
radio
  pub fn popular(country: Option<&str>) -> Result<Vec<Track>>   // ISO 3166-1 alpha-2, None = worldwide
  pub fn search(query: &str) -> Result<Vec<Track>>
secret
  pub fn save(path: &Path, plain: &[u8]) -> io::Result<()>      // DPAPI on Windows, 0600 file elsewhere
  pub fn load(path: &Path) -> Option<Vec<u8>>
spotify  (Web API, the person's own Client ID, Authorization Code + PKCE)
  pub const REDIRECT_URI: &str = "http://127.0.0.1:43821/callback";
  pub struct Client  (Send + Sync, share in Arc)
  Client::restore(store: PathBuf) -> Option<Client>             // no network
  Client::login(client_id: &str, store: PathBuf, open: &dyn Fn(&str), cancel: &AtomicBool) -> Result<Client>
  client.logout()
  client.name(&self) -> Result<String>
  client.playlists() -> Result<Vec<Collection>>
  client.albums() -> Result<Vec<Collection>>
  client.liked(offset: u32) -> Result<(Vec<Track>, u32)>        // 50 a page, total
  client.recent() -> Result<Vec<Track>>
  client.top_tracks() -> Result<Vec<Track>>
  client.top_artists() -> Result<Vec<Collection>>
  client.tracks(collection: &Collection) -> Result<Vec<Track>>  // all pages, playlist/album
  client.artist_albums(artist_uri: &str) -> Result<Vec<Collection>>
  client.search(query: &str) -> Result<Found { tracks: Vec<Track>, albums, artists, playlists: Vec<Collection> }>
  client.is_liked(uri: &str) -> Result<bool>
  client.set_liked(uri: &str, liked: bool) -> Result<()>
soloist  (Spotify's own headless player)
  pub fn install(dir: &Path, progress: &dyn Fn(u64, Option<u64>)) -> Result<PathBuf>  // downloads from Spotify, returns the program's path
  pub fn save_key(exe: &Path, data_dir: &Path, key: &str) -> Result<()>               // `setup-api-key` through stdin
  pub struct Soloist                                                                   // methods below never block
  Soloist::start(exe: PathBuf, data_dir: PathBuf, cache_dir: PathBuf, wake: Arc<dyn Fn()+Send+Sync>) -> Soloist
  s.snapshot() -> Snapshot { phase: Phase, playing, buffering: bool, position_ms: u64 /*interpolated*/, duration_ms: u64, uri: String, track: Option<Track>, volume: u8, quality: String, queued: bool }
  Phase { Starting, NeedsPairing, Ready, Expired, Failed(String) }
  s.play(uri: &str) / resume() / pause() / next() / previous() / seek(ms) / set_volume(0..=100) / queue(uri)
  s.events() -> Vec<Event>    // TrackChanged { uri }, Stopped, Error(String)
  Drop stops the process.
