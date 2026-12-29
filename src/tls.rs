//! HTTP/1.1-клиент с TLS для запросов к инстанции soap и загрузки файлов.
//!
//! Зачем свой клиент, а не готовая библиотека:
//!   • приложение должно собираться и работать на пяти Android-ABI,
//!     включая древний `armeabi` (ARMv5TE), и на Windows XP (i686), для
//!     которых `ring` не компилируется;
//!   • нужен стриминг больших файлов (APK из «Софта») без загрузки всего
//!     ответа в память;
//!   • нужен минимум зависимостей и понятные русские ошибки.
//!
//! TLS обеспечивает `rustls`. Криптопровайдер выбирается фичей Cargo:
//!   • `tls-ring` (по умолчанию) — проверенный `ring` для armv7/arm64/x86/x86_64;
//!   • `tls-rustcrypto` — чисто Rust-провайдер для armeabi (ARMv5) и Windows XP.
//!
//! HTTP/1.1 реализован поверх `std::net::TcpStream`: разбор статуса и
//! заголовков, `Content-Length`, chunked-тело и чтение до закрытия соединения.

use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// Потолок размера буферизуемого ответа (страницы сайта, JSON API).
pub const MAX_BODY_BYTES: usize = 24 * 1024 * 1024;
const MAX_HEADER_BYTES: usize = 64 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const WRITE_TIMEOUT: Duration = Duration::from_secs(20);
const READ_TIMEOUT: Duration = Duration::from_secs(45);

/// User-Agent по умолчанию (если вызывающий код не передал свой).
pub const DEFAULT_UA: &str = "Mozilla/5.0 (Linux; Android 13; Soap) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Mobile Safari/537.36";

#[cfg(all(not(feature = "tls-ring"), not(feature = "tls-rustcrypto")))]
compile_error!("Нужна одна из фич TLS: tls-ring или tls-rustcrypto");

/// Классифицированная ошибка обращения к сети.
#[derive(Debug, Clone)]
pub enum UpstreamError {
    Dns(String),
    Timeout(String),
    Tls(String),
    Network(String),
    Protocol(String),
    TooLarge,
}

impl UpstreamError {
    pub fn kind(&self) -> &'static str {
        match self {
            UpstreamError::Dns(_) => "dns",
            UpstreamError::Timeout(_) => "timeout",
            UpstreamError::Tls(_) => "tls",
            UpstreamError::Network(_) => "network",
            UpstreamError::Protocol(_) => "protocol",
            UpstreamError::TooLarge => "too_large",
        }
    }

    pub fn detail(&self) -> String {
        match self {
            UpstreamError::Dns(s)
            | UpstreamError::Timeout(s)
            | UpstreamError::Tls(s)
            | UpstreamError::Network(s)
            | UpstreamError::Protocol(s) => s.clone(),
            UpstreamError::TooLarge => "ответ превысил допустимый размер".to_string(),
        }
    }

    pub fn is_timeout(&self) -> bool {
        matches!(self, UpstreamError::Timeout(_))
    }
}

impl std::fmt::Display for UpstreamError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.kind(), self.detail())
    }
}

/// Разобранный абсолютный URL (только http/https, без фрагмента).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedUrl {
    pub scheme: String,
    pub host: String,
    pub port: u16,
    pub host_header: String,
    pub path: String,
}

impl ParsedUrl {
    pub fn origin(&self) -> String {
        format!("{}://{}", self.scheme, self.host_header)
    }

    pub fn full(&self) -> String {
        format!("{}://{}{}", self.scheme, self.host_header, self.path)
    }

    /// Разрешает значение заголовка Location относительно текущего URL.
    pub fn resolve(&self, location: &str) -> Result<ParsedUrl, UpstreamError> {
        let loc = location.trim();
        if loc.is_empty() {
            return Err(UpstreamError::Protocol("пустой Location".into()));
        }
        if loc.contains("://") {
            return parse_url(loc);
        }
        if let Some(rest) = loc.strip_prefix("//") {
            return parse_url(&format!("{}://{}", self.scheme, rest));
        }
        let base_path = self.path.split('?').next().unwrap_or("/");
        if let Some(rest) = loc.strip_prefix('/') {
            return parse_url(&format!("{}://{}/{}", self.scheme, self.host_header, rest));
        }
        if loc.starts_with('?') {
            return parse_url(&format!("{}://{}{}{}", self.scheme, self.host_header, base_path, loc));
        }
        if loc.starts_with('#') {
            return parse_url(&(self.origin() + base_path));
        }
        let dir = &base_path[..=base_path.rfind('/').unwrap_or(0)];
        parse_url(&format!("{}://{}{}{}", self.scheme, self.host_header, dir, loc))
    }
}

/// Разбирает URL вида `https://host[:port]/path?query`.
pub fn parse_url(raw: &str) -> Result<ParsedUrl, UpstreamError> {
    let s = raw.trim();
    let (scheme, rest) = s
        .split_once("://")
        .ok_or_else(|| UpstreamError::Protocol(format!("URL без схемы: {s}")))?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return Err(UpstreamError::Protocol(format!(
            "схема {scheme} не поддерживается"
        )));
    }
    let cut = rest
        .find(|c| c == '/' || c == '?' || c == '#')
        .unwrap_or(rest.len());
    let (authority, raw_path) = (&rest[..cut], &rest[cut..]);
    let authority = authority.rsplit_once('@').map(|(_, h)| h).unwrap_or(authority);
    if authority.is_empty() {
        return Err(UpstreamError::Protocol("в URL не указан сервер".into()));
    }
    let default_port = if scheme == "https" { 443 } else { 80 };
    let (host, port) = if let Some(stripped) = authority.strip_prefix('[') {
        let end = stripped
            .find(']')
            .ok_or_else(|| UpstreamError::Protocol("некорректный IPv6-адрес".into()))?;
        let host = format!("[{}]", &stripped[..end]);
        let after = &stripped[end + 1..];
        let port = if let Some(p) = after.strip_prefix(':') {
            p.parse::<u16>()
                .map_err(|_| UpstreamError::Protocol(format!("некорректный порт: {p}")))?
        } else if after.is_empty() {
            default_port
        } else {
            return Err(UpstreamError::Protocol("некорректный IPv6-адрес".into()));
        };
        (host, port)
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        let port = p
            .parse::<u16>()
            .map_err(|_| UpstreamError::Protocol(format!("некорректный порт: {p}")))?;
        (h.to_string(), port)
    } else {
        (authority.to_string(), default_port)
    };
    let host = host.to_ascii_lowercase();
    if host.is_empty() || port == 0 {
        return Err(UpstreamError::Protocol("некорректный адрес сервера".into()));
    }
    let host_header = if port == default_port {
        host.clone()
    } else {
        format!("{host}:{port}")
    };
    let no_fragment = raw_path.split('#').next().unwrap_or("");
    let path = if no_fragment.is_empty() {
        "/".to_string()
    } else if let Some(q) = no_fragment.strip_prefix('?') {
        format!("/{q}")
    } else {
        no_fragment.to_string()
    };
    Ok(ParsedUrl {
        scheme,
        host,
        port,
        host_header,
        path,
    })
}

fn resolve_host(host: &str, port: u16) -> Result<Vec<SocketAddr>, UpstreamError> {
    let connect_host = host.trim_start_matches('[').trim_end_matches(']');
    let addrs: Vec<SocketAddr> = (connect_host, port)
        .to_socket_addrs()
        .map_err(|e| UpstreamError::Dns(format!("DNS {host}: {e}")))?
        .collect();
    if addrs.is_empty() {
        return Err(UpstreamError::Dns(format!(
            "DNS {host}: не найдено ни одного адреса"
        )));
    }
    Ok(addrs)
}

fn connect_any(addrs: &[SocketAddr], timeout: Duration) -> Result<TcpStream, UpstreamError> {
    let mut last: Option<io::Error> = None;
    for addr in addrs {
        match TcpStream::connect_timeout(addr, timeout) {
            Ok(stream) => return Ok(stream),
            Err(err) => last = Some(err),
        }
    }
    let err = last.unwrap_or_else(|| io::Error::new(io::ErrorKind::Other, "нет адресов"));
    Err(map_io_err(err))
}

fn map_io<T>(result: io::Result<T>) -> Result<T, UpstreamError> {
    result.map_err(map_io_err)
}

fn map_io_err(err: io::Error) -> UpstreamError {
    let kind = err.kind();
    let text = format!("{err}");
    let lower = text.to_ascii_lowercase();
    if matches!(kind, io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) {
        UpstreamError::Timeout(text)
    } else if lower.contains("certificate")
        || lower.contains("handshake")
        || lower.contains("tls")
        || lower.contains("alert")
        || lower.contains("peer")
        || lower.contains("invalid dns")
    {
        UpstreamError::Tls(text)
    } else {
        UpstreamError::Network(text)
    }
}

#[allow(deprecated)]
fn tls_config() -> Arc<ClientConfig> {
    static CONFIG: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let mut roots = RootCertStore::empty();
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());

            #[cfg(feature = "tls-ring")]
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            #[cfg(all(not(feature = "tls-ring"), feature = "tls-rustcrypto"))]
            let provider = Arc::new(rustls_rustcrypto::provider());

            let config = ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .expect("TLS 1.2/1.3 должны поддерживаться провайдером")
                .with_root_certificates(roots)
                .with_no_client_auth();
            Arc::new(config)
        })
        .clone()
}

trait ReadWrite: Read + Write {}
impl<T: Read + Write> ReadWrite for T {}

fn open_connection(url: &ParsedUrl) -> Result<Box<dyn ReadWrite>, UpstreamError> {
    let addrs = resolve_host(&url.host, url.port)?;
    let stream = connect_any(&addrs, CONNECT_TIMEOUT)?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(READ_TIMEOUT));
    let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));
    if url.scheme == "https" {
        let server_host = url
            .host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .to_string();
        let server_name = ServerName::try_from(server_host)
            .map_err(|e| UpstreamError::Tls(format!("некорректное имя сервера: {e}")))?;
        let conn = ClientConnection::new(tls_config(), server_name)
            .map_err(|e| UpstreamError::Tls(e.to_string()))?;
        Ok(Box::new(StreamOwned::new(conn, stream)))
    } else {
        Ok(Box::new(stream))
    }
}

/// Открывает соединение, отправляет запрос и читает только строку статуса и
/// заголовки ответа. Тело читается методами [`ResponseReader`].
pub fn send(
    url: &ParsedUrl,
    method: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> Result<ResponseReader, UpstreamError> {
    let mut stream = open_connection(url)?;
    let method_up = method.to_ascii_uppercase();

    let mut head = String::with_capacity(512);
    head.push_str(&format!("{method_up} {} HTTP/1.1\r\n", url.path));
    head.push_str(&format!("Host: {}\r\n", url.host_header));
    head.push_str("Connection: close\r\n");

    let mut has_length = false;
    let mut has_ua = false;
    let mut has_accept = false;
    let mut has_encoding = false;
    for (name, value) in headers {
        let name = name.trim();
        let value = value.replace(['\r', '\n'], " ");
        if name.is_empty()
            || name.eq_ignore_ascii_case("host")
            || name.eq_ignore_ascii_case("connection")
        {
            continue;
        }
        if name.eq_ignore_ascii_case("content-length") {
            has_length = true;
        } else if name.eq_ignore_ascii_case("user-agent") {
            has_ua = true;
        } else if name.eq_ignore_ascii_case("accept") {
            has_accept = true;
        } else if name.eq_ignore_ascii_case("accept-encoding") {
            has_encoding = true;
        }
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    if !has_ua {
        head.push_str(&format!("User-Agent: {DEFAULT_UA}\r\n"));
    }
    if !has_accept {
        head.push_str("Accept: */*\r\n");
    }
    if !has_encoding {
        head.push_str("Accept-Encoding: identity\r\n");
    }
    let sends_body = !body.is_empty() || matches!(method_up.as_str(), "POST" | "PUT" | "PATCH");
    if sends_body && !has_length {
        head.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    head.push_str("\r\n");

    map_io(stream.write_all(head.as_bytes()))?;
    if sends_body {
        map_io(stream.write_all(body))?;
    }
    map_io(stream.flush())?;

    let mut reader = BufReader::with_capacity(16 * 1024, stream);
    let (status, resp_headers) = read_head(&mut reader)?;
    Ok(ResponseReader {
        reader,
        status,
        headers: resp_headers,
    })
}

fn read_head<R: BufRead>(
    reader: &mut R,
) -> Result<(u16, Vec<(String, String)>), UpstreamError> {
    loop {
        let mut line = Vec::new();
        let n = map_io(reader.read_until(b'\n', &mut line))?;
        if n == 0 {
            return Err(UpstreamError::Protocol("пустой ответ сервера".into()));
        }
        let status_line = String::from_utf8_lossy(&line).trim().to_string();
        let mut parts = status_line.split_whitespace();
        let version = parts.next().unwrap_or("");
        let status: u16 = parts
            .next()
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| {
                UpstreamError::Protocol(format!("непонятная строка статуса: {status_line}"))
            })?;
        if !version.starts_with("HTTP/") {
            return Err(UpstreamError::Protocol(format!(
                "непонятная строка статуса: {status_line}"
            )));
        }

        let mut headers: Vec<(String, String)> = Vec::new();
        let mut header_bytes = 0usize;
        loop {
            line.clear();
            let n = map_io(reader.read_until(b'\n', &mut line))?;
            if n == 0 {
                break;
            }
            header_bytes += n;
            if header_bytes > MAX_HEADER_BYTES {
                return Err(UpstreamError::Protocol("слишком большие заголовки ответа".into()));
            }
            let text = String::from_utf8_lossy(&line);
            let text = text.trim_end_matches(['\r', '\n']);
            if text.is_empty() {
                break;
            }
            if let Some((name, value)) = text.split_once(':') {
                headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
            }
        }

        // 1xx (кроме 101) — промежуточный ответ, читаем следующий.
        if (100..200).contains(&status) && status != 101 {
            continue;
        }
        return Ok((status, headers));
    }
}

/// Потоковое чтение ответа: заголовки уже прочитаны, тело читается по мере
/// необходимости (в память или на диск).
pub struct ResponseReader {
    reader: BufReader<Box<dyn ReadWrite>>,
    pub status: u16,
    pub headers: Vec<(String, String)>,
}

impl ResponseReader {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn all_headers(&self, name: &str) -> Vec<String> {
        self.headers
            .iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
            .collect()
    }

    fn bodyless(&self, is_head: bool) -> bool {
        is_head || self.status == 204 || self.status == 304 || (100..200).contains(&self.status)
    }

    fn consume_body<F>(&mut self, is_head: bool, max: u64, mut sink: F) -> Result<u64, UpstreamError>
    where
        F: FnMut(&[u8]) -> Result<(), UpstreamError>,
    {
        if self.bodyless(is_head) {
            return Ok(0);
        }
        let chunked = self
            .header("transfer-encoding")
            .map(|v| v.to_ascii_lowercase().contains("chunked"))
            .unwrap_or(false);
        let content_length = self
            .header("content-length")
            .and_then(|v| v.trim().parse::<u64>().ok());

        if content_length.map(|len| len > max).unwrap_or(false) {
            return Err(UpstreamError::TooLarge);
        }
        let mut total: u64 = 0;
        let mut buf = [0u8; 16 * 1024];

        if chunked {
            loop {
                let mut line = Vec::new();
                let n = map_io(self.reader.read_until(b'\n', &mut line))?;
                if n == 0 {
                    return Err(UpstreamError::Protocol("обрыв соединения в chunked-ответе".into()));
                }
                let text = String::from_utf8_lossy(&line);
                let size_part = text.trim().split(';').next().unwrap_or("").trim();
                let size = u64::from_str_radix(size_part, 16).map_err(|_| {
                    UpstreamError::Protocol(format!("некорректный размер chunk: {size_part}"))
                })?;
                if size == 0 {
                    // Дочитываем возможные trailer-заголовки до пустой строки.
                    loop {
                        line.clear();
                        let n = map_io(self.reader.read_until(b'\n', &mut line))?;
                        if n == 0 || line == b"\r\n" || line == b"\n" {
                            break;
                        }
                    }
                    break;
                }
                if total.saturating_add(size) > max {
                    return Err(UpstreamError::TooLarge);
                }
                let mut remaining = size;
                while remaining > 0 {
                    let want = remaining.min(buf.len() as u64) as usize;
                    let got = map_io(self.reader.read_exact(&mut buf[..want]))?;
                    let _ = got;
                    sink(&buf[..want])?;
                    remaining -= want as u64;
                    total += want as u64;
                }
                let mut crlf = [0u8; 2];
                map_io(self.reader.read_exact(&mut crlf))?;
            }
        } else if let Some(len) = content_length {
            let mut remaining = len;
            while remaining > 0 {
                let want = remaining.min(buf.len() as u64) as usize;
                map_io(self.reader.read_exact(&mut buf[..want]))?;
                sink(&buf[..want])?;
                remaining -= want as u64;
                total += want as u64;
            }
        } else {
            loop {
                let n = map_io(self.reader.read(&mut buf))?;
                if n == 0 {
                    break;
                }
                total += n as u64;
                if total > max {
                    return Err(UpstreamError::TooLarge);
                }
                sink(&buf[..n])?;
            }
        }
        Ok(total)
    }

    /// Читает тело целиком в память (не больше `max` байт).
    pub fn read_body_to_vec(&mut self, is_head: bool, max: usize) -> Result<Vec<u8>, UpstreamError> {
        let mut out: Vec<u8> = Vec::new();
        let limit = (max as u64).min(u64::MAX);
        self.consume_body(is_head, limit, |chunk| {
            out.extend_from_slice(chunk);
            Ok(())
        })?;
        Ok(out)
    }

    /// Стримит тело в `writer`, вызывая `progress(получено, всего)` после
    /// каждого блока. Если `progress` вернул `false`, чтение прерывается с
    /// ошибкой `Protocol("cancelled")`. Ничего не буферизует в памяти.
    pub fn stream_body_to<W: Write + ?Sized>(
        &mut self,
        writer: &mut W,
        is_head: bool,
        progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
        max: u64,
    ) -> Result<u64, UpstreamError> {
        let total = self
            .header("content-length")
            .and_then(|v| v.trim().parse::<u64>().ok());
        let mut received: u64 = 0;
        self.consume_body(is_head, max, &mut |chunk: &[u8]| {
            map_io(writer.write_all(chunk))?;
            received += chunk.len() as u64;
            if !progress(received, total) {
                return Err(UpstreamError::Protocol("cancelled".into()));
            }
            Ok(())
        })?;
        map_io(writer.flush())?;
        Ok(received)
    }
}

/// Полный буферизуемый запрос (страницы сайта, JSON API, редиректы).
pub fn fetch(
    url: &ParsedUrl,
    method: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> Result<UpstreamResponse, UpstreamError> {
    let is_head = method.eq_ignore_ascii_case("HEAD");
    let mut reader = send(url, method, headers, body)?;
    let body = reader.read_body_to_vec(is_head, MAX_BODY_BYTES)?;
    Ok(UpstreamResponse {
        status: reader.status,
        headers: reader.headers,
        body,
    })
}

/// Описание запроса для [`fetch_request`].
pub struct UpstreamRequest<'a> {
    pub method: &'a str,
    pub url: &'a ParsedUrl,
    pub headers: &'a [(String, String)],
    pub body: &'a [u8],
}

/// Буферизуемый запрос по уже разобранному URL.
pub fn fetch_request(req: &UpstreamRequest<'_>) -> Result<UpstreamResponse, UpstreamError> {
    fetch(req.url, req.method, req.headers, req.body)
}

/// Быстрый GET с таймаутами для служебных запросов (погода, курсы, новости).
/// Возвращает тело ответа при статусе 200.
pub fn quick_get(
    url: &str,
    headers: &[(String, String)],
    connect: Duration,
    read: Duration,
) -> Result<Vec<u8>, UpstreamError> {
    let parsed = parse_url(url)?;
    let addrs = resolve_host(&parsed.host, parsed.port)?;
    let mut stream = connect_any(&addrs, connect)?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(read));
    let _ = stream.set_write_timeout(Some(connect));
    let mut boxed: Box<dyn ReadWrite> = if parsed.scheme == "https" {
        let server_host = parsed
            .host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .to_string();
        let server_name = ServerName::try_from(server_host)
            .map_err(|e| UpstreamError::Tls(format!("некорректное имя сервера: {e}")))?;
        let conn = ClientConnection::new(tls_config(), server_name)
            .map_err(|e| UpstreamError::Tls(e.to_string()))?;
        Box::new(StreamOwned::new(conn, stream))
    } else {
        Box::new(stream)
    };
    let mut head = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nUser-Agent: {DEFAULT_UA}\r\nAccept: */*\r\nAccept-Encoding: identity\r\n",
        parsed.path, parsed.host_header
    );
    for (name, value) in headers {
        let name = name.trim();
        if name.is_empty()
            || name.eq_ignore_ascii_case("host")
            || name.eq_ignore_ascii_case("user-agent")
            || name.eq_ignore_ascii_case("connection")
            || name.eq_ignore_ascii_case("accept")
            || name.eq_ignore_ascii_case("accept-encoding")
        {
            continue;
        }
        head.push_str(&format!("{name}: {}\r\n", value.replace(['\r', '\n'], " ")));
    }
    head.push_str("\r\n");
    map_io(boxed.write_all(head.as_bytes()))?;
    map_io(boxed.flush())?;
    let mut reader = BufReader::with_capacity(16 * 1024, boxed);
    let (status, _headers) = read_head(&mut reader)?;
    let mut limited = reader.take((MAX_BODY_BYTES + 1) as u64);
    let mut body = Vec::new();
    map_io(limited.read_to_end(&mut body))?;
    if body.len() > MAX_BODY_BYTES {
        return Err(UpstreamError::TooLarge);
    }
    if status != 200 {
        return Err(UpstreamError::Protocol(format!("HTTP {status}")));
    }
    Ok(body)
}

/// Ответ upstream-сервера, прочитанный в память.
pub struct UpstreamResponse {
    pub status: u16,
    /// Заголовки с именами в нижнем регистре; повторяющиеся сохранены.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl UpstreamResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn all_headers(&self, name: &str) -> Vec<String> {
        self.headers
            .iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn resp(raw: &[u8]) -> UpstreamResponse {
        let mut reader = BufReader::new(Cursor::new(raw.to_vec()));
        let (status, headers) = read_head(&mut reader).unwrap();
        // Для тестов тела используем тот же разбор через локальный ResponseReader
        // не получится (нужен Box<dyn ReadWrite>), поэтому проверяем тело вручную
        // через мини-функцию ниже.
        let _ = &mut reader;
        UpstreamResponse {
            status,
            headers,
            body: Vec::new(),
        }
    }

    struct CursorRw(Cursor<Vec<u8>>);
    impl Read for CursorRw {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.0.read(buf)
        }
    }
    impl Write for CursorRw {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.write(buf)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn make_reader(raw: &[u8]) -> ResponseReader {
        let rw = CursorRw(Cursor::new(raw.to_vec()));
        let mut reader: BufReader<Box<dyn ReadWrite>> = BufReader::new(Box::new(rw));
        let (status, headers) = read_head(&mut reader).unwrap();
        ResponseReader {
            reader,
            status,
            headers,
        }
    }

    #[test]
    fn parses_urls() {
        let u = parse_url("https://soap.ynd.su/m.html?x=1#frag").unwrap();
        assert_eq!(u.scheme, "https");
        assert_eq!(u.host, "soap.ynd.su");
        assert_eq!(u.port, 443);
        assert_eq!(u.host_header, "soap.ynd.su");
        assert_eq!(u.path, "/m.html?x=1");
        assert_eq!(u.full(), "https://soap.ynd.su/m.html?x=1");

        let u = parse_url("http://localhost:8080").unwrap();
        assert_eq!(u.port, 8080);
        assert_eq!(u.host_header, "localhost:8080");
        assert_eq!(u.path, "/");

        assert!(parse_url("ftp://host/file").is_err());
        assert!(parse_url("not a url").is_err());
        assert!(parse_url("https://host:abc/").is_err());

        let base = parse_url("https://host/dir/page.html").unwrap();
        assert_eq!(base.resolve("https://other/x").unwrap().full(), "https://other/x");
        assert_eq!(base.resolve("/abs?q=1").unwrap().full(), "https://host/abs?q=1");
        assert_eq!(base.resolve("next.html").unwrap().full(), "https://host/dir/next.html");
        assert_eq!(base.resolve("//cdn.example/a").unwrap().full(), "https://cdn.example/a");
        assert_eq!(base.resolve("?page=2").unwrap().full(), "https://host/dir/page.html?page=2");
    }

    #[test]
    fn parses_content_length_response() {
        let mut r = make_reader(b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 5\r\n\r\nhello");
        let body = r.read_body_to_vec(false, 1024).unwrap();
        assert_eq!(r.status, 200);
        assert_eq!(r.header("content-type"), Some("text/html"));
        assert_eq!(body, b"hello");
    }

    #[test]
    fn parses_chunked_response() {
        let mut r = make_reader(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6;ext=1\r\n world\r\n0\r\n\r\n",
        );
        assert_eq!(r.read_body_to_vec(false, 1024).unwrap(), b"hello world");
    }

    #[test]
    fn parses_close_delimited_response() {
        let mut r = make_reader(b"HTTP/1.0 200 OK\r\n\r\nbody until close");
        assert_eq!(r.read_body_to_vec(false, 1024).unwrap(), b"body until close");
    }

    #[test]
    fn handles_error_status_with_body() {
        let mut r = make_reader(b"HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\n\r\nnot found");
        assert_eq!(r.status, 404);
        assert_eq!(r.read_body_to_vec(false, 1024).unwrap(), b"not found");
    }

    #[test]
    fn skips_informational_response() {
        let raw = b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 201 Created\r\nContent-Length: 2\r\n\r\nok";
        let r = resp(raw);
        assert_eq!(r.status, 201);
        let mut r = make_reader(raw);
        assert_eq!(r.read_body_to_vec(false, 1024).unwrap(), b"ok");
    }

    #[test]
    fn head_response_has_no_body() {
        let mut r = make_reader(b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\n");
        assert_eq!(r.read_body_to_vec(true, 1024).unwrap(), b"");
    }

    #[test]
    fn duplicate_headers_are_kept() {
        let r = resp(b"HTTP/1.1 200 OK\r\nSet-Cookie: a=1\r\nSet-Cookie: b=2\r\nContent-Length: 0\r\n\r\n");
        assert_eq!(r.all_headers("set-cookie"), vec!["a=1", "b=2"]);
    }

    #[test]
    fn bad_status_line_is_protocol_error() {
        let mut cur = Cursor::new(b"<html>oops</html>".to_vec());
        assert!(matches!(read_head(&mut cur), Err(UpstreamError::Protocol(_))));
    }

    #[test]
    fn too_large_is_detected() {
        let mut r = make_reader(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n0123456789");
        assert!(matches!(r.read_body_to_vec(false, 10), Err(UpstreamError::TooLarge)));
    }

    #[test]
    fn streaming_reports_progress() {
        let raw = b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n0123456789";
        let mut r = make_reader(raw);
        let mut out: Vec<u8> = Vec::new();
        let mut calls = 0usize;
        let mut last = 0u64;
        let n = r
            .stream_body_to(&mut out, false, &mut |rec, total| {
                calls += 1;
                last = rec;
                assert_eq!(total, Some(10));
                true
            }, 1024)
            .unwrap();
        assert_eq!(n, 10);
        assert_eq!(out, b"0123456789");
        assert!(calls >= 1);
        assert_eq!(last, 10);
    }
}
