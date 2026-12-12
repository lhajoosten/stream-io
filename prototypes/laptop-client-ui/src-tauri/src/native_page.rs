//! Native mode serves exactly two static assets. It cannot load the demo's
//! host picker, grant capabilities, invoke commands, or select a profile.
use std::borrow::Cow;
use tauri::{
    Assets, Wry,
    utils::assets::{AssetKey, AssetsIter, CspHash},
};

pub struct NativePage;

const FILES: [(&str, &[u8]); 2] = [
    (
        "/index.html",
        include_bytes!("../../dist-native/index.html"),
    ),
    (
        "/session.css",
        include_bytes!("../../dist-native/session.css"),
    ),
];

impl Assets<Wry> for NativePage {
    fn get(&self, key: &AssetKey) -> Option<Cow<'_, [u8]>> {
        FILES
            .iter()
            .find(|(path, _)| *path == key.as_ref())
            .map(|(_, bytes)| Cow::Borrowed(*bytes))
    }

    fn iter(&self) -> Box<AssetsIter<'_>> {
        Box::new(
            FILES
                .into_iter()
                .map(|(path, bytes)| (Cow::Borrowed(path), Cow::Borrowed(bytes))),
        )
    }

    fn csp_hashes(&self, _: &AssetKey) -> Box<dyn Iterator<Item = CspHash<'_>> + '_> {
        Box::new(std::iter::empty())
    }
}

#[test]
fn native_page_links_generated_styles_with_the_tailwind_license() {
    let html = NativePage.get(&AssetKey::from("/index.html")).unwrap();
    let css = NativePage.get(&AssetKey::from("/session.css")).unwrap();
    let html = std::str::from_utf8(&html).unwrap();
    let css = std::str::from_utf8(&css).unwrap();
    assert!(html.contains(r#"href="/session.css""#));
    assert!(css.contains("Copyright (c) Tailwind Labs, Inc."));
    assert!(css.contains("Permission is hereby granted"));
    assert!(!css.contains("url("));
}
