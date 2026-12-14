//! Which release file fits this device, which URLs may be downloaded, what a
//! published digest looks like. Platform independent so the rules are
//! unit-tested on any host.
use crate::Product;
use crate::release::Asset;
use serde::{Deserialize, Serialize};

/// Release files are ~200 MB at most; refuse anything absurd.
pub const MAX_BYTES: u64 = 512 * 1024 * 1024;

/// The file picked for this device and what must hold for it to be accepted.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Choice {
    pub name: String,
    pub url: String,
    pub size: u64,
    /// Lowercase hex SHA-256 when GitHub published a digest for the asset.
    pub sha256: Option<String>,
}

impl Choice {
    fn from(asset: &Asset) -> Self {
        Self {
            name: asset.name.clone(),
            url: asset.url.clone(),
            size: asset.size,
            sha256: parse_digest(asset.digest.as_deref()),
        }
    }
}

/// A first-party release file of a sane size.
fn acceptable(product: &Product, asset: &Asset) -> bool {
    asset.url.starts_with(&product.download_prefix()) && asset.size > 0 && asset.size <= MAX_BYTES
}

/// `<prefix>-Android-<variant>-<version>.apk`.
fn variant_matches(product: &Product, name: &str, variant: &str) -> bool {
    name.strip_prefix(product.asset_prefix)
        .and_then(|rest| rest.strip_prefix("-Android-"))
        .and_then(|rest| rest.strip_prefix(variant))
        .is_some_and(|rest| rest.starts_with('-') && rest.ends_with(".apk"))
}

/// Is `<prefix>-Android-<variant>-<version>.apk` newer than the running
/// version? An APK that isn't is already installed (or older) and only takes
/// space.
pub fn apk_newer_than(product: &Product, name: &str, base: &str) -> bool {
    let version = name
        .strip_prefix(product.asset_prefix)
        .and_then(|rest| rest.strip_prefix("-Android-"))
        .and_then(|rest| rest.strip_suffix(".apk"))
        // Variants (`arm64-v8a`) and versions (`0.0.90-beta.1`) both hold
        // dashes: the version is the longest tail that parses as one.
        .and_then(|rest| {
            rest.match_indices('-')
                .find_map(|(at, _)| semver::Version::parse(&rest[at + 1..]).ok())
        });
    version
        .zip(semver::Version::parse(base).ok())
        .is_some_and(|(apk, current)| apk.cmp_precedence(&current).is_gt())
}

/// GitHub's `digest` field: `sha256:<64 hex>`. Anything else is ignored.
pub fn parse_digest(digest: Option<&str>) -> Option<String> {
    let hex = digest?.strip_prefix("sha256:")?;
    (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then(|| hex.to_lowercase())
}

/// First device ABI (in `Build.SUPPORTED_ABIS` order) that has its own APK,
/// else the universal one.
pub fn choose_apk(product: &Product, assets: &[Asset], abis: &[String]) -> Option<Choice> {
    let usable = |variant: &str| {
        assets
            .iter()
            .find(|a| variant_matches(product, &a.name, variant) && acceptable(product, a))
    };
    abis.iter()
        .find_map(|abi| usable(abi))
        .or_else(|| usable("universal"))
        .map(Choice::from)
}

/// The portable Windows bundle, `<prefix>-Windows-x86_64-<version>.zip`.
pub fn choose_windows_zip(product: &Product, assets: &[Asset]) -> Option<Choice> {
    let prefix = format!("{}-Windows-x86_64-", product.asset_prefix);
    assets
        .iter()
        .find(|a| a.name.starts_with(&prefix) && a.name.ends_with(".zip") && acceptable(product, a))
        .map(Choice::from)
}

/// The AppImage for this CPU, `<prefix>-Linux-<arch>-<version>.AppImage`.
pub fn choose_appimage(product: &Product, assets: &[Asset], arch: &str) -> Option<Choice> {
    let prefix = format!("{}-Linux-{arch}-", product.asset_prefix);
    assets
        .iter()
        .find(|a| {
            a.name.starts_with(&prefix) && a.name.ends_with(".AppImage") && acceptable(product, a)
        })
        .map(Choice::from)
}

/// Cache file name for a chosen asset: the release name, never a path.
pub fn safe_file_name(name: &str) -> Option<&str> {
    ((name.ends_with(".apk") || name.ends_with(".zip") || name.ends_with(".AppImage"))
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')))
    .then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TEST_PRODUCT as P;

    const READER: Product = Product {
        name: "Nova Reader",
        repo: "misobarisic/nova-reader",
        asset_prefix: "Nova-Reader",
        ..P
    };

    fn asset(name: &str) -> Asset {
        Asset {
            name: name.into(),
            url: format!("{}v1.0.0/{name}", P.download_prefix()),
            size: 1000,
            digest: None,
        }
    }

    fn abis(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn release_assets() -> Vec<Asset> {
        [
            "Nova-Android-universal-1.0.0.apk",
            "Nova-Android-arm64-v8a-1.0.0.apk",
            "Nova-Android-armeabi-v7a-1.0.0.apk",
            "Nova-Android-x86_64-1.0.0.apk",
            "Nova-Linux-1.0.0.deb",
        ]
        .map(asset)
        .to_vec()
    }

    #[test]
    fn only_a_newer_apk_is_still_pending() {
        assert!(apk_newer_than(
            &P,
            "Nova-Android-universal-0.0.74.apk",
            "0.0.73"
        ));
        assert!(apk_newer_than(
            &P,
            "Nova-Android-arm64-v8a-0.1.0.apk",
            "0.0.73"
        ));
        assert!(!apk_newer_than(
            &P,
            "Nova-Android-arm64-v8a-0.0.73.apk",
            "0.0.73"
        ));
        assert!(!apk_newer_than(
            &P,
            "Nova-Android-x86_64-0.0.72.apk",
            "0.0.73"
        ));
        assert!(!apk_newer_than(
            &P,
            "Nova-Android-universal-0.0.74.apk.part",
            "0.0.73"
        ));
        assert!(!apk_newer_than(&P, "junk.apk", "0.0.73"));
        for variant in ["universal", "arm64-v8a", "x86_64"] {
            let beta = format!("Nova-Android-{variant}-0.0.90-beta.2.apk");
            assert!(apk_newer_than(&P, &beta, "0.0.89"));
            assert!(apk_newer_than(&P, &beta, "0.0.90-beta.1"));
            assert!(!apk_newer_than(&P, &beta, "0.0.90-beta.2"));
            assert!(!apk_newer_than(&P, &beta, "0.0.90"));
        }
        assert!(apk_newer_than(
            &READER,
            "Nova-Reader-Android-universal-0.1.45.apk",
            "0.1.44"
        ));
        assert!(!apk_newer_than(
            &P,
            "Nova-Reader-Android-universal-0.1.45.apk",
            "0.1.44"
        ));
    }

    #[test]
    fn device_abi_order_decides_and_universal_is_the_fallback() {
        let assets = release_assets();
        let pick = |list: &[&str]| choose_apk(&P, &assets, &abis(list)).map(|c| c.name);
        assert_eq!(
            pick(&["arm64-v8a", "armeabi-v7a", "armeabi"]).as_deref(),
            Some("Nova-Android-arm64-v8a-1.0.0.apk")
        );
        // A 32-bit-preferring device must not be handed the 64-bit build.
        assert_eq!(
            pick(&["armeabi-v7a", "arm64-v8a"]).as_deref(),
            Some("Nova-Android-armeabi-v7a-1.0.0.apk")
        );
        assert_eq!(
            pick(&["x86_64", "arm64-v8a"]).as_deref(),
            Some("Nova-Android-x86_64-1.0.0.apk")
        );
        assert_eq!(
            pick(&["riscv64"]).as_deref(),
            Some("Nova-Android-universal-1.0.0.apk")
        );
        // `x86` must not match `x86_64`.
        assert_eq!(
            pick(&["x86"]).as_deref(),
            Some("Nova-Android-universal-1.0.0.apk")
        );
        let only_abi: Vec<_> = assets
            .iter()
            .filter(|a| !a.name.contains("universal"))
            .cloned()
            .collect();
        assert!(choose_apk(&P, &only_abi, &abis(&["riscv64"])).is_none());
    }

    #[test]
    fn another_products_files_are_never_chosen() {
        // Nova's prefix must not pick Nova Reader's files, nor the reverse.
        let mut assets = release_assets();
        for a in &mut assets {
            a.url = a
                .url
                .replace("misobarisic/nova/", "misobarisic/nova-reader/");
        }
        assert!(choose_apk(&READER, &assets, &abis(&["arm64-v8a"])).is_none());
        let reader: Vec<_> = ["Nova-Reader-Android-universal-1.0.0.apk"]
            .map(|name| Asset {
                url: format!("{}v1.0.0/{name}", READER.download_prefix()),
                ..asset(name)
            })
            .to_vec();
        assert!(choose_apk(&P, &reader, &abis(&["arm64-v8a"])).is_none());
        assert_eq!(
            choose_apk(&READER, &reader, &abis(&["arm64-v8a"]))
                .unwrap()
                .name,
            "Nova-Reader-Android-universal-1.0.0.apk"
        );
    }

    #[test]
    fn the_windows_zip_is_picked_by_name_and_url() {
        let mut assets = release_assets();
        assert!(choose_windows_zip(&P, &assets).is_none());
        assets.push(asset("Nova-Windows-x86_64-1.0.0.zip"));
        assert_eq!(
            choose_windows_zip(&P, &assets).unwrap().name,
            "Nova-Windows-x86_64-1.0.0.zip"
        );
        assets[5].url = "https://evil.example/Nova-Windows-x86_64-1.0.0.zip".into();
        assert!(choose_windows_zip(&P, &assets).is_none());
    }

    #[test]
    fn the_appimage_matches_the_cpu() {
        let mut assets = release_assets();
        assets.push(asset("Nova-Linux-x86_64-1.0.0.AppImage"));
        assert_eq!(
            choose_appimage(&P, &assets, "x86_64").unwrap().name,
            "Nova-Linux-x86_64-1.0.0.AppImage"
        );
        assert!(choose_appimage(&P, &assets, "aarch64").is_none());
        assert!(choose_appimage(&P, &release_assets(), "x86_64").is_none());
    }

    #[test]
    fn foreign_urls_and_odd_sizes_are_never_chosen() {
        let mut assets = release_assets();
        assets[1].url = "https://evil.example/Nova-Android-arm64-v8a-1.0.0.apk".into();
        assets[2].size = 0;
        let choice = choose_apk(&P, &assets, &abis(&["arm64-v8a", "armeabi-v7a"])).unwrap();
        assert_eq!(choice.name, "Nova-Android-universal-1.0.0.apk");
        assets[0].size = MAX_BYTES + 1;
        assert!(choose_apk(&P, &assets, &abis(&["arm64-v8a"])).is_none());
    }

    #[test]
    fn digests_and_file_names_are_validated() {
        let hex = "ab".repeat(32);
        assert_eq!(
            parse_digest(Some(&format!("sha256:{hex}"))),
            Some(hex.clone())
        );
        assert_eq!(
            parse_digest(Some(&format!("sha256:{}", hex.to_uppercase()))),
            Some(hex)
        );
        assert_eq!(parse_digest(Some("sha256:abc")), None);
        assert_eq!(parse_digest(Some("md5:00")), None);
        assert_eq!(parse_digest(None), None);
        assert!(safe_file_name("Nova-Android-x86_64-1.0.0.apk").is_some());
        assert!(safe_file_name("Nova-Windows-x86_64-1.0.0.zip").is_some());
        assert!(safe_file_name("Nova-Linux-x86_64-1.0.0.AppImage").is_some());
        for bad in ["../x.apk", "a/b.apk", ".hidden.apk", "x.exe", "a b.apk"] {
            assert!(safe_file_name(bad).is_none(), "{bad}");
        }
    }
}
