use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::Path;

/// Одна закладка. URL хранится в каноническом виде (`https://<инстанция>/...`
/// для страниц сайта или полный внешний URL).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Bookmark {
    pub title: String,
    pub url: String,
}

fn default_instance() -> String {
    crate::core::DEFAULT_INSTANCE.to_string()
}

fn default_true() -> bool {
    true
}

/// Настройки приложения. Файл `settings.json` лежит в приватной директории
/// приложения (`getFilesDir()` на Android, `%APPDATA%\Soap` на Windows).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    /// Включена ли встроенная Holo-тема для страниц инстанции.
    #[serde(default = "default_true")]
    pub holo_theme: bool,
    /// Закладки пользователя (новые добавляются в конец списка).
    #[serde(default)]
    pub bookmarks: Vec<Bookmark>,
    /// Номер версии схемы настроек (для миграций).
    #[serde(default)]
    pub schema: u32,
    /// Адрес инстанции soap без завершающего слэша (по умолчанию https://soap.ynd.su).
    #[serde(default = "default_instance")]
    pub instance_url: String,
    /// Cookie-заголовок сессии аккаунта soap (после входа через настройки).
    #[serde(default)]
    pub account_cookie: String,
    /// Логин/email вошедшего аккаунта (для отображения).
    #[serde(default)]
    pub account_login: String,
    /// Ник вошедшего аккаунта (для отображения).
    #[serde(default)]
    pub account_nick: String,
    /// Тихо устанавливать скачанные APK через root (su + pm install).
    #[serde(default)]
    pub silent_install_root: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            holo_theme: true,
            bookmarks: Vec::new(),
            schema: 2,
            instance_url: default_instance(),
            account_cookie: String::new(),
            account_login: String::new(),
            account_nick: String::new(),
            silent_install_root: false,
        }
    }
}

impl Settings {
    pub fn load(dir: &Path) -> Settings {
        let path = dir.join("settings.json");
        match fs::read_to_string(&path) {
            Ok(text) => {
                let mut s: Settings = serde_json::from_str(&text).unwrap_or_else(|_| Settings::default());
                // Старые версии могли сохранить адрес с завершающим слэшем.
                s.instance_url = s.instance_url.trim().trim_end_matches('/').to_string();
                if s.instance_url.is_empty() {
                    s.instance_url = default_instance();
                }
                s
            }
            Err(_) => Settings::default(),
        }
    }

    pub fn save(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let path = dir.join("settings.json");
        let tmp = dir.join("settings.json.tmp");
        let json = serde_json::to_vec_pretty(self)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        fs::write(&tmp, json)?;
        // На Windows rename поверх существующего файла может не сработать.
        #[cfg(windows)]
        {
            let _ = fs::remove_file(&path);
        }
        fs::rename(&tmp, &path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_sane() {
        let s = Settings::default();
        assert!(s.holo_theme);
        assert!(s.bookmarks.is_empty());
        assert_eq!(s.instance_url, "https://soap.ynd.su");
        assert!(!s.silent_install_root);
        assert!(s.account_cookie.is_empty());
        assert_eq!(s.schema, 2);
    }

    #[test]
    fn round_trip() {
        let dir = std::env::temp_dir().join(format!(
            "soap-settings-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let mut s = Settings::default();
        s.bookmarks.push(Bookmark {
            title: "Поиск".into(),
            url: "https://soap.ynd.su/search.html?q=test".into(),
        });
        s.holo_theme = false;
        s.instance_url = "https://soap.example.org".into();
        s.account_cookie = "sid=abc".into();
        s.account_login = "user@example.org".into();
        s.account_nick = "nick".into();
        s.silent_install_root = true;
        s.save(&dir).unwrap();
        let loaded = Settings::load(&dir);
        assert!(!loaded.holo_theme);
        assert_eq!(loaded.bookmarks.len(), 1);
        assert_eq!(loaded.bookmarks[0].title, "Поиск");
        assert_eq!(loaded.instance_url, "https://soap.example.org");
        assert_eq!(loaded.account_cookie, "sid=abc");
        assert_eq!(loaded.account_login, "user@example.org");
        assert_eq!(loaded.account_nick, "nick");
        assert!(loaded.silent_install_root);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_settings_without_new_fields_load() {
        let dir = std::env::temp_dir().join(format!("soap-settings-old-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("settings.json"), r#"{"holo_theme":true,"bookmarks":[],"schema":1}"#).unwrap();
        let loaded = Settings::load(&dir);
        assert_eq!(loaded.instance_url, "https://soap.ynd.su");
        assert!(!loaded.silent_install_root);
        assert!(loaded.account_cookie.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }
}
