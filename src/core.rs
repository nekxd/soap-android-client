//! Платформенно-независимая логика приложения Soap.
//!
//! Здесь нет ни Android API, ни HTTP-сервера: только состояние, настройки,
//! закладки, выбор инстанции и аккаунта, сопоставление URL и вкладок и
//! формирование ответов для тонкого Java-хоста. Благодаря этому логика
//! полностью покрывается обычными юнит-тестами `cargo test` на любой ОС.

use crate::settings::{Bookmark, Settings};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

/// Канонический адрес сайта по умолчанию (инстанция soap).
pub const DEFAULT_INSTANCE: &str = "https://soap.ynd.su";
/// Совместимый псевдоним по умолчанию.
pub const UPSTREAM_ORIGIN: &str = DEFAULT_INSTANCE;

pub const TAB_HOME: i32 = 0;
pub const TAB_SEARCH: i32 = 1;
pub const TAB_CHAT: i32 = 2;
pub const TAB_SOFT: i32 = 3;
pub const TAB_COUNT: usize = 4;

pub const ACTION_REFRESH: i32 = 1;
pub const ACTION_BOOKMARK_ADD: i32 = 2;
pub const ACTION_BOOKMARKS_OPEN: i32 = 3;
pub const ACTION_THEME_TOGGLE: i32 = 4;
pub const ACTION_SHARE: i32 = 5;
pub const ACTION_OPEN_EXTERNAL: i32 = 6;
pub const ACTION_ABOUT: i32 = 7;
pub const ACTION_BOOKMARKS_CLEAR: i32 = 8;
pub const ACTION_EXIT: i32 = 9;
/// Настройки (обрабатывается Java-хостом).
pub const ACTION_SETTINGS: i32 = 10;
/// Список загрузок (обрабатывается Java-хостом).
pub const ACTION_DOWNLOADS: i32 = 11;

/// Специальный ответ для Java-хоста: не загружать страницу, а сфокусировать
/// поле поиска на уже открытой странице результатов.
pub const TOKEN_FOCUS_SEARCH: &str = "__focus_search__";

/// Нормализует адрес инстанции: добавляет https://, убирает завершающий слэш,
/// проверяет схему, хост и порт. Путь и параметры не допускаются.
pub fn normalize_instance(input: &str) -> Result<String, String> {
    let mut s = input.trim().to_string();
    while s.ends_with('/') {
        s.pop();
    }
    if s.is_empty() {
        return Err("Укажите адрес инстанции, например https://soap.ynd.su".to_string());
    }
    if !s.contains("://") {
        s = format!("https://{s}");
    }
    let (scheme, rest) = s.split_once("://").unwrap();
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "https" && scheme != "http" {
        return Err("Поддерживаются только адреса http:// и https://".to_string());
    }
    if rest.is_empty() {
        return Err("В адресе не указан сервер".to_string());
    }
    if rest.contains('/') {
        return Err("Укажите только адрес сервера без пути: https://example.com".to_string());
    }
    if rest.contains(['?', '#', '@', ' ', '\t', '\n', '\r']) {
        return Err("Недопустимые символы в адресе инстанции".to_string());
    }
    let rest = rest.to_ascii_lowercase();
    let (host, port_part) = match rest.rsplit_once(':') {
        Some((h, p)) if !h.contains(':') => (h.to_string(), Some(p.to_string())),
        _ => (rest.clone(), None),
    };
    if host.is_empty() {
        return Err("В адресе не указан сервер".to_string());
    }
    if !host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    {
        return Err("Имя сервера может содержать только латиницу, цифры, точки и дефис".to_string());
    }
    if host.starts_with('.')
        || host.ends_with('.')
        || host.contains("..")
        || host.starts_with('-')
        || host.ends_with('-')
    {
        return Err("Некорректное имя сервера".to_string());
    }
    let mut port: Option<u16> = None;
    if let Some(p) = port_part {
        if p.is_empty() || !p.chars().all(|c| c.is_ascii_digit()) {
            return Err("Некорректный порт".to_string());
        }
        let n: u32 = p.parse().map_err(|_| "Некорректный порт".to_string())?;
        if n == 0 || n > 65535 {
            return Err("Порт должен быть от 1 до 65535".to_string());
        }
        port = Some(n as u16);
    }
    let default_port = if scheme == "https" { 443 } else { 80 };
    let host_port = match port {
        Some(p) if p != default_port => format!("{host}:{p}"),
        _ => host,
    };
    Ok(format!("{scheme}://{host_port}"))
}

/// Хост (с портом, если нестандартный) из нормализованного origin.
pub fn host_of(origin: &str) -> String {
    origin
        .split_once("://")
        .map(|(_, rest)| rest.trim_end_matches('/').to_string())
        .unwrap_or_else(|| origin.to_string())
}

/// Варианты записи адреса инстанции, которые нужно переписывать на локальный
/// origin: https://host, http://host, //host и (для совместимости со старыми
/// закладками/ссылками) soap.ynd.su.
pub fn host_variants(instance_origin: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if let Some((_, rest)) = instance_origin.split_once("://") {
        let rest = rest.trim_end_matches('/');
        out.push(format!("https://{rest}"));
        out.push(format!("http://{rest}"));
        out.push(format!("//{rest}"));
    }
    for legacy in [
        "https://soap.ynd.su",
        "http://soap.ynd.su",
        "//soap.ynd.su",
    ] {
        if !out.iter().any(|v| v == legacy) {
            out.push(legacy.to_string());
        }
    }
    out
}

pub struct Core {
    /// Локальный origin прокси, например `http://127.0.0.1:34567`.
    pub origin: String,
    /// Приватная директория приложения (на Android — `getFilesDir()`).
    pub data_dir: PathBuf,
    pub version: String,
    settings: RwLock<Settings>,
    instance: RwLock<String>,
}

impl Core {
    pub fn new(origin: String, data_dir: PathBuf, version: &str) -> Self {
        let settings = Settings::load(&data_dir);
        let instance = normalize_instance(&settings.instance_url)
            .unwrap_or_else(|_| DEFAULT_INSTANCE.to_string());
        Core {
            origin,
            data_dir,
            version: version.to_string(),
            settings: RwLock::new(settings),
            instance: RwLock::new(instance),
        }
    }

    pub fn holo_theme_enabled(&self) -> bool {
        self.settings.read().map(|s| s.holo_theme).unwrap_or(true)
    }

    pub fn bookmarks(&self) -> Vec<Bookmark> {
        self.settings
            .read()
            .map(|s| s.bookmarks.clone())
            .unwrap_or_default()
    }

    /// Текущий адрес инстанции (например, https://soap.ynd.su).
    pub fn instance_origin(&self) -> String {
        self.instance
            .read()
            .map(|s| s.clone())
            .unwrap_or_else(|_| DEFAULT_INSTANCE.to_string())
    }

    /// Хост инстанции для отображения в интерфейсе.
    pub fn instance_host(&self) -> String {
        host_of(&self.instance_origin())
    }

    pub fn account_cookie(&self) -> String {
        self.settings
            .read()
            .map(|s| s.account_cookie.clone())
            .unwrap_or_default()
    }

    pub fn silent_install_enabled(&self) -> bool {
        self.settings
            .read()
            .map(|s| s.silent_install_root)
            .unwrap_or(false)
    }

    /// Сохраняет настройки на диск. Ошибку возвращает вызывающему коду,
    /// чтобы тот мог честно сообщить пользователю о проблеме.
    fn persist(&self) -> std::io::Result<()> {
        let guard = self
            .settings
            .read()
            .map_err(|_| std::io::Error::other("settings lock poisoned"))?;
        guard.save(&self.data_dir)
    }

    /// Снимок настроек и состояния аккаунта для Java-настроек и PC-клиента.
    pub fn settings_json(&self) -> Value {
        let inst = self.instance_origin();
        let s = self.settings.read().ok();
        let (login, nick, silent, theme, logged_in) = match s.as_ref() {
            Some(s) => (
                s.account_login.clone(),
                s.account_nick.clone(),
                s.silent_install_root,
                s.holo_theme,
                !s.account_cookie.is_empty() && !s.account_login.is_empty(),
            ),
            None => (String::new(), String::new(), false, true, false),
        };
        json!({
            "ok": true,
            "instance": inst,
            "instanceHost": host_of(&inst),
            "loggedIn": logged_in,
            "login": login,
            "nick": nick,
            "silentInstall": silent,
            "holoTheme": theme,
            "version": self.version,
        })
    }

    /// Сохраняет сессию аккаунта soap (cookie + логин/ник), полученную при входе.
    pub fn set_account_session(&self, login: &str, nick: &str, cookie: &str) -> Value {
        let login = login.trim().to_string();
        let nick = {
            let n = nick.trim().to_string();
            if n.is_empty() { login.clone() } else { n }
        };
        {
            let Ok(mut s) = self.settings.write() else {
                return json!({ "ok": false, "error": "Не удалось сохранить сессию" });
            };
            s.account_login = login.clone();
            s.account_nick = nick.clone();
            s.account_cookie = cookie.trim().to_string();
        }
        match self.persist() {
            Ok(()) => {
                let mut v = self.settings_json();
                v["ok"] = json!(true);
                v["toast"] = json!(format!("Вход выполнен: {nick}"));
                v
            }
            Err(_) => json!({ "ok": false, "error": "Не удалось сохранить настройки на устройстве" }),
        }
    }

    /// Сбрасывает сохранённую сессию аккаунта.
    pub fn clear_account_session(&self) -> Value {
        if let Ok(mut s) = self.settings.write() {
            s.account_cookie.clear();
            s.account_login.clear();
            s.account_nick.clear();
        }
        let _ = self.persist();
        let mut v = self.settings_json();
        v["ok"] = json!(true);
        v["toast"] = json!("Вы вышли из аккаунта");
        v
    }

    /// Включает/выключает тихую установку APK через root.
    pub fn set_silent_install(&self, enabled: bool) -> Value {
        if let Ok(mut s) = self.settings.write() {
            s.silent_install_root = enabled;
        }
        let _ = self.persist();
        let mut v = self.settings_json();
        v["ok"] = json!(true);
        v["toast"] = json!(if enabled {
            "Тихая установка через root включена"
        } else {
            "Тихая установка через root выключена"
        });
        v
    }

    /// Меняет инстанцию. При смене хоста сессия аккаунта сбрасывается, т.к.
    /// cookie от старого сервера новому не подходит.
    pub fn set_instance(&self, input: &str) -> Value {
        let new = match normalize_instance(input) {
            Ok(v) => v,
            Err(e) => return json!({ "ok": false, "error": e }),
        };
        let old = self.instance_origin();
        let changed = old != new;
        if let Ok(mut inst) = self.instance.write() {
            *inst = new.clone();
        }
        {
            let Ok(mut s) = self.settings.write() else {
                return json!({ "ok": false, "error": "Не удалось сохранить настройки" });
            };
            s.instance_url = new.clone();
            if changed {
                s.account_cookie.clear();
                s.account_login.clear();
                s.account_nick.clear();
            }
        }
        if self.persist().is_err() {
            return json!({ "ok": false, "error": "Не удалось сохранить настройки на устройстве" });
        }
        let mut v = self.settings_json();
        v["ok"] = json!(true);
        v["changed"] = json!(changed);
        v["accountCleared"] = json!(changed);
        v["reload"] = json!(true);
        v["toast"] = json!(if changed {
            "Инстанция сохранена"
        } else {
            "Адрес инстанции не изменился"
        });
        v
    }

    /// Если `url` указывает на локальный прокси, возвращает путь с query
    /// (начинается с `/`), иначе `None`.
    pub fn local_path(&self, url: &str) -> Option<String> {
        let rest = url.strip_prefix(&self.origin)?;
        if rest.is_empty() {
            Some("/".to_string())
        } else if rest.starts_with('/') {
            Some(rest.to_string())
        } else if rest.starts_with('?') || rest.starts_with('#') {
            Some(format!("/{rest}"))
        } else {
            None
        }
    }

    pub fn is_local(&self, url: &str) -> bool {
        self.local_path(url).is_some()
    }

    /// Приводит URL к каноническому виду для хранения в закладках и отправки
    /// во внешние приложения. Локальные адреса прокси и адреса прежнего
    /// soap.ynd.su превращаются в адрес текущей инстанции.
    pub fn canonical_url(&self, url: &str) -> String {
        let inst = self.instance_origin();
        if let Some(path) = self.local_path(url) {
            return format!("{inst}{path}");
        }
        let trimmed = url.trim();
        for prefix in host_variants(&inst) {
            if prefix.starts_with("//") {
                continue;
            }
            if trimmed == prefix {
                return format!("{inst}/");
            }
            if let Some(rest) = trimmed.strip_prefix(&prefix) {
                if rest.starts_with('/') {
                    return format!("{inst}{rest}");
                }
                if rest.starts_with('?') || rest.starts_with('#') {
                    return format!("{inst}/{rest}");
                }
            }
        }
        if trimmed.starts_with('/') {
            return format!("{inst}{trimmed}");
        }
        trimmed.to_string()
    }

    /// Превращает канонический адрес инстанции или относительный путь
    /// в адрес локального прокси. Внешние URL остаются без изменений.
    pub fn localize(&self, url: &str) -> String {
        rewrite_instance_url(url.trim(), &self.origin, &self.instance_origin())
    }

    /// Определяет, какой вкладке соответствует URL.
    /// `-1` — внешний сайт (ни одна вкладка не активна).
    pub fn tab_for_url(&self, url: &str) -> i32 {
        let Some(path) = self.local_path(url) else {
            return -1;
        };
        let path = path_only(&path);
        match path {
            "/search.html" => TAB_SEARCH,
            "/chat.html" | "/chat.php" => TAB_CHAT,
            "/soft.html" => TAB_SOFT,
            _ => TAB_HOME,
        }
    }

    /// URL, который нужно загрузить при выборе вкладки, либо специальный
    /// токен, либо пустая строка, если мы уже находимся в этом разделе.
    pub fn on_tab_selected(&self, index: i32, current_url: &str) -> String {
        let tab_target = match index {
            TAB_SEARCH => "/search.html",
            TAB_CHAT => "/chat.html",
            TAB_SOFT => "/soft.html",
            _ => "/m.html",
        };
        let current_path = self
            .local_path(current_url)
            .map(|p| path_only(&p).to_string());

        match (index, current_path.as_deref()) {
            (TAB_SEARCH, Some("/search.html")) => TOKEN_FOCUS_SEARCH.to_string(),
            (TAB_CHAT, Some("/chat.html")) => String::new(),
            (TAB_SOFT, Some("/soft.html")) => String::new(),
            (TAB_HOME, Some("/m.html" | "/index.html" | "/")) => String::new(),
            _ => format!("{}{}", self.origin, tab_target),
        }
    }

    /// Обрабатывает пункт меню и возвращает JSON-команду для Java-хоста.
    pub fn on_menu_action(&self, action: i32, current_url: &str, page_title: &str) -> Value {
        match action {
            ACTION_REFRESH => json!({ "reload": true }),
            ACTION_BOOKMARK_ADD => self.add_bookmark(current_url, page_title),
            ACTION_BOOKMARKS_OPEN => self.bookmarks_dialog(),
            ACTION_THEME_TOGGLE => self.toggle_theme(),
            ACTION_SHARE => json!({ "share": self.canonical_url(current_url) }),
            ACTION_OPEN_EXTERNAL => json!({ "openExternal": self.canonical_url(current_url) }),
            ACTION_ABOUT => self.about_dialog(),
            ACTION_BOOKMARKS_CLEAR => self.clear_bookmarks(),
            ACTION_EXIT => json!({ "finish": true }),
            _ => json!({ "toast": "Неизвестное действие" }),
        }
    }

    fn add_bookmark(&self, current_url: &str, page_title: &str) -> Value {
        let canonical = self.canonical_url(current_url);
        let lower = canonical.to_ascii_lowercase();
        if canonical.is_empty() || lower.starts_with("about:") || lower.starts_with("javascript:") {
            return json!({ "toast": "Эту страницу нельзя добавить в закладки" });
        }
        let title = clean_title(page_title, &canonical);
        let mut duplicate = false;
        {
            let Ok(mut settings) = self.settings.write() else {
                return json!({ "toast": "Не удалось сохранить закладку" });
            };
            if settings.bookmarks.iter().any(|b| b.url == canonical) {
                duplicate = true;
            } else {
                settings.bookmarks.push(Bookmark {
                    title: title.clone(),
                    url: canonical,
                });
            }
        }
        if duplicate {
            return json!({ "toast": "Эта страница уже в закладках" });
        }
        match self.persist() {
            Ok(()) => json!({ "toast": format!("Добавлено в закладки: {title}") }),
            Err(_) => {
                if let Ok(mut settings) = self.settings.write() {
                    settings.bookmarks.pop();
                }
                json!({ "toast": "Не удалось сохранить закладку" })
            }
        }
    }

    fn clear_bookmarks(&self) -> Value {
        let had_any = {
            let Ok(mut settings) = self.settings.write() else {
                return json!({ "toast": "Не удалось очистить закладки" });
            };
            let had = !settings.bookmarks.is_empty();
            settings.bookmarks.clear();
            had
        };
        if !had_any {
            return json!({ "toast": "Закладок не было" });
        }
        match self.persist() {
            Ok(()) => json!({ "toast": "Закладки очищены" }),
            Err(_) => json!({ "toast": "Не удалось сохранить изменения" }),
        }
    }

    fn toggle_theme(&self) -> Value {
        let enabled = {
            let Ok(mut settings) = self.settings.write() else {
                return json!({ "toast": "Не удалось переключить тему" });
            };
            settings.holo_theme = !settings.holo_theme;
            settings.holo_theme
        };
        let toast = if enabled {
            "Тема Holo включена"
        } else {
            "Тема Holo выключена — показан оригинальный дизайн сайта"
        };
        let _ = self.persist();
        json!({ "reload": true, "toast": toast })
    }

    fn bookmarks_dialog(&self) -> Value {
        let bookmarks = self.bookmarks();
        if bookmarks.is_empty() {
            return json!({
                "dialog": {
                    "title": "Закладки",
                    "message": "Закладок пока нет. Откройте нужную страницу и выберите «Добавить в закладки» в меню.",
                    "positive": "Закрыть"
                }
            });
        }
        // Новые закладки — сверху.
        let items: Vec<Value> = bookmarks
            .iter()
            .rev()
            .map(|b| {
                json!({
                    "label": b.title,
                    "load": self.localize(&b.url)
                })
            })
            .collect();
        json!({
            "dialog": {
                "title": "Закладки",
                "items": items,
                "positive": "Закрыть",
                "neutral": { "label": "Очистить всё", "action": ACTION_BOOKMARKS_CLEAR }
            }
        })
    }

    fn about_dialog(&self) -> Value {
        let message = format!(
            "Версия {}\n\nSoap — нативный клиент для {}.\n\nЯдро написано на Rust: локальный прокси, встроенная Holo-тема, закладки, загрузки и настройки. Интерфейс — классический Android Holo.\n\n© 2026 Soap",
            self.version,
            self.instance_host()
        );
        json!({
            "dialog": {
                "title": "Soap",
                "message": message,
                "positive": "Закрыть",
                "neutral": { "label": "Открыть сайт", "url": format!("{}/", self.instance_origin()) }
            }
        })
    }
}

/// Переписывает канонические ссылки soap.ynd.su на локальный origin прокси
/// (вариант по умолчанию, для совместимости).
pub fn rewrite_upstream_url(value: &str, origin: &str) -> String {
    rewrite_instance_url(value, origin, DEFAULT_INSTANCE)
}

/// Переписывает ссылки на инстанцию (и исторические ссылки soap.ynd.su)
/// на локальный origin прокси. Внешние URL не меняются.
pub fn rewrite_instance_url(value: &str, origin: &str, instance_origin: &str) -> String {
    for prefix in host_variants(instance_origin) {
        if value == prefix {
            return format!("{origin}/");
        }
        if let Some(rest) = value.strip_prefix(&prefix) {
            if rest.starts_with('/') {
                return format!("{origin}{rest}");
            }
            if rest.starts_with('?') || rest.starts_with('#') {
                return format!("{origin}/{rest}");
            }
        }
    }
    value.to_string()
}

/// Заменяет вхождения абсолютных и протокол-относительных ссылок на
/// soap.ynd.su (вариант по умолчанию, для совместимости).
pub fn rewrite_origin(text: &str, origin: &str) -> String {
    rewrite_origin_for(text, origin, DEFAULT_INSTANCE)
}

/// Заменяет в тексте (HTML/CSS/JS) ссылки на инстанцию и на soap.ynd.su
/// (включая `//host` и экранированные `https:\/\/host`) на локальный origin.
pub fn rewrite_origin_for(text: &str, origin: &str, instance_origin: &str) -> String {
    let variants = host_variants(instance_origin);
    let mut out = text.to_string();
    for v in &variants {
        if v.starts_with("https://") || v.starts_with("http://") {
            out = out.replace(v.as_str(), origin);
        }
    }
    // `//soap.ynd.su` → `//127.0.0.1:port` (схема локального прокси всегда http).
    if let Some(scheme_relative) = origin.strip_prefix("https:").or_else(|| origin.strip_prefix("http:")) {
        for v in &variants {
            if v.starts_with("//") {
                out = out.replace(v.as_str(), scheme_relative);
            }
        }
    }
    // Экранированные варианты внутри inline-JSON/inline-JS.
    let origin_escaped = origin.replace('/', "\\/");
    for v in &variants {
        if v.starts_with("https://") || v.starts_with("http://") {
            let escaped = v.replace('/', "\\/");
            out = out.replace(&escaped, &origin_escaped);
        }
    }
    out
}

fn path_only(url: &str) -> &str {
    let no_fragment = url.split('#').next().unwrap_or(url);
    no_fragment.split('?').next().unwrap_or(no_fragment)
}

fn clean_title(page_title: &str, canonical_url: &str) -> String {
    let mut title: String = page_title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string();
    if title.is_empty() {
        title = canonical_url
            .strip_prefix("https://")
            .or_else(|| canonical_url.strip_prefix("http://"))
            .unwrap_or(canonical_url)
            .to_string();
    }
    let max_chars = 80;
    if title.chars().count() > max_chars {
        title = title.chars().take(max_chars - 1).collect::<String>() + "…";
    }
    title
}

/// Удобный конструктор ядра для тестов и desktop-сервера.
#[allow(dead_code)]
pub fn core_for_tests(origin: &str, dir: &Path, version: &str) -> Core {
    let _ = fs::create_dir_all(dir);
    Core::new(origin.to_string(), dir.to_path_buf(), version)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "soap-core-{}-{}-{}",
            name,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn core(name: &str) -> Core {
        core_for_tests("http://127.0.0.1:41234", &temp_dir(name), "2.5.0")
    }

    #[test]
    fn normalize_instance_variants() {
        assert_eq!(normalize_instance("soap.ynd.su").unwrap(), "https://soap.ynd.su");
        assert_eq!(normalize_instance(" HTTPS://Soap.Example.COM/ ").unwrap(), "https://soap.example.com");
        assert_eq!(normalize_instance("http://localhost:8080/").unwrap(), "http://localhost:8080");
        assert_eq!(normalize_instance("https://host:443").unwrap(), "https://host");
        assert_eq!(normalize_instance("http://host:80").unwrap(), "http://host");
        assert!(normalize_instance("").is_err());
        assert!(normalize_instance("ftp://host").is_err());
        assert!(normalize_instance("https://host/path").is_err());
        assert!(normalize_instance("https://user@host").is_err());
        assert!(normalize_instance("https://host:99999").is_err());
        assert!(normalize_instance("https://host:abc").is_err());
        assert!(normalize_instance("https://-bad.example").is_err());
        assert!(normalize_instance("https://пример.рф").is_err());
    }

    #[test]
    fn rewrite_origin_handles_all_forms() {
        let origin = "http://127.0.0.1:41234";
        let input = "<a href=\"https://soap.ynd.su/chat.html\">x</a>\
                     <img src=\"http://soap.ynd.su/a.png\">\
                     <script src=\"//soap.ynd.su/assets/app.js\"></script>";
        let out = rewrite_origin(input, origin);
        assert!(!out.contains("soap.ynd.su"));
        assert!(out.contains("http://127.0.0.1:41234/chat.html"));
        assert!(out.contains("http://127.0.0.1:41234/a.png"));
        assert!(out.contains("\"//127.0.0.1:41234/assets/app.js\""));
        assert!(!out.contains("////"));
    }

    #[test]
    fn custom_instance_urls_are_rewritten() {
        let origin = "http://127.0.0.1:41234";
        let inst = "https://soap.example.org";
        let input = "<a href=\"https://soap.example.org/chat.html\">x</a>\
                     <img src=\"//soap.example.org/a.png\">\
                     <a href=\"https://soap.ynd.su/m.html\">legacy</a>\
                     <a href=\"https://evil.example/soap.example.org\">ext</a>";
        let out = rewrite_origin_for(input, origin, inst);
        assert!(out.contains("http://127.0.0.1:41234/chat.html"));
        assert!(out.contains("\"//127.0.0.1:41234/a.png\""));
        assert!(out.contains("http://127.0.0.1:41234/m.html"));
        assert!(out.contains("https://evil.example/soap.example.org"));
        assert!(!out.contains("href=\"https://soap.example.org"));
        assert_eq!(
            rewrite_instance_url("https://soap.example.org/x?y=1", origin, inst),
            "http://127.0.0.1:41234/x?y=1"
        );
        assert_eq!(
            rewrite_instance_url("https://soap.example.org.evil/x", origin, inst),
            "https://soap.example.org.evil/x"
        );
    }

    #[test]
    fn external_urls_untouched() {
        assert_eq!(
            rewrite_upstream_url("https://habr.com/ru/news/", "http://127.0.0.1:1"),
            "https://habr.com/ru/news/"
        );
        assert_eq!(
            rewrite_upstream_url("https://soap.ynd.su/soft.html?store=luna", "http://127.0.0.1:1"),
            "http://127.0.0.1:1/soft.html?store=luna"
        );
        assert_eq!(
            rewrite_upstream_url("https://soap.ynd.su", "http://127.0.0.1:1"),
            "http://127.0.0.1:1/"
        );
    }

    #[test]
    fn canonical_and_local_roundtrip() {
        let c = core("roundtrip");
        let local = "http://127.0.0.1:41234/search.html?q=%D1%82%D0%B5%D1%81%D1%82";
        let canonical = c.canonical_url(local);
        assert_eq!(canonical, "https://soap.ynd.su/search.html?q=%D1%82%D0%B5%D1%81%D1%82");
        assert_eq!(c.localize(&canonical), local);
        assert_eq!(c.canonical_url("http://soap.ynd.su/chat.html"), "https://soap.ynd.su/chat.html");
        assert_eq!(c.canonical_url("https://example.org/a"), "https://example.org/a");
        assert_eq!(c.localize("https://example.org/a"), "https://example.org/a");
    }

    #[test]
    fn tab_mapping() {
        let c = core("tabs");
        let o = &c.origin;
        assert_eq!(c.tab_for_url(&format!("{o}/m.html")), TAB_HOME);
        assert_eq!(c.tab_for_url(&format!("{o}/search.html?q=x")), TAB_SEARCH);
        assert_eq!(c.tab_for_url(&format!("{o}/chat.html")), TAB_CHAT);
        assert_eq!(c.tab_for_url(&format!("{o}/soft.html?store=luna")), TAB_SOFT);
        assert_eq!(c.tab_for_url("https://habr.com/"), -1);
    }

    #[test]
    fn tab_selection_logic() {
        let c = core("tabselect");
        let o = &c.origin;
        assert_eq!(c.on_tab_selected(TAB_SEARCH, &format!("{o}/search.html?q=x")), TOKEN_FOCUS_SEARCH);
        assert_eq!(c.on_tab_selected(TAB_CHAT, &format!("{o}/chat.html")), "");
        assert_eq!(c.on_tab_selected(TAB_CHAT, &format!("{o}/m.html")), format!("{o}/chat.html"));
        assert_eq!(c.on_tab_selected(TAB_HOME, &format!("{o}/m.html")), "");
        assert_eq!(c.on_tab_selected(TAB_HOME, &format!("{o}/chat.html")), format!("{o}/m.html"));
        assert_eq!(c.on_tab_selected(TAB_SOFT, "https://example.org/"), format!("{o}/soft.html"));
        assert_eq!(c.on_tab_selected(TAB_SEARCH, ""), format!("{o}/search.html"));
    }

    #[test]
    fn bookmarks_add_dedupe_clear_persist() {
        let c = core("bookmarks");
        let page = format!("{}/search.html?q=holo", c.origin);

        let v = c.on_menu_action(ACTION_BOOKMARK_ADD, &page, "  Поиск@soap  ");
        assert!(v["toast"].as_str().unwrap().contains("Добавлено"));
        assert_eq!(c.bookmarks().len(), 1);
        assert_eq!(c.bookmarks()[0].title, "Поиск@soap");
        assert_eq!(c.bookmarks()[0].url, "https://soap.ynd.su/search.html?q=holo");

        // Повторное добавление не создаёт дубль.
        let v = c.on_menu_action(ACTION_BOOKMARK_ADD, &page, "Поиск@soap");
        assert!(v["toast"].as_str().unwrap().contains("уже в закладках"));
        assert_eq!(c.bookmarks().len(), 1);

        // Закладки переживают перезапуск ядра.
        let reopened = Core::new(c.origin.clone(), c.data_dir.clone(), "2.5.0");
        assert_eq!(reopened.bookmarks().len(), 1);

        // Диалог содержит элемент с локальным URL.
        let dlg = reopened.on_menu_action(ACTION_BOOKMARKS_OPEN, &page, "");
        let items = dlg["dialog"]["items"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["load"], format!("{}/search.html?q=holo", c.origin));

        // Очистка.
        let v = reopened.on_menu_action(ACTION_BOOKMARKS_CLEAR, &page, "");
        assert_eq!(v["toast"], "Закладки очищены");
        assert!(reopened.bookmarks().is_empty());
    }

    #[test]
    fn empty_title_falls_back_to_url() {
        let c = core("fallbacktitle");
        let page = format!("{}/m.html", c.origin);
        c.on_menu_action(ACTION_BOOKMARK_ADD, &page, "   ");
        assert_eq!(c.bookmarks()[0].title, "soap.ynd.su/m.html");
    }

    #[test]
    fn theme_toggle_persists_and_asks_for_reload() {
        let c = core("theme");
        assert!(c.holo_theme_enabled());
        let v = c.on_menu_action(ACTION_THEME_TOGGLE, "", "");
        assert_eq!(v["reload"], true);
        assert!(!c.holo_theme_enabled());
        let reopened = Core::new(c.origin.clone(), c.data_dir.clone(), "2.5.0");
        assert!(!reopened.holo_theme_enabled());
        let v = reopened.on_menu_action(ACTION_THEME_TOGGLE, "", "");
        assert!(reopened.holo_theme_enabled());
        assert!(v["toast"].as_str().unwrap().contains("включена"));
    }

    #[test]
    fn share_and_external_use_canonical_url() {
        let c = core("actions");
        let v = c.on_menu_action(ACTION_SHARE, &format!("{}/m.html", c.origin), "");
        assert_eq!(v["share"], "https://soap.ynd.su/m.html");
        let v = c.on_menu_action(ACTION_OPEN_EXTERNAL, &format!("{}/chat.html", c.origin), "");
        assert_eq!(v["openExternal"], "https://soap.ynd.su/chat.html");
        let v = c.on_menu_action(ACTION_EXIT, "", "");
        assert_eq!(v["finish"], true);
    }

    #[test]
    fn about_uses_brand_and_instance() {
        let c = core("about");
        let v = c.on_menu_action(ACTION_ABOUT, "", "");
        let msg = v["dialog"]["message"].as_str().unwrap();
        assert!(msg.contains("Версия 2.5.0"));
        assert!(msg.contains("soap.ynd.su"));
        assert!(!msg.contains("Soap Holo"));
        assert_eq!(v["dialog"]["title"], "Soap");
    }

    #[test]
    fn long_titles_are_truncated() {
        let c = core("longtitle");
        let title = "Я".repeat(200);
        c.on_menu_action(ACTION_BOOKMARK_ADD, &format!("{}/m.html", c.origin), &title);
        let stored = &c.bookmarks()[0].title;
        assert_eq!(stored.chars().count(), 80);
        assert!(stored.ends_with('…'));
    }

    #[test]
    fn instance_change_persists_and_clears_account() {
        let c = core("instance");
        let v = c.set_account_session("user@example.org", "Ник", "sid=abc");
        assert_eq!(v["loggedIn"], true);
        assert_eq!(v["nick"], "Ник");
        assert_eq!(c.account_cookie(), "sid=abc");

        let bad = c.set_instance("ftp://nope");
        assert_eq!(bad["ok"], false);
        assert_eq!(c.instance_origin(), "https://soap.ynd.su");

        let ok = c.set_instance("soap.example.org/");
        assert_eq!(ok["ok"], true);
        assert_eq!(ok["instance"], "https://soap.example.org");
        assert_eq!(ok["changed"], true);
        assert_eq!(ok["accountCleared"], true);
        assert_eq!(c.instance_origin(), "https://soap.example.org");
        assert_eq!(c.instance_host(), "soap.example.org");
        assert_eq!(c.account_cookie(), "");

        // Закладка использует новую инстанцию.
        let page = format!("{}/m.html", c.origin);
        assert_eq!(c.canonical_url(&page), "https://soap.example.org/m.html");

        let reopened = Core::new(c.origin.clone(), c.data_dir.clone(), "2.5.0");
        assert_eq!(reopened.instance_origin(), "https://soap.example.org");
        assert_eq!(reopened.settings_json()["loggedIn"], false);
        assert_eq!(reopened.settings_json()["instanceHost"], "soap.example.org");

        // Повторное сохранение того же адреса не сбрасывает аккаунт.
        reopened.set_account_session("u", "n", "c=1");
        let same = reopened.set_instance("https://soap.example.org");
        assert_eq!(same["changed"], false);
        assert_eq!(same["accountCleared"], false);
        assert_eq!(reopened.account_cookie(), "c=1");
    }

    #[test]
    fn account_and_silent_install_persist() {
        let c = core("account");
        let v = c.set_account_session("  login  ", "  nick ", " sid=1; x=2 ");
        assert_eq!(v["ok"], true);
        assert_eq!(v["login"], "login");
        assert_eq!(v["nick"], "nick");
        let v = c.set_account_session("onlylogin", "", "a=b");
        assert_eq!(v["nick"], "onlylogin");

        let v = c.set_silent_install(true);
        assert_eq!(v["ok"], true);
        assert_eq!(v["silentInstall"], true);
        assert!(c.silent_install_enabled());

        let reopened = Core::new(c.origin.clone(), c.data_dir.clone(), "2.5.0");
        assert_eq!(reopened.account_cookie(), "a=b");
        assert!(reopened.silent_install_enabled());
        assert_eq!(reopened.settings_json()["loggedIn"], true);

        let v = reopened.clear_account_session();
        assert_eq!(v["loggedIn"], false);
        assert_eq!(reopened.account_cookie(), "");
        assert!(!reopened.settings_json()["loggedIn"].as_bool().unwrap());
    }
}
