//! Covers: found, shrunk to the size they're shown at, and forgotten when out of sight.

use crate::color::Mood;
use crate::jobs::Jobs;
use egui::{ColorImage, Context, TextureHandle, TextureId, TextureOptions};
use nj_core::Art;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::mpsc;

/// How much the covers may take in memory. More than a screenful at every size.
const LIMIT: usize = 9 << 20;
const DISK_LIMIT: u64 = 120 << 20;

enum Slot {
    Loading,
    Ready { texture: TextureHandle, seen: u64 },
    Missing,
}

/// The size that stands for the blurred picture. No real cover is asked for this small.
const BLURRED: u32 = 32;

struct Loaded {
    key: (Art, u32),
    picture: Option<(ColorImage, Mood)>,
}

pub struct Covers {
    slots: HashMap<(Art, u32), Slot>,
    moods: HashMap<Art, Mood>,
    jobs: Jobs,
    results: (mpsc::Sender<Loaded>, mpsc::Receiver<Loaded>),
    dir: PathBuf,
    frame: u64,
}

impl Covers {
    pub fn new(dir: PathBuf) -> Self {
        let jobs = Jobs::new("covers", 2, true);
        let d = dir.clone();
        jobs.run(move || tidy(&d));
        Self { slots: HashMap::new(), moods: HashMap::new(), jobs, results: mpsc::channel(), dir, frame: 0 }
    }

    /// Takes in what the workers finished. Call it once a frame.
    pub fn begin(&mut self, ctx: &Context) {
        self.frame += 1;
        while let Ok(l) = self.results.1.try_recv() {
            let slot = match l.picture {
                Some((image, mood)) => {
                    self.moods.insert(l.key.0.clone(), mood);
                    Slot::Ready { texture: ctx.load_texture("cover", image, TextureOptions::LINEAR), seen: self.frame }
                }
                None => Slot::Missing,
            };
            self.slots.insert(l.key, slot);
        }
        let size = |k: &(Art, u32)| (k.1 * k.1 * 4) as usize;
        let mut total: usize = self.slots.iter().filter(|s| matches!(s.1, Slot::Ready { .. })).map(|(k, _)| size(k)).sum();
        if total > LIMIT {
            let mut old: Vec<(u64, (Art, u32))> = self
                .slots
                .iter()
                .filter_map(|(k, s)| match s {
                    Slot::Ready { seen, .. } if seen + 3 < self.frame => Some((*seen, k.clone())),
                    _ => None,
                })
                .collect();
            old.sort_by_key(|o| o.0);
            for (_, k) in old {
                if total <= LIMIT * 3 / 4 {
                    break;
                }
                total -= size(&k);
                self.slots.remove(&k);
            }
        }
        if self.moods.len() > 600 {
            self.moods.clear();
        }
    }

    /// The cover, at least as sharp as it's shown at `points` wide. `None` until it has loaded.
    pub fn get(&mut self, ctx: &Context, art: &Art, points: f32) -> Option<TextureId> {
        let want = points * ctx.pixels_per_point();
        let px = [48, 96, 176, 320, 560].into_iter().find(|s| *s as f32 >= want * 0.9).unwrap_or(760);
        self.ask(ctx, art, px)
    }

    /// The cover as soft colour, for stretching over a whole window. Costs 4 KB.
    pub fn blurred(&mut self, ctx: &Context, art: &Art) -> Option<TextureId> {
        self.ask(ctx, art, BLURRED)
    }

    fn ask(&mut self, ctx: &Context, art: &Art, px: u32) -> Option<TextureId> {
        let key = (art.clone(), px);
        match self.slots.get_mut(&key) {
            Some(Slot::Ready { texture, seen }) => {
                *seen = self.frame;
                return Some(texture.id());
            }
            Some(Slot::Missing) => return None,
            Some(Slot::Loading) => {}
            None => {
                self.slots.insert(key.clone(), Slot::Loading);
                let (tx, ctx, dir) = (self.results.0.clone(), ctx.clone(), self.dir.clone());
                self.jobs.run(move || {
                    let picture = load(&key.0, key.1, &dir);
                    let _ = tx.send(Loaded { key, picture });
                    ctx.request_repaint();
                });
            }
        }
        if px == BLURRED {
            return None;
        }
        // Another size of the same picture is better than an empty square.
        for s in [96, 176, 320, 48, 560, 760] {
            if let Some(Slot::Ready { texture, seen }) = self.slots.get_mut(&(art.clone(), s)) {
                *seen = self.frame;
                return Some(texture.id());
            }
        }
        None
    }

    pub fn mood(&self, art: &Art) -> Option<Mood> {
        self.moods.get(art).copied()
    }

    /// The window is out of sight: keep nothing but the smallest covers.
    pub fn shrink(&mut self) {
        self.slots.retain(|k, s| matches!(s, Slot::Loading) || k.1 <= 48);
    }
}

fn load(art: &Art, px: u32, dir: &Path) -> Option<(ColorImage, Mood)> {
    let picture = match art {
        Art::Url(u) if u.starts_with("demo:") => {
            let s = px as usize;
            let rgba = crate::demo::cover(u[5..].parse().ok()?, s);
            image::RgbaImage::from_raw(px, px, rgba)?
        }
        art => {
            let bytes = match art {
                Art::Embedded(p) => nj_sources::library::embedded_art(p)?,
                Art::File(p) => {
                    if std::fs::metadata(p).ok()?.len() > 30 << 20 {
                        return None;
                    }
                    std::fs::read(p).ok()?
                }
                Art::Url(u) if u.starts_with("asset:") => crate::pictures::get(&u[6..])?.to_vec(),
                Art::Url(u) => fetch(u, dir)?,
            };
            let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(6000);
            limits.max_image_height = Some(6000);
            limits.max_alloc = Some(160 << 20);
            reader.limits(limits);
            let full = reader.decode().ok()?;
            let side = full.width().min(full.height());
            let square = full.crop_imm((full.width() - side) / 2, (full.height() - side) / 2, side, side);
            drop(full);
            if side > px * 2 {
                let half = square.thumbnail_exact(px * 2, px * 2);
                half.resize_exact(px, px, image::imageops::FilterType::Triangle).into_rgba8()
            } else {
                square.resize_exact(px, px, image::imageops::FilterType::CatmullRom).into_rgba8()
            }
        }
    };
    let small = image::imageops::thumbnail(&picture, 32, 32);
    let mood = Mood::of(&small);
    let picture = if px == BLURRED { image::imageops::blur(&picture, 3.2) } else { picture };
    Some((ColorImage::from_rgba_unmultiplied([px as usize; 2], &picture), mood))
}

fn fetch(url: &str, dir: &Path) -> Option<Vec<u8>> {
    let mut h = DefaultHasher::new();
    url.hash(&mut h);
    let file = dir.join(format!("{:016x}", h.finish()));
    if let Ok(b) = std::fs::read(&file) {
        return Some(b);
    }
    let b = nj_sources::net::get_bytes(url, 12 << 20).ok()?;
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(&file, &b);
    Some(b)
}

/// Keeps the saved covers under a limit, dropping the oldest first.
fn tidy(dir: &Path) {
    let Ok(list) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<_> = list.flatten().filter_map(|e| e.metadata().ok().map(|m| (m.modified().ok(), m.len(), e.path()))).collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    if total < DISK_LIMIT {
        return;
    }
    files.sort();
    for (_, len, path) in files {
        if total < DISK_LIMIT * 2 / 3 {
            break;
        }
        total -= len;
        let _ = std::fs::remove_file(path);
    }
}
