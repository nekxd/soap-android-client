//! JNI-мост и логика нативного UI (без WebView).
//!
//! Java-хост вызывает:
//!   • nativeLoadUrl(url)      — загрузить HTML-страницу инстанции и получить
//!                               JSON с блоками для Canvas-рендерера;
//!   • nativeSearch / nativeSoft — готовые блоки поиска и каталога «Софт»;
//!   • nativeChatLoad / nativeChatSend / nativeChatSetNick / nativeChatLogout;
//!   • nativeAction(action, fields, page) — нажатия, формы, переходы;
//!   • nativeRegister — регистрация аккаунта soap.
//!
//! Вся сеть идёт через Rust-TLS (работает на Android 2.3.3 без системного TLS).

use crate::account;
use crate::core::Core;
use crate::feeds;
use crate::tls;
use crate::ui;
use crate::{jstring_to_rust, rust_to_jstring, server_slot, with_core};
use jni::objects::{JClass, JString};
use jni::sys::{jint, jstring};
use jni::JNIEnv;
use serde_json::{json, Value};
use std::sync::{Mutex, OnceLock};

/// Состояние нативного UI (чат, погода, выбор магазина/категории софта).
#[derive(Default)]
struct UiState {
    chat_room: String,
    chat_nick: String,
    chat_token: String,
    chat_last_id: i64,
    chat_inited: bool,
    chat_me_nick: String,
    chat_me_email: String,
    chat_me_admin: bool,
    weather_city: String,
    weather_lat: Option<f64>,
    weather_lon: Option<f64>,
    soft_store: String,
    soft_cat: String,
}

fn ui_state() -> &'static Mutex<UiState> {
    static ST: OnceLock<Mutex<UiState>> = OnceLock::new();
    ST.get_or_init(|| Mutex::new(UiState::default()))
}

fn s(v: &str) -> Value {
    json!(v)
}

fn txt(text: &str, color: &str, size: f32) -> Value {
    let mut sp = json!({ "t": text, "c": color, "sz": size });
    sp
}

fn link_span(text: &str, color: &str, size: f32, bold: bool, act: Value) -> Value {
    let mut sp = json!({ "t": text, "c": color, "sz": size, "u": 1, "act": act });
    if bold {
        sp["b"] = json!(1);
    }
    sp
}

fn btn_span(label: &str, act: Value) -> Value {
    json!({ "btn": label, "act": act })
}

fn para(spans: Vec<Value>, mt: f32, mb: f32) -> Value {
    json!({ "k": "p", "spans": spans, "mt": mt, "mb": mb })
}

fn card_begin(pad: f32) -> Value {
    json!({ "k": "begin", "bg": "#111920", "bd": "#263747", "r": 3, "pad": pad, "mb": 8 })
}

fn card_end() -> Value {
    json!({ "k": "end" })
}

fn tab_block(items: Vec<(&str, bool, Value)>) -> Value {
    let arr: Vec<Value> = items
        .into_iter()
        .map(|(label, on, act)| json!({ "t": label, "on": if on { 1 } else { 0 }, "act": act }))
        .collect();
    json!({ "k": "tabs", "items": arr })
}

fn query_map(query: &str) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        map.insert(percent_decode(k), percent_decode(v));
    }
    map
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hi = (bytes[i + 1] as char).to_digit(16);
                let lo = (bytes[i + 2] as char).to_digit(16);
                if let (Some(hi), Some(lo)) = (hi, lo) {
                    out.push((hi * 16 + lo) as u8);
                    i += 3;
                    continue;
                }
                out.push(b'%');
                i += 1;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn core_info() -> (String, String, String, String) {
    with_core((String::new(), String::new(), String::new(), String::new()), |core| {
        (
            core.origin.clone(),
            core.instance_origin(),
            core.version.clone(),
            core.account_cookie(),
        )
    })
}

fn strip_jsonp(text: &str) -> &str {
    let t = text.trim();
    if t.starts_with('{') || t.starts_with('[') {
        return t.trim_end_matches(';');
    }
    if let Some(open) = t.find('(') {
        let end = t.rfind(')').unwrap_or(t.len());
        if end > open {
            return &t[open + 1..end];
        }
    }
    t
}

fn fetch_json(url: &str, referer: &str, cookie: &str, version: &str) -> Result<Value, String> {
    let parsed = tls::parse_url(url).map_err(|e| format!("{}: {}", e.kind(), e.detail()))?;
    let mut headers = vec![
        ("User-Agent".to_string(), format!("Mozilla/5.0 (Linux; Android 13; Soap) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Mobile Safari/537.36 Soap/{version}")),
        ("Accept".to_string(), "*/*".to_string()),
        ("Accept-Encoding".to_string(), "identity".to_string()),
        ("Referer".to_string(), referer.to_string()),
    ];
    if !cookie.is_empty() {
        headers.push(("Cookie".to_string(), cookie.to_string()));
    }
    let resp = tls::fetch(&parsed, "GET", &headers, &[]).map_err(|e| friendly_err(&e))?;
    let text = String::from_utf8_lossy(&resp.body);
    serde_json::from_str::<Value>(strip_jsonp(&text)).map_err(|e| format!("Ошибка ответа сервера: {e}"))
}

fn friendly_err(e: &tls::UpstreamError) -> String {
    match e.kind() {
        "dns" => "Не удалось найти сервер. Проверьте подключение к интернету.".to_string(),
        "timeout" => "Сервер не ответил вовремя. Попробуйте ещё раз.".to_string(),
        "tls" => "Не удалось установить защищённое соединение с сайтом.".to_string(),
        _ => format!("Нет связи с сервером ({})", e.detail()),
    }
}

// ---------------------------------------------------------------------------
// nativeLoadUrl: HTML → блоки
// ---------------------------------------------------------------------------

fn page_for_path(path: &str) -> &'static str {
    match path {
        "/m.html" | "/" | "/index.html" => "home",
        "/search.html" => "search",
        "/chat.html" => "chat",
        "/login.html" => "login",
        "/soft.html" => "soft",
        "/about.html" => "about",
        "/help.html" | "/adv.html" => "info",
        _ => "other",
    }
}

fn normalize_nav_url(raw: &str, origin: &str, instance: &str) -> String {
    let t = raw.trim();
    if t.is_empty() {
        return format!("{instance}/m.html");
    }
    if let Some(rest) = t.strip_prefix(origin) {
        return format!("{instance}{rest}");
    }
    if t.starts_with("http://") || t.starts_with("https://") {
        return t.to_string();
    }
    if t.starts_with("//") {
        return format!("https:{t}");
    }
    if t.starts_with('/') {
        return format!("{instance}{t}");
    }
    format!("{instance}/{t}")
}

fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    rest.split('/').next().unwrap_or(rest).to_ascii_lowercase()
}


/// ???????? ?????? ?????? ??? ??????? (?????? ??????????? .m-search-wrap):
/// ???? ????? + ?????? ??????? ? ??????? ?????? ????? ? ?????? ? ????.
fn prepend_home_search(mut blocks: Vec<Value>) -> Vec<Value> {
    let mut search: Vec<Value> = vec![
        json!({ "k": "p", "mt": 4, "mb": 8, "spans": [
            { "in": "mq", "v": "", "ph": "????? ? ?????????" },
            { "t": " ", "c": "#e8eef4", "sz": 14 },
            { "btn": "?????", "act": { "op": "search_home" } }
        ] }),
        json!({ "k": "p", "mt": 0, "mb": 6, "spans": [
            { "t": "???????: ", "c": "#ffffff", "sz": 12.5, "b": 1 },
            { "t": "????", "c": "#66d3f0", "sz": 12.5, "u": 1, "act": { "go": "/search.html?q=%D0%B8%D0%B3%D1%80%D1%8B" } },
            { "t": " ? ", "c": "#4e687c", "sz": 12.5 },
            { "t": "??????", "c": "#66d3f0", "sz": 12.5, "u": 1, "act": { "go": "/search.html?q=%D0%BF%D0%BE%D0%B3%D0%BE%D0%B4%D0%B0" } },
            { "t": " ? ", "c": "#4e687c", "sz": 12.5 },
            { "t": "???", "c": "#66d3f0", "sz": 12.5, "u": 1, "act": { "go": "/chat.html" } }
        ] }),
    ];
    search.append(&mut blocks);
    search
}

fn extract_title(doc: &ui::Document) -> Option<String> {
    for n in &doc.nodes {
        if n.tag == "title" {
            for &c in &n.children {
                let t = doc.nodes[c].text.trim();
                if !t.is_empty() {
                    return Some(ui::collapse_ws(t));
                }
            }
        }
    }
    None
}

// --- Гидрирование главной: подставляем свежие погоду/курсы/новости в HTML ---

fn replace_element_inner(html: &str, id: &str, new_inner: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let needle = format!("id=\"{}\"", id.to_ascii_lowercase());
    let Some(pos) = lower.find(&needle) else {
        // возможно, атрибут с одинарными кавычками
        let needle2 = format!("id='{}'", id.to_ascii_lowercase());
        let Some(pos2) = lower.find(&needle2) else { return html.to_string(); };
        return replace_at(html, pos2, &needle2, new_inner);
    };
    replace_at(html, pos, &needle, new_inner)
}

fn replace_at(html: &str, id_pos: usize, needle: &str, new_inner: &str) -> String {
    let lower = html.to_ascii_lowercase();
    // Находим начало открывающего тега и его имя.
    let tag_open = match lower[..id_pos].rfind('<') {
        Some(p) => p,
        None => return html.to_string(),
    };
    let name_start = tag_open + 1;
    let mut name_end = name_start;
    let bytes = html.as_bytes();
    while name_end < html.len() && (bytes[name_end].is_ascii_alphanumeric() || bytes[name_end] == b'-' || bytes[name_end] == b':') {
        name_end += 1;
    }
    let tag = &html[name_start..name_end].to_ascii_lowercase();
    if tag.is_empty() {
        return html.to_string();
    }
    let Some(gt_rel) = html[tag_open..].find('>') else { return html.to_string(); };
    let gt = tag_open + gt_rel;
    let self_closing = html[tag_open..gt].trim_end().ends_with('/');
    if self_closing || matches!(tag.as_str(), "img" | "input" | "meta" | "link" | "br" | "hr") {
        return html.to_string();
    }
    let content_start = gt + 1;
    // Ищем закрывающий тег с учётом вложенности таких же тегов.
    let open_pat = format!("<{tag}");
    let close_pat = format!("</{tag}");
    let mut depth = 1usize;
    let mut i = content_start;
    let hay = html.as_bytes();
    while i < html.len() {
        if hay[i] == b'<' {
            let rest = &html[i..];
            let rest_lower = &lower[i..];
            if rest_lower.starts_with(&close_pat) {
                depth -= 1;
                if depth == 0 {
                    let mut out = String::with_capacity(html.len() + new_inner.len());
                    out.push_str(&html[..content_start]);
                    out.push_str(new_inner);
                    out.push_str(&html[i..]);
                    return out;
                }
            } else if rest_lower.starts_with(&open_pat) {
                // проверяем, что после имени тега идёт разделитель
                let after = rest.get(open_pat.len()..).and_then(|x| x.chars().next());
                if matches!(after, Some(' ') | Some('>') | Some('\t') | Some('\n') | Some('\r') | Some('/')) {
                    depth += 1;
                }
            }
        }
        i += 1;
    }
    let _ = needle;
    html.to_string()
}

fn hydrate_home_html(html: &str) -> String {
    let (city, lat, lon) = {
        let st = ui_state().lock().ok();
        match st.as_ref() {
            Some(s) => (s.weather_city.clone(), s.weather_lat, s.weather_lon),
            None => (String::new(), None, None),
        }
    };

    // Параллельно запрашиваем внешние данные, ждём не дольше 2.8 с суммарно.
    use std::sync::mpsc;
    let (tx, rx) = mpsc::channel::<(&'static str, Value)>();
    {
        let tx1 = tx.clone();
        let city1 = city.clone();
        std::thread::spawn(move || {
            let _ = tx1.send(("weather", feeds::weather(&city1, lat, lon)));
        });
        let tx2 = tx.clone();
        std::thread::spawn(move || {
            let _ = tx2.send(("cbr", feeds::cbr()));
        });
        let tx3 = tx.clone();
        std::thread::spawn(move || {
            let _ = tx3.send(("news", feeds::habr("news")));
        });
        let tx4 = tx.clone();
        std::thread::spawn(move || {
            let _ = tx4.send(("hitech", feeds::habr("hitech")));
        });
    }
    let mut weather: Option<Value> = None;
    let mut cbr: Option<Value> = None;
    let mut news: Option<Value> = None;
    let mut hitech: Option<Value> = None;
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(2800);
    let mut received = 0;
    while received < 4 {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            break;
        }
        match rx.recv_timeout(left) {
            Ok((key, v)) => {
                received += 1;
                if v["ok"] == true {
                    match key {
                        "weather" => weather = Some(v),
                        "cbr" => cbr = Some(v),
                        "news" => news = Some(v),
                        "hitech" => hitech = Some(v),
                        _ => {}
                    }
                }
            }
            Err(_) => break,
        }
    }

    let mut out = html.to_string();

    if let Some(w) = &weather {
        let city_name = w["city"].as_str().unwrap_or("Москва");
        if let Some(num) = w["temp"].as_f64() {
            let t = format!("{:+}°", num.round() as i64);
            out = replace_element_inner(&out, "m_w_temp", &ui::esc(&t));
        }
        if let Some(label) = w["label"].as_str() {
            out = replace_element_inner(&out, "m_w_label", &ui::esc(label));
        }
        if let Some(m) = w["morn"].as_str() {
            out = replace_element_inner(&out, "m_w_morn", &ui::esc(m));
        }
        if let Some(d) = w["day"].as_str() {
            out = replace_element_inner(&out, "m_w_day", &ui::esc(d));
        }
        if let Some(t) = w["tomorrow"].as_str() {
            out = replace_element_inner(&out, "m_w_tom", &ui::esc(t));
        }
        if !city_name.is_empty() {
            out = replace_element_inner(&out, "m_city_title", &format!("({})", ui::esc(city_name)));
        }
    }
    if let Some(c) = &cbr {
        let usd = c["usd"].as_str().unwrap_or("");
        let usd_d = c["usdDelta"].as_str().unwrap_or("");
        let eur = c["eur"].as_str().unwrap_or("");
        let eur_d = c["eurDelta"].as_str().unwrap_or("");
        let date = c["date"].as_str().unwrap_or("");
        if !usd.is_empty() {
            out = replace_element_inner(&out, "m_usd_val", &ui::esc(usd));
            out = replace_element_inner(&out, "m_eur_val", &ui::esc(eur));
            let usd_class = if usd_d.starts_with('-') { "m-currency-delta-neg" } else { "m-currency-delta-pos" };
            let eur_class = if eur_d.starts_with('-') { "m-currency-delta-neg" } else { "m-currency-delta-pos" };
            out = replace_element_outer(&out, "m_usd_delta", &format!("<span id=\"m_usd_delta\" class=\"{usd_class}\">{}</span>", ui::esc(usd_d)));
            out = replace_element_outer(&out, "m_eur_delta", &format!("<span id=\"m_eur_delta\" class=\"{eur_class}\">{}</span>", ui::esc(eur_d)));
            if !date.is_empty() {
                out = replace_element_inner(&out, "m_cbr_date", &ui::esc(&format!("Курс ЦБ на {date}")));
            }
        }
    }

    if let Some(n) = &news {
        if let Some(items) = n["items"].as_array() {
            if !items.is_empty() {
                let first = &items[0];
                let title = first["title"].as_str().unwrap_or("");
                let link = first["link"].as_str().unwrap_or("https://habr.com/ru/news/");
                out = replace_element_outer(
                    &out,
                    "m_top_news_link",
                    &format!("<a href=\"{}\" id=\"m_top_news_link\">{}</a>", ui::esc(link), ui::esc(title)),
                );
                let mut bullets = String::new();
                for it in items.iter().skip(1).take(4) {
                    bullets.push_str(&format!(
                        "<div class=\"m-news-item\"><a href=\"{}\">{}</a></div>",
                        ui::esc(it["link"].as_str().unwrap_or("")),
                        ui::esc(it["title"].as_str().unwrap_or(""))
                    ));
                }
                out = replace_element_inner(&out, "m_news_bullets", &bullets);
            }
        }
    }
    if let Some(h) = &hitech {
        if let Some(items) = h["items"].as_array() {
            if let Some(first) = items.first() {
                out = replace_element_outer(
                    &out,
                    "m_news_hitech",
                    &format!(
                        "<a href=\"{}\" id=\"m_news_hitech\">{}</a>",
                        ui::esc(first["link"].as_str().unwrap_or("")),
                        ui::esc(first["title"].as_str().unwrap_or(""))
                    ),
                );
            }
        }
    }
    out
}

/// Заменяет элемент целиком (открывающий тег с id ... закрывающий тег) на new_html.
fn replace_element_outer(html: &str, id: &str, new_html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let needle = format!("id=\"{}\"", id.to_ascii_lowercase());
    let Some(id_pos) = lower.find(&needle) else { return html.to_string(); };
    let Some(tag_open) = lower[..id_pos].rfind('<') else { return html.to_string(); };
    let name_start = tag_open + 1;
    let bytes = html.as_bytes();
    let mut name_end = name_start;
    while name_end < html.len() && (bytes[name_end].is_ascii_alphanumeric() || bytes[name_end] == b'-' || bytes[name_end] == b':') {
        name_end += 1;
    }
    let tag = html[name_start..name_end].to_ascii_lowercase();
    if tag.is_empty() {
        return html.to_string();
    }
    let Some(gt_rel) = html[tag_open..].find('>') else { return html.to_string(); };
    let gt = tag_open + gt_rel;
    if html[tag_open..gt].trim_end().ends_with('/') || matches!(tag.as_str(), "img" | "input" | "meta" | "link" | "br" | "hr") {
        let mut out = String::with_capacity(html.len() + new_html.len());
        out.push_str(&html[..tag_open]);
        out.push_str(new_html);
        out.push_str(&html[gt + 1..]);
        return out;
    }
    let close_pat = format!("</{tag}");
    let open_pat = format!("<{tag}");
    let mut depth = 1usize;
    let mut i = gt + 1;
    while i < html.len() {
        if html.as_bytes()[i] == b'<' {
            let rest_lower = &lower[i..];
            if rest_lower.starts_with(&close_pat) {
                depth -= 1;
                if depth == 0 {
                    let Some(close_end_rel) = html[i..].find('>') else { return html.to_string(); };
                    let close_end = i + close_end_rel + 1;
                    let mut out = String::with_capacity(html.len() + new_html.len());
                    out.push_str(&html[..tag_open]);
                    out.push_str(new_html);
                    out.push_str(&html[close_end..]);
                    return out;
                }
            } else if rest_lower.starts_with(&open_pat) {
                let after = html[i + open_pat.len()..].chars().next();
                if matches!(after, Some(' ') | Some('>') | Some('\t') | Some('\n') | Some('\r') | Some('/')) {
                    depth += 1;
                }
            }
        }
        i += 1;
    }
    html.to_string()
}

// ---------------------------------------------------------------------------
// nativeLoadUrl
// ---------------------------------------------------------------------------

#[no_mangle]
pub extern "system" fn Java_su_ynd_soap_MainActivity_nativeLoadUrl(
    mut env: JNIEnv,
    _class: JClass,
    url: JString,
) -> jstring {
    let raw_url = jstring_to_rust(&mut env, &url);
    let (origin, instance, version, account_cookie) = core_info();
    if origin.is_empty() {
        let text = json!({ "ok": false, "error": "Ядро приложения не запущено" }).to_string();
        return rust_to_jstring(&mut env, &text);
    }
    let target = normalize_nav_url(&raw_url, &origin, &instance);
    if !target.starts_with("http://") && !target.starts_with("https://") {
        let text = json!({ "ok": false, "error": format!("Неподдерживаемая ссылка: {target}") }).to_string();
        return rust_to_jstring(&mut env, &text);
    }
    let same_instance = host_of(&target).eq_ignore_ascii_case(&host_of(&instance)) || target.starts_with(&origin);
    if !same_instance {
        let text = json!({ "ok": false, "external": target }).to_string();
        return rust_to_jstring(&mut env, &text);
    }
    // Приводим к виду {instance}{path}.
    let up = if let Some(rest) = target.strip_prefix(&origin) {
        format!("{instance}{rest}")
    } else {
        let after = target.split_once("://").map(|(_, r)| r).unwrap_or(&target);
        match after.find('/') {
            Some(idx) => format!("{instance}{}", &after[idx..]),
            None => format!("{instance}/"),
        }
    };
    let Some(inst_rest) = up.strip_prefix(&instance) else {
        let text = json!({ "ok": false, "external": up }).to_string();
        return rust_to_jstring(&mut env, &text);
    };
    let inst_rest = if inst_rest.is_empty() { "/m.html".to_string() } else { inst_rest.to_string() };
    if !inst_rest.starts_with('/') {
        let text = json!({ "ok": false, "error": "Некорректный адрес страницы" }).to_string();
        return rust_to_jstring(&mut env, &text);
    }
    let up = format!("{instance}{inst_rest}");
    let path_only = inst_rest.split('?').next().unwrap_or(&inst_rest).to_string();
    let query = inst_rest.split_once('?').map(|(_, q)| q.to_string()).unwrap_or_default();
    let page = page_for_path(&path_only);

    // Локальная нативная страница входа/регистрации (без загрузки login.html).
    if path_only == "/login.html" {
        let qm = query_map(&query);
        let tab = qm.get("tab").map(|x| x.as_str()).unwrap_or("login");
        let blocks = build_login_blocks(tab, qm.get("err").map(|x| x.as_str()).unwrap_or(""));
        let text = json!({
            "ok": true, "kind": "page", "page": "login", "path": "/login.html",
            "title": "Вход — Soap", "url": up, "blocks": blocks,
            "origin": origin, "instance": instance, "version": version,
        })
        .to_string();
        return rust_to_jstring(&mut env, &text);
    }

    let parsed = match tls::parse_url(&up) {
        Ok(p) => p,
        Err(e) => {
            let text = json!({ "ok": false, "error": format!("{}: {}", e.kind(), e.detail()) }).to_string();
            return rust_to_jstring(&mut env, &text);
        }
    };
    let mut headers: Vec<(String, String)> = vec![
        ("User-Agent".into(), format!("Mozilla/5.0 (Linux; Android 13; Soap) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Mobile Safari/537.36 Soap/{version}")),
        ("Accept".into(), "text/html,application/xhtml+xml,*/*".into()),
        ("Accept-Encoding".into(), "identity".into()),
        ("Referer".into(), format!("{instance}/")),
    ];
    if !account_cookie.is_empty() {
        headers.push(("Cookie".into(), account_cookie));
    }
    let resp = match tls::fetch(&parsed, "GET", &headers, &[]) {
        Ok(r) => r,
        Err(e) => {
            let text = json!({
                "ok": true, "kind": "page", "page": "other", "path": path_only,
                "title": "Нет связи",
                "url": up,
                "blocks": error_blocks("Нет связи с сайтом", "Не удалось подключиться к сайту. Проверьте подключение к интернету и попробуйте ещё раз.", &format!("{}: {}", e.kind(), e.detail()), &version),
                "origin": origin, "instance": instance, "version": version,
            })
            .to_string();
            return rust_to_jstring(&mut env, &text);
        }
    };
    if matches!(resp.status, 301 | 302 | 303 | 307 | 308) {
        if let Some(loc) = resp.header("location") {
            let next = match parsed.resolve(loc) {
                Ok(u) => u.origin() + &u.path,
                Err(_) => loc.to_string(),
            };
            let text = json!({ "ok": true, "redirect": next }).to_string();
            return rust_to_jstring(&mut env, &text);
        }
    }
    if resp.status != 200 {
        let text = json!({
            "ok": true, "kind": "page", "page": "other", "path": path_only,
            "title": format!("Ошибка {}", resp.status),
            "url": up,
            "blocks": error_blocks(&format!("Ошибка {}", resp.status), "Сайт ответил ошибкой. Попробуйте повторить позже.", &format!("HTTP {} для {}", resp.status, path_only), &version),
            "origin": origin, "instance": instance, "version": version,
        })
        .to_string();
        return rust_to_jstring(&mut env, &text);
    }
    let mut html = String::from_utf8_lossy(&resp.body).into_owned();
    if page == "home" {
        html = hydrate_home_html(&html);
    }
    // Применяем патчи сайта (LarpKate вместо LegacyVK, без LunaStore).
    html = crate::theme::patch_site_html(&html, page, &origin);
    let doc = ui::parse_html(&html);
    let title = extract_title(&doc).unwrap_or_else(|| "Soap".to_string());
    let ex = ui::Extractor::new(&doc, &origin, &instance, page);
    let mut blocks = ex.run();
    if page == "home" {
        blocks = prepend_home_search(blocks);
    }
    let text = json!({
        "ok": true, "kind": "page", "page": page, "path": path_only,
        "title": title, "url": up, "blocks": blocks,
        "origin": origin, "instance": instance, "version": version,
    })
    .to_string();
    rust_to_jstring(&mut env, &text)
}

fn error_blocks(title: &str, message: &str, detail: &str, version: &str) -> Vec<Value> {
    vec![
        json!({ "k": "p", "sz": 21.0, "c": "#ffffff", "mt": 12, "mb": 12, "spans": [txt(title, "#ffffff", 21.0)] }),
        card_begin(14.0),
        para(vec![txt(message, "#b9c6d2", 14.0)], 2.0, 8.0),
        para(vec![txt(detail, "#8fa3b4", 12.0)], 2.0, 6.0),
        para(vec![click_btn("Повторить", json!({"op": "reload"})), txt(" ", "#fff", 12.0), click_btn("На главную", json!({"go": "/m.html"}))], 6.0, 4.0),
        card_end(),
        para(vec![txt(&format!("Soap {} · {}", version, detail), "#566573", 11.0)], 10.0, 4.0),
    ]
}

fn click_btn(label: &str, act: Value) -> Value {
    json!({ "btn": label, "act": act })
}

fn build_login_blocks(tab: &str, err_text: &str) -> Vec<Value> {
    let reg = tab == "reg";
    let mut blocks = vec![
        tab_block(vec![
            ("ВХОД", !reg, json!({ "go": "/login.html?tab=login" })),
            ("РЕГИСТРАЦИЯ", reg, json!({ "go": "/login.html?tab=reg" })),
        ]),
        card_begin(14.0),
    ];
    if reg {
        blocks.push(para(vec![txt("Логин (до 20 символов)", "#8fa3b4", 12.0)], 2.0, 2.0));
        blocks.push(para(vec![json!({ "in": "rLogin", "v": "", "ph": "Логин" })], 0.0, 6.0));
        blocks.push(para(vec![txt("Пароль", "#8fa3b4", 12.0)], 2.0, 2.0));
        blocks.push(para(vec![json!({ "in": "rPass", "v": "", "ph": "Пароль", "pw": 1 })], 0.0, 6.0));
        blocks.push(para(vec![txt("Ник в чате", "#8fa3b4", 12.0)], 2.0, 2.0));
        blocks.push(para(vec![json!({ "in": "rNick", "v": "", "ph": "Ник" })], 0.0, 10.0));
        blocks.push(para(vec![click_btn("Зарегистрироваться", json!({ "op": "account_register" }))], 4.0, 2.0));
    } else {
        blocks.push(para(vec![txt("Логин или e-mail", "#8fa3b4", 12.0)], 2.0, 2.0));
        blocks.push(para(vec![json!({ "in": "lLogin", "v": "", "ph": "Логин или e-mail" })], 0.0, 6.0));
        blocks.push(para(vec![txt("Пароль", "#8fa3b4", 12.0)], 2.0, 2.0));
        blocks.push(para(vec![json!({ "in": "lPass", "v": "", "ph": "Пароль", "pw": 1 })], 0.0, 10.0));
        blocks.push(para(vec![click_btn("Войти", json!({ "op": "account_login" }))], 4.0, 2.0));
    }
    if !err_text.is_empty() {
        blocks.push(para(vec![txt(err_text, "#ff5252", 13.0)], 6.0, 2.0));
    }
    blocks.push(para(vec![txt("Аккаунт soap нужен для чата под своим ником. Данные отправляются только на выбранную инстанцию.", "#8fa3b4", 12.0)], 8.0, 2.0));
    blocks.push(card_end());
    blocks
}

// ---------------------------------------------------------------------------
// nativeAction
// ---------------------------------------------------------------------------

#[no_mangle]
pub extern "system" fn Java_su_ynd_soap_MainActivity_nativeAction(
    mut env: JNIEnv,
    _class: JClass,
    action_json: JString,
    fields_json: JString,
    page_json: JString,
) -> jstring {
    let action_text = jstring_to_rust(&mut env, &action_json);
    let fields_text = jstring_to_rust(&mut env, &fields_json);
    let page_text = jstring_to_rust(&mut env, &page_json);
    let action: Value = serde_json::from_str(&action_text).unwrap_or(Value::Null);
    let fields: Value = serde_json::from_str(&fields_text).unwrap_or(Value::Null);
    let page: Value = serde_json::from_str(&page_text).unwrap_or(Value::Null);
    let result = handle_action(&action, &fields, &page);
    let text = result.to_string();
    rust_to_jstring(&mut env, &text)
}

fn field(fields: &Value, name: &str) -> String {
    fields.get(name).and_then(|v| v.as_str()).unwrap_or("").to_string()
}

fn err_toast(text: &str) -> Value {
    json!({ "ok": false, "toast": text })
}

fn reload_toast(text: &str) -> Value {
    json!({ "ok": true, "reload": true, "toast": text })
}

fn handle_action(action: &Value, fields: &Value, page: &Value) -> Value {
    let _ = page;
    // Кнопки-ссылки: {"btn":"...", "submit":"..."} → классифицируем onsubmit/onclick.
    if action.get("op").is_none() {
        if let Some(submit) = action.get("submit").and_then(|v| v.as_str()) {
            if let Some(op) = ui::classify_js(submit, "") {
                return handle_action(&op, fields, page);
            }
        }
        if let Some(onclick) = action.get("onclick").and_then(|v| v.as_str()) {
            if let Some(op) = ui::classify_js(onclick, "") {
                return handle_action(&op, fields, page);
            }
        }
    }
    if let Some(op) = action.get("op").and_then(|v| v.as_str()) {
        return match op {
            "reload" => json!({ "ok": true, "reload": true }),
            "search_home" => {
                let q = field(fields, "mq").trim().to_string();
                if q.is_empty() {
                    err_toast("Введите поисковый запрос")
                } else {
                    json!({ "ok": true, "load": format!("/search.html?q={}", account::encode(&q)) })
                }
            }
            "search_input" => {
                let q = field(fields, "q").trim().to_string();
                if q.is_empty() {
                    err_toast("Введите поисковый запрос")
                } else {
                    json!({ "ok": true, "load": format!("/search.html?q={}", account::encode(&q)) })
                }
            }
            "weather_city" => {
                let (city, lat, lon) = ui_state()
                    .lock()
                    .ok()
                    .map(|s| (s.weather_city.clone(), s.weather_lat, s.weather_lon))
                    .unwrap_or((String::new(), None, None));
                let value = if city.is_empty() { "Москва".to_string() } else { city };
                json!({ "ok": true, "prompt": { "title": "Город для погоды", "hint": "Например: Санкт-Петербург", "value": value, "op": "weather_city_set", "lat": lat, "lon": lon } })
            }
            "weather_city_set" => {
                let city = field(fields, "city").trim().to_string();
                if city.is_empty() {
                    err_toast("Введите название города")
                } else {
                    let geo = feeds::geocode(&city);
                    if geo["ok"] != true {
                        err_toast(geo["error"].as_str().unwrap_or("Город не найден"))
                    } else {
                        if let Ok(mut st) = ui_state().lock() {
                            st.weather_city = geo["city"].as_str().unwrap_or(&city).to_string();
                            st.weather_lat = geo["lat"].as_f64();
                            st.weather_lon = geo["lon"].as_f64();
                        }
                        reload_toast(&format!("Погода: {}", geo["city"].as_str().unwrap_or(&city)))
                    }
                }
            }
            "weather_set" => {
                let city = field(fields, "city").trim().to_string();
                let lat = field(fields, "lat").trim().parse::<f64>().ok();
                let lon = field(fields, "lon").trim().parse::<f64>().ok();
                if let Ok(mut st) = ui_state().lock() {
                    st.weather_city = city;
                    st.weather_lat = lat;
                    st.weather_lon = lon;
                }
                reload_toast("Город сохранён")
            }
            "soft_search" => {
                let store = action["store"].as_str().unwrap_or("oddmarket");
                let cat = action["cat"].as_str().unwrap_or("");
                let q = field(fields, "softQ").trim().to_string();
                let mut url = format!("/soft.html?store={}", account::encode(store));
                if !cat.is_empty() {
                    url.push_str(&format!("&cat={}", account::encode(cat)));
                }
                if !q.is_empty() {
                    url.push_str(&format!("&q={}", account::encode(&q)));
                }
                json!({ "ok": true, "load": url })
            }
            "soft_store" => {
                let store = action["store"].as_str().unwrap_or("oddmarket");
                if store == "luna" {
                    json!({ "ok": true, "load": "/soft.html?store=oddmarket" })
                } else {
                    json!({ "ok": true, "load": format!("/soft.html?store={}", account::encode(store)) })
                }
            }
            "chat_room" => {
                let room = action["room"].as_str().unwrap_or("general");
                json!({ "ok": true, "load": format!("/chat.html#{room}") })
            }
            "chat_login" => json!({ "ok": true, "openLogin": action["tab"].as_str().unwrap_or("login") }),
            "chat_logout" => {
                logout_account();
                json!({ "ok": true, "toast": "Вы вышли из аккаунта", "chatReload": true })
            }
            "account_login" => {
                let login = field(fields, "lLogin").trim().to_string();
                let password = field(fields, "lPass");
                if login.is_empty() || password.is_empty() {
                    err_toast("Введите логин и пароль")
                } else {
                    let (instance, origin) = with_core((String::new(), String::new()), |c| (c.instance_origin(), c.origin.clone()));
                    match account::login(&instance, &login, &password) {
                        Ok(session) => {
                            if let Ok(mut st) = ui_state().lock() {
                                st.chat_token.clear();
                                st.chat_inited = false;
                                st.chat_me_nick.clear();
                            }
                            let _ = with_core(json!({}), |core| core.set_account_session(&session.login, &session.nick, &session.cookie));
                            let _ = origin;
                            json!({ "ok": true, "load": "/chat.html", "toast": format!("Вход выполнен: {}", session.nick) })
                        }
                        Err(e) => json!({ "ok": true, "load": format!("/login.html?tab=login&err={}", account::encode(&e)), "toast": e }),
                    }
                }
            }
            "account_register" => {
                let login = field(fields, "rLogin").trim().to_string();
                let password = field(fields, "rPass");
                let nick = field(fields, "rNick").trim().to_string();
                if login.is_empty() || password.is_empty() || nick.is_empty() {
                    err_toast("Заполните логин, пароль и ник")
                } else {
                    let instance = with_core(String::new(), |c| c.instance_origin());
                    match account::register(&instance, &login, &password, &nick) {
                        Ok(session) => {
                            if let Ok(mut st) = ui_state().lock() {
                                st.chat_token.clear();
                                st.chat_inited = false;
                                st.chat_me_nick.clear();
                            }
                            let _ = with_core(json!({}), |core| core.set_account_session(&session.login, &session.nick, &session.cookie));
                            json!({ "ok": true, "load": "/chat.html", "toast": format!("Аккаунт создан: {}", session.nick) })
                        }
                        Err(e) => json!({ "ok": true, "load": format!("/login.html?tab=reg&err={}", account::encode(&e)), "toast": e }),
                    }
                }
            }
            "open_settings" => json!({ "ok": true, "openSettings": true }),
            "open_account" => json!({ "ok": true, "openLogin": "login" }),
            "open_downloads" => json!({ "ok": true, "openDownloads": true }),
            "zapret" => json!({ "ok": true, "openZapret": true }),
            _ => err_toast("Действие не поддерживается"),
        };
    }
    // Кнопка с готовым действием-загрузкой: {"dl":"url","name":"title"}
    if let Some(dl) = action.get("dl").and_then(|v| v.as_str()) {
        let name = action.get("name").and_then(|v| v.as_str()).unwrap_or("app");
        return json!({ "ok": true, "download": { "url": dl, "name": name } });
    }
    if let Some(ext) = action.get("ext").and_then(|v| v.as_str()) {
        return json!({ "ok": true, "openExternal": ext });
    }
    if let Some(go) = action.get("go").and_then(|v| v.as_str()) {
        let go = go.trim();
        if go.is_empty() || go == "#" {
            return json!({ "ok": true });
        }
        if go.starts_with("mailto:") || go.starts_with("tel:") {
            return json!({ "ok": true, "openExternal": go });
        }
        if go.starts_with('/') && !go.starts_with("//") {
            return json!({ "ok": true, "load": go });
        }
        let (origin, instance) = with_core((String::new(), String::new()), |c| (c.origin.clone(), c.instance_origin()));
        if go.starts_with(&origin) {
            let local = go[origin.len()..].to_string();
            return json!({ "ok": true, "load": if local.is_empty() { "/m.html".to_string() } else { local } });
        }
        if go.starts_with("http://") || go.starts_with("https://") || go.starts_with("//") {
            let abs = if go.starts_with("//") { format!("https:{go}") } else { go.to_string() };
            if host_of(&abs).eq_ignore_ascii_case(&host_of(&instance)) {
                let after = abs.split_once("://").map(|(_, r)| r).unwrap_or(&abs);
                let path = after.find('/').map(|i| after[i..].to_string()).unwrap_or_else(|| "/m.html".to_string());
                return json!({ "ok": true, "load": path });
            }
            return json!({ "ok": true, "openExternal": abs });
        }
        // относительный путь внутри инстанции
        return json!({ "ok": true, "load": format!("/{}", go.trim_start_matches("./")) });
    }
    json!({ "ok": true })
}

fn logout_account() {
    let (instance, cookie) = with_core((String::new(), String::new()), |c| (c.instance_origin(), c.account_cookie()));
    if !instance.is_empty() && !cookie.is_empty() {
        let _ = account::logout(&instance, &cookie);
    }
    let _ = with_core(json!({}), |core| core.clear_account_session());
    if let Ok(mut st) = ui_state().lock() {
        st.chat_token.clear();
        st.chat_inited = false;
        st.chat_last_id = 0;
        st.chat_me_nick.clear();
        st.chat_me_email.clear();
        st.chat_me_admin = false;
    }
}

// ---------------------------------------------------------------------------
// Аккаунт
// ---------------------------------------------------------------------------

#[no_mangle]
pub extern "system" fn Java_su_ynd_soap_MainActivity_nativeRegister(
    mut env: JNIEnv,
    _class: JClass,
    login: JString,
    password: JString,
    nick: JString,
) -> jstring {
    let login = jstring_to_rust(&mut env, &login);
    let password = jstring_to_rust(&mut env, &password);
    let nick = jstring_to_rust(&mut env, &nick);
    let instance = with_core(String::new(), |core| core.instance_origin());
    let value = if instance.is_empty() {
        json!({ "ok": false, "error": "Ядро приложения не запущено" })
    } else {
        match account::register(&instance, &login, &password, &nick) {
            Ok(session) => with_core(
                json!({ "ok": false, "error": "Ядро приложения не запущено" }),
                |core| core.set_account_session(&session.login, &session.nick, &session.cookie),
            ),
            Err(error) => json!({ "ok": false, "error": error }),
        }
    };
    let text = value.to_string();
    rust_to_jstring(&mut env, &text)
}

// ---------------------------------------------------------------------------
// Поиск и «Софт»: готовые блоки
// ---------------------------------------------------------------------------

#[no_mangle]
pub extern "system" fn Java_su_ynd_soap_MainActivity_nativeSearch(
    mut env: JNIEnv,
    _class: JClass,
    query: JString,
    page: jint,
) -> jstring {
    let q = jstring_to_rust(&mut env, &query);
    let (origin, instance, version, cookie) = core_info();
    if instance.is_empty() {
        let text = json!({ "ok": false, "error": "Ядро приложения не запущено" }).to_string();
        return rust_to_jstring(&mut env, &text);
    }
    let page_n = if page < 1 { 1 } else { page };
    let mut blocks: Vec<Value> = vec![
        json!({ "k": "p", "mt": 4, "mb": 10, "spans": [
            { "in": "q", "v": q, "ph": "Поиск в Интернете" },
            { "t": " ", "c": "#e8eef4", "sz": 14 },
            { "btn": "Найти", "act": { "op": "search_input" } }
        ] }),
    ];
    let q_trim = q.trim();
    let mut results_out: Vec<Value> = Vec::new();
    let mut has_next = false;
    let mut page_title = "Поиск".to_string();
    if q_trim.is_empty() {
        blocks.push(card_begin(14.0));
        blocks.push(para(vec![txt("Введите запрос и нажмите «Найти». Поиск идёт через сервер инстанции soap (DuckDuckGo / SearXNG).", "#b9c6d2", 13.5)], 2.0, 2.0));
        blocks.push(card_end());
    } else {
        let url = if page_n > 1 {
            format!("{instance}/api/search?q={}&page={}", account::encode(q_trim), page_n)
        } else {
            format!("{instance}/api/search?q={}", account::encode(q_trim))
        };
        match fetch_json(&url, &format!("{instance}/search.html"), &cookie, &version) {
            Ok(v) => {
                let items: Vec<Value> = v["results"].as_array().cloned().unwrap_or_default();
                has_next = items.len() >= 10;
                page_title = format!("Поиск: {}", q_trim);
                let n = items.len();
                blocks.push(para(vec![txt(&format!("Найдено: {} (стр. {})", n, page_n), "#66d3f0", 12.5)], 2.0, 6.0));
                if items.is_empty() {
                    blocks.push(card_begin(14.0));
                    blocks.push(para(vec![txt("Ничего не найдено. Попробуйте изменить запрос.", "#b9c6d2", 13.5)], 2.0, 2.0));
                    blocks.push(card_end());
                }
                for r in &items {
                    let title = ui::decode_entities(r["title"].as_str().unwrap_or(""));
                    let link = r["url"].as_str().unwrap_or("");
                    let snippet = ui::decode_entities(r["snippet"].as_str().unwrap_or(""));
                    let display = r["displayUrl"].as_str().unwrap_or(link);
                    results_out.push(json!({ "title": title, "url": link, "snippet": snippet, "displayUrl": display }));
                    blocks.push(card_begin(12.0));
                    blocks.push(para(vec![
                        json!({ "t": title, "c": "#7fd0f0", "sz": 15.0, "b": 1, "u": 1, "act": { "go": link } }),
                    ], 2.0, 6.0));
                    if !snippet.is_empty() {
                        blocks.push(para(vec![txt(&snippet, "#b9c6d2", 13.0)], 2.0, 6.0));
                    }
                    blocks.push(para(vec![
                        json!({ "t": display, "c": "#99cc00", "sz": 12.0, "act": { "go": link } }),
                    ], 2.0, 2.0));
                    blocks.push(card_end());
                }
                let mut pager: Vec<Value> = Vec::new();
                if page_n > 1 {
                    pager.push(click_btn("← Назад", json!({ "go": format!("/search.html?q={}&page={}", account::encode(q_trim), page_n - 1) })));
                    pager.push(txt("  ", "#e8eef4", 13.0));
                }
                pager.push(txt(&format!("Стр. {}", page_n), "#b9c6d2", 13.0));
                if has_next {
                    pager.push(txt("  ", "#e8eef4", 13.0));
                    pager.push(click_btn("Вперёд →", json!({ "go": format!("/search.html?q={}&page={}", account::encode(q_trim), page_n + 1) })));
                }
                blocks.push(para(pager, 8.0, 14.0));
            }
            Err(e) => {
                blocks.push(card_begin(14.0));
                blocks.push(para(vec![txt(&format!("Поиск не удался: {e}"), "#ff5252", 13.5)], 2.0, 2.0));
                blocks.push(card_end());
            }
        }
    }
    let text = json!({
        "ok": true, "kind": "search", "page": "search", "title": page_title, "query": q, "page_n": page_n,
        "hasNext": has_next, "results": results_out, "blocks": blocks,
        "origin": origin, "instance": instance, "version": version,
        "url": format!("{instance}/search.html?q={}", account::encode(q_trim)),
    })
    .to_string();
    rust_to_jstring(&mut env, &text)
}

#[no_mangle]
pub extern "system" fn Java_su_ynd_soap_MainActivity_nativeSoft(
    mut env: JNIEnv,
    _class: JClass,
    store: JString,
    cat: JString,
    q: JString,
    page: jint,
) -> jstring {
    let store_raw = jstring_to_rust(&mut env, &store);
    let cat = jstring_to_rust(&mut env, &cat);
    let q = jstring_to_rust(&mut env, &q);
    let (origin, instance, version, cookie) = core_info();
    if instance.is_empty() {
        let text = json!({ "ok": false, "error": "Ядро приложения не запущено" }).to_string();
        return rust_to_jstring(&mut env, &text);
    }
    let mut store = store_raw.trim().to_string();
    if store.is_empty() || store.eq_ignore_ascii_case("luna") {
        store = "oddmarket".to_string();
    }
    let store = if store == "oddmarket" || store == "oldmarket" { store } else { "oddmarket".to_string() };
    let page_n = if page < 1 { 1 } else { page };
    let q_trim = q.trim().to_string();
    let cat_trim = cat.trim().to_string();
    let referer = format!("{instance}/soft.html?store={store}");
    let mut url = format!("{instance}/api/soft?store={}&page={}&limit=12", account::encode(&store), page_n);
    if !q_trim.is_empty() {
        url.push_str(&format!("&q={}", account::encode(&q_trim)));
    }
    if !cat_trim.is_empty() {
        url.push_str(&format!("&cat={}", account::encode(&cat_trim)));
    }
    let cat_url = format!("{instance}/api/soft/categories?store={}", account::encode(&store));

    // Блоки: вкладки магазинов, строка поиска.
    let mut blocks: Vec<Value> = vec![
        tab_block(vec![
            ("OldMarket", store == "oldmarket", json!({ "go": "/soft.html?store=oldmarket" })),
            ("OddMarket", store == "oddmarket", json!({ "go": "/soft.html?store=oddmarket" })),
        ]),
        json!({ "k": "p", "mt": 6, "mb": 8, "spans": [
            { "in": "softQ", "v": q_trim, "ph": "Найти программу…" },
            { "t": " ", "c": "#e8eef4", "sz": 14 },
            { "btn": "Найти", "act": { "op": "soft_search", "store": store, "cat": cat_trim } }
        ] }),
    ];

    let cats = fetch_json(&cat_url, &referer, &cookie, &version).unwrap_or_else(|_| json!({ "categories": [], "platforms": [] }));
    let mut categories_out: Vec<Value> = Vec::new();
    let mut chip_spans: Vec<Value> = Vec::new();
    let all_on = cat_trim.is_empty();
    chip_spans.push(link_span("Все", if all_on { "#ffffff" } else { "#6fb9dd" }, 12.0, all_on, json!({ "go": format!("/soft.html?store={}", store) })));
    let mut count = 0;
    if let Some(cats_arr) = cats["categories"].as_array() {
        for c in cats_arr {
            let code = c["code"].as_str().unwrap_or("");
            let name = c["name"].as_str().unwrap_or("");
            if name.is_empty() {
                continue;
            }
            categories_out.push(json!({ "code": code, "name": name, "count": c["count"].clone() }));
            count += 1;
            if count <= 14 {
                chip_spans.push(txt(" · ", "#4e687c", 12.0));
                let on = !cat_trim.is_empty() && cat_trim == code;
                let mut url = format!("/soft.html?store={}&cat={}", account::encode(&store), account::encode(code));
                if !q_trim.is_empty() {
                    url.push_str(&format!("&q={}", account::encode(&q_trim)));
                }
                chip_spans.push(link_span(name, if on { "#ffffff" } else { "#6fb9dd" }, 12.0, on, json!({ "go": url })));
            }
        }
    }
    if !chip_spans.is_empty() {
        blocks.push(para(chip_spans, 2.0, 8.0));
    }

    let mut results_out: Vec<Value> = Vec::new();
    let mut has_next = false;
    match fetch_json(&url, &referer, &cookie, &version) {
        Ok(v) => {
            if v["error"].as_str().map(|x| !x.is_empty()).unwrap_or(false) {
                blocks.push(card_begin(14.0));
                blocks.push(para(vec![txt(&format!("Каталог ответил ошибкой: {}", v["error"].as_str().unwrap_or("")), "#ff5252", 13.0)], 2.0, 2.0));
                blocks.push(para(vec![txt("Попробуйте другой магазин (OldMarket / OddMarket) или обновите позже.", "#8fa3b4", 12.5)], 2.0, 2.0));
                blocks.push(card_end());
            } else {
                let items: Vec<Value> = v["results"].as_array().cloned().unwrap_or_default();
                let total = v["count"].as_i64().unwrap_or(items.len() as i64);
                has_next = v.get("hasMore").and_then(|x| x.as_bool()).unwrap_or((page_n as i64 * 12) < total);
                blocks.push(para(vec![txt(&format!("Найдено: {} · стр. {}", total, page_n), "#66d3f0", 12.5)], 2.0, 6.0));
                if items.is_empty() {
                    blocks.push(card_begin(14.0));
                    blocks.push(para(vec![txt("Ничего не найдено.", "#b9c6d2", 13.5)], 2.0, 2.0));
                    blocks.push(card_end());
                }
                for a in &items {
                    let title = a["title"].as_str().unwrap_or("").to_string();
                    let icon = a["icon"].as_str().unwrap_or("").to_string();
                    let dl = a["download_url"].as_str().unwrap_or("").to_string();
                    let app_url = a["url"].as_str().unwrap_or("").to_string();
                    let desc = ui::decode_entities(a["description"].as_str().unwrap_or(""));
                    let mut meta: Vec<String> = Vec::new();
                    if let Some(ver) = a["version"].as_str() {
                        if !ver.is_empty() {
                            meta.push(format!("v{ver}"));
                        }
                    }
                    if let Some(dev) = a["developer"].as_str() {
                        if !dev.is_empty() {
                            meta.push(dev.to_string());
                        }
                    }
                    if let Some(c) = a["category"].as_str() {
                        if !c.is_empty() {
                            meta.push(c.to_string());
                        }
                    }
                    if let Some(r) = a["rating"].as_f64() {
                        if r > 0.0 {
                            meta.push(format!("★ {r}"));
                        }
                    }
                    results_out.push(json!({
                        "title": title, "version": a["version"], "description": desc,
                        "icon": icon, "download_url": dl, "url": app_url,
                    }));
                    blocks.push(card_begin(12.0));
                    let mut title_spans: Vec<Value> = Vec::new();
                    if !icon.is_empty() {
                        title_spans.push(json!({ "img": icon, "w": 44, "h": 44 }));
                    }
                    title_spans.push(json!({ "t": format!("  {title}"), "c": "#7fd0f0", "sz": 15.0, "b": 1, "u": 1, "act": { "go": app_url } }));
                    blocks.push(para(title_spans, 2.0, 4.0));
                    if !meta.is_empty() {
                        blocks.push(para(vec![txt(&meta.join(" • "), "#8fa3b4", 12.0)], 2.0, 6.0));
                    }
                    if !desc.is_empty() {
                        blocks.push(para(vec![txt(&desc, "#b3c1ce", 12.5)], 2.0, 8.0));
                    }
                    let mut act_spans: Vec<Value> = Vec::new();
                    if !dl.is_empty() {
                        act_spans.push(click_btn("Скачать", json!({ "dl": dl, "name": title })));
                    } else {
                        act_spans.push(click_btn("Открыть", json!({ "go": app_url, "ext": app_url })));
                    }
                    act_spans.push(txt("  ", "#e8eef4", 12.0));
                    act_spans.push(link_span("Подробнее", "#6fb9dd", 12.0, false, json!({ "ext": app_url })));
                    blocks.push(para(act_spans, 2.0, 2.0));
                    blocks.push(card_end());
                }
                let mut pager: Vec<Value> = Vec::new();
                let mk_url = |p: i32| -> String {
                    let mut u = format!("/soft.html?store={}&page={}", account::encode(&store), p);
                    if !q_trim.is_empty() {
                        u.push_str(&format!("&q={}", account::encode(&q_trim)));
                    }
                    if !cat_trim.is_empty() {
                        u.push_str(&format!("&cat={}", account::encode(&cat_trim)));
                    }
                    u
                };
                if page_n > 1 {
                    pager.push(click_btn("← Назад", json!({ "go": mk_url(page_n - 1) })));
                    pager.push(txt("  ", "#e8eef4", 13.0));
                }
                pager.push(txt(&format!("Стр. {} из {}", page_n, ((total + 11) / 12).max(1)), "#b9c6d2", 13.0));
                if has_next {
                    pager.push(txt("  ", "#e8eef4", 13.0));
                    pager.push(click_btn("Вперёд →", json!({ "go": mk_url(page_n + 1) })));
                }
                blocks.push(para(pager, 8.0, 14.0));
            }
        }
        Err(e) => {
            blocks.push(card_begin(14.0));
            blocks.push(para(vec![txt(&format!("Не удалось загрузить каталог: {e}"), "#ff5252", 13.0)], 2.0, 2.0));
            blocks.push(card_end());
        }
    }
    let text = json!({
        "ok": true, "kind": "soft", "page": "soft",
        "title": format!("Софт — {}", if store == "oldmarket" { "OldMarket" } else { "OddMarket" }),
        "store": store, "page_n": page_n, "cat": cat_trim, "query": q_trim,
        "hasNext": has_next, "results": results_out, "categories": categories_out,
        "blocks": blocks, "origin": origin, "instance": instance, "version": version,
        "url": format!("{instance}/soft.html?store={store}"),
    })
    .to_string();
    rust_to_jstring(&mut env, &text)
}

// ---------------------------------------------------------------------------
// Чат
// ---------------------------------------------------------------------------

fn chat_fetch(api: &str) -> Result<Value, String> {
    let (instance, cookie, version) = with_core((String::new(), String::new(), String::new()), |c| {
        (c.instance_origin(), c.account_cookie(), c.version.clone())
    });
    if instance.is_empty() {
        return Err("Ядро приложения не запущено".to_string());
    }
    let token = chat_token();
    let mut url = format!("{instance}/chat.php?{api}");
    if !token.is_empty() && !api.contains("token=") {
        url.push_str(&format!("&token={}", account::encode(&token)));
    }
    let referer = format!("{instance}/chat.html");
    // chat.php отдаёт JSONP; callback не обязателен, но сайт всегда его добавляет.
    fetch_json(&url, &referer, &cookie, &version).map_err(|e| {
        if e.contains("Ошибка ответа сервера") {
            "Нет связи с чатом. Попробую снова…".to_string()
        } else {
            e
        }
    })
}

fn chat_token() -> String {
    if let Ok(st) = ui_state().lock() {
        if !st.chat_token.is_empty() {
            return st.chat_token.clone();
        }
    }
    let cookie = with_core(String::new(), |c| c.account_cookie());
    for part in cookie.split(';') {
        let part = part.trim();
        for name in ["soap_chat_token=", "soap_token=", "token="] {
            if let Some(v) = part.strip_prefix(name) {
                if !v.is_empty() {
                    return v.to_string();
                }
            }
        }
    }
    String::new()
}

fn chat_room() -> String {
    ui_state()
        .lock()
        .ok()
        .map(|s| if s.chat_room.is_empty() { "general".to_string() } else { s.chat_room.clone() })
        .unwrap_or_else(|| "general".to_string())
}

fn chat_generate_nick() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(1234);
    format!("Гость{}", 100 + (nanos % 8900))
}

const DEFAULT_ROOMS: &[(&str, &str)] = &[
    ("general", "Общий"),
    ("dating", "Знакомства"),
    ("fluff", "Флудилка"),
    ("tech", "Технологии"),
];

fn rooms_json(server_rooms: &Value) -> Vec<Value> {
    if let Some(arr) = server_rooms.as_array() {
        if !arr.is_empty() {
            return arr
                .iter()
                .filter_map(|r| {
                    let code = r["code"].as_str()?;
                    let title = r["title"].as_str().unwrap_or(code);
                    Some(json!({ "code": code, "title": title }))
                })
                .collect();
        }
    }
    DEFAULT_ROOMS.iter().map(|(c, t)| json!({ "code": c, "title": t })).collect()
}

#[no_mangle]
pub extern "system" fn Java_su_ynd_soap_MainActivity_nativeChatLoad(
    mut env: JNIEnv,
    _class: JClass,
    room: JString,
) -> jstring {
    let room_in = jstring_to_rust(&mut env, &room);
    let room = if room_in.trim().is_empty() { chat_room() } else { room_in.trim().to_string() };
    let room = room.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect::<String>();
    let room = if room.is_empty() { "general".to_string() } else { room };
    if let Ok(mut st) = ui_state().lock() {
        if st.chat_room != room {
            st.chat_room = room.clone();
            st.chat_inited = false;
            st.chat_last_id = 0;
        }
    }
    // Ник и токен.
    let mut token = chat_token();
    if token.is_empty() {
        let cookie = with_core(String::new(), |c| c.account_cookie());
        if !cookie.is_empty() {
            if let Ok(v) = chat_fetch("action=sso") {
                if v["ok"] == true {
                    if let Some(t) = v["token"].as_str() {
                        token = t.to_string();
                        if let Ok(mut st) = ui_state().lock() {
                            st.chat_token = token.clone();
                        }
                    }
                }
            }
        }
    }
    let mut nick = ui_state().lock().ok().map(|s| s.chat_nick.clone()).unwrap_or_default();
    if nick.is_empty() {
        nick = chat_generate_nick();
    }
    let since = ui_state()
        .lock()
        .ok()
        .map(|s| if s.chat_inited { s.chat_last_id } else { 0 })
        .unwrap_or(0);
    let api = format!(
        "action=poll&room={}&nick={}&since={}",
        account::encode(&room),
        account::encode(&nick),
        since
    );
    let poll = match chat_fetch(&api) {
        Ok(v) => v,
        Err(e) => {
            let rooms: Vec<Value> = rooms_json(&Value::Null);
            let text = json!({
                "ok": false, "error": e, "room": room, "roomTitle": room_title(&room),
                "nick": nick, "since": since, "messages": [], "users": [], "online": 0,
                "rooms": rooms, "lastId": since, "hasMore": false, "authOk": Value::Null,
            })
            .to_string();
            return rust_to_jstring(&mut env, &text);
        }
    };
    if poll["ok"] != true {
        let e = poll["error"].as_str().unwrap_or("Ошибка чата").to_string();
        let text = json!({ "ok": false, "error": e, "room": room, "nick": nick, "since": since, "messages": [], "users": [], "online": 0, "rooms": rooms_json(&Value::Null) }).to_string();
        return rust_to_jstring(&mut env, &text);
    }
    let mut auth_ok: Option<bool> = None;
    if poll["authOk"].is_boolean() {
        auth_ok = poll["authOk"].as_bool();
    }
    let mut me_nick = String::new();
    let mut me_email = String::new();
    let mut me_admin = false;
    if poll["me"].is_object() {
        me_nick = poll["me"]["nick"].as_str().unwrap_or("").to_string();
        me_email = poll["me"]["email"].as_str().unwrap_or("").to_string();
        me_admin = poll["me"]["is_admin"].as_bool().unwrap_or(false);
    }
    if !me_nick.is_empty() {
        nick = me_nick.clone();
    }
    let last_id = poll["lastId"].as_i64().unwrap_or(since);
    let online = poll["online"].as_i64().unwrap_or(0);
    let room_actual = poll["room"].as_str().unwrap_or(&room).to_string();
    let room_title = poll["roomTitle"].as_str().map(|x| x.to_string()).unwrap_or_else(|| room_title(&room_actual));
    let mut messages: Vec<Value> = Vec::new();
    if let Some(arr) = poll["messages"].as_array() {
        for m in arr {
            let nick_m = m["nick"].as_str().unwrap_or("");
            messages.push(json!({
                "id": m["id"].as_i64().unwrap_or(0),
                "nick": nick_m,
                "text": m["text"].as_str().unwrap_or(""),
                "time": m["time"].as_str().unwrap_or(""),
                "sys": nick_m.is_empty(),
                "reg": m["reg"].clone(),
            }));
        }
    }
    let users: Vec<Value> = poll["users"].as_array().cloned().unwrap_or_default();
    let rooms = rooms_json(&poll["rooms"]);
    {
        if let Ok(mut st) = ui_state().lock() {
            st.chat_nick = nick.clone();
            st.chat_room = room_actual.clone();
            st.chat_inited = true;
            if last_id > st.chat_last_id {
                st.chat_last_id = last_id;
            }
            if !me_nick.is_empty() {
                st.chat_me_nick = me_nick.clone();
                st.chat_me_email = me_email.clone();
                st.chat_me_admin = me_admin;
            }
        }
    }
    let text = json!({
        "ok": true,
        "room": room_actual,
        "roomTitle": room_title,
        "rooms": rooms,
        "messages": messages,
        "users": users,
        "online": online,
        "lastId": last_id,
        "since": since,
        "deleted": poll["deleted"].clone(),
        "clear": poll["clear"].clone(),
        "nick": nick,
        "me": { "nick": me_nick, "email": me_email, "is_admin": me_admin },
        "authOk": auth_ok,
        "canAdmin": poll["canAdmin"].clone(),
        "hasMore": since > 0 && last_id > 0,
        "serverTime": poll["serverTime"].clone(),
    })
    .to_string();
    rust_to_jstring(&mut env, &text)
}

fn room_title(code: &str) -> String {
    DEFAULT_ROOMS
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, t)| t.to_string())
        .unwrap_or_else(|| "Общий".to_string())
}

#[no_mangle]
pub extern "system" fn Java_su_ynd_soap_MainActivity_nativeChatSend(
    mut env: JNIEnv,
    _class: JClass,
    text: JString,
) -> jstring {
    let text = jstring_to_rust(&mut env, &text);
    let value = chat_send(&text);
    let out = value.to_string();
    rust_to_jstring(&mut env, &out)
}

fn chat_send(text: &str) -> Value {
    let text = text.trim();
    if text.is_empty() {
        return err_toast("Введите сообщение");
    }
    if text.chars().count() > 400 {
        return err_toast("Слишком длинное сообщение (макс. 400 символов)");
    }
    let room = chat_room();
    let nick = {
        let mut st = ui_state().lock().ok();
        match st.as_mut() {
            Some(s) => {
                if s.chat_nick.is_empty() {
                    s.chat_nick = chat_generate_nick();
                }
                s.chat_nick.clone()
            }
            None => chat_generate_nick(),
        }
    };
    let api = format!(
        "action=send&room={}&nick={}&text={}",
        account::encode(&room),
        account::encode(&nick),
        account::encode(text)
    );
    match chat_fetch(&api) {
        Ok(v) => {
            if v["ok"] == true {
                json!({ "ok": true, "message": v.get("message").cloned().unwrap_or(Value::Null) })
            } else {
                let e = v["error"].as_str().unwrap_or("Не удалось отправить сообщение").to_string();
                json!({ "ok": false, "error": e, "toast": e })
            }
        }
        Err(e) => json!({ "ok": false, "error": e, "toast": e }),
    }
}

#[no_mangle]
pub extern "system" fn Java_su_ynd_soap_MainActivity_nativeChatSetNick(
    mut env: JNIEnv,
    _class: JClass,
    nick: JString,
) -> jstring {
    let nick = jstring_to_rust(&mut env, &nick);
    let nick = nick.trim().to_string();
    let valid = (2..=20).contains(&nick.chars().count())
        && nick
            .chars()
            .all(|c| c.is_alphanumeric() || c == ' ' || matches!(c, '_' | '.' | '-' | 'Ё' | 'ё'));
    let value = if valid {
        if let Ok(mut st) = ui_state().lock() {
            st.chat_nick = nick.clone();
        }
        json!({ "ok": true, "nick": nick })
    } else {
        json!({ "ok": false, "error": "Ник: 2–20 символов (буквы, цифры, пробел, _ . -)" })
    };
    let text = value.to_string();
    rust_to_jstring(&mut env, &text)
}

#[no_mangle]
pub extern "system" fn Java_su_ynd_soap_MainActivity_nativeChatLogout(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    logout_account();
    let text = json!({ "ok": true, "toast": "Вы вышли из аккаунта" }).to_string();
    rust_to_jstring(&mut env, &text)
}

/// Сброс состояния нативного UI (смена инстанции/аккаунта).
#[no_mangle]
pub extern "system" fn Java_su_ynd_soap_MainActivity_nativeResetUi(_env: JNIEnv, _class: JClass) {
    if let Ok(mut st) = ui_state().lock() {
        *st = UiState::default();
    }
}

/// Сводка для шапки: подзаголовок (инстанция / аккаунт) и ник в чате.
#[no_mangle]
pub extern "system" fn Java_su_ynd_soap_MainActivity_nativeUiInfo(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let info = with_core(json!({}), |core| {
        let s = core.settings_json();
        json!({
            "instanceHost": s["instanceHost"],
            "loggedIn": s["loggedIn"],
            "nick": s["nick"],
            "login": s["login"],
            "silentInstall": s["silentInstall"],
            "holoTheme": s["holoTheme"],
            "version": s["version"],
        })
    });
    let text = info.to_string();
    rust_to_jstring(&mut env, &text)
}

/// Desktop-отладка нативного UI: собирает JSON страницы без JNI тем же
/// конвейером, что `nativeLoadUrl` (используется `soap-server --dump`).
pub fn load_page_for_desktop(raw_url: &str, origin: &str, instance: &str, version: &str, cookie: &str) -> Value {
    let target = normalize_nav_url(raw_url, origin, instance);
    let up = if let Some(rest) = target.strip_prefix(origin) {
        format!("{instance}{rest}")
    } else {
        let after = target.split_once("://").map(|(_, r)| r).unwrap_or(&target);
        match after.find('/') {
            Some(idx) => format!("{instance}{}", &after[idx..]),
            None => format!("{instance}/m.html"),
        }
    };
    let parsed = match tls::parse_url(&up) {
        Ok(p) => p,
        Err(e) => return json!({ "ok": false, "error": format!("{}: {}", e.kind(), e.detail()) }),
    };
    let path_only = parsed.path.split('?').next().unwrap_or(&parsed.path).to_string();
    let page = page_for_path(&path_only);
    let mut headers: Vec<(String, String)> = vec![
        ("User-Agent".into(), format!("Mozilla/5.0 (Linux; Android 13; Soap) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Mobile Safari/537.36 Soap/{version}")),
        ("Accept".into(), "text/html,application/xhtml+xml,*/*".into()),
        ("Accept-Encoding".into(), "identity".into()),
    ];
    if !cookie.is_empty() {
        headers.push(("Cookie".into(), cookie.to_string()));
    }
    let resp = match tls::fetch(&parsed, "GET", &headers, &[]) {
        Ok(r) => r,
        Err(e) => return json!({ "ok": false, "error": format!("{}: {}", e.kind(), e.detail()) }),
    };
    if resp.status != 200 {
        return json!({ "ok": false, "error": format!("HTTP {}", resp.status) });
    }
    let mut html = String::from_utf8_lossy(&resp.body).into_owned();
    if page == "home" {
        html = hydrate_home_html(&html);
    }
    html = crate::theme::patch_site_html(&html, page, origin);
    let doc = ui::parse_html(&html);
    let title = extract_title(&doc).unwrap_or_else(|| "Soap".to_string());
    let ex = ui::Extractor::new(&doc, origin, instance, page);
    let mut blocks = ex.run();
    if page == "home" {
        blocks = prepend_home_search(blocks);
    }
    json!({
        "ok": true, "kind": "page", "page": page, "path": path_only,
        "title": title, "url": up, "blocks": blocks,
        "origin": origin, "instance": instance, "version": version,
    })
}

#[allow(dead_code)]
fn _keep_account_token_helper() {
    // Зарезервировано: токен чата хранится в UiState и берётся из cookie аккаунта.
    let _ = account::encode("");
    let _ = server_slot();
    let _ = Core::new;
}
