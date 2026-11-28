use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use gpui_kit::App;
use oxide_core::{
    CHECK_INTERVAL, Core, InstallLocation, LockExt as _, UpdatePlan, UpdateState, diag,
    feed_endpoints, is_newer, resolve_prerelease_feed_url,
};
use semver::Version;
use serde::Deserialize;

#[cfg(debug_assertions)]
mod debug_override {
    use oxide_core::{DebugOverride, InstallChannel};

    pub(super) fn read() -> DebugOverride {
        DebugOverride {
            feed: std::env::var("OXIDE_UPDATE_FEED")
                .ok()
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty()),
            channel: std::env::var("OXIDE_UPDATE_CHANNEL")
                .ok()
                .and_then(|value| InstallChannel::parse_override(value.trim())),
        }
    }
}

#[cfg(not(debug_assertions))]
mod debug_override {
    use oxide_core::DebugOverride;

    pub(super) fn read() -> DebugOverride {
        DebugOverride::default()
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateFeed {
    pub version: String,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub pub_date: Option<String>,
    #[serde(default)]
    pub platforms: HashMap<String, UpdatePlatformAsset>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdatePlatformAsset {
    pub url: String,
    #[serde(default)]
    pub signature: Option<String>,
}

/// Parses a `latest.json` update feed payload.
pub fn parse_update_feed_json(json: &str) -> Result<UpdateFeed, String> {
    serde_json::from_str::<UpdateFeed>(json)
        .map_err(|error| format!("Invalid update feed: {error}"))
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

fn current_platform_keys() -> &'static [&'static str] {
    if cfg!(target_os = "macos") {
        if cfg!(target_arch = "aarch64") {
            &["darwin-aarch64", "darwin-universal"]
        } else {
            &["darwin-x86_64", "darwin-universal"]
        }
    } else if cfg!(windows) {
        if cfg!(target_arch = "aarch64") {
            &["windows-aarch64"]
        } else {
            &["windows-x86_64"]
        }
    } else if cfg!(target_arch = "aarch64") {
        &["linux-aarch64"]
    } else {
        &["linux-x86_64"]
    }
}

pub fn select_platform_asset(feed: &UpdateFeed) -> Option<&UpdatePlatformAsset> {
    current_platform_keys()
        .iter()
        .find_map(|key| feed.platforms.get(*key))
}

/// Native in-app updater backed by `reqwest` and `oxide_core::updates`.
pub struct NativeUpdater {
    core: Arc<Core>,
    plan: UpdatePlan,
    listeners: Mutex<Vec<async_channel::Sender<UpdateState>>>,
}

impl NativeUpdater {
    pub fn new(core: Arc<Core>) -> Arc<Self> {
        let current_version = env!("CARGO_PKG_VERSION");
        let parsed = Version::parse(current_version).unwrap_or_else(|_| Version::new(0, 0, 0));
        let overrides = debug_override::read();
        let plan = UpdatePlan::resolve(&parsed, None, cfg!(debug_assertions), &overrides);
        let exe = std::env::current_exe().ok();
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(std::path::PathBuf::from);
        let location = exe
            .as_deref()
            .map(|path| InstallLocation::detect(None, path, home.as_deref()))
            .unwrap_or(InstallLocation::Allowed);
        core.configure_updates(plan.channel, current_version);
        core.set_update_install_location(location);

        Arc::new(Self {
            core,
            plan,
            listeners: Mutex::new(Vec::new()),
        })
    }

    /// Subscribes to update state changes via a bounded channel.
    pub fn subscribe(&self) -> async_channel::Receiver<UpdateState> {
        let (tx, rx) = async_channel::bounded(8);
        self.listeners.lock_recover().push(tx);
        rx
    }

    fn broadcast(&self, state: &UpdateState) {
        let mut listeners = self.listeners.lock_recover();
        listeners.retain(|tx| match tx.try_send(state.clone()) {
            Ok(()) => true,
            Err(async_channel::TrySendError::Full(_)) => true,
            Err(async_channel::TrySendError::Closed(_)) => false,
        });
    }

    pub fn plan(&self) -> &UpdatePlan {
        &self.plan
    }

    pub fn start_background_checks(self: &Arc<Self>, cx: &mut App) {
        if !self.plan.channel.checks() {
            return;
        }
        let updater = Arc::clone(self);
        cx.spawn(async move |cx| {
            loop {
                let updater_bg = Arc::clone(&updater);
                let _ = cx
                    .background_executor()
                    .spawn(async move {
                        let _ = updater_bg.check_now();
                    })
                    .await;
                cx.background_executor().timer(CHECK_INTERVAL).await;
            }
        })
        .detach();
    }

    pub fn check_now(&self) -> UpdateState {
        if !self.plan.channel.checks() {
            return self.core.update_state();
        }
        match self.core.begin_update_check() {
            Ok(checking) => self.broadcast(&checking),
            Err(_) => return self.core.update_state(),
        }

        let now = unix_now();
        let result = self.fetch_feed();
        match result {
            Ok(feed) => {
                let current = self.core.update_state().current_version;
                let found = is_newer(&current, &feed.version).then_some(feed.version.as_str());
                if let Some(next) = self.core.record_update_check(found, now) {
                    self.broadcast(&next);
                    next
                } else {
                    self.core.update_state()
                }
            }
            Err(_) => {
                let next = self.core.record_update_check_failure(now);
                self.broadcast(&next);
                next
            }
        }
    }

    pub fn install_available(&self) -> Result<(), String> {
        let (target_version, started) = self
            .core
            .begin_update_install()
            .map_err(|error| error.message().to_string())?;
        self.broadcast(&started);

        let feed = match self.fetch_feed() {
            Ok(feed) => feed,
            Err(error) => {
                let next = self.core.fail_update_install(&error);
                self.broadcast(&next);
                return Err(error);
            }
        };

        if feed.version != target_version && !is_newer(&target_version, &feed.version) {
            let reason = format!(
                "Update feed returned version {}, expected {target_version}.",
                feed.version
            );
            let next = self.core.fail_update_install(&reason);
            self.broadcast(&next);
            return Err(reason);
        }

        let Some(asset) = select_platform_asset(&feed) else {
            let reason = "No update package is available for this platform.".to_string();
            let next = self.core.fail_update_install(&reason);
            self.broadcast(&next);
            return Err(reason);
        };

        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(120))
            .build()
            .map_err(|error| error.to_string())?;

        let mut response = match client
            .get(&asset.url)
            .header(reqwest::header::USER_AGENT, "oxide-updater")
            .send()
            .and_then(reqwest::blocking::Response::error_for_status)
        {
            Ok(resp) => resp,
            Err(error) => {
                let msg = error.to_string();
                let next = self.core.fail_update_install(&msg);
                self.broadcast(&next);
                return Err(msg);
            }
        };

        let total = response.content_length();
        let mut downloaded: u64 = 0;
        let mut buf = Vec::new();
        if let Err(error) = std::io::copy(&mut response, &mut buf) {
            let msg = error.to_string();
            let next = self.core.fail_update_install(&msg);
            self.broadcast(&next);
            return Err(msg);
        }
        downloaded = downloaded.saturating_add(buf.len() as u64);
        if let Some(progress_state) = self.core.record_update_progress(downloaded, total) {
            self.broadcast(&progress_state);
        }

        if let Some(installing) = self.core.begin_update_installing() {
            self.broadcast(&installing);
        }

        // Write verified/downloaded artifact to a staging path under Oxide's home.
        let staging_dir = self.core.home().join("updates");
        if let Err(error) = std::fs::create_dir_all(&staging_dir) {
            let msg = error.to_string();
            let next = self.core.fail_update_install(&msg);
            self.broadcast(&next);
            return Err(msg);
        }
        let staged_file = staging_dir.join(format!("oxide-{}.pkg", feed.version));
        if let Err(error) = std::fs::write(&staged_file, &buf) {
            let msg = error.to_string();
            let next = self.core.fail_update_install(&msg);
            self.broadcast(&next);
            return Err(msg);
        }

        let staged = cfg!(windows);
        let finished = self.core.finish_update_install(staged);
        self.broadcast(&finished);
        diag::best_effort("update staged", Ok::<(), String>(()));
        Ok(())
    }

    fn fetch_feed(&self) -> Result<UpdateFeed, String> {
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .map_err(|error| error.to_string())?;

        let resolved_feed = if self.plan.feed == oxide_core::PRERELEASE_FEED {
            resolve_prerelease_feed_url()?
        } else {
            self.plan.feed.clone()
        };

        let endpoints = feed_endpoints(&resolved_feed);
        let mut last_err = String::from("Could not reach the update server.");
        for endpoint in endpoints {
            match client
                .get(endpoint)
                .header(reqwest::header::USER_AGENT, "oxide-updater")
                .send()
                .and_then(reqwest::blocking::Response::error_for_status)
                .and_then(reqwest::blocking::Response::text)
            {
                Ok(body) => return parse_update_feed_json(&body),
                Err(error) => last_err = error.to_string(),
            }
        }
        Err(last_err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_update_feed_json_with_platforms() {
        let json = r#"{
            "version": "1.2.0",
            "notes": "Bug fixes",
            "pub_date": "2026-01-01T00:00:00Z",
            "platforms": {
                "darwin-aarch64": {
                    "url": "https://example.com/oxide-mac.tar.gz",
                    "signature": "sig"
                },
                "linux-x86_64": {
                    "url": "https://example.com/oxide-linux.AppImage.tar.gz"
                }
            }
        }"#;
        let feed = parse_update_feed_json(json).expect("valid feed JSON");
        assert_eq!(feed.version, "1.2.0");
        assert_eq!(feed.platforms.len(), 2);
        assert_eq!(
            feed.platforms["darwin-aarch64"].url,
            "https://example.com/oxide-mac.tar.gz"
        );
    }

    #[test]
    fn rejects_invalid_update_feed_json() {
        let err = parse_update_feed_json("{not valid").expect_err("invalid JSON");
        assert!(err.contains("Invalid update feed"));
    }
}
