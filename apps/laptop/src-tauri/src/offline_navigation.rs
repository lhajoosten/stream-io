//! Restrict native shell navigation to the one embedded offline page.

use tauri::Url;

/// Reject links and arguments outside the pinned Windows asset origin.
pub(crate) fn allow_embedded_navigation(url: &Url) -> bool {
    // The pinned Windows Tauri runtime maps the embedded protocol to HTTPS.
    url.scheme() == "https"
        && url.host_str() == Some("tauri.localhost")
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(url.path(), "/" | "/index.html")
        && url.query().is_none()
        && url.fragment().is_none()
}
