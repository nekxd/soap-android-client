//! Desktop-версия ядра Soap для разработки и отладки.
//!
//! Запускает тот же локальный прокси, что и Android-приложение, и печатает
//! адрес. Удобно открывать в браузере/Playwright, чтобы проверять Holo-тему
//! и патчи сайта, не собирая APK:
//!
//! ```text
//! cargo run --bin soap-server -- --port 8765 --data-dir .dev-data
//! ```
//!
//! Дополнительные команды:
//!   --instance URL     адрес инстанции (по умолчанию https://soap.ynd.su)
//!   --silent-install  включить тихую установку (для отладки настроек)
//!   --download URL     скачать файл через ядро и выйти (проверка загрузчика)

use soap::core::Core;
use soap::proxy::start_server;
use std::path::PathBuf;
use std::time::Duration;

fn main() {
    let mut port: u16 = 8765;
    let mut data_dir = std::env::temp_dir().join("soap-dev-data");
    let mut instance: Option<String> = None;
    let mut download: Option<String> = None;
    let mut dump: Option<String> = None;
    let args_vec: Vec<String> = std::env::args().skip(1).collect();
    if let Some(pos) = args_vec.iter().position(|a| a == "--dump") {
        let url = args_vec.get(pos + 1).cloned().unwrap_or_else(|| "/m.html".to_string());
        let inst = args_vec
            .iter()
            .position(|a| a == "--instance")
            .and_then(|p| args_vec.get(p + 1).cloned())
            .unwrap_or_else(|| "https://soap.ynd.su".to_string());
        let inst = soap::core::normalize_instance(&inst).unwrap_or_else(|_| "https://soap.ynd.su".to_string());
        let v = soap::jni_ui::load_page_for_desktop(&url, "http://127.0.0.1:1", &inst, env!("CARGO_PKG_VERSION"), "");
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_else(|_| v.to_string()));
        return;
    }
    let mut args = args_vec.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--port" | "-p" => {
                if let Some(value) = args.next() {
                    port = value.parse().unwrap_or(8765);
                }
            }
            "--data-dir" | "-d" => {
                if let Some(value) = args.next() {
                    data_dir = PathBuf::from(value);
                }
            }
            "--instance" => {
                if let Some(value) = args.next() {
                    instance = Some(value);
                }
            }
            "--download" => {
                if let Some(value) = args.next() {
                    download = Some(value);
                }
            }
            "--help" | "-h" => {
                println!("soap-server [--port 8765] [--data-dir PATH] [--instance URL] [--download URL]");
                return;
            }
            other => eprintln!("Неизвестный аргумент: {other}"),
        }
    }

    if let Some(url) = download {
        let dest = std::env::temp_dir().join("soap-desktop-download.bin");
        let dest_str = dest.to_string_lossy().to_string();
        match soap::download::start(&url, &dest_str, "download.bin", None) {
            Ok(id) => {
                println!("Загрузка запущена: id={id} -> {dest_str}");
                match soap::download::wait(id, Duration::from_secs(120)) {
                    Some(v) => println!("Результат: {v}"),
                    None => eprintln!("Статус загрузки недоступен"),
                }
                soap::download::release(id);
            }
            Err(err) => eprintln!("Не удалось начать загрузку: {err}"),
        }
        return;
    }

    match start_server(port, data_dir.clone(), env!("CARGO_PKG_VERSION")) {
        Ok(server) => {
            if let Some(value) = instance {
                let core = Core::new(server.origin.clone(), data_dir, env!("CARGO_PKG_VERSION"));
                let result = core.set_instance(&value);
                println!("Инстанция: {result}");
            }
            println!("SOAP_READY {}", server.origin);
            println!("Откройте {} в браузере или Playwright.", server.origin);
            // Сервер работает в фоновых потоках; главный поток просто ждёт
            // завершения процесса (Ctrl+C).
            loop {
                std::thread::sleep(Duration::from_secs(3600));
            }
        }
        Err(err) => {
            eprintln!("Не удалось запустить прокси на 127.0.0.1:{port}: {err}");
            std::process::exit(1);
        }
    }
}
