use super::*;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AppUpdates {
    pub daily: bool,
    pub checked: Option<i64>,
    pub latest: Option<String>,
}

impl AppUpdates {
    pub fn due(&self, now: i64) -> bool {
        self.daily
            && self
                .checked
                .is_none_or(|last| last > now || now.saturating_sub(last) >= 86400)
    }

    pub fn available(&self) -> Option<Version> {
        let version = stable(self.latest.as_deref()?)?;
        let installed = Version::parse(env!("CARGO_PKG_VERSION")).ok()?;
        version
            .cmp_precedence(&installed)
            .is_gt()
            .then_some(version)
    }
}

fn stable(s: &str) -> Option<Version> {
    let v = Version::parse(s).ok()?;
    (v.pre.is_empty() && v.build.is_empty()).then_some(v)
}

fn parse(bytes: &[u8]) -> Result<String> {
    #[derive(Deserialize)]
    struct Release {
        tag_name: String,
        prerelease: bool,
        draft: bool,
    }
    let r: Release = serde_json::from_slice(bytes)?;
    ensure!(
        !r.draft && !r.prerelease,
        "Expected a published stable release"
    );
    let tag = r
        .tag_name
        .strip_prefix('v')
        .context("Missing version prefix")?;
    stable(tag).context("Invalid release version")?;
    Ok(tag.to_owned())
}

pub fn fetch() -> Result<String> {
    #[cfg(windows)]
    let curl =
        std::path::PathBuf::from(std::env::var_os("SystemRoot").context("Missing system root")?)
            .join("System32/curl.exe");
    #[cfg(not(windows))]
    let curl = std::path::PathBuf::from("/usr/bin/curl");
    let mut cmd = process::command(&curl);
    cmd.args([
        "-q",
        "--fail",
        "--silent",
        "--max-time",
        "15",
        "--max-filesize",
        "524288",
        "--proto",
        "=https",
        "https://api.github.com/repos/YlitaloJuha/initd/releases/latest",
    ]);
    parse(&process::output(&mut cmd, 20, 524288)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checks_require_opt_in_and_respect_previous_attempts() -> Result<()> {
        let mut state: AppUpdates = serde_json::from_str("{}")?;
        assert!(!state.due(100000));
        state.daily = true;
        assert!(state.due(100000));
        state.checked = Some(100000);
        let saved: AppUpdates = serde_json::from_slice(&serde_json::to_vec(&state)?)?;
        assert!(!saved.due(100000) && !saved.due(186399));
        assert!(saved.due(186400));
        assert!(saved.due(99999));
        Ok(())
    }
    #[test]
    fn only_newer_stable_versions_qualify() -> Result<()> {
        let mut state = AppUpdates::default();
        for tag in ["v2.5.0-rc.1", "v1.0.0+build", "foo", "v1.0.0/evil", "1.2.3"] {
            assert!(
                parse(
                    format!(r#"{{"tag_name":"{tag}","draft":false,"prerelease":false}}"#)
                        .as_bytes()
                )
                .is_err()
            );
        }
        assert!(parse(br#"{"tag_name":"v3.0.0","draft":true,"prerelease":false}"#).is_err());
        assert!(parse(br#"{"tag_name":"v3.0.0","draft":false,"prerelease":true}"#).is_err());
        for v in [env!("CARGO_PKG_VERSION"), "0.0.1", "bad"] {
            state.latest = Some(v.into());
            assert!(state.available().is_none());
        }
        state.latest = Some(parse(
            br#"{"tag_name":"v100.0.0","draft":false,"prerelease":false,"html_url":"https://example.org"}"#,
        )?);
        assert_eq!(state.available(), Some(Version::new(100, 0, 0)));
        Ok(())
    }
}
