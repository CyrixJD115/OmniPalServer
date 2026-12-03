//! Panel settings owned by the auth service: the login toggle, the shared
//! `panel_settings.yaml` merge helper, and the public login-page info payload.

use omnipal_core::files::atomic_write;
use serde_json::{Value, json};

use super::Auth;
use super::consts::DEFAULT_PANEL_SETTINGS;

impl Auth {
    pub fn login_enabled(&self) -> bool {
        self.login_enabled
            .load(std::sync::atomic::Ordering::Relaxed)
    }
    pub async fn set_login_enabled(&self, enabled: bool) -> anyhow::Result<()> {
        self.login_enabled
            .store(enabled, std::sync::atomic::Ordering::Relaxed);
        self.update_panel_settings(|settings| {
            settings["login_enabled"] = enabled.into();
        })
        .await
    }
    /// Merge one or more keys into `panel_settings.yaml`, preserving the rest.
    async fn update_panel_settings(
        &self,
        mutate: impl FnOnce(&mut serde_yaml::Value),
    ) -> anyhow::Result<()> {
        let mut settings: serde_yaml::Value = match tokio::fs::read_to_string(
            self.config.data_dir.join(DEFAULT_PANEL_SETTINGS),
        )
        .await
        {
            Ok(text) => serde_yaml::from_str(&text).unwrap_or_else(|_| serde_yaml::Value::Null),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => serde_yaml::Value::Null,
            Err(e) => return Err(e.into()),
        };
        if !settings.is_mapping() {
            settings = serde_yaml::Value::Mapping(serde_yaml::Mapping::new());
        }
        mutate(&mut settings);
        atomic_write(
            &self.config.data_dir.join(DEFAULT_PANEL_SETTINGS),
            serde_yaml::to_string(&settings)?.as_bytes(),
        )
        .await
    }
    /// True while the seeded default password is still in place. Used to pin
    /// the listener to loopback until first-run setup is complete and to warn
    /// inside the panel; deliberately NOT part of the public login-page
    /// payload, where it would advertise the working default pair.
    pub fn default_credentials_active(&self) -> bool {
        self.default_credentials
            .load(std::sync::atomic::Ordering::Relaxed)
    }
    /// Public login-page info: whether the login form is used at all.
    pub fn panel_info(&self) -> Value {
        json!({
            "login_enabled": self.login_enabled(),
        })
    }
}
