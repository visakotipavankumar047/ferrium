use std::fmt;

/// Redacted API key wrapper that never prints the secret in Debug or Display output.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiKey(String);

impl ApiKey {
    pub fn new(raw: impl Into<String>) -> Option<Self> {
        let trimmed = raw.into().trim().to_string();
        if trimmed.is_empty() {
            None
        } else {
            Some(Self(trimmed))
        }
    }

    pub fn from_env() -> Option<Self> {
        std::env::var("OPENAI_API_KEY").ok().and_then(Self::new)
    }

    pub fn from_env_or_keychain() -> Option<Self> {
        Self::from_env().or_else(Self::load_from_keychain)
    }

    #[cfg(target_os = "macos")]
    pub fn load_from_keychain() -> Option<Self> {
        let out = std::process::Command::new("/usr/bin/security")
            .args([
                "find-generic-password",
                "-a",
                "ferrum",
                "-s",
                "com.ferrum.openai",
                "-w",
            ])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let s = String::from_utf8(out.stdout).ok()?;
        Self::new(s)
    }

    #[cfg(not(target_os = "macos"))]
    pub fn load_from_keychain() -> Option<Self> {
        None
    }

    #[cfg(target_os = "macos")]
    pub fn save_to_keychain(&self) {
        let _ = std::process::Command::new("/usr/bin/security")
            .args([
                "add-generic-password",
                "-U",
                "-a",
                "ferrum",
                "-s",
                "com.ferrum.openai",
                "-w",
                self.expose(),
            ])
            .output();
    }

    #[cfg(not(target_os = "macos"))]
    pub fn save_to_keychain(&self) {}

    #[cfg(target_os = "macos")]
    pub fn clear_keychain() {
        let _ = std::process::Command::new("/usr/bin/security")
            .args([
                "delete-generic-password",
                "-a",
                "ferrum",
                "-s",
                "com.ferrum.openai",
            ])
            .output();
    }

    #[cfg(not(target_os = "macos"))]
    pub fn clear_keychain() {}

    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn masked(&self) -> String {
        let len = self.0.len();
        if len <= 8 {
            return "****".to_string();
        }
        format!("{}...{} ({len} chars)", &self.0[..5], &self.0[len - 4..])
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiKey(<REDACTED>)")
    }
}

impl fmt::Display for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<REDACTED>")
    }
}
