//! Each window supplies its own fixed list of embedded files. No filesystem fallback.
use std::borrow::Cow;
use tauri::{
    Assets, Wry,
    utils::assets::{AssetKey, AssetsIter, CspHash},
};

pub(crate) struct EmbeddedPage(pub(crate) &'static [(&'static str, &'static [u8])]);

impl Assets<Wry> for EmbeddedPage {
    fn get(&self, key: &AssetKey) -> Option<Cow<'_, [u8]>> {
        self.0
            .iter()
            .find(|(path, _)| *path == key.as_ref())
            .map(|(_, bytes)| Cow::Borrowed(*bytes))
    }

    fn iter(&self) -> Box<AssetsIter<'_>> {
        Box::new(
            self.0
                .iter()
                .copied()
                .map(|(path, bytes)| (Cow::Borrowed(path), Cow::Borrowed(bytes))),
        )
    }

    fn csp_hashes(&self, _: &AssetKey) -> Box<dyn Iterator<Item = CspHash<'_>> + '_> {
        Box::new(std::iter::empty())
    }
}
