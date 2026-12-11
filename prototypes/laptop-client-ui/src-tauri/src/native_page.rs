//! Native mode serves exactly two static assets. It cannot load the demo's
//! host picker, grant capabilities, invoke commands, or select a profile.
use std::borrow::Cow;
use tauri::{
    Assets, Wry,
    utils::assets::{AssetKey, AssetsIter, CspHash},
};

pub struct NativePage;

const FILES: [(&str, &[u8]); 2] = [
    ("/index.html", include_bytes!("native/index.html")),
    ("/session.css", include_bytes!("native/session.css")),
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
