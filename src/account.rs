//! Вход в аккаунт soap через настройки приложения.
//!
//! Сайт использует `POST account.php` с полями `action=login&login=...&password=...`.
//! При успехе сервер выдаёт cookie сессии; чат и другие разделы определяют
//! пользователя по этой cookie (`chat.php?action=sso`). Поэтому ядро хранит
//! cookie в `settings.json` и добавляет её к каждому запросу к инстанции —
//! вход в настройках действует во всём WebView (включая чат).
//!
//! Выход: `POST account.php` с `action=logout` и той же cookie.

use crate::tls;
use serde_json::Value;
use std::collections::BTreeMap;

/// URL-кодирование компонента (application/x-www-form-urlencoded).
pub fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Параметры формы `application/x-www-form-urlencoded`.
fn form_encode(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", encode(k), encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// Превращает заголовки Set-Cookie в значение заголовка Cookie (name=value; ...).
fn cookie_header_from(set_cookies: &[String]) -> String {
    let mut jar: BTreeMap<String, String> = BTreeMap::new();
    for raw in set_cookies {
        let first = raw.split(';').next().unwrap_or("").trim();
        if let Some((name, value)) = first.split_once('=') {
            let name = name.trim();
            if !name.is_empty() {
                jar.insert(name.to_string(), value.trim().to_string());
            }
        }
    }
    jar.into_iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("; ")
}

fn account_url(instance_origin: &str, suffix: &str) -> Result<tls::ParsedUrl, String> {
    let origin = instance_origin.trim_end_matches('/');
    let full = format!("{origin}/account.php{suffix}");
    tls::parse_url(&full).map_err(|e| format!("Некорректный адрес инстанции: {}", e.detail()))
}

fn json_body(resp: &tls::UpstreamResponse) -> Result<Value, String> {
    serde_json::from_slice::<Value>(&resp.body).map_err(|_| {
        if (300..400).contains(&resp.status) {
            "Сервер перенаправил запрос входа (возможно, требуется HTTPS)".to_string()
        } else {
            format!("Сервер вернул неожиданный ответ (HTTP {})", resp.status)
        }
    })
}

fn user_agent() -> String {
    format!(
        "Mozilla/5.0 (Linux; Android 13; Soap) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Mobile Safari/537.36 Soap/{}",
        env!("CARGO_PKG_VERSION")
    )
}

fn base_headers(instance_origin: &str, cookie: Option<&str>) -> Vec<(String, String)> {
    let mut h = vec![
        ("User-Agent".to_string(), user_agent()),
        ("Accept".to_string(), "application/json, text/plain, */*".to_string()),
        ("Origin".to_string(), instance_origin.trim_end_matches('/').to_string()),
        (
            "Referer".to_string(),
            format!("{}/login.html", instance_origin.trim_end_matches('/')),
        ),
    ];
    if let Some(c) = cookie {
        if !c.trim().is_empty() {
            h.push(("Cookie".to_string(), c.trim().to_string()));
        }
    }
    h
}

/// Результат успешного входа.
pub struct AccountSession {
    pub login: String,
    pub nick: String,
    pub cookie: String,
}

/// Выполняет вход: POST account.php (login) → cookie → проверка account.php?action=me.
pub fn login(instance_origin: &str, login_name: &str, password: &str) -> Result<AccountSession, String> {
    let login_name = login_name.trim();
    if login_name.is_empty() || password.is_empty() {
        return Err("Введите логин и пароль".to_string());
    }
    let url = account_url(instance_origin, "")?;
    let body = form_encode(&[
        ("action", "login"),
        ("login", login_name),
        ("password", password),
    ]);
    let mut headers = base_headers(instance_origin, None);
    headers.push((
        "Content-Type".to_string(),
        "application/x-www-form-urlencoded; charset=UTF-8".to_string(),
    ));

    let resp = tls::fetch(&url, "POST", &headers, body.as_bytes()).map_err(|e| {
        format!("Нет связи с сервером ({}). Проверьте подключение и адрес инстанции.", e.kind())
    })?;
    let json = json_body(&resp)?;
    if json["ok"] != Value::Bool(true) {
        let message = json
            .get("error")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("Неверный логин или пароль");
        return Err(message.to_string());
    }

    let mut cookie = cookie_header_from(&resp.all_headers("set-cookie"));
    // Если сервер вернул токен в JSON, а cookie не поставил — сохраняем токен
    // как cookie (некоторые инстанции используют token в параметрах запросов).
    if cookie.is_empty() {
        if let Some(token) = json.get("token").and_then(|v| v.as_str()) {
            if !token.is_empty() {
                cookie = format!("soap_chat_token={token}");
            }
        }
    }

    let mut nick = json
        .get("nick")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let mut display_login = json
        .get("email")
        .and_then(|v| v.as_str())
        .or_else(|| json.get("login").and_then(|v| v.as_str()))
        .unwrap_or(login_name)
        .to_string();

    // Проверяем сессию через account.php?action=me (с той же cookie).
    let me_url = account_url(instance_origin, "?action=me")?;
    let me_headers = base_headers(instance_origin, Some(&cookie));
    if let Ok(me_resp) = tls::fetch(&me_url, "GET", &me_headers, &[]) {
        if let Ok(me) = json_body(&me_resp) {
            let authed = me["auth"] == Value::Bool(true) || me["ok"] == Value::Bool(true);
            if authed && (cookie.is_empty() && me["auth"] == Value::Bool(true)) {
                return Err("Сервер не выдал cookie сессии — вход невозможен".to_string());
            }
            if authed {
                if let Some(v) = me.get("nick").and_then(|v| v.as_str()) {
                    if !v.is_empty() {
                        nick = v.to_string();
                    }
                }
                if let Some(v) = me
                    .get("email")
                    .and_then(|v| v.as_str())
                    .or_else(|| me.get("login").and_then(|v| v.as_str()))
                {
                    if !v.is_empty() {
                        display_login = v.to_string();
                    }
                }
            }
        }
    }
    if cookie.is_empty() {
        return Err("Сервер не выдал cookie сессии — вход не подтверждён".to_string());
    }
    if nick.is_empty() {
        nick = display_login.clone();
    }
    Ok(AccountSession {
        login: display_login,
        nick,
        cookie,
    })
}

/// Регистрирует новый аккаунт (`action=register`) и сразу выполняет вход.
pub fn register(
    instance_origin: &str,
    login_name: &str,
    password: &str,
    nick: &str,
) -> Result<AccountSession, String> {
    let login_name = login_name.trim();
    let nick = nick.trim();
    if login_name.is_empty() || password.is_empty() || nick.is_empty() {
        return Err("Заполните логин, пароль и ник".to_string());
    }
    let url = account_url(instance_origin, "")?;
    let body = form_encode(&[
        ("action", "register"),
        ("login", login_name),
        ("password", password),
        ("nick", nick),
    ]);
    let mut headers = base_headers(instance_origin, None);
    headers.push((
        "Content-Type".to_string(),
        "application/x-www-form-urlencoded; charset=UTF-8".to_string(),
    ));
    let resp = tls::fetch(&url, "POST", &headers, body.as_bytes()).map_err(|e| {
        format!("Нет связи с сервером ({}). Проверьте подключение и адрес инстанции.", e.kind())
    })?;
    let json = json_body(&resp)?;
    if json["ok"] != Value::Bool(true) {
        let message = json
            .get("error")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("Не удалось зарегистрироваться");
        return Err(message.to_string());
    }
    login(instance_origin, login_name, password)
}

/// Выполняет выход: POST account.php action=logout с текущей cookie.
pub fn logout(instance_origin: &str, cookie: &str) -> Result<(), String> {
    if cookie.trim().is_empty() {
        return Ok(());
    }
    let url = account_url(instance_origin, "")?;
    let body = form_encode(&[("action", "logout")]);
    let mut headers = base_headers(instance_origin, Some(cookie));
    headers.push((
        "Content-Type".to_string(),
        "application/x-www-form-urlencoded; charset=UTF-8".to_string(),
    ));
    match tls::fetch(&url, "POST", &headers, body.as_bytes()) {
        Ok(_) => Ok(()),
        Err(e) => Err(format!("Не удалось выйти на сервере: {}", e.kind())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::thread;

    #[test]
    fn form_encoding_and_cookie_parsing() {
        assert_eq!(
            form_encode(&[("action", "login"), ("login", "a b@c"), ("password", "p&=+")]),
            "action=login&login=a+b%40c&password=p%26%3D%2B"
        );
        let c = cookie_header_from(&[
            "sid=abc; Path=/; HttpOnly".to_string(),
            "theme=dark; Max-Age=10".to_string(),
            "sid=new; Path=/".to_string(),
        ]);
        assert_eq!(c, "sid=new; theme=dark");
    }

    /// Мини-сервер account.php: логин/пароль задаются в замыкании.
    fn spawn_account_server(expect_login: &'static str, expect_password: &'static str) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen_clone = seen.clone();
        thread::spawn(move || {
            for incoming in listener.incoming().take(8) {
                let Ok(mut stream) = incoming else { break };
                let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
                // Читаем заголовки, затем тело по Content-Length (оно может
                // прийти отдельным TCP-сегментом).
                let mut raw: Vec<u8> = Vec::new();
                let mut tmp = [0u8; 4096];
                let head_end = loop {
                    if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                        break pos;
                    }
                    let n = stream.read(&mut tmp).unwrap_or(0);
                    if n == 0 {
                        break raw.len();
                    }
                    raw.extend_from_slice(&tmp[..n]);
                };
                let head_text = String::from_utf8_lossy(&raw).to_string();
                let content_length = head_text
                    .lines()
                    .find_map(|l| {
                        let lower = l.to_ascii_lowercase();
                        lower.strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0))
                    })
                    .unwrap_or(0);
                while raw.len() < head_end + 4 + content_length {
                    let n = stream.read(&mut tmp).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    raw.extend_from_slice(&tmp[..n]);
                }
                let req = String::from_utf8_lossy(&raw).to_string();
                seen_clone.lock().unwrap().push(req.clone());
                let first = req.lines().next().unwrap_or("").to_string();
                let (status, extra, body) = if first.starts_with("POST /account.php") {
                    let body_part = req.split("\r\n\r\n").nth(1).unwrap_or("");
                    if body_part.contains(&format!("login={expect_login}"))
                        && body_part.contains(&format!("password={expect_password}"))
                        && body_part.contains("action=login")
                    {
                        (200u16, "Set-Cookie: soap_sid=secret123; Path=/; HttpOnly\r\n", r#"{"ok":true,"email":"user@example.org","nick":"Тестер"}"#.to_string())
                    } else if body_part.contains("action=logout") {
                        (200, "", r#"{"ok":true}"#.to_string())
                    } else {
                        (401, "", r#"{"ok":false,"error":"Неверный логин или пароль"}"#.to_string())
                    }
                } else if first.starts_with("GET /account.php?action=me") {
                    if req.contains("Cookie: soap_sid=secret123") {
                        (200, "", r#"{"ok":true,"auth":true,"email":"user@example.org","nick":"Тестер"}"#.to_string())
                    } else {
                        (200, "", r#"{"ok":true,"auth":false}"#.to_string())
                    }
                } else {
                    (404, "", "not found".to_string())
                };
                let response = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: application/json; charset=utf-8\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        (format!("http://127.0.0.1:{port}"), seen)
    }

    #[test]
    fn successful_login_verifies_session_and_returns_profile() {
        let (base, seen) = spawn_account_server("user%40example.org", "p%40ss");
        let session = login(&base, "user@example.org", "p@ss").unwrap();
        assert_eq!(session.login, "user@example.org");
        assert_eq!(session.nick, "Тестер");
        assert_eq!(session.cookie, "soap_sid=secret123");
        let requests = seen.lock().unwrap().clone();
        assert_eq!(requests.len(), 2, "ожидается POST login и GET me");
        assert!(requests[1].contains("Cookie: soap_sid=secret123"));

        logout(&base, &session.cookie).unwrap();
        let requests = seen.lock().unwrap().clone();
        assert!(requests.last().unwrap().contains("action=logout"));
    }

    #[test]
    fn wrong_password_returns_server_error() {
        let (base, _) = spawn_account_server("right", "rightpass");
        let err = login(&base, "right", "wrongpass").err().unwrap();
        assert!(err.contains("Неверный логин или пароль"), "err: {err}");
        let err = login(&base, "  ", "x").err().unwrap();
        assert!(err.contains("Введите логин и пароль"));
    }
}
