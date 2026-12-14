//! One language for the UI, tray and background workers. Switching is disabled
//! for the duration of a transfer, so a conversation never changes language.
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
#[repr(i32)]
pub enum Language {
    #[default]
    System,
    En,
    Zh,
}

static CHINESE: AtomicBool = AtomicBool::new(false);

pub fn chinese() -> bool {
    CHINESE.load(Ordering::Relaxed)
}

pub fn system_chinese() -> bool {
    ["LC_ALL", "LC_MESSAGES", "LANGUAGE", "LANG"]
        .into_iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|s| !s.is_empty())
        .is_some_and(|s| chinese_locale(&s))
}
fn chinese_locale(locale: &str) -> bool {
    locale
        .split(['_', '-', '.', ':', '@'])
        .next()
        .is_some_and(|tag| tag.eq_ignore_ascii_case("zh"))
}
impl Language {
    pub fn from_index(index: i32) -> Self {
        match index {
            1 => Self::En,
            2 => Self::Zh,
            _ => Self::System,
        }
    }
    pub fn apply(self) {
        CHINESE.store(
            match self {
                Self::En => false,
                Self::Zh => true,
                Self::System => system_chinese(),
            },
            Ordering::Relaxed,
        );
    }
}

#[macro_export]
macro_rules! tr {
    ($en:literal, $zh:literal $(,)?) => {
        if $crate::language::chinese() {
            $zh
        } else {
            $en
        }
    };
}

#[macro_export]
macro_rules! trf {
    ($en:literal, $zh:literal $(, $arg:expr)* $(,)?) => {
        if $crate::language::chinese() { format!($zh $(,$arg)*) } else { format!($en $(,$arg)*) }
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn locale_and_language_choices() {
        for tag in ["zh", "zh_CN.UTF-8", "zh-Hans", "zh_TW:en"] {
            assert!(chinese_locale(tag));
        }
        for tag in ["en_US", "en:zh", "C.UTF-8", "", "zho"] {
            assert!(!chinese_locale(tag));
        }
        for lang in [Language::System, Language::En, Language::Zh] {
            assert_eq!(Language::from_index(lang as i32), lang);
        }
        Language::Zh.apply();
        assert_eq!(tr!("Send", "发送"), "发送");
        Language::En.apply();
        assert_eq!(trf!("Files · {}", "文件 · {}", 2), "Files · 2");
    }
}
