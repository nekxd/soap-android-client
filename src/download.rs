//! Фоновые загрузки APK из раздела «Софт» силами Rust-ядра.
//!
//! Зачем не стандартный DownloadManager/Java-загрузчик: на старых телефонах
//! (включая Android 2.3.3) системный стек TLS не умеет современные шифры и
//! сертификаты. Поэтому скачивание идёт через наш TLS-клиент ([`crate::tls`]):
//! поддержка http/https, редиректы, стриминг на диск без буферизации в памяти,
//! прогресс и отмена.
//!
//! Java-хост запускает загрузку ([`start`]), периодически опрашивает
//! [`status_json`] и может отменить её ([`cancel`]). Desktop-версия использует
//! те же функции, только без JNI.

use crate::tls;
use serde_json::json;
use std::collections::HashMap;
use std::fs::{self, File};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;

/// Максимальный размер скачиваемого файла.
pub const MAX_DOWNLOAD_BYTES: u64 = 400 * 1024 * 1024;
const MAX_REDIRECTS: usize = 6;

struct DownloadState {
    url: String,
    referer: Option<String>,
    dest: PathBuf,
    name: String,
    // AtomicU64 отсутствует на ARMv5TE (armeabi), поэтому счётчики 32-битные:
    // максимальный размер загрузки 400 МБ всё равно помещается в u32.
    received: AtomicU32,
    /// 0 — размер неизвестен.
    total: AtomicU32,
    done: AtomicBool,
    success: AtomicBool,
    cancelled: AtomicBool,
    error: Mutex<String>,
}

fn registry() -> &'static Mutex<HashMap<u64, Arc<DownloadState>>> {
    static REG: OnceLock<Mutex<HashMap<u64, Arc<DownloadState>>>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(HashMap::new()))
}

fn next_id() -> u64 {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    NEXT.fetch_add(1, Ordering::SeqCst) as u64
}

fn friendly(err: &tls::UpstreamError) -> String {
    if err.detail() == "cancelled" {
        return "Загрузка отменена".to_string();
    }
    match err.kind() {
        "dns" => "Не удалось найти сервер загрузки. Проверьте подключение к интернету.".to_string(),
        "timeout" => "Сервер загрузки не ответил вовремя.".to_string(),
        "tls" => "Не удалось установить защищённое соединение с сервером загрузки.".to_string(),
        "too_large" => "Файл слишком большой для загрузки.".to_string(),
        _ => format!("Ошибка загрузки: {}", err.detail()),
    }
}

/// Запускает фоновую загрузку. Возвращает id для опроса статуса.
pub fn start(url: &str, dest_path: &str, name: &str, referer: Option<&str>) -> Result<u64, String> {
    let url = url.trim();
    if url.is_empty() {
        return Err("Пустая ссылка на скачивание".to_string());
    }
    if dest_path.trim().is_empty() {
        return Err("Не указан путь для сохранения".to_string());
    }
    tls::parse_url(url).map_err(|e| format!("Некорректная ссылка: {}", e.detail()))?;

    let id = next_id();
    let display_name = {
        let n = name.trim();
        if n.is_empty() {
            url.split('?')
                .next()
                .unwrap_or(url)
                .rsplit('/')
                .next()
                .unwrap_or("file.apk")
                .to_string()
        } else {
            n.to_string()
        }
    };
    let state = Arc::new(DownloadState {
        url: url.to_string(),
        referer: referer.map(|s| s.to_string()),
        dest: PathBuf::from(dest_path),
        name: display_name,
        received: AtomicU32::new(0),
        total: AtomicU32::new(0),
        done: AtomicBool::new(false),
        success: AtomicBool::new(false),
        cancelled: AtomicBool::new(false),
        error: Mutex::new(String::new()),
    });
    if let Ok(mut reg) = registry().lock() {
        reg.insert(id, state.clone());
    }
    let worker = state.clone();
    thread::Builder::new()
        .name("soap-download".to_string())
        .spawn(move || {
            let result = run(&worker);
            if let Err(message) = result {
                if let Ok(mut err) = worker.error.lock() {
                    *err = message;
                }
            }
            worker.done.store(true, Ordering::SeqCst);
        })
        .map_err(|e| format!("Не удалось запустить поток загрузки: {e}"))?;
    Ok(id)
}

fn run(state: &Arc<DownloadState>) -> Result<(), String> {
    if state.cancelled.load(Ordering::SeqCst) {
        return Err("Загрузка отменена".to_string());
    }
    let mut url = tls::parse_url(&state.url).map_err(|e| friendly(&e))?;
    let mut headers: Vec<(String, String)> = Vec::new();
    if let Some(referer) = &state.referer {
        headers.push(("Referer".to_string(), referer.clone()));
    }
    let accept = "application/vnd.android.package-archive, application/octet-stream, */*";
    headers.push(("Accept".to_string(), accept.to_string()));

    // Редиректы (в т.ч. на зеркала/другой хост) обрабатываем вручную.
    let mut reader = {
        let mut attempt = 0usize;
        loop {
            let resp = tls::send(&url, "GET", &headers, &[]).map_err(|e| friendly(&e))?;
            if matches!(resp.status, 301 | 302 | 303 | 307 | 308) {
                let Some(location) = resp.header("location") else {
                    return Err(format!("Сервер вернул HTTP {} без адреса перенаправления", resp.status));
                };
                attempt += 1;
                if attempt > MAX_REDIRECTS {
                    return Err("Слишком много перенаправлений при загрузке".to_string());
                }
                url = url
                    .resolve(location)
                    .map_err(|e| format!("Некорректное перенаправление: {}", e.detail()))?;
                continue;
            }
            break resp;
        }
    };

    if reader.status != 200 && reader.status != 206 {
        return Err(format!("Сервер загрузки ответил HTTP {}", reader.status));
    }
    if let Some(total) = reader
        .header("content-length")
        .and_then(|v| v.trim().parse::<u64>().ok())
    {
        if total > MAX_DOWNLOAD_BYTES {
            return Err("Файл слишком большой для загрузки.".to_string());
        }
        state.total.store(total.min(u32::MAX as u64) as u32, Ordering::SeqCst);
    }

    if let Some(parent) = state.dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Не удалось создать папку загрузок: {e}"))?;
    }
    let mut part_os = state.dest.clone().into_os_string();
    part_os.push(".part");
    let part = PathBuf::from(part_os);
    let mut file = File::create(&part).map_err(|e| format!("Не удалось создать файл: {e}"))?;

    let mut on_progress = |received: u64, total: Option<u64>| -> bool {
        state.received.store(received.min(u32::MAX as u64) as u32, Ordering::SeqCst);
        if let Some(t) = total {
            state.total.store(t.min(u32::MAX as u64) as u32, Ordering::SeqCst);
        }
        !state.cancelled.load(Ordering::SeqCst)
    };
    let streamed = reader.stream_body_to(&mut file, false, &mut on_progress, MAX_DOWNLOAD_BYTES);
    drop(file);
    match streamed {
        Ok(n) => {
            state.received.store(n.min(u32::MAX as u64) as u32, Ordering::SeqCst);
        }
        Err(e) => {
            let _ = fs::remove_file(&part);
            return Err(friendly(&e));
        }
    }
    if state.cancelled.load(Ordering::SeqCst) {
        let _ = fs::remove_file(&part);
        return Err("Загрузка отменена".to_string());
    }
    if state.received.load(Ordering::SeqCst) == 0 {
        let _ = fs::remove_file(&part);
        return Err("Сервер вернул пустой файл".to_string());
    }
    fs::rename(&part, &state.dest).map_err(|e| {
        let _ = fs::remove_file(&part);
        format!("Не удалось сохранить файл: {e}")
    })?;
    state.success.store(true, Ordering::SeqCst);
    Ok(())
}

/// JSON-статус загрузки для Java-хоста / desktop-клиента.
pub fn status_json(id: u64) -> String {
    let state = registry().lock().ok().and_then(|r| r.get(&id).cloned());
    let Some(state) = state else {
        return json!({ "ok": false, "error": "Загрузка не найдена" }).to_string();
    };
    let received = state.received.load(Ordering::SeqCst) as u64;
    let total = state.total.load(Ordering::SeqCst) as u64;
    let done = state.done.load(Ordering::SeqCst);
    let success = state.success.load(Ordering::SeqCst);
    let error = state.error.lock().map(|s| s.clone()).unwrap_or_default();
    let percent: u64 = if total > 0 {
        (received.min(total).saturating_mul(100)) / total
    } else if done && success {
        100
    } else {
        0
    };
    json!({
        "ok": true,
        "id": id,
        "name": state.name,
        "done": done,
        "success": success,
        "received": received,
        "total": total,
        "percent": percent,
        "error": error,
        "path": state.dest.to_string_lossy(),
    })
    .to_string()
}

/// Просит поток загрузки остановиться (файл .part будет удалён).
pub fn cancel(id: u64) {
    if let Some(state) = registry().lock().ok().and_then(|r| r.get(&id).cloned()) {
        state.cancelled.store(true, Ordering::SeqCst);
    }
}

/// Удаляет запись о загрузке из реестра (файл на диске не трогает).
pub fn release(id: u64) {
    if let Ok(mut reg) = registry().lock() {
        reg.remove(&id);
    }
}

/// Удобный helper для ожидания завершения (используется в тестах и desktop).
pub fn wait(id: u64, timeout: std::time::Duration) -> Option<serde_json::Value> {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        let text = status_json(id);
        let v: serde_json::Value = serde_json::from_str(&text).ok()?;
        if v["done"].as_bool().unwrap_or(true) {
            return Some(v);
        }
        if std::time::Instant::now() >= deadline {
            return Some(v);
        }
        thread::sleep(std::time::Duration::from_millis(150));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn serve_once(body: &'static [u8], content_type: &'static str, redirect_to: Option<&'static str>) -> String {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            for incoming in listener.incoming().take(4) {
                let Ok(mut stream) = incoming else { break };
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf);
                let request = String::from_utf8_lossy(&buf);
                let response: Vec<u8> = if request.contains("GET /redir ") {
                    format!(
                        "HTTP/1.1 302 Found\r\nLocation: {}\r\nContent-Length: 0\r\n\r\n",
                        redirect_to.unwrap_or("/file.apk")
                    )
                    .into_bytes()
                } else {
                    let mut head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\n\r\n",
                        content_type,
                        body.len()
                    )
                    .into_bytes();
                    head.extend_from_slice(body);
                    head
                };
                let _ = stream.write_all(&response);
                let _ = stream.flush();
            }
        });
        format!("http://127.0.0.1:{port}")
    }

    #[test]
    fn downloads_http_file_with_progress() {
        let base = serve_once(b"PK\x03\x04fakeapkpayload", "application/vnd.android.package-archive", None);
        let dir = std::env::temp_dir().join(format!("soap-dl-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let dest = dir.join("Test.apk");
        let id = start(&format!("{base}/file.apk"), dest.to_str().unwrap(), "Test.apk", Some("http://127.0.0.1/")).unwrap();
        let status = wait(id, std::time::Duration::from_secs(10)).unwrap();
        assert_eq!(status["done"], true, "status: {status}");
        assert_eq!(status["success"], true, "status: {status}");
        assert_eq!(status["percent"], 100);
        assert_eq!(status["received"], 18);
        assert_eq!(fs::read(&dest).unwrap(), b"PK\x03\x04fakeapkpayload");
        assert!(!dir.join("Test.apk.part").exists());
        release(id);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn follows_redirect() {
        let base = serve_once(b"APKDATA", "application/octet-stream", Some("/file.apk"));
        let dir = std::env::temp_dir().join(format!("soap-dl-redir-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let dest = dir.join("Redir.apk");
        let id = start(&format!("{base}/redir"), dest.to_str().unwrap(), "Redir.apk", None).unwrap();
        let status = wait(id, std::time::Duration::from_secs(10)).unwrap();
        assert_eq!(status["success"], true, "status: {status}");
        assert_eq!(fs::read(&dest).unwrap(), b"APKDATA");
        release(id);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn bad_url_is_rejected() {
        assert!(start("", "x", "x", None).is_err());
        assert!(start("ftp://host/file", "x", "x", None).is_err());
        assert!(start("http://127.0.0.1:1/x", "", "x", None).is_err());
    }

    #[test]
    fn server_error_is_reported() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 1024];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
            }
        });
        let dir = std::env::temp_dir().join(format!("soap-dl-404-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let id = start(&format!("http://127.0.0.1:{port}/missing.apk"), dir.join("m.apk").to_str().unwrap(), "m.apk", None).unwrap();
        let status = wait(id, std::time::Duration::from_secs(10)).unwrap();
        assert_eq!(status["done"], true);
        assert_eq!(status["success"], false);
        assert!(status["error"].as_str().unwrap().contains("404"), "status: {status}");
        assert!(!dir.join("m.apk").exists());
        release(id);
        let _ = fs::remove_dir_all(&dir);
    }
}
