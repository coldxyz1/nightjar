//! Pictures that come with the app, made for it. Show one with
//! `app.covers.get(ctx, &Art::Url("asset:<name>".into()), points)`: it's decoded at the size it's
//! shown at, and forgotten when it's out of sight. Files are in `assets/pictures`.

/// The file behind a name: JPEG, PNG or WebP, square.
pub fn get(name: &str) -> Option<&'static [u8]> {
    let _ = name;
    None
}
