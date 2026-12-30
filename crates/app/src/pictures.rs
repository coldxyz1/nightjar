//! Pictures that come with the app, made for it. Show one with
//! `app.covers.get(ctx, &Art::Url("asset:<name>".into()), points)`: it's decoded at the size it's
//! shown at, and forgotten when it's out of sight. Files are in `assets/pictures`.

/// The file behind a name: JPEG, PNG or WebP, square.
pub fn get(name: &str) -> Option<&'static [u8]> {
    let bytes: &'static [u8] = match name {
        "icon" => include_bytes!("../../../assets/pictures/icon.png"),
        "curtain" => include_bytes!("../../../assets/pictures/curtain.webp"),
        "embers" => include_bytes!("../../../assets/pictures/embers.webp"),
        "tide" => include_bytes!("../../../assets/pictures/tide.webp"),
        "bus" => include_bytes!("../../../assets/pictures/bus.webp"),
        "hush" => include_bytes!("../../../assets/pictures/hush.webp"),
        "paper" => include_bytes!("../../../assets/pictures/paper.webp"),
        _ => return None,
    };
    Some(bytes)
}
