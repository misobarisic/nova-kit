//! GitHub's release JSON, the cached form and the version rules.
use serde::{Deserialize, Serialize};

/// One downloadable file of a release (only installer files are kept).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    /// The download URL. GitHub's API sends it as `browser_download_url`
    /// next to its own API `url`, so the response is read through
    /// [`GithubRelease`]; this struct is the cached form only.
    pub url: String,
    #[serde(default)]
    pub size: u64,
    /// `sha256:<hex>`, published by GitHub for assets uploaded since mid-2025.
    #[serde(default)]
    pub digest: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    /// Release notes, markdown; bounded before they are cached.
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

/// GitHub's release JSON as sent. Kept apart from the cached [`Release`]:
/// every real asset carries both `url` (the API URL) and
/// `browser_download_url`, and mapping both onto one field (an alias) makes
/// serde reject each response as a duplicate field, which failed every
/// update check in Nova 0.0.68 to 0.0.71.
#[derive(Deserialize)]
pub struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

impl GithubRelease {
    pub fn parse(body: &[u8]) -> serde_json::Result<Release> {
        let release: Self = serde_json::from_slice(body)?;
        Ok(Release {
            tag_name: release.tag_name,
            draft: release.draft,
            prerelease: release.prerelease,
            body: release.body,
            assets: release
                .assets
                .into_iter()
                .map(|asset| Asset {
                    name: asset.name,
                    url: asset.browser_download_url,
                    size: asset.size,
                    digest: asset.digest,
                })
                .collect(),
        })
    }
}

impl Release {
    /// The stable version this release names; `None` for drafts,
    /// pre-releases and tags that are not a plain version.
    pub fn version(&self) -> Option<semver::Version> {
        if self.draft || self.prerelease || self.tag_name.len() > 128 {
            return None;
        }
        let version =
            semver::Version::parse(self.tag_name.strip_prefix('v').unwrap_or(&self.tag_name))
                .ok()?;
        version.pre.is_empty().then_some(version)
    }

    pub fn newer_than(&self, base: &str) -> bool {
        self.version()
            .zip(semver::Version::parse(base).ok())
            .is_some_and(|(latest, current)| latest.cmp_precedence(&current).is_gt())
    }

    /// Keeps the cached copy small: installer assets and a bounded body only.
    pub fn trimmed(mut self) -> Self {
        self.assets.retain(|a| {
            (a.name.ends_with(".apk") || a.name.ends_with(".zip") || a.name.ends_with(".AppImage"))
                && a.name.len() <= 128
                && a.url.len() <= 512
        });
        self.assets.truncate(8);
        if let Some(body) = &mut self.body
            && body.len() > 8 * 1024
        {
            let mut end = 8 * 1024;
            while !body.is_char_boundary(end) {
                end -= 1;
            }
            body.truncate(end);
        }
        self
    }

    /// The release page in `repo`. Only a parsed version can form the path;
    /// never open a server-supplied URL.
    pub fn page_url(&self, repo: &str) -> Option<String> {
        self.version()?;
        Some(format!(
            "https://github.com/{repo}/releases/tag/{}",
            self.tag_name
        ))
    }
}

/// Release notes as plain text for the dialog: markdown markers dropped,
/// bullets as dots, blank runs collapsed, bounded to `limit` characters.
pub fn plain_notes(markdown: &str, limit: usize) -> String {
    let mut out = String::new();
    let mut blank = true;
    for raw in markdown.lines() {
        let mut line = raw.trim().trim_start_matches('#').trim().to_string();
        if let Some(rest) = line.strip_prefix("* ").or_else(|| line.strip_prefix("- ")) {
            line = format!("• {rest}");
        }
        // `[text](url)` keeps its text only.
        while let (Some(open), Some(mid)) = (line.find('['), line.find("](")) {
            let Some(close) = line[mid..].find(')').map(|i| mid + i) else {
                break;
            };
            if open >= mid {
                break;
            }
            line = format!(
                "{}{}{}",
                &line[..open],
                &line[open + 1..mid],
                &line[close + 1..]
            );
        }
        let line = line.replace("**", "").replace("__", "").replace('`', "");
        if line.is_empty() {
            if !blank {
                out.push('\n');
            }
            blank = true;
            continue;
        }
        blank = false;
        out.push_str(&line);
        out.push('\n');
    }
    let out = out.trim().to_string();
    if out.chars().count() <= limit {
        return out;
    }
    let cut: String = out.chars().take(limit).collect();
    format!("{}…", cut.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TEST_PRODUCT;
    use crate::assets;

    fn release(tag: &str) -> Release {
        Release {
            tag_name: tag.into(),
            draft: false,
            prerelease: false,
            body: None,
            assets: Vec::new(),
        }
    }

    #[test]
    fn releases_compare_semantically_and_never_offer_downgrades() {
        assert!(release("v0.0.10").newer_than("0.0.9"));
        assert!(!release("v0.0.9").newer_than("0.0.10"));
        assert!(!release("v0.0.10+build.2").newer_than("0.0.10+build.1"));
        for tag in [
            "v0.0.11-beta.1",
            "latest",
            "../../evil",
            "https://example.com",
        ] {
            assert!(!release(tag).newer_than("0.0.10"));
            assert!(release(tag).page_url("misobarisic/nova").is_none());
        }
        let mut draft = release("v9.0.0");
        draft.draft = true;
        assert!(!draft.newer_than("0.0.10"));
        let mut prerelease = release("v9.0.0");
        prerelease.prerelease = true;
        assert!(!prerelease.newer_than("0.0.10"));
        assert_eq!(
            release("v1.2.3")
                .page_url("misobarisic/nova-reader")
                .as_deref(),
            Some("https://github.com/misobarisic/nova-reader/releases/tag/v1.2.3")
        );
    }

    #[test]
    fn github_release_json_parses_and_trims_to_installers() {
        // Real assets carry the API `url` beside `browser_download_url`.
        let json = r#"{"tag_name":"v0.0.68","draft":false,"prerelease":false,"body":null,
            "assets":[{"url":"https://api.github.com/repos/misobarisic/nova/releases/assets/1",
              "name":"Nova-Android-universal-0.0.68.apk","size":5,
              "browser_download_url":"https://github.com/misobarisic/nova/releases/download/v0.0.68/Nova-Android-universal-0.0.68.apk",
              "digest":"sha256:00"},
              {"url":"https://api.github.com/repos/misobarisic/nova/releases/assets/2",
               "name":"Nova.deb","size":1,"browser_download_url":"https://x/y"}]}"#;
        let release = GithubRelease::parse(json.as_bytes()).unwrap().trimmed();
        assert_eq!(release.assets.len(), 1);
        assert!(release.assets[0].url.starts_with("https://github.com/"));
        // The cached form round-trips through the `url` name.
        let again: Release =
            serde_json::from_str(&serde_json::to_string(&release).unwrap()).unwrap();
        assert_eq!(again.assets[0].url, release.assets[0].url);
    }

    #[test]
    fn the_published_nova_v0_0_71_release_parses_with_every_asset() {
        // GitHub's own response for Nova v0.0.71 (notes and uploader shortened).
        let body = include_bytes!("testdata/release-v0.0.71.json");
        let release = GithubRelease::parse(body).unwrap();
        assert_eq!(release.version(), Some(semver::Version::new(0, 0, 71)));
        assert!(release.newer_than("0.0.69"));
        let release = release.trimmed();
        // Four APKs, the Windows zip and the AppImage; the .deb is dropped.
        assert_eq!(release.assets.len(), 6);
        for asset in &release.assets {
            assert!(
                asset
                    .url
                    .starts_with("https://github.com/misobarisic/nova/releases/download/v0.0.71/")
            );
            assert!(asset.size > 0);
            assert!(
                asset
                    .digest
                    .as_deref()
                    .is_some_and(|d| d.starts_with("sha256:") && d.len() == 71)
            );
        }
    }

    #[test]
    fn the_published_nova_v0_0_71_release_offers_a_file_for_every_platform() {
        let body = include_bytes!("testdata/release-v0.0.71.json");
        let list = GithubRelease::parse(body).unwrap().trimmed().assets;
        let abis = |list: &[&str]| list.iter().map(|abi| abi.to_string()).collect::<Vec<_>>();
        let p = &TEST_PRODUCT;
        let phone = assets::choose_apk(p, &list, &abis(&["arm64-v8a", "armeabi-v7a"])).unwrap();
        assert_eq!(phone.name, "Nova-Android-arm64-v8a-0.0.71.apk");
        assert!(phone.sha256.is_some());
        let tv = assets::choose_apk(p, &list, &abis(&["armeabi-v7a", "armeabi"])).unwrap();
        assert_eq!(tv.name, "Nova-Android-armeabi-v7a-0.0.71.apk");
        let other = assets::choose_apk(p, &list, &abis(&["mips"])).unwrap();
        assert_eq!(other.name, "Nova-Android-universal-0.0.71.apk");
        let zip = assets::choose_windows_zip(p, &list).unwrap();
        assert_eq!(zip.name, "Nova-Windows-x86_64-0.0.71.zip");
        assert!(zip.sha256.is_some());
        let appimage = assets::choose_appimage(p, &list, "x86_64").unwrap();
        assert_eq!(appimage.name, "Nova-Linux-x86_64-0.0.71.AppImage");
    }

    #[test]
    fn notes_lose_markdown_and_are_bounded() {
        let md =
            "## What's new\n\n\n* **Faster** [search](https://x.y/z)\n- `fix` crash\n\nFull text";
        assert_eq!(
            plain_notes(md, 200),
            "What's new\n\n• Faster search\n• fix crash\n\nFull text"
        );
        assert_eq!(plain_notes("abcdef", 3), "abc…");
        assert_eq!(plain_notes("", 3), "");
    }
}
