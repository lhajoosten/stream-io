//! The laptop shell serves only the static connection instructions and stylesheet.
use crate::embedded_page::EmbeddedPage;

pub(crate) const PAGE: EmbeddedPage = EmbeddedPage(&[
    (
        "/index.html",
        include_bytes!("../../dist-native/index.html"),
    ),
    (
        "/session.css",
        include_bytes!("../../dist-native/session.css"),
    ),
]);

#[test]
fn native_page_links_generated_styles_with_the_tailwind_license() {
    use tauri::{Assets, utils::assets::AssetKey};
    let html = PAGE.get(&AssetKey::from("/index.html")).unwrap();
    let css = PAGE.get(&AssetKey::from("/session.css")).unwrap();
    let html = std::str::from_utf8(&html).unwrap();
    let css = std::str::from_utf8(&css).unwrap();
    assert!(html.contains(r#"href="/session.css""#));
    assert!(css.contains("Copyright (c) Tailwind Labs, Inc."));
    assert!(css.contains("Permission is hereby granted"));
    assert!(!css.contains("url("));
}
