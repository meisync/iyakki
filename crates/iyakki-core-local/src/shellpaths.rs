//! Where the machine keeps its accounts, audit log, AI settings and data: the paths the core program and the UI program start from. Plain data, below the
//! shell (F-SDK-1350); `iyakki_shell::shell::ShellPaths` is this type.

pub struct ShellPaths {
    pub users: String,
    pub audit: String,
    pub ai_conf: String,
    /// Settings, vaults and the knowledge base live here.
    pub data: String,
    /// Start in the hardware check.
    pub hwcheck: bool,
    /// This process is a headless web service (`iyakki serve --profile NAME`): no screen, no sound, no camera, so nothing here may set up
    /// or probe sound hardware.
    pub headless: bool,
}

impl Default for ShellPaths {
    fn default() -> Self {
        Self { users: "/var/lib/iyakki/users.json".into(), audit: "/var/lib/iyakki/audit.log".into(), ai_conf: "/etc/iyakki/ai.conf".into(), data: "/var/lib/iyakki".into(), hwcheck: false, headless: false }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_paths_are_the_images() {
        let p = ShellPaths::default();
        assert_eq!((p.users.as_str(), p.audit.as_str(), p.ai_conf.as_str(), p.data.as_str()), ("/var/lib/iyakki/users.json", "/var/lib/iyakki/audit.log", "/etc/iyakki/ai.conf", "/var/lib/iyakki"));
        assert!(!p.hwcheck && !p.headless);
    }
}
