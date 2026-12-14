use anyhow::{Context, Result, ensure};
use plumedrop::{language::Language, tr};
use serde::{Deserialize, Serialize};
use std::{env, fs, path::PathBuf, process::Command};

pub fn base(key: &str, fallback: &str) -> PathBuf {
    env::var_os(key)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").expect("HOME")).join(fallback))
}
pub fn state() -> PathBuf {
    base("XDG_STATE_HOME", ".local/state").join("plumedrop")
}
fn config() -> PathBuf {
    base("XDG_CONFIG_HOME", ".config").join("plumedrop/config.json")
}
fn startup() -> PathBuf {
    base("XDG_CONFIG_HOME", ".config").join("autostart/plumedrop.desktop")
}
pub fn enabled() -> bool {
    startup().is_file()
}
pub fn set_enabled(yes: bool) -> Result<()> {
    let p = startup();
    if yes {
        fs::create_dir_all(p.parent().unwrap())?;
        fs::write(
            p,
            "[Desktop Entry]\nType=Application\nName=PlumeDrop\nName[zh_CN]=羽传 PlumeDrop\nExec=/usr/bin/plumedrop --background\nIcon=plumedrop\nTerminal=false\n",
        )?;
    } else if p.is_file() {
        fs::remove_file(p)?;
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default = "legacy_language")]
    pub language: Language,
    pub name: String,
    pub folder: PathBuf,
    pub concurrent: bool,
}

// Existing installations used a Chinese-only interface.
fn legacy_language() -> Language {
    Language::Zh
}

impl Default for Settings {
    fn default() -> Self {
        let folder = Command::new("xdg-user-dir")
            .arg("DOWNLOAD")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| PathBuf::from(String::from_utf8_lossy(&o.stdout).trim_end()))
            .filter(|p| p.is_absolute() && p.is_dir() && p != &base("HOME", ""))
            .unwrap_or_else(|| base("HOME", "").join("Downloads"));
        Self {
            name: "Linux PC".into(),
            language: Language::System,
            folder,
            concurrent: false,
        }
    }
}
impl Settings {
    pub fn load() -> Result<Self> {
        if !config().exists() {
            return Ok(Self::default());
        }
        Ok(serde_json::from_slice(&fs::read(config())?)
            .context(tr!("Invalid settings file", "设置文件无效"))?)
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.name.trim().is_empty()
                && self.name.chars().count() <= 32
                && !self.name.chars().any(char::is_control),
            tr!(
                "Use 1–32 characters for the device name.",
                "设备名需要 1 到 32 个字符。"
            )
        );
        ensure!(
            self.folder.is_absolute() && self.folder.is_dir(),
            tr!(
                "Choose an existing download folder.",
                "请选择有效的接收文件夹。"
            )
        );
        Ok(())
    }
    pub fn save(&self) -> Result<()> {
        self.validate()?;
        let p = config();
        fs::create_dir_all(p.parent().unwrap())?;
        let tmp = p.with_extension("tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        fs::rename(tmp, p)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_profiles_keep_chinese_and_new_profiles_follow_the_system() {
        let old = r#"{"name":"Linux PC","folder":"/tmp","concurrent":true}"#;
        let mut profile: Settings = serde_json::from_str(old).unwrap();
        assert_eq!(profile.language, Language::Zh);
        assert_eq!(Settings::default().language, Language::System);
        for lang in [Language::En, Language::Zh, Language::System] {
            profile.language = lang;
            let copy: Settings =
                serde_json::from_slice(&serde_json::to_vec(&profile).unwrap()).unwrap();
            assert_eq!(copy.language, lang);
            assert!(copy.concurrent);
        }
    }
}
