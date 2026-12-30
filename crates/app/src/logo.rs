//! Window and in-app marks share the same transparent master.
pub fn draw(size: usize) -> Vec<u8> {
    let edge = size as u32;
    if let Some(bytes) = crate::pictures::get("icon")
        && let Ok(img) = image::load_from_memory(bytes)
    {
        return img.resize_exact(edge, edge, image::imageops::FilterType::Lanczos3).into_rgba8().into_raw();
    }
    vec![0; size * size * 4]
}

// The faces meet at the spine. Coordinates are fractions of the enclosing square.
pub const WINGS: [[(f32, f32); 3]; 6] = [
    [(0.08, 0.27), (0.42, 0.38), (0.57, 0.57)],
    [(0.08, 0.27), (0.57, 0.57), (0.37, 0.54)],
    [(0.16, 0.78), (0.49, 0.49), (0.71, 0.55)],
    [(0.34, 0.66), (0.71, 0.55), (0.48, 0.63)],
    [(0.44, 0.55), (0.77, 0.14), (0.63, 0.54)],
    [(0.51, 0.60), (0.71, 0.44), (0.92, 0.51)],
];

pub fn window_icon() -> Option<winit::window::Icon> {
    winit::window::Icon::from_rgba(draw(64), 64, 64).ok()
}
