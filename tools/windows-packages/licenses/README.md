# Supplementary crate notices

The Windows Cargo resolution at `v0.2.0` contains four crates without license texts at their package roots. The package builder uses these copies only for matching names, versions and declared licenses. The upstream revisions come from each crate's `.cargo_vcs_info.json`.

- [webview2-rs-MIT.txt](webview2-rs-MIT.txt) is the upstream MIT license from [webview2-com and webview2-com-sys 0.39.1](https://github.com/wravery/webview2-rs/blob/edc2caf886175ccaebe86078c9cfe1ae2a187328/LICENSE) and [webview2-com-macros 0.8.1](https://github.com/wravery/webview2-rs/blob/dffa41a8a46d3f5565eefbff2de57d38d399f158/LICENSE). Both revisions contain the identical Git blob `de9a7e660e173136b351982a34f715af424ff812`. Review the Microsoft WebView2 loader separately.
- [MPL-2.0.txt](MPL-2.0.txt) is a verbatim copy of Debian's `/usr/share/common-licenses/MPL-2.0`, SHA-256 `fab3dd6bdab226f1c08630b1dd917e11fcb4ec5e1e020e2c16f83a0a13863e85`. The unmodified [selectors 0.41.0 source](https://github.com/servo/stylo/tree/34d25f741765a0bdb894f8271852e633299352d8/selectors) is also available as the [published source crate](https://crates.io/api/v1/crates/selectors/0.41.0/download).

The hardware preview's Windows Cargo metadata also includes `asn1-rs-impl` 0.2.0 through an optional dependency of rcgen. Its archive declares MIT/Apache-2.0 and omits the license files. [asn1-rs-MIT.txt](asn1-rs-MIT.txt) is the [upstream MIT option](https://github.com/rusticata/asn1-rs/blob/a20e5f7319c896737ad0f2557037817b91ad854f/LICENSE-MIT) at the crate's published revision, Git blob `290e7b9be19d39a81c8eb24c75a6b5f1e57fea71`.

These third-party texts are outside the [project license](../../../README.md#license). Complete the [rights review](../../../docs/release/windows-packaging.md#public-uploads-require-separate-authorization) before any distribution.
