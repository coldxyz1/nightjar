//! The window: input in, pixels out.
//!
//! Everything is drawn on the CPU, straight into the window's own buffer. A graphics driver would
//! take more memory than the rest of the app. To keep that cheap, each frame is compared with the
//! one before, and only the parts that changed are drawn again.

use crate::backdrop::Backdrop;
use egui::{ClippedPrimitive, Context, Pos2, Rect, Vec2, epaint::Primitive};
use egui_software_backend::{BufferMutRef, ColorFieldOrder, EguiSoftwareRender};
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
    renderer: EguiSoftwareRender,
    before: Vec<ClippedPrimitive>,
    size: [usize; 2],
    backdrop_version: u64,
}

impl Painter {
    pub fn new() -> Self {
        Self {
            renderer: EguiSoftwareRender::new(ColorFieldOrder::Bgra).with_caching(false),
            before: Vec::new(),
            size: [0; 2],
            backdrop_version: 0,
        }
    }

    /// Takes in new pictures and letters without drawing.
    fn keep_up(&mut self, textures: &egui::TexturesDelta) {
        let mut none = [[0u8; 4]; 1];
        self.renderer.render(&mut BufferMutRef::new(&mut none, 1, 1), &[], textures, 1.0);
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
            vec![whole]
        } else {
            damage(&self.before, &jobs, ppp, whole)
        };
        self.size = size;
        self.backdrop_version = backdrop.version();

        let t2 = clock.elapsed();
        let mut textures = out.textures_delta;
        let free = std::mem::take(&mut textures.free);
        for r in &dirty {
            backdrop.fill(pixels, size, r);
            let mut target = BufferMutRef::new(bytemuck::cast_slice_mut(pixels), size[0], size[1]);
            if *r == whole {
                self.renderer.render(&mut target, &jobs, &textures, ppp);
            } else {
                self.renderer.render(&mut target, &within(&jobs, *r / ppp), &textures, ppp);
            }
            textures.set.clear();
        }
        if dirty.is_empty() && !textures.set.is_empty() || !free.is_empty() {
            textures.free = free;
            let mut none = [[0u8; 4]; 1];
            self.renderer.render(&mut BufferMutRef::new(&mut none, 1, 1), &[], &textures, ppp);
        }
        if std::env::var_os("TIMES").is_some() {
            let n: usize = jobs.iter().map(|j| if let Primitive::Mesh(m) = &j.primitive { m.indices.len() / 3 } else { 0 }).sum();
            println!("  tessellate {:.2}, compare {:.2}, draw {:.2}, {} triangles", t1.as_secs_f64() * 1e3, (t2 - t1).as_secs_f64() * 1e3, (clock.elapsed() - t2).as_secs_f64() * 1e3, n);
        }
        self.before = jobs;
        dirty
    }
}

/// The part of a frame that touches an area.
fn within(jobs: &[ClippedPrimitive], area: Rect) -> Vec<ClippedPrimitive> {
    let mut out = Vec::new();
    for job in jobs {
        let clip = job.clip_rect.intersect(area);
        let Primitive::Mesh(m) = &job.primitive else { continue };
        if !clip.is_positive() {
            continue;
        }
        let side = |p: Pos2| (p.x < clip.min.x) as u8 | ((p.x > clip.max.x) as u8) << 1 | ((p.y < clip.min.y) as u8) << 2 | ((p.y > clip.max.y) as u8) << 3;
        let sides: Vec<u8> = m.vertices.iter().map(|v| side(v.pos)).collect();
        let mut part = egui::Mesh::with_texture(m.texture_id);
        // Where each kept corner went, plus one.
        let mut place = vec![0u32; m.vertices.len()];
        for t in m.indices.as_chunks::<3>().0 {
            // All three corners beyond the same edge: no part of it can be inside.
            if sides[t[0] as usize] & sides[t[1] as usize] & sides[t[2] as usize] != 0 {
                continue;
            }
            for i in t {
                let p = &mut place[*i as usize];
                if *p == 0 {
                    part.vertices.push(m.vertices[*i as usize]);
                    *p = part.vertices.len() as u32;
                }
                part.indices.push(*p - 1);
            }
        }
        if !part.indices.is_empty() {
            out.push(ClippedPrimitive { clip_rect: clip, primitive: Primitive::Mesh(part) });
        }
    }
    out
}

/// Compares two frames triangle by triangle and returns the areas that differ.
fn damage(old: &[ClippedPrimitive], new: &[ClippedPrimitive], ppp: f32, whole: Rect) -> Vec<Rect> {
    if old.len() != new.len() {
        return vec![whole];
    }
    let mut found: Vec<Rect> = Vec::new();
    for (a, b) in old.iter().zip(new) {
        let (Primitive::Mesh(ma), Primitive::Mesh(mb)) = (&a.primitive, &b.primitive) else {
            return vec![whole];
        };
        let mut add = |r: Rect, clip: Rect| {
            let r = r.intersect(clip);
            if r.is_positive() {
                push(&mut found, (r * ppp).expand(1.5).intersect(whole));
            }
        };
        if ma.texture_id != mb.texture_id || a.clip_rect != b.clip_rect {
            add(ma.calc_bounds(), a.clip_rect);
            add(mb.calc_bounds(), b.clip_rect);
            continue;
        }
        // Text that got longer shifts everything after it, so match the end from the back.
        let (na, nb) = (ma.vertices.len(), mb.vertices.len());
        let same = |x: &egui::epaint::Vertex, y: &egui::epaint::Vertex| x.pos == y.pos && x.uv == y.uv && x.color == y.color;
        if na == nb {
            let mut run: Option<Rect> = None;
            let mut last = 0;
            for (i, (x, y)) in ma.vertices.iter().zip(&mb.vertices).enumerate() {
                if same(x, y) {
                    continue;
                }
                // Neighbours in the list are neighbours on screen: close a run after a gap.
                if run.is_some() && i - last > 24 {
                    add(run.take().unwrap(), b.clip_rect);
                }
                let mut r = run.unwrap_or(Rect::NOTHING);
                // The rest of the shape is within a few vertices on both sides.
                for v in ma.vertices[i.saturating_sub(8)..(i + 9).min(na)].iter().chain(&mb.vertices[i.saturating_sub(8)..(i + 9).min(nb)]) {
                    if v.pos.distance(x.pos.min(y.pos)) < 400.0 {
                        r.extend_with(v.pos);
                    }
                }
                r.extend_with(x.pos);
                r.extend_with(y.pos);
                run = Some(r);
                last = i;
            }
            if let Some(r) = run {
                add(r, b.clip_rect);
            }
        } else {
            let head = ma.vertices.iter().zip(&mb.vertices).take_while(|(x, y)| same(x, y)).count();
            let tail = ma.vertices[head..].iter().rev().zip(mb.vertices[head..].iter().rev()).take_while(|(x, y)| same(x, y)).count();
            let mut r = Rect::NOTHING;
            for v in ma.vertices[head.saturating_sub(4)..(na - tail + 4).min(na)].iter().chain(&mb.vertices[head.saturating_sub(4)..(nb - tail + 4).min(nb)]) {
                r.extend_with(v.pos);
            }
            add(r, b.clip_rect);
        }
    }
    let area: f32 = found.iter().map(|r| r.area()).sum();
    if area > whole.area() * 0.7 { vec![whole] } else { found }
}

/// Adds an area, joining it with others when drawing them together costs about the same.
fn push(list: &mut Vec<Rect>, r: Rect) {
    let mut r = Rect::from_min_max(r.min.floor(), r.max.ceil());
    while let Some(i) = list.iter().position(|o| {
        let u = o.union(r);
        o.intersects(r) || u.area() < (o.area() + r.area()) * 1.25 || list.len() > 12
    }) {
        r = r.union(list.swap_remove(i));
    }
    list.push(r);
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

/// Spreads the frames of a movement evenly: one for each time the screen refreshes, or for every
/// second or third time if drawing takes too long for that.
struct Pace {
    refresh: Duration,
    last: Instant,
    /// How long a frame takes, evened out.
    cost: f32,
}

impl Pace {
    fn new(window: &Window) -> Self {
        let mut p = Self { refresh: Duration::from_micros(16_667), last: Instant::now(), cost: 0.0 };
        p.look(window);
        p
    }

    fn look(&mut self, window: &Window) {
        if let Some(mhz) = window.current_monitor().and_then(|m| m.refresh_rate_millihertz()) {
            self.refresh = Duration::from_secs_f64(1000.0 / f64::from(mhz.clamp(50_000, 165_000)));
        }
    }

    fn drew(&mut self, started: Instant) {
        self.last = started;
        self.cost += (started.elapsed().as_secs_f32() - self.cost) * 0.12;
    }

    fn earliest(&self) -> Instant {
        let room = self.refresh.as_secs_f32() * 0.65;
        let skip = (self.cost / room).ceil().clamp(1.0, 4.0) as u32;
        self.last + self.refresh * skip
    }
}

pub struct Shell<A> {
    ctx: Context,
    app: A,
    painter: Painter,
    live: Option<Live>,
    display: softbuffer::Context<OwnedDisplayHandle>,
    title: String,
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
            drop(pixels);
        }
        live.pace.drew(started);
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
                    l.window.request_redraw();
                }
            }
        }
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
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

    /// Drawing only what changed must leave the same picture as drawing everything.
    #[test]
    fn partial_frames_match_whole_ones() {
        let size = [1100usize, 720usize];
        let ctx = Context::default();
        let mut app = Nightjar::new(&ctx, true);
        let mut painter = Painter::new();
        let mut kept = vec![0u32; size[0] * size[1]];
        let mut partial = 0;
        for i in 0..90 {
            match i {
                30 => app.go(Page::Lyrics),
                45 => app.go(Page::Home),
                60 => app.popup = Some(crate::app::Popup::Equalizer),
                70 => app.popup = None,
                75 => app.player.next(),
                _ => {}
            }
            app.player.seek(47_000 + i * 170);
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
            app.backdrop.fill(&mut whole, size, &Rect::from_min_size(Pos2::ZERO, vec2(size[0] as f32, size[1] as f32)));
            let mut target = BufferMutRef::new(bytemuck::cast_slice_mut(&mut whole), size[0], size[1]);
            painter.renderer.render(&mut target, &painter.before, &Default::default(), ppp);
            // Slanted edges round a little differently when they're cut elsewhere.
            let wrong: Vec<usize> = (0..whole.len()).filter(|k| (0..3).any(|c| ((whole[*k] >> (c * 8)) as u8).abs_diff((kept[*k] >> (c * 8)) as u8) > 10)).collect();
            assert!(wrong.is_empty(), "frame {i}: {} pixels differ, first at {},{}; drawn {dirty:?}", wrong.len(), wrong[0] % size[0], wrong[0] / size[0]);
            std::thread::sleep(Duration::from_millis(4));
        }
        assert!(partial > 40, "only {partial} of 90 frames were partial");
    }
}
