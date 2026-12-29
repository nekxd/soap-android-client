//! Локальный HTTP-прокси, оркестратор запросов и редиректы приложения.
//!
//! Схема работы:
//!   WebView → http://127.0.0.1:<port>/... (этот модуль) → <инстанция>/...
//!
//! Прокси принимает запросы от WebView, переписывает заголовки, забирает
//! ответ у инстанции (по умолчанию https://soap.ynd.su) через свой
//! HTTP/1.1-клиент в [`crate::tls`], переписывает ссылки на локальный origin,
//! внедряет Holo-CSS/JS и возвращает ответ в WebView.
//! Наружу порт не открывается: слушаем только loopback.

use crate::core::{rewrite_instance_url, rewrite_origin_for, Core, DEFAULT_INSTANCE};
use crate::theme;
use crate::tls::{self, UpstreamError, UpstreamRequest, UpstreamResponse};
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;

const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_BODY_BYTES: usize = 24 * 1024 * 1024;
const USER_AGENT_ANDROID: &str = "Mozilla/5.0 (Linux; Android 13; Soap) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Mobile Safari/537.36";

/// Общее состояние сервера и ядра. Живёт, пока запущен прокси.
pub struct AppState {
    pub core: Core,
    /// Текущий адрес инстанции (меняется в настройках без перезапуска сервера).
    pub instance: RwLock<String>,
    /// Последний URL, о котором сообщил WebView (для отладки и логов).
    pub current_url: Mutex<String>,
}

impl AppState {
    pub fn new(core: Core) -> Self {
        let instance = core.instance_origin();
        AppState {
            core,
            instance: RwLock::new(instance),
            current_url: Mutex::new(String::new()),
        }
    }

    pub fn instance_origin(&self) -> String {
        self.instance
            .read()
            .map(|s| s.clone())
            .unwrap_or_else(|_| DEFAULT_INSTANCE.to_string())
    }

    /// Меняет инстанцию (после успешной проверки в [`Core::set_instance`]).
    pub fn set_instance(&self, origin: &str) {
        if let Ok(mut guard) = self.instance.write() {
            *guard = origin.to_string();
        }
    }
}

/// Запущенный локальный прокси.
pub struct RunningServer {
    pub port: u16,
    pub origin: String,
    pub state: Arc<AppState>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl RunningServer {
    /// Останавливает сервер и дожидается потока accept().
    pub fn shutdown(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Разбудить accept() контрольным подключением.
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for RunningServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Запускает прокси на `127.0.0.1:port` (порт 0 — выбрать свободный).
pub fn start_server(port: u16, data_dir: PathBuf, version: &str) -> io::Result<RunningServer> {
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    let port = listener.local_addr()?.port();
    let origin = format!("http://127.0.0.1:{port}");

    let core = Core::new(origin.clone(), data_dir, version);
    let state = Arc::new(AppState::new(core));
    let stop = Arc::new(AtomicBool::new(false));
    let stop_flag = stop.clone();
    let thread_state = state.clone();

    let handle = thread::Builder::new()
        .name("soap-proxy".to_string())
        .spawn(move || {
            for incoming in listener.incoming() {
                if stop_flag.load(Ordering::SeqCst) {
                    break;
                }
                match incoming {
                    Ok(stream) => {
                        let st = thread_state.clone();
                        let flag = stop_flag.clone();
                        // Каждое соединение обслуживается в отдельном потоке:
                        // WebView держит несколько параллельных запросов, а чат
                        // использует долгие JSONP-опросы.
                        let _ = thread::Builder::new()
                            .name("soap-conn".to_string())
                            .spawn(move || {
                                if !flag.load(Ordering::SeqCst) {
                                    let _ = handle_connection(&st, stream);
                                }
                            });
                    }
                    Err(_) => {
                        if stop_flag.load(Ordering::SeqCst) {
                            break;
                        }
                        thread::sleep(Duration::from_millis(10));
                    }
                }
            }
        })?;

    Ok(RunningServer {
        port,
        origin,
        state,
        stop,
        handle: Some(handle),
    })
}

#[derive(Debug)]
struct IncomingRequest {
    method: String,
    /// Нормализованный target: путь + query, всегда начинается с `/`.
    target: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl IncomingRequest {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    fn path(&self) -> &str {
        self.target
            .split(['?', '#'])
            .next()
            .unwrap_or(self.target.as_str())
    }
}

struct LocalResponse {
    status: u16,
    content_type: String,
    extra_headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl LocalResponse {
    fn text(status: u16, content_type: &str, body: impl Into<Vec<u8>>) -> Self {
        LocalResponse {
            status,
            content_type: content_type.to_string(),
            extra_headers: vec![("Cache-Control".into(), "no-store".into())],
            body: body.into(),
        }
    }

    fn html(status: u16, body: String) -> Self {
        Self::text(status, "text/html; charset=utf-8", body.into_bytes())
    }

    fn redirect(location: &str) -> Self {
        LocalResponse {
            status: 302,
            content_type: "text/html; charset=utf-8".to_string(),
            extra_headers: vec![
                ("Location".into(), location.to_string()),
                ("Cache-Control".into(), "no-store".into()),
            ],
            body: Vec::new(),
        }
    }
}

fn handle_connection(state: &AppState, mut stream: TcpStream) -> io::Result<()> {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(25)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));

    let request = match read_request(&mut stream) {
        Ok(Some(req)) => req,
        Ok(None) => return Ok(()),
        Err(_) => {
            let _ = write_response(
                &mut stream,
                &LocalResponse::text(400, "text/plain; charset=utf-8", "Bad Request"),
                false,
            );
            return Ok(());
        }
    };

    let head_only = request.method.eq_ignore_ascii_case("HEAD");
    let response = route(state, &request);
    write_response(&mut stream, &response, head_only)
}

fn route(state: &AppState, req: &IncomingRequest) -> LocalResponse {
    if let Some(path) = req.target.strip_prefix("/__holo/") {
        let path = path.split('?').next().unwrap_or(path);
        return match path {
            "health" => LocalResponse::text(200, "text/plain; charset=utf-8", "ok"),
            "error" => {
                // Диагностическая страница ошибки (используется для проверки
                // вёрстки и как запасной маршрут). В обычной навигации не нужна.
                let detail = query_param(&req.target, "detail")
                    .unwrap_or_else(|| "Учебный вызов /__holo/error".to_string());
                let path = query_param(&req.target, "path").unwrap_or_else(|| "/m.html".to_string());
                LocalResponse::html(
                    502,
                    theme::error_page(
                        502,
                        "Нет связи с сайтом",
                        "Не удалось подключиться к сайту. Проверьте подключение к интернету и попробуйте ещё раз.",
                        &detail,
                        &path,
                        &state.core.version,
                    ),
                )
            }
            // Загрузка внешних картинок/мелочей для нативного UI через Rust-TLS:
            // /__holo/fetch?url=<http(s)-URL>. Отдаём только успешные ответы до 3 МБ.
            // ???????? ??????? ???????? ??? ????????? UI ????? Rust-TLS:
            // /__holo/fetch/<url-encoded URL> (????, ? ?? query: ????? ??????????
            // ?? ?????? ???????? ? URL-??????? query_param).
            other if other.starts_with("fetch/") => {
                let url = percent_decode_path(&other["fetch/".len()..]);
                if !(url.starts_with("http://") || url.starts_with("https://")) {
                    return LocalResponse::text(400, "text/plain; charset=utf-8", "Bad Request");
                }
                let parsed = match tls::parse_url(&url) {
                    Ok(p) => p,
                    Err(_) => return LocalResponse::text(400, "text/plain; charset=utf-8", "Bad Request"),
                };
                let instance = state.instance_origin();
                let headers: Vec<(String, String)> = vec![
                    ("User-Agent".into(), format!("{USER_AGENT_ANDROID} Soap/{}", state.core.version)),
                    ("Accept".into(), "image/*,*/*".into()),
                    ("Accept-Encoding".into(), "identity".into()),
                    ("Referer".into(), format!("{instance}/")),
                ];
                match tls::fetch(&parsed, "GET", &headers, &[]) {
                    Ok(resp) if resp.status == 200 && resp.body.len() <= 3 * 1024 * 1024 => {
                        let content_type = resp
                            .header("content-type")
                            .unwrap_or("application/octet-stream")
                            .to_string();
                        LocalResponse {
                            status: 200,
                            content_type,
                            extra_headers: vec![("Cache-Control".into(), "max-age=3600".into())],
                            body: resp.body,
                        }
                    }
                    _ => LocalResponse::text(502, "text/plain; charset=utf-8", "Bad Gateway"),
                }
            }
            // Статический ассет приложения: имя — только из белого списка.
            other => {
                let asset = other.strip_prefix("asset/").and_then(theme::embedded_asset);
                match asset {
                    Some((content_type, bytes)) => LocalResponse {
                        status: 200,
                        content_type: content_type.to_string(),
                        extra_headers: vec![("Cache-Control".into(), "max-age=86400".into())],
                        body: bytes.to_vec(),
                    },
                    None => LocalResponse::text(404, "text/plain; charset=utf-8", "Not Found"),
                }
            }
        };
    }

    if !req.target.starts_with('/') {
        return LocalResponse::text(400, "text/plain; charset=utf-8", "Bad Request");
    }

    let themed = state.core.holo_theme_enabled();
    let is_get = req.method.eq_ignore_ascii_case("GET") || req.method.eq_ignore_ascii_case("HEAD");
    let path = req.path();

    // При включённой Holo-теме:
    //   • корень и десктопный index.html ведут на мобильную главную;
    //   • /soft.html?store=luna (несуществующий в приложении магазин) ведёт на
    //     OddMarket — рабочий Android-каталог;
    //   • /soft.html без store сразу получает store=oddmarket (в коде страницы
    //     магазин по умолчанию уже oddmarket).
    if themed && is_get {
        if matches!(path, "/" | "/index.html") {
            return LocalResponse::redirect("/m.html");
        }
        if path == "/soft.html" {
            if let Some(store) = query_param(&req.target, "store") {
                if store.eq_ignore_ascii_case("luna") {
                    let rest = remove_query_param(&req.target, "store");
                    let sep = if rest.contains('?') { '&' } else { '?' };
                    return LocalResponse::redirect(&format!("{rest}{sep}store=oddmarket"));
                }
            } else if query_param(&req.target, "q").is_none() {
                return LocalResponse::redirect("/soft.html?store=oddmarket");
            }
        }
    }

    // Аккаунт: вошедший в настройках пользователь получает cookie сессии.
    let account_cookie = state.core.account_cookie();
    // При смене инстанции cookie старого сервера не отправляем.
    let account_cookie = if account_cookie.is_empty() { None } else { Some(account_cookie) };

    let instance = state.instance_origin();
    let upstream_url = format!("{instance}{}", req.target);
    let parsed = match tls::parse_url(&upstream_url) {
        Ok(u) => u,
        Err(err) => return transport_error_detail(state, req, &format!("{}: {}", err.kind(), err.detail())),
    };

    let headers = build_upstream_headers(state, req, account_cookie.as_deref());
    let upstream_request = UpstreamRequest {
        method: &req.method,
        url: &parsed,
        headers: &headers,
        body: &req.body,
    };

    match tls::fetch_request(&upstream_request) {
        Ok(resp) => relay_response(state, req, &instance, resp),
        Err(err) => transport_error_response(state, req, &err),
    }
}

fn query_param(target: &str, name: &str) -> Option<String> {
    let (_, query) = target.split_once('?')?;
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        if k == name {
            return Some(percent_decode(v));
        }
    }
    None
}

/// Убирает параметр из query, сохраняя остальные и путь.
fn remove_query_param(target: &str, name: &str) -> String {
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p, q),
        None => return target.to_string(),
    };
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| {
            let k = pair.split_once('=').map(|(k, _)| k).unwrap_or(pair);
            !k.eq_ignore_ascii_case(name)
        })
        .filter(|p| !p.is_empty())
        .collect();
    if kept.is_empty() {
        path.to_string()
    } else {
        format!("{path}?{}", kept.join("&"))
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hi = hex_val(bytes[i + 1]);
                let lo = hex_val(bytes[i + 2]);
                if let (Some(hi), Some(lo)) = (hi, lo) {
                    out.push(hi * 16 + lo);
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

/// ?????????? %XX ? ???? (???? ???????? ??????).
pub fn percent_decode_path(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                    out.push(hi * 16 + lo);
                    i += 3;
                    continue;
                }
                out.push(b'%');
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

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Формирует заголовки запроса к инстанции.
fn build_upstream_headers(
    state: &AppState,
    req: &IncomingRequest,
    account_cookie: Option<&str>,
) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    // User-Agent WebView не пробрасываем: на Android 2.3 он древний
    // (Android 2.3.3 / AppleWebKit 533), и Cloudflare может ответить 403.
    // Всегда представляемся современным мобильным Chrome с меткой Soap.
    const FORWARD: &[&str] = &[
        "cookie",
        "accept",
        "accept-language",
        "content-type",
        "x-requested-with",
        "range",
        "cache-control",
        "pragma",
    ];
    for (name, value) in &req.headers {
        if FORWARD.contains(&name.as_str()) {
            out.push((name.clone(), value.clone()));
        }
    }
    // Cookie сессии аккаунта из настроек добавляется к cookie WebView.
    if let Some(account) = account_cookie {
        if let Some((_, existing)) = out.iter_mut().find(|(k, _)| k == "cookie") {
            *existing = format!("{existing}; {account}");
        } else {
            out.push(("cookie".into(), account.to_string()));
        }
    }
    // Не даём Cloudflare сжимать ответ: так тело гарантированно читается
    // построчно без возни с Content-Encoding.
    out.push(("accept-encoding".into(), "identity".into()));
    out.push((
        "user-agent".into(),
        format!("{USER_AGENT_ANDROID} Soap/{}", state.core.version),
    ));
    let has_accept = out.iter().any(|(k, _)| k == "accept");
    if !has_accept {
        out.push(("accept".into(), "*/*".into()));
    }

    // Referer из локального адреса превращаем в адрес инстанции.
    let instance = state.instance_origin();
    let upstream_target = format!("{instance}{}", req.target);
    let referer = req
        .header("referer")
        .map(|r| rewrite_instance_url(r, &instance, &state.core.origin))
        .filter(|r| r.starts_with(&instance));
    if let Some(referer) = referer {
        out.push(("referer".into(), referer));
    } else if !req.method.eq_ignore_ascii_case("GET") && !req.method.eq_ignore_ascii_case("HEAD") {
        out.push(("referer".into(), upstream_target));
    }

    if !req.method.eq_ignore_ascii_case("GET") && !req.method.eq_ignore_ascii_case("HEAD") {
        out.push(("origin".into(), instance));
    }

    out
}

fn relay_response(
    state: &AppState,
    req: &IncomingRequest,
    instance: &str,
    resp: UpstreamResponse,
) -> LocalResponse {
    let status = resp.status;
    let content_type = resp
        .header("content-type")
        .unwrap_or("application/octet-stream")
        .to_string();
    let set_cookies: Vec<String> = resp.all_headers("set-cookie");
    let location = resp.header("location").map(str::to_string);
    let disposition = resp.header("content-disposition").map(str::to_string);
    let cache_control = resp.header("cache-control").map(str::to_string);

    let is_head = req.method.eq_ignore_ascii_case("HEAD");
    let mut body = Vec::new();
    if status != 204 && status != 304 && !is_head {
        if resp.body.len() > MAX_BODY_BYTES {
            return LocalResponse::text(502, "text/plain; charset=utf-8", "Response too large");
        }
        body = resp.body;
    }

    let ct_lower = content_type.to_ascii_lowercase();
    let is_html = ct_lower.starts_with("text/html")
        || ct_lower.starts_with("application/xhtml+xml");
    let is_css = ct_lower.starts_with("text/css");
    let is_js = ct_lower.contains("javascript") || ct_lower.contains("ecmascript");

    let mut extra_headers: Vec<(String, String)> = Vec::new();
    for cookie in set_cookies {
        extra_headers.push(("Set-Cookie".into(), rewrite_set_cookie(&cookie)));
    }
    if let Some(loc) = location {
        let rewritten = rewrite_instance_url(&loc, &state.core.origin, instance);
        // Абсолютный адрес другого хоста (редирект на зеркало/внешний сайт)
        // оставляем как есть, относительный — уже указывает на локальный прокси.
        extra_headers.push(("Location".into(), rewritten));
    }
    if let Some(cd) = disposition {
        extra_headers.push(("Content-Disposition".into(), cd));
    }

    if is_html {
        let text = String::from_utf8_lossy(&body).into_owned();
        let page = theme::page_kind(req.path());
        let themed = state.core.holo_theme_enabled();
        let rewritten = theme::rewrite_html(
            &text,
            &state.core.origin,
            instance,
            themed,
            &state.core.version,
            page,
        );
        body = rewritten.into_bytes();
        // Страницы сайта динамические (погода, курсы, чат), поэтому не даём
        // WebView кэшировать HTML.
        extra_headers.push(("Cache-Control".into(), "no-store".into()));
    } else if is_css || is_js {
        let text = String::from_utf8_lossy(&body).into_owned();
        body = rewrite_origin_for(&text, &state.core.origin, instance).into_bytes();
        if let Some(cc) = cache_control {
            extra_headers.push(("Cache-Control".into(), cc));
        }
    } else if let Some(cc) = cache_control {
        extra_headers.push(("Cache-Control".into(), cc));
    }

    LocalResponse {
        status,
        content_type,
        extra_headers,
        body,
    }
}

/// Set-Cookie для домена инстанции нужно «приземлить» на 127.0.0.1:
/// убираем Domain/Secure/Partitioned, а SameSite=None заменяем на Lax,
/// иначе WebView не сохранит cookie на http-адресе прокси.
fn rewrite_set_cookie(cookie: &str) -> String {
    let mut parts = cookie.split(';');
    let Some(first) = parts.next() else {
        return String::new();
    };
    let mut out = vec![first.trim().to_string()];
    let mut has_path = false;
    for attr in parts {
        let trimmed = attr.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("domain=") || lower == "secure" || lower == "partitioned" {
            continue;
        }
        if lower.starts_with("samesite=") {
            // SameSite=None требует Secure; на локальном http оставляем Lax.
            if !out.iter().any(|p| p.eq_ignore_ascii_case("SameSite=Lax")) {
                out.push("SameSite=Lax".to_string());
            }
            continue;
        }
        if lower.starts_with("path=") {
            has_path = true;
        }
        out.push(trimmed.to_string());
    }
    if !has_path {
        out.push("Path=/".to_string());
    }
    out.join("; ")
}

fn friendly_transport_error_text(raw: &str) -> (String, String) {
    let detail: String = raw
        .replace(['\r', '\n'], " ")
        .chars()
        .take(200)
        .collect();
    let lower = detail.to_ascii_lowercase();
    let message = if lower.starts_with("dns:")
        || lower.contains("dns error")
        || lower.contains("name or service")
        || lower.contains("failed to lookup")
    {
        "Не удалось найти сервер. Проверьте подключение к интернету и адрес инстанции."
    } else if lower.starts_with("timeout:")
        || lower.contains("timed out")
        || lower.contains("would block")
    {
        "Сервер не ответил вовремя. Попробуйте ещё раз."
    } else if lower.starts_with("tls:")
        || lower.contains("certificate")
        || lower.contains("handshake")
        || lower.contains("alert")
    {
        "Не удалось установить защищённое соединение с сайтом."
    } else {
        "Не удалось подключиться к сайту. Проверьте подключение к интернету и попробуйте ещё раз."
    };
    (message.to_string(), detail)
}

fn transport_error_response(
    state: &AppState,
    req: &IncomingRequest,
    err: &UpstreamError,
) -> LocalResponse {
    let raw = format!("{}: {}", err.kind(), err.detail());
    transport_error_detail(state, req, &raw)
}

fn transport_error_detail(state: &AppState, req: &IncomingRequest, raw: &str) -> LocalResponse {
    let (message, detail) = friendly_transport_error_text(raw);
    let accept = req.header("accept").unwrap_or("").to_ascii_lowercase();
    let wants_html = req.method.eq_ignore_ascii_case("GET")
        && (accept.contains("text/html") || accept.is_empty());

    if wants_html {
        LocalResponse::html(
            502,
            theme::error_page(
                502,
                "Нет связи с сайтом",
                &message,
                &detail,
                &req.target,
                &state.core.version,
            ),
        )
    } else {
        LocalResponse::text(
            502,
            "text/plain; charset=utf-8",
            format!("502 Bad Gateway: {message} ({detail})"),
        )
    }
}

// ---------------------------------------------------------------------------
// Разбор входящего HTTP-запроса и запись ответа
// ---------------------------------------------------------------------------

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn read_more(stream: &mut TcpStream, buf: &mut Vec<u8>) -> io::Result<usize> {
    let mut tmp = [0u8; 16 * 1024];
    let n = stream.read(&mut tmp)?;
    buf.extend_from_slice(&tmp[..n]);
    Ok(n)
}

fn read_request(stream: &mut TcpStream) -> io::Result<Option<IncomingRequest>> {
    let mut buf: Vec<u8> = Vec::new();
    let header_end = loop {
        if let Some(pos) = find_bytes(&buf, b"\r\n\r\n") {
            break pos;
        }
        if buf.len() > MAX_HEADER_BYTES {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "headers too large"));
        }
        match read_more(stream, &mut buf) {
            Ok(0) => {
                if buf.is_empty() {
                    return Ok(None);
                }
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "eof in headers"));
            }
            Ok(_) => {}
            Err(e)
                if buf.is_empty()
                    && matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
            {
                // Idle-соединение без запроса — штатная ситуация.
                return Ok(None);
            }
            Err(e) => return Err(e),
        }
    };

    let head = String::from_utf8_lossy(&buf[..header_end]).into_owned();
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_ascii_uppercase();
    let raw_target = parts.next().unwrap_or("").to_string();
    if method.is_empty() || raw_target.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "bad request line"));
    }

    let mut headers = Vec::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
        }
    }

    // Если клиент прислал Expect: 100-continue, разрешаем ему отправлять тело.
    if headers
        .iter()
        .any(|(k, v)| k == "expect" && v.eq_ignore_ascii_case("100-continue"))
    {
        let _ = stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n");
    }

    let mut leftover = buf[(header_end + 4)..].to_vec();
    let chunked = headers.iter().any(|(k, v)| {
        k == "transfer-encoding" && v.to_ascii_lowercase().contains("chunked")
    });
    let content_length = headers
        .iter()
        .find(|(k, _)| k == "content-length")
        .and_then(|(_, v)| v.parse::<usize>().ok());

    let body = if chunked {
        read_chunked_body(stream, &mut leftover)?
    } else if let Some(len) = content_length {
        if len > MAX_BODY_BYTES {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "body too large"));
        }
        while leftover.len() < len {
            if read_more(stream, &mut leftover)? == 0 {
                break;
            }
        }
        leftover.truncate(len);
        leftover
    } else {
        Vec::new()
    };

    Ok(Some(IncomingRequest {
        method,
        target: normalize_target(&raw_target),
        headers,
        body,
    }))
}

fn read_chunked_body(stream: &mut TcpStream, data: &mut Vec<u8>) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    loop {
        let line_end = loop {
            if let Some(rel) = find_bytes(&data[pos..], b"\r\n") {
                break pos + rel;
            }
            if data.len() > MAX_BODY_BYTES || read_more(stream, data)? == 0 {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "bad chunked body"));
            }
        };
        let line = String::from_utf8_lossy(&data[pos..line_end]);
        let size_str = line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_str, 16)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "bad chunk size"))?;
        pos = line_end + 2;
        if size == 0 {
            break;
        }
        if out.len() + size > MAX_BODY_BYTES {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "body too large"));
        }
        while data.len() < pos + size + 2 {
            if read_more(stream, data)? == 0 {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "eof in chunk"));
            }
        }
        out.extend_from_slice(&data[pos..pos + size]);
        pos += size + 2; // пропускаем завершающий CRLF
    }
    Ok(out)
}

/// Превращает absolute-form target (`GET http://host/path HTTP/1.1`) или
/// origin-form (`/path?x=1`) в путь, начинающийся с `/`.
fn normalize_target(raw: &str) -> String {
    if raw.starts_with('/') {
        return raw.to_string();
    }
    for scheme in ["http://", "https://"] {
        if let Some(rest) = raw.strip_prefix(scheme) {
            return match rest.find('/') {
                Some(idx) => rest[idx..].to_string(),
                None => "/".to_string(),
            };
        }
    }
    raw.to_string()
}

fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        206 => "Partial Content",
        301 => "Moved Permanently",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        307 => "Temporary Redirect",
        308 => "Permanent Redirect",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        409 => "Conflict",
        413 => "Payload Too Large",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "OK",
    }
}

fn write_response(stream: &mut TcpStream, resp: &LocalResponse, head_only: bool) -> io::Result<()> {
    let mut head = String::new();
    head.push_str(&format!(
        "HTTP/1.1 {} {}\r\n",
        resp.status,
        reason_phrase(resp.status)
    ));
    head.push_str(&format!("Content-Type: {}\r\n", resp.content_type));
    head.push_str(&format!("Content-Length: {}\r\n", resp.body.len()));
    head.push_str("Connection: close\r\n");
    head.push_str("X-Content-Type-Options: nosniff\r\n");
    for (name, value) in &resp.extra_headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    if !head_only && resp.status != 204 && resp.status != 304 {
        stream.write_all(&resp.body)?;
    }
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_state(name: &str) -> AppState {
        let dir = std::env::temp_dir().join(format!("soap-proxy-{}-{}", name, std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let core = Core::new("http://127.0.0.1:41234".into(), dir, "2.5.0");
        AppState::new(core)
    }

    fn get(target: &str, headers: &[(&str, &str)]) -> IncomingRequest {
        IncomingRequest {
            method: "GET".into(),
            target: target.into(),
            headers: headers
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            body: Vec::new(),
        }
    }

    #[test]
    fn normalize_target_variants() {
        assert_eq!(normalize_target("/a/b?c=1"), "/a/b?c=1");
        assert_eq!(normalize_target("http://soap.ynd.su/x?y=1"), "/x?y=1");
        assert_eq!(normalize_target("https://soap.ynd.su"), "/");
    }

    #[test]
    fn set_cookie_is_relaxed_for_local_proxy() {
        let c = rewrite_set_cookie("sid=abc; Domain=.soap.ynd.su; Path=/; Secure; HttpOnly; SameSite=None");
        assert!(c.starts_with("sid=abc; Path=/; HttpOnly; SameSite=Lax"));
        assert!(!c.to_ascii_lowercase().contains("domain"));
        assert!(!c.to_ascii_lowercase().contains("secure"));
        assert!(!c.contains("SameSite=None"));
    }

    #[test]
    fn set_cookie_adds_default_path() {
        let c = rewrite_set_cookie("a=1; Max-Age=3600");
        assert_eq!(c, "a=1; Max-Age=3600; Path=/");
    }

    #[test]
    fn percent_decoding_and_remove_param() {
        assert_eq!(percent_decode("%D1%82%D0%B5%D1%81%D1%82+x"), "тест x");
        assert_eq!(percent_decode("bad%2"), "bad%2");
        assert_eq!(remove_query_param("/soft.html?store=luna&q=test", "store"), "/soft.html?q=test");
        assert_eq!(remove_query_param("/soft.html?store=luna", "store"), "/soft.html");
        assert_eq!(remove_query_param("/soft.html", "store"), "/soft.html");
    }

    #[test]
    fn query_params() {
        assert_eq!(query_param("/__holo/error?detail=hello%20world&path=/x", "detail").as_deref(), Some("hello world"));
        assert_eq!(query_param("/__holo/error?a=1", "missing"), None);
        assert_eq!(query_param("/soft.html?store=oddmarket", "store").as_deref(), Some("oddmarket"));
    }

    #[test]
    fn redirects_home_and_lunastore() {
        let state = test_state("redirects");
        // Корень и index.html → мобильная главная.
        let r = route(&state, &get("/", &[]));
        assert_eq!(r.status, 302);
        assert_eq!(r.extra_headers[0], ("Location".into(), "/m.html".into()));
        assert_eq!(route(&state, &get("/index.html?full=1", &[])).status, 302);
        // soft.html без store → oddmarket.
        let r = route(&state, &get("/soft.html", &[]));
        assert_eq!(r.status, 302);
        assert_eq!(r.extra_headers[0].1, "/soft.html?store=oddmarket");
        // store=luna → oddmarket (с сохранением остальных параметров).
        let r = route(&state, &get("/soft.html?store=luna&q=clock", &[]));
        assert_eq!(r.status, 302);
        assert_eq!(r.extra_headers[0].1, "/soft.html?q=clock&store=oddmarket");
        // Единственный параметр store=luna: после удаления не должно остаться «&».
        let r = route(&state, &get("/soft.html?store=luna", &[]));
        assert_eq!(r.status, 302);
        assert_eq!(r.extra_headers[0].1, "/soft.html?store=oddmarket");
        // Другие магазины не трогаем (уходят в сеть, а не редиректятся).
        // Чтобы тест не ходил в интернет, направляем инстанцию на закрытый
        // локальный порт — route вернёт 502, но не 302.
        assert!(state.core.set_instance("http://127.0.0.1:9")["ok"].as_bool().unwrap());
        state.set_instance("http://127.0.0.1:9");
        let r = route(&state, &get("/soft.html?store=oldmarket", &[]));
        assert_ne!(r.status, 302);
        // Поиск по софту без store: не редиректим, чтобы не потерять запрос.
        let r = route(&state, &get("/soft.html?q=clock", &[]));
        assert_ne!(r.status, 302);
    }

    #[test]
    fn fetch_route_decodes_path_and_rejects_bad_urls() {
        let state = test_state("fetch");
        // ?? http(s) ? ????? ? 400.
        assert_eq!(route(&state, &get("/__holo/fetch/ftp%3A%2F%2Fexample.org%2Fa", &[])).status, 400);
        assert_eq!(route(&state, &get("/__holo/fetch/", &[])).status, 400);
        assert_eq!(route(&state, &get("/__holo/fetch/not-a-url", &[])).status, 400);
        // ?????????? http-URL ? ????????? ????? ? ?? 400/404, ? 502 (????).
        let r = route(&state, &get("/__holo/fetch/http%3A%2F%2F127.0.0.1%3A9%2Ficon.png", &[]));
        assert_eq!(r.status, 502);
        assert_eq!(percent_decode_path("https%3A%2F%2Fsoap.ynd.su%2Fa+b.png%3Fx%3D1"), "https://soap.ynd.su/a+b.png?x=1");
    }

    #[test]
    fn embedded_assets_are_served() {
        let state = test_state("assets");
        let r = route(&state, &get("/__holo/asset/logo.png", &[]));
        assert_eq!(r.status, 200);
        assert_eq!(r.content_type, "image/png");
        assert!(r.body.starts_with(b"\x89PNG"));
        let r = route(&state, &get("/__holo/asset/roboto-regular.ttf", &[]));
        assert_eq!(r.status, 200);
        assert_eq!(r.content_type, "font/ttf");
        assert!(r.body.len() > 100_000);
        // Никакого выхода за пределы списка встроенных файлов.
        for bad in ["/__holo/asset/../theme.rs", "/__holo/asset/secret", "/__holo/asset/", "/__holo/other"] {
            assert_eq!(route(&state, &get(bad, &[])).status, 404, "path {bad}");
        }
        let r = route(&state, &get("/__holo/health", &[]));
        assert_eq!(r.status, 200);
        assert_eq!(r.body, b"ok");
    }

    #[test]
    fn transport_error_message_is_russian() {
        let (msg, detail) = friendly_transport_error_text("dns: DNS soap.ynd.su: нет адреса");
        assert!(msg.contains("найти сервер"));
        assert!(detail.starts_with("dns:"));

        let (msg, _) = friendly_transport_error_text("timeout: operation timed out");
        assert!(msg.contains("не ответил вовремя"));

        let (msg, _) = friendly_transport_error_text("tls: invalid peer certificate");
        assert!(msg.contains("защищённое соединение"));

        let (msg, detail) = friendly_transport_error_text("network: connection refused\nподробности");
        assert!(msg.contains("Не удалось подключиться"));
        assert!(!detail.contains('\n'));
    }

    #[test]
    fn old_webview_user_agent_is_replaced_with_modern_one() {
        let state = test_state("ua");
        let req = get(
            "/m.html",
            &[
                ("user-agent", "Mozilla/5.0 (Linux; U; Android 2.3.3; ru-ru; Nexus S Build/GRI40) AppleWebKit/533.1 (KHTML, like Gecko) Version/4.0 Mobile Safari/533.1"),
                ("accept", "text/html"),
            ],
        );
        let headers = build_upstream_headers(&state, &req, None);
        let ua = headers.iter().find(|(k, _)| k == "user-agent").map(|(_, v)| v.clone()).unwrap();
        assert!(ua.contains("Chrome/120"), "ожидается современный UA, получено: {ua}");
        assert!(!ua.contains("Android 2.3.3"));
        assert!(ua.contains("Soap/2.5.0"));
        assert_eq!(headers.iter().filter(|(k, _)| k == "user-agent").count(), 1);
    }

    #[test]
    fn account_cookie_is_added_and_append_to_existing() {
        let state = test_state("cookie");
        let req = get("/chat.html", &[("cookie", "soap_chat_nick=Гость1")]);
        let headers = build_upstream_headers(&state, &req, Some("soap_sid=secret"));
        let cookie = headers.iter().find(|(k, _)| k == "cookie").map(|(_, v)| v.clone()).unwrap();
        assert_eq!(cookie, "soap_chat_nick=Гость1; soap_sid=secret");
        // Без cookie WebView — только cookie аккаунта.
        let req = get("/chat.html", &[]);
        let headers = build_upstream_headers(&state, &req, Some("soap_sid=secret"));
        let cookie = headers.iter().find(|(k, _)| k == "cookie").map(|(_, v)| v.clone()).unwrap();
        assert_eq!(cookie, "soap_sid=secret");
        // Без аккаунта cookie не добавляется.
        let headers = build_upstream_headers(&state, &req, None);
        assert!(headers.iter().all(|(k, _)| k != "cookie"));
    }

    #[test]
    fn upstream_headers_use_custom_instance() {
        let state = test_state("custom-instance");
        assert!(state.core.set_instance("https://my.soap.test")["ok"].as_bool().unwrap());
        state.set_instance("https://my.soap.test");
        let req = IncomingRequest {
            method: "POST".into(),
            target: "/account.php".into(),
            headers: vec![("referer".into(), "http://127.0.0.1:41234/login.html".into())],
            body: b"a=1".to_vec(),
        };
        let headers = build_upstream_headers(&state, &req, None);
        let get = |name: &str| headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone());
        assert_eq!(get("origin").as_deref(), Some("https://my.soap.test"));
        assert_eq!(get("referer").as_deref(), Some("https://my.soap.test/login.html"));
    }

    #[test]
    fn missing_theme_assets_do_not_break_rewrite() {
        // Проверяем, что CSS и JS действительно встроены в бинарник.
        assert!(theme::HOLO_CSS.contains("soap-holo"));
        assert!(theme::HOLO_JS.contains("__SOAP_HOLO__") || theme::HOLO_JS.contains("SoapHolo"));
    }
}
