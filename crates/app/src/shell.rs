//! The window: input in, pixels out.
//!
//! Everything is drawn on the CPU, straight into the window's own buffer. A graphics driver would
//! take more memory than the rest of the app. To keep that cheap, each frame is compared with the
//! one before, and only the parts that changed are drawn again.

use crate::backdrop::Backdrop;
use egui::{ClippedPrimitive, Context, Pos2, Rect, Vec2, epaint::Primitive};
use nj_raster::{Cut, Fade, Raster};
use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy, OwnedDisplayHandle};
use winit::window::{Fullscreen, Window, WindowId, WindowLevel};

/// What the app asks of the window after a frame.
pub enum Ask {
    Title(String),
    Fullscreen(bool),
    /// Small, always on top.
    Mini(bool),
    Quit,
}

pub trait App {
    fn ui(&mut self, ui: &mut egui::Ui);
    /// Keeps the music going while there's no window to draw.
    fn background(&mut self);
    fn backdrop(&mut self) -> &Backdrop;
    fn asks(&mut self) -> Vec<Ask>;
    fn window_created(&mut self, window: &Window);
    fn hidden(&mut self, hidden: bool);
    fn closing(&mut self);
}

#[derive(Debug)]
pub enum Wake {
    Repaint(Instant),
}

pub struct Painter {
    raster: Raster,
    before: Vec<ClippedPrimitive>,
    size: [usize; 2],
    backdrop_version: u64,
    under: Vec<Under>,
}

/// What lies under something that keeps moving in one place, like the label of a turning record.
/// It's drawn once, and then only the moving part is.
struct Under {
    area: Rect,
    /// Holds everything before this.
    upto: Cut,
    /// Empty until the same place has changed a few times in a row.
    pixels: Vec<u32>,
    seen: u32,
    used: bool,
    /// Frames since it was last of use.
    idle: u32,
}

/// All that are kept for long together, in pixels: 2.4 MB.
const UNDER_MAX: usize = 600_000;

/// A larger one is worth it for the fifth of a second in which a page changes, and is dropped at once
/// afterwards.
const UNDER_BRIEFLY: usize = 4_000_000;

impl Painter {
    pub fn new() -> Self {
        Self {
            raster: Raster::new(),
            before: Vec::new(),
            size: [0; 2],
            backdrop_version: 0,
            under: Vec::new(),
        }
    }

    /// Takes in new pictures and letters without drawing.
    fn keep_up(&mut self, textures: &egui::TexturesDelta) {
        self.raster.set_textures(textures);
        self.raster.free_textures(textures);
        self.size = [0; 2];
    }

    /// Draws a frame and returns what changed, in pixels. Nothing changed: an empty list.
    pub fn paint(
        &mut self,
        pixels: &mut [u32],
        size: [usize; 2],
        backdrop: &Backdrop,
        out: egui::FullOutput,
        ctx: &Context,
    ) -> Vec<Rect> {
        let ppp = out.pixels_per_point;
        let clock = Instant::now();
        let jobs = ctx.tessellate(out.shapes, ppp);
        let t1 = clock.elapsed();
        let whole = Rect::from_min_size(Pos2::ZERO, Vec2::new(size[0] as f32, size[1] as f32));
        // A picture that's replaced under the same id leaves the shapes as they were.
        let replaced = out.textures_delta.set.iter().any(|(id, d)| {
            d.pos.is_none()
                && self.before.iter().any(|p| matches!(&p.primitive, Primitive::Mesh(m) if m.texture_id == *id))
        });
        let dirty = if self.size != size || self.backdrop_version != backdrop.version() || replaced {
            vec![(whole, Cut::START)]
        } else {
            damage(&self.before, &jobs, ppp, whole)
        };
        self.size = size;
        self.backdrop_version = backdrop.version();

        let t2 = clock.elapsed();
        self.raster.set_textures(&out.textures_delta);
        if self.before.len() != jobs.len() {
            self.under.clear();
        }
        // Text that got longer moves the place in the list that `upto` stands for.
        let moved = |c: &Cut| match (self.before.get(c.job).map(|j| &j.primitive), jobs.get(c.job).map(|j| &j.primitive)) {
            (Some(Primitive::Mesh(a)), Some(Primitive::Mesh(b))) => c.vertex > 0 && (a.vertices.len() != b.vertices.len() || a.indices.len() != b.indices.len()),
            _ => false,
        };
        self.under.retain(|u| !moved(&u.upto));
        self.under.retain(|u| !dirty.iter().any(|(r, first)| *first < u.upto && r.intersects(u.area)));
        for (r, first) in &dirty {
            self.area(pixels, size, backdrop, *r, *first, &jobs, ppp);
        }
        // Some things move only now and then, like the arm of the record player.
        self.under.retain_mut(|u| {
            u.idle = if std::mem::take(&mut u.used) { 0 } else { u.idle + 1 };
            u.idle < if u.pixels.is_empty() { 40 } else if u.pixels.len() > UNDER_MAX / 2 { 3 } else { 90 }
        });
        self.raster.free_textures(&out.textures_delta);
        if std::env::var_os("TIMES").is_some() {
            let n: usize = jobs.iter().map(|j| if let Primitive::Mesh(m) = &j.primitive { m.indices.len() / 3 } else { 0 }).sum();
            println!("  tessellate {:.2}, compare {:.2}, draw {:.2}, {} triangles", t1.as_secs_f64() * 1e3, (t2 - t1).as_secs_f64() * 1e3, (clock.elapsed() - t2).as_secs_f64() * 1e3, n);
        }
        self.before = jobs;
        dirty.into_iter().map(|(r, _)| r).collect()
    }

    /// Draws one area. Nothing before `first` has changed in it.
    #[allow(clippy::too_many_arguments)]
    fn area(&mut self, pixels: &mut [u32], size: [usize; 2], backdrop: &Backdrop, r: Rect, first: Cut, jobs: &[ClippedPrimitive], ppp: f32) {
        let sky = |rows: &mut [[u8; 4]], row| backdrop.fill(bytemuck::cast_slice_mut(rows), row, size, &r);
        let (x, y) = (r.min.x as usize, r.min.y as usize);
        let (w, h) = ((r.max.x as usize).min(size[0]) - x, (r.max.y as usize).min(size[1]) - y);
        let i = self.under.iter().position(|u| u.area == r && u.upto <= first);
        let Some(i) = i else {
            self.raster.draw(bytemuck::cast_slice_mut(pixels), size[0], r, jobs, Cut::START..Cut::END, ppp, &sky);
            if first > Cut::START {
                self.under.push(Under { area: r, upto: first, pixels: Vec::new(), seen: 0, used: true, idle: 0 });
            }
            return;
        };
        let taken: usize = self.under.iter().map(|u| u.pixels.len()).sum();
        let u = &mut self.under[i];
        u.used = true;
        u.seen += 1;
        if u.pixels.is_empty() {
            let brief = w * h > UNDER_MAX / 2;
            if u.seen < if brief { 1 } else { 3 } || taken + w * h > if brief { UNDER_BRIEFLY } else { UNDER_MAX } {
                self.raster.draw(bytemuck::cast_slice_mut(pixels), size[0], r, jobs, Cut::START..Cut::END, ppp, &sky);
                return;
            }
            self.raster.draw(bytemuck::cast_slice_mut(pixels), size[0], r, jobs, Cut::START..u.upto, ppp, &sky);
            u.pixels.reserve_exact(w * h);
            for row in pixels.chunks_exact(size[0]).skip(y).take(h) {
                u.pixels.extend_from_slice(&row[x..x + w]);
            }
            self.raster.draw(bytemuck::cast_slice_mut(pixels), size[0], r, jobs, u.upto..Cut::END, ppp, &|_, _| ());
            return;
        }
        let kept = &u.pixels;
        let copy = |rows: &mut [[u8; 4]], row: usize| {
            let rows: &mut [u32] = bytemuck::cast_slice_mut(rows);
            for (line, to) in rows.chunks_exact_mut(size[0]).enumerate() {
                let from = (row + line).checked_sub(y).filter(|k| *k < h);
                if let Some(k) = from {
                    to[x..x + w].copy_from_slice(&kept[k * w..][..w]);
                }
            }
        };
        self.raster.draw(bytemuck::cast_slice_mut(pixels), size[0], r, jobs, u.upto..Cut::END, ppp, &copy);
    }
}

/// Compares two frames triangle by triangle and returns the areas that differ, each
/// with where the first change in it is.
fn damage(old: &[ClippedPrimitive], new: &[ClippedPrimitive], ppp: f32, whole: Rect) -> Vec<(Rect, Cut)> {
    let mut found = Found { list: Vec::new(), open: None, from: None, ppp, whole };
    // What's between the marks of a fading area is only ever drawn with both of them.
    let mut mark = None;
    let marks: Vec<Option<usize>> = new
        .iter()
        .enumerate()
        .map(|(i, j)| match Fade::of(&j.primitive) {
            Some((_, f)) if f.start => {
                mark = Some(i);
                mark
            }
            Some(_) => mark.take(),
            None => mark,
        })
        .collect();
    // Something that appears or goes is in the middle, between batches that stay.
    let alike = |a: &ClippedPrimitive, b: &ClippedPrimitive| match (&a.primitive, &b.primitive) {
        (Primitive::Mesh(x), Primitive::Mesh(y)) => x.texture_id == y.texture_id && a.clip_rect == b.clip_rect,
        (Primitive::Callback(_), Primitive::Callback(_)) => a.clip_rect == b.clip_rect && Fade::of(&a.primitive).is_some_and(|(_, f)| Fade::of(&b.primitive).is_some_and(|(_, g)| f.start == g.start)),
        _ => false,
    };
    let head = if old.len() == new.len() { new.len() } else { old.iter().zip(new).take_while(|(a, b)| alike(a, b)).count() };
    let tail = old[head..].iter().rev().zip(new[head..].iter().rev()).take_while(|(a, b)| alike(a, b)).count();
    for (list, clip_from) in [(old, old.len() - tail), (new, new.len() - tail)] {
        for job in &list[head..clip_from] {
            let r = match &job.primitive {
                Primitive::Mesh(m) => m.calc_bounds(),
                Primitive::Callback(c) => c.rect,
            };
            found.add(r.intersect(job.clip_rect), Cut::START);
            found.close();
        }
    }
    let pairs = (0..head).map(|i| (i, i)).chain((0..tail).rev().map(|k| (old.len() - 1 - k, new.len() - 1 - k)));
    for (i, at) in pairs {
        let (a, b) = (&old[i], &new[at]);
        found.from = marks[at];
        if let (Some(f), Some(g)) = (Fade::of(&a.primitive), Fade::of(&b.primitive)) {
            if f != g {
                found.add(f.0.union(g.0).intersect(b.clip_rect), Cut { job: at, vertex: 0 });
                found.close();
            }
            continue;
        }
        let (Primitive::Mesh(ma), Primitive::Mesh(mb)) = (&a.primitive, &b.primitive) else {
            return vec![(whole, Cut::START)];
        };
        if !alike(a, b) {
            found.add(ma.calc_bounds().intersect(a.clip_rect), Cut { job: at, vertex: 0 });
            found.add(mb.calc_bounds().intersect(b.clip_rect), Cut { job: at, vertex: 0 });
            found.close();
            continue;
        }
        // Text that got longer shifts everything after it, so match the end from the back.
        let (na, nb) = (ma.vertices.len(), mb.vertices.len());
        let same = |x: &egui::epaint::Vertex, y: &egui::epaint::Vertex| x.pos == y.pos && x.uv == y.uv && x.color == y.color;
        if na == nb && ma.indices == mb.indices {
            let changed: Vec<bool> = ma.vertices.iter().zip(&mb.vertices).map(|(x, y)| !same(x, y)).collect();
            if changed.contains(&true) {
                touched(mb, &changed, &mut |t, vertex| {
                    let mut r = Rect::NOTHING;
                    for i in t {
                        r.extend_with(ma.vertices[i as usize].pos);
                        r.extend_with(mb.vertices[i as usize].pos);
                    }
                    found.add(r.intersect(b.clip_rect), Cut { job: at, vertex });
                });
            }
        } else {
            let head = ma.vertices.iter().zip(&mb.vertices).take_while(|(x, y)| same(x, y)).count();
            let tail = ma.vertices[head..].iter().rev().zip(mb.vertices[head..].iter().rev()).take_while(|(x, y)| same(x, y)).count();
            for m in [ma, mb] {
                let changed: Vec<bool> = (0..m.vertices.len()).map(|i| i >= head && i < m.vertices.len() - tail).collect();
                touched(m, &changed, &mut |t, _| {
                    found.add(Rect::from_points(&t.map(|i| m.vertices[i as usize].pos)).intersect(b.clip_rect), Cut { job: at, vertex: head });
                });
            }
        }
        found.close();
    }
    let area: f32 = found.list.iter().map(|(r, _)| r.area()).sum();
    if area > whole.area() * 0.7 {
        let first = found.list.iter().map(|(_, k)| *k).min().unwrap_or(Cut::START);
        return vec![(whole, first)];
    }
    found.list
}

/// Gathers changed triangles into areas. Those of one shape come one after another, so they're
/// joined first, before the shape is compared with the other areas.
struct Found {
    list: Vec<(Rect, Cut)>,
    open: Option<(Rect, Cut)>,
    /// Nothing starts later than this shape.
    from: Option<usize>,
    ppp: f32,
    whole: Rect,
}

impl Found {
    /// `r` is in points.
    fn add(&mut self, r: Rect, first: Cut) {
        let first = self.from.map_or(first, |job| first.min(Cut { job, vertex: 0 }));
        if !(r.width() >= 0.0 && r.height() >= 0.0) {
            return;
        }
        if let Some((o, k)) = &mut self.open {
            let u = o.union(r);
            if u.area() <= (o.area() + r.area()) * 1.25 + 600.0 || o.intersects(r) {
                *o = u;
                *k = first.min(*k);
                return;
            }
        }
        self.close();
        self.open = Some((r, first));
    }

    fn close(&mut self) {
        if let Some((r, first)) = self.open.take() {
            let r = steady((r * self.ppp).expand(1.5)).intersect(self.whole);
            if r.is_positive() {
                push(&mut self.list, r, first);
            }
        }
    }
}

/// Calls `each` with every triangle that has a changed corner, and the first such corner in it.
fn touched(m: &egui::Mesh, changed: &[bool], each: &mut dyn FnMut([u32; 3], usize)) {
    for t in m.indices.as_chunks::<3>().0 {
        if let Some(first) = t.iter().map(|i| *i as usize).filter(|i| changed[*i]).min() {
            each(*t, first);
        }
    }
}

/// Larger areas grow to round numbers, so that they stay the same while something in them moves.
fn steady(r: Rect) -> Rect {
    if r.width().min(r.height()) < 64.0 {
        return r;
    }
    Rect::from_min_max((r.min / 32.0).floor() * 32.0, (r.max / 32.0).ceil() * 32.0)
}

/// Adds an area, joining it with others when drawing them together costs about the same.
fn push(list: &mut Vec<(Rect, Cut)>, r: Rect, mut first: Cut) {
    let mut r = Rect::from_min_max(r.min.floor(), r.max.ceil());
    while let Some(i) = list.iter().position(|(o, _)| {
        let u = o.union(r);
        o.intersects(r) || u.area() < (o.area() + r.area()) * 1.25 || list.len() > 32
    }) {
        let (o, k) = list.swap_remove(i);
        r = r.union(o);
        first = first.min(k);
    }
    list.push((r, first));
}

struct Live {
    // The surface has to go before the window.
    surface: softbuffer::Surface<OwnedDisplayHandle, Rc<Window>>,
    window: Rc<Window>,
    input: egui_winit::State,
    next: Option<Instant>,
    hidden: bool,
    pace: Pace,
    normal_size: Option<(winit::dpi::PhysicalSize<u32>, PhysicalPosition<i32>, bool)>,
}

/// Spreads the frames of a movement evenly. They're started when the screen refreshes: every time
/// while someone's using the app, and otherwise at an even part of that, up to 165 a second. If
/// drawing takes too long for that, the steps get longer, but stay even.
struct Pace {
    refresh: Duration,
    /// A moment when the screen refreshed.
    tick: Instant,
    looked: Instant,
    last: Instant,
    touched: Option<Instant>,
    /// How long a frame takes, evened out.
    cost: f32,
}

impl Pace {
    fn new(window: &Window) -> Self {
        let now = Instant::now();
        let mut p = Self { refresh: Duration::from_micros(16_667), tick: now, looked: now, last: now, touched: None, cost: 0.0 };
        p.look(window);
        p
    }

    /// Finds out how the screen refreshes.
    fn look(&mut self, window: &Window) {
        self.looked = Instant::now();
        if let Some(mhz) = window.current_monitor().and_then(|m| m.refresh_rate_millihertz()) {
            self.refresh = Duration::from_secs_f64(1000.0 / f64::from(mhz.clamp(24_000, 1_000_000)));
        }
        // With several screens, Windows only tells about one of them.
        if let Some((tick, refresh)) = crate::clock::screen()
            && (refresh.as_secs_f64() / self.refresh.as_secs_f64() - 1.0).abs() < 0.03
        {
            (self.tick, self.refresh) = (tick, refresh);
        }
    }

    fn drew(&mut self, window: &Window, started: Instant) {
        self.last = started;
        self.cost += (started.elapsed().as_secs_f32() - self.cost) * 0.12;
        // The two clocks drift apart a little.
        if self.looked.elapsed() > Duration::from_secs(2) {
            self.look(window);
        }
    }

    fn earliest(&self) -> Instant {
        let refresh = self.refresh.as_secs_f64();
        let used = self.touched.is_some_and(|t| self.last.saturating_duration_since(t) < Duration::from_millis(700));
        let least = if used { 1.0 } else { (0.006 / refresh).ceil() };
        let steps = (f64::from(self.cost) / (refresh * 0.65)).ceil().clamp(least, least.max(6.0));
        // The refresh closest to that many steps after the last frame.
        let from = self.last.saturating_duration_since(self.tick).as_secs_f64() / refresh;
        self.tick + Duration::from_secs_f64((from + steps).round() * refresh)
    }
}

pub struct Shell<A> {
    ctx: Context,
    app: A,
    painter: Painter,
    live: Option<Live>,
    display: softbuffer::Context<OwnedDisplayHandle>,
    title: String,
    quit: bool,
    size: Vec2,
    stats: Option<Stats>,
}

#[derive(Default)]
struct Stats {
    frames: u32,
    spent: Duration,
    since: Option<Instant>,
}

pub fn run<A: App>(size: Vec2, stats: bool, make: impl FnOnce(&Context, EventLoopProxy<Wake>) -> A) -> Result<(), String> {
    let events = EventLoop::<Wake>::with_user_event().build().map_err(|e| e.to_string())?;
    let display = softbuffer::Context::new(events.owned_display_handle()).map_err(|e| e.to_string())?;
    let ctx = Context::default();
    let proxy = events.create_proxy();
    let p = proxy.clone();
    ctx.set_request_repaint_callback(move |info| {
        let _ = p.send_event(Wake::Repaint(Instant::now() + info.delay));
    });
    let app = make(&ctx, proxy);
    let mut shell = Shell {
        ctx,
        app,
        painter: Painter::new(),
        live: None,
        display,
        title: "Nightjar".into(),
        quit: false,
        size,
        stats: stats.then(Stats::default),
    };
    events.run_app(&mut shell).map_err(|e| e.to_string())
}

impl<A: App> Shell<A> {
    /// Nothing asks a minimized window to draw, but the next song still has to come.
    fn unseen_frame(&mut self) {
        let Some(live) = &mut self.live else { return };
        let raw = live.input.take_egui_input(&live.window);
        let app = &mut self.app;
        let out = self.ctx.run_ui(raw, |_| app.background());
        self.painter.keep_up(&out.textures_delta);
        self.obey();
    }

    fn frame(&mut self) {
        let Some(live) = &mut self.live else { return };
        let started = Instant::now();
        live.next = None;
        let size = live.window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else { return };
        let raw = live.input.take_egui_input(&live.window);
        let app = &mut self.app;
        let mut out = self.ctx.run_ui(raw, |ui| app.ui(ui));
        live.input.handle_platform_output(&live.window, std::mem::take(&mut out.platform_output));
        if live.surface.resize(w, h).is_err() {
            return;
        }
        let Ok(mut pixels) = live.surface.buffer_mut() else { return };
        if pixels.age() == 0 {
            self.painter.size = [0; 2];
        }
        let dirty = self.painter.paint(&mut pixels, [size.width as usize, size.height as usize], app.backdrop(), out, &self.ctx);
        if !dirty.is_empty() {
            let rects: Vec<softbuffer::Rect> = dirty
                .iter()
                .filter_map(|r| {
                    Some(softbuffer::Rect {
                        x: r.min.x as u32,
                        y: r.min.y as u32,
                        width: NonZeroU32::new(r.width() as u32)?,
                        height: NonZeroU32::new(r.height() as u32)?,
                    })
                })
                .collect();
            let _ = pixels.present_with_damage(&rects);
        } else {
            // On some systems it has work to do when it's let go.
            #[allow(clippy::drop_non_drop)]
            drop(pixels);
        }
        live.pace.drew(&live.window, started);
        if let Some(s) = &mut self.stats {
            s.frames += 1;
            s.spent += started.elapsed();
            let since = *s.since.get_or_insert(started);
            if since.elapsed() > Duration::from_secs(2) {
                let part: f32 = dirty.iter().map(|r| r.area()).sum::<f32>() / (size.width * size.height) as f32;
                eprintln!(
                    "{:.1} frames/s, {:.2} ms each, last one drew {:.0}% of the window",
                    s.frames as f32 / since.elapsed().as_secs_f32(),
                    s.spent.as_secs_f32() * 1000.0 / s.frames as f32,
                    part * 100.0
                );
                *s = Stats::default();
            }
        }
        self.obey();
    }

    /// Does to the window what the app asked for.
    fn obey(&mut self) {
        let Some(live) = &mut self.live else { return };
        for ask in self.app.asks() {
            match ask {
                Ask::Title(t) if t != self.title => {
                    live.window.set_title(&t);
                    self.title = t;
                }
                Ask::Title(_) => {}
                Ask::Fullscreen(on) => live.window.set_fullscreen(on.then_some(Fullscreen::Borderless(None))),
                Ask::Quit => self.quit = true,
                Ask::Mini(true) => {
                    let pos = live.window.outer_position().unwrap_or_default();
                    live.normal_size = Some((live.window.inner_size(), pos, live.window.is_maximized()));
                    live.window.set_maximized(false);
                    live.window.set_min_inner_size(Some(LogicalSize::new(MINI.x, MINI.y)));
                    let _ = live.window.request_inner_size(LogicalSize::new(MINI.x, MINI.y));
                    live.window.set_resizable(false);
                    live.window.set_window_level(WindowLevel::AlwaysOnTop);
                }
                Ask::Mini(false) => {
                    live.window.set_window_level(WindowLevel::Normal);
                    live.window.set_resizable(true);
                    if let Some((size, pos, max)) = live.normal_size.take() {
                        let _ = live.window.request_inner_size(size);
                        live.window.set_outer_position(pos);
                        live.window.set_maximized(max);
                    }
                    live.window.set_min_inner_size(Some(LogicalSize::new(MIN.x, MIN.y)));
                }
            }
        }
    }
}

pub const MIN: Vec2 = Vec2::new(860.0, 560.0);
pub const MINI: Vec2 = Vec2::new(380.0, 132.0);

impl<A: App> ApplicationHandler<Wake> for Shell<A> {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.live.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title(&self.title)
            .with_visible(false)
            .with_inner_size(LogicalSize::new(self.size.x, self.size.y))
            .with_min_inner_size(LogicalSize::new(MIN.x, MIN.y))
            .with_theme(Some(winit::window::Theme::Dark))
            .with_window_icon(crate::logo::window_icon());
        let window = match events.create_window(attributes) {
            Ok(w) => Rc::new(w),
            Err(e) => {
                eprintln!("Couldn't open a window: {e}");
                return events.exit();
            }
        };
        let surface = match softbuffer::Surface::new(&self.display, window.clone()) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("Couldn't draw in the window: {e}");
                return events.exit();
            }
        };
        let input = egui_winit::State::new(self.ctx.clone(), egui::ViewportId::ROOT, &window, Some(window.scale_factor() as f32), None, None);
        self.app.window_created(&window);
        let pace = Pace::new(&window);
        self.live = Some(Live { surface, window, input, next: None, hidden: false, pace, normal_size: None });
        // Drawn once before it's shown, so there's no empty white window.
        self.frame();
        self.frame();
        if let Some(l) = &self.live {
            l.window.set_visible(true);
            l.window.request_redraw();
        }
    }

    fn user_event(&mut self, _: &ActiveEventLoop, Wake::Repaint(at): Wake) {
        if let Some(l) = &mut self.live {
            l.next = Some(l.next.map_or(at, |n| n.min(at)));
        }
    }

    fn new_events(&mut self, _: &ActiveEventLoop, cause: StartCause) {
        if let (StartCause::ResumeTimeReached { .. }, Some(l)) = (cause, &self.live)
            && !l.hidden
        {
            l.window.request_redraw();
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::RedrawRequested => self.frame(),
            WindowEvent::CloseRequested => {
                self.app.closing();
                events.exit();
            }
            event => {
                let hidden = match event {
                    WindowEvent::Occluded(hidden) => Some(hidden),
                    WindowEvent::Resized(s) => Some(s.width == 0 || s.height == 0),
                    _ => None,
                };
                if let (Some(hidden), Some(l)) = (hidden, &mut self.live)
                    && l.hidden != hidden
                {
                    l.hidden = hidden;
                    self.app.hidden(hidden);
                    if !hidden {
                        l.window.request_redraw();
                    }
                }
                if let (WindowEvent::Moved(_), Some(l)) = (&event, &mut self.live) {
                    l.pace.look(&l.window);
                }
                if let Some(l) = &mut self.live
                    && l.input.on_window_event(&l.window, &event).repaint
                {
                    if matches!(event, WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. }) {
                        l.window.request_redraw();
                    } else {
                        // A mouse can report far more often than the screen refreshes.
                        let now = Instant::now();
                        l.pace.touched = Some(now);
                        l.next = Some(l.next.map_or(now, |n| n.min(now)));
                    }
                }
            }
        }
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        if self.quit {
            return events.exit();
        }
        let Some(l) = &mut self.live else { return };
        let due = l.next.map(|at| if l.hidden { at } else { at.max(l.pace.earliest()) });
        match due {
            Some(at) if at <= Instant::now() => {
                l.next = None;
                if l.hidden {
                    self.unseen_frame();
                } else {
                    l.window.request_redraw();
                }
                events.set_control_flow(ControlFlow::Wait);
            }
            Some(at) => events.set_control_flow(ControlFlow::WaitUntil(at)),
            None => events.set_control_flow(ControlFlow::Wait),
        }
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        self.app.closing();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{App as Nightjar, Page};
    use egui::{RawInput, vec2};

    #[test]
    fn frames_follow_the_screen() {
        let tick = Instant::now();
        let run = |hz: f64, cost: f32, used: bool| {
            let refresh = Duration::from_secs_f64(1.0 / hz);
            let mut p = Pace { refresh, tick, looked: tick, last: tick, touched: None, cost };
            let steps: Vec<f64> = (0..200)
                .map(|i| {
                    let due = p.earliest();
                    // Woken up late by a different amount each time.
                    let started = due + refresh.mul_f64(0.05 * f64::from(i % 7));
                    p.last = started;
                    p.touched = used.then_some(started);
                    due.duration_since(tick).as_secs_f64() * hz
                })
                .collect();
            let gaps: Vec<f64> = steps.windows(2).map(|w| (w[1] - w[0]).round()).collect();
            assert!(gaps.iter().all(|g| *g == gaps[0]), "{hz} Hz: {gaps:?}");
            assert!(steps.iter().all(|s| (s - s.round()).abs() < 0.01));
            gaps[0]
        };
        assert_eq!(run(60.0, 0.001, false), 1.0);
        assert_eq!(run(144.0, 0.002, false), 1.0);
        assert_eq!(run(165.0, 0.002, false), 1.0);
        assert_eq!(run(239.0, 0.002, false), 2.0);
        assert_eq!(run(239.0, 0.002, true), 1.0);
        assert_eq!(run(239.0, 0.0057, true), 3.0);
        assert_eq!(run(60.0, 0.02, true), 2.0);
    }

    /// Drawing only what changed must leave the same picture as drawing everything.
    #[test]
    fn partial_frames_match_whole_ones() {
        let size = [1100usize, 720usize];
        let ctx = Context::default();
        let mut app = Nightjar::new(&ctx, true);
        let mut painter = Painter::new();
        let mut kept = vec![0u32; size[0] * size[1]];
        let mut partial = 0;
        let mut turned = false;
        for i in 0..120 {
            match i {
                30 => app.go(Page::Lyrics),
                45 => app.go(Page::Home),
                60 => app.popup = Some(crate::app::Popup::Equalizer),
                70 => app.popup = None,
                75 => app.player.next(),
                // The turning record.
                90 => (app.stage, app.settings.scene) = (true, 1),
                _ => {}
            }
            app.player.seek(47_000 + i * 170);
            turned |= i > 95 && painter.under.iter().any(|u| !u.pixels.is_empty());
            let mouse = egui::pos2(300.0 + (i * 37 % 700) as f32, 90.0 + (i * 53 % 600) as f32);
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(size[0] as f32, size[1] as f32))),
                time: Some(i as f64 / 30.0),
                events: vec![egui::Event::PointerMoved(mouse)],
                ..Default::default()
            };
            let out = ctx.run_ui(input, |ui| App::ui(&mut app, ui));
            let dirty = painter.paint(&mut kept, size, &app.backdrop, out, &ctx);
            let area: f32 = dirty.iter().map(|r| r.area()).sum();
            if area < (size[0] * size[1]) as f32 * 0.7 {
                partial += 1;
            }
            let mut whole = vec![0u32; size[0] * size[1]];
            let ppp = ctx.pixels_per_point();
            let all = Rect::from_min_size(Pos2::ZERO, vec2(size[0] as f32, size[1] as f32));
            let sky = |rows: &mut [[u8; 4]], first| app.backdrop.fill(bytemuck::cast_slice_mut(rows), first, size, &all);
            painter.raster.draw(bytemuck::cast_slice_mut(&mut whole), size[0], all, &painter.before, Cut::START..Cut::END, ppp, &sky);
            // Small text and stars round a little differently when they're cut elsewhere: a few
            // pixels at their edges, by too little to see.
            let wrong: Vec<usize> = (0..whole.len()).filter(|k| (0..3).any(|c| ((whole[*k] >> (c * 8)) as u8).abs_diff((kept[*k] >> (c * 8)) as u8) > 10)).collect();
            assert!(wrong.len() < 12, "frame {i}: {} pixels differ, first at {},{}; drawn {dirty:?}", wrong.len(), wrong[0] % size[0], wrong[0] / size[0]);
            std::thread::sleep(Duration::from_millis(4));
        }
        assert!(turned, "the label turns over a kept picture");
        assert!(partial > 40, "only {partial} of 90 frames were partial");
    }
}
