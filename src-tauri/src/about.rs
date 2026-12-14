use serde::{Deserialize, Serialize};
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LicenseKind {
    Project,
    SingBox,
    Xray,
    Rust,
    JavaScript,
    ThirdParty,
}
#[derive(Serialize)]
pub struct Document {
    name: &'static str,
    mime: &'static str,
    text: &'static str,
}
#[tauri::command]
pub fn license_document(kind: LicenseKind) -> Document {
    match kind {
        LicenseKind::Project => Document {
            name: "Moth-GPL-3.0.txt",
            mime: "text/plain",
            text: include_str!("../../LICENSE"),
        },
        LicenseKind::SingBox => Document {
            name: "sing-box-GPL-3.0.txt",
            mime: "text/plain",
            text: include_str!("../../licenses/sing-box-GPL-3.0.txt"),
        },
        LicenseKind::Xray => Document {
            name: "Xray-MPL-2.0.txt",
            mime: "text/plain",
            text: include_str!("../../licenses/Xray-MPL-2.0.txt"),
        },
        LicenseKind::Rust => Document {
            name: "Moth-Rust-dependencies.html",
            mime: "text/html",
            text: include_str!("../../licenses/Rust-dependencies.html"),
        },
        LicenseKind::JavaScript => Document {
            name: "Moth-JavaScript.txt",
            mime: "text/plain",
            text: concat!(
                "@tauri-apps/api\n",
                include_str!("../../licenses/tauri-api-MIT.txt"),
                "\njsQR 1.4.0 (https://github.com/cozmo/jsQR)\n",
                include_str!("../../licenses/jsqr-Apache-2.0.txt"),
            ),
        },
        LicenseKind::ThirdParty => Document {
            name: "Moth-third-party.txt",
            mime: "text/plain",
            text: include_str!("../../THIRD_PARTY.md"),
        },
    }
}

#[tauri::command]
pub fn bundled_changelog(english: bool) -> &'static str {
    if english {
        include_str!("../../CHANGELOG.md")
    } else {
        include_str!("../../CHANGELOG.ru.md")
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProjectPage {
    Source,
    Releases,
}
#[tauri::command]
pub fn open_project_page(page: ProjectPage) -> Result<(), &'static str> {
    let url = match page {
        ProjectPage::Source => "https://github.com/Bu11t0N/Moth-Desktop",
        ProjectPage::Releases => "https://github.com/Bu11t0N/Moth-Desktop/releases",
    };
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        let wide: Vec<u16> = url.encode_utf16().chain([0]).collect();
        let action: Vec<u16> = "open".encode_utf16().chain([0]).collect();
        // Both strings are fixed locally, terminated, and live through the call.
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                action.as_ptr(),
                wide.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
            )
        };
        if result as usize > 32 {
            Ok(())
        } else {
            Err("projectPageUnavailable")
        }
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|_| "projectPageUnavailable")
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = url;
        Err("projectPageUnavailable")
    }
}

#[derive(Serialize)]
pub struct ReleaseNote {
    version: String,
    body: String,
}
#[derive(Deserialize)]
struct GitHubRelease {
    tag_name: String,
    body: Option<String>,
    draft: bool,
    prerelease: bool,
}

const RELEASE_LIMIT: usize = 256 * 1024;
const RELEASE_ENDPOINT: &str =
    "https://api.github.com/repos/Bu11t0N/Moth-Desktop/releases?per_page=10";

fn parse_releases(bytes: &[u8]) -> Result<Vec<ReleaseNote>, &'static str> {
    if bytes.len() > RELEASE_LIMIT {
        return Err("releaseHistoryTooLarge");
    }
    let entries: Vec<GitHubRelease> =
        serde_json::from_slice(bytes).map_err(|_| "releaseHistoryInvalid")?;
    let filtered = entries
        .into_iter()
        .filter(|entry| !entry.draft && !entry.prerelease)
        .filter_map(|entry| {
            let version = entry.tag_name.strip_prefix('v')?;
            let segments: Vec<_> = version.split('.').collect();
            if segments.len() != 3
                || segments
                    .iter()
                    .any(|n| n.is_empty() || n.len() > 6 || !n.bytes().all(|b| b.is_ascii_digit()))
            {
                return None;
            }
            let body = entry
                .body
                .unwrap_or_default()
                .chars()
                .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
                .take(16_384)
                .collect();
            Some(ReleaseNote {
                version: version.into(),
                body,
            })
        })
        .take(10)
        .collect::<Vec<_>>();
    if filtered.is_empty() {
        Err("releaseHistoryEmpty")
    } else {
        Ok(filtered)
    }
}

#[tauri::command]
pub async fn release_history() -> Result<Vec<ReleaseNote>, &'static str> {
    // Public notes only; never used as update metadata or to select an installer.
    let client = reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(std::time::Duration::from_secs(3))
        .timeout(std::time::Duration::from_secs(8))
        .user_agent(concat!("Moth-Desktop/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| "releaseHistoryUnavailable")?;
    let mut response = client
        .get(RELEASE_ENDPOINT)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|_| "releaseHistoryUnavailable")?;
    if !response.status().is_success() {
        return Err("releaseHistoryUnavailable");
    }
    if response
        .content_length()
        .is_some_and(|len| len > RELEASE_LIMIT as u64)
    {
        return Err("releaseHistoryTooLarge");
    }
    let mut out = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "releaseHistoryUnavailable")?
    {
        if chunk.len() > RELEASE_LIMIT.saturating_sub(out.len()) {
            return Err("releaseHistoryTooLarge");
        }
        out.extend_from_slice(&chunk);
    }
    parse_releases(&out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn release_notes_only_accept_stable_tags_and_cap_text() {
        let input = serde_json::json!([
            {"tag_name":"v9.0.0-beta.1", "body":"beta", "draft":false,"prerelease":true},
            {"tag_name":"v1.0.0", "body":"hidden", "draft":true,"prerelease":false},
            {"tag_name":"v2.0.0", "body": "ab\u{0000}\ncd", "draft":false,"prerelease":false},
            {"tag_name":"https://invalid.invalid", "body":"link tag","draft":false,"prerelease":false}
        ]);
        let entries = parse_releases(&serde_json::to_vec(&input).unwrap()).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].version, "2.0.0");
        assert_eq!(entries[0].body, "ab\ncd");
        assert!(
            parse_releases(&std::iter::repeat_n(b' ', RELEASE_LIMIT + 1).collect::<Vec<_>>())
                .is_err()
        );
    }
}
