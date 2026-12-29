//! Soap — ядро приложения для Android (и desktop-отладки).
//!
//! `cdylib` (`libsoap.so`) экспортирует JNI-функции для тонкого Java-хоста
//! `su.ynd.soap.MainActivity`: запуск/остановка локального прокси, вкладки,
//! меню, настройки (инстанция, аккаунт, тихая установка), загрузки APK.
//! Вся логика находится в [`core::Core`], [`proxy`], [`theme`], [`account`]
//! и [`download`] и не зависит от Android.
//!
//! Дополнительно библиотека собрана как `rlib`, чтобы desktop-сервер
//! (`src/bin/soap-server.rs`) и тесты могли использовать тот же код.

#[cfg(all(target_os = "android", target_pointer_width = "32"))]
mod android_compat;

pub mod account;
pub mod core;
pub mod download;
pub mod feeds;
pub mod proxy;
pub mod settings;
pub mod theme;
pub mod tls;
pub mod ui;
pub mod jni_ui;

use core::Core;
use jni::objects::{JClass, JString};
use jni::sys::{jboolean, jbyteArray, jint, jlong, jstring, JNI_FALSE, JNI_TRUE};
use jni::JNIEnv;
use proxy::RunningServer;
use serde_json::json;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

static SERVER: OnceLock<Mutex<Option<RunningServer>>> = OnceLock::new();

pub(crate) fn server_slot() -> &'static Mutex<Option<RunningServer>> {
    SERVER.get_or_init(|| Mutex::new(None))
}

pub(crate) fn jstring_to_rust(env: &mut JNIEnv, value: &JString) -> String {
    if value.is_null() {
        return String::new();
    }
    env.get_string(value)
        .map(|s| s.into())
        .unwrap_or_default()
}

pub(crate) fn rust_to_jstring(env: &mut JNIEnv, value: &str) -> jstring {
    env.new_string(value)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

/// Выполняет `f` с доступом к ядру, пока сервер запущен.
pub(crate) fn with_core<T>(default: T, f: impl FnOnce(&Core) -> T) -> T {
    let Ok(slot) = server_slot().lock() else {
        return default;
    };
    match slot.as_ref() {
        Some(server) => f(&server.state.core),
        None => default,
    }
}

// ---------------------------------------------------------------------------
// Жизненный цикл и навигация
// ---------------------------------------------------------------------------

/// Запускает локальный прокси и возвращает его порт (0 — ошибка).
#[no_mangle]
pub extern "system" fn Java_su_ynd_soap_MainActivity_nativeStart(
    mut env: JNIEnv,
    _class: JClass,
    files_dir: JString,
) -> jint {
    let dir = jstring_to_rust(&mut env, &files_dir);
    if dir.is_empty() {
        return 0;
    }
    let data_dir = PathBuf::from(dir);

    let Ok(mut slot) = server_slot().lock() else {
        return 0;
    };
    // Если активность пересоздалась — корректно останавливаем прошлый сервер.
    if let Some(mut old) = slot.take() {
        old.shutdown();
    }
    match proxy::start_server(0, data_dir, env!("CARGO_PKG_VERSION")) {
        Ok(server) => {
            let port = server.port;
            *slot = Some(server);
            port as jint
        }
        Err(_) => 0,
    }
}

/// Останавливает локальный прокси.
#[no_mangle]
pub extern "system" fn Java_su_ynd_soap_MainActivity_nativeStop(_env: JNIEnv, _class: JClass) {
    if let Ok(mut slot) = server_slot().lock() {
        if let Some(mut server) = slot.take() {
            server.shutdown();
        }
    }
}

/// WebView начал загрузку страницы.
#[no_mangle]
pub extern "system" fn Java_su_ynd_soap_MainActivity_nativeOnPageStarted(
    mut env: JNIEnv,
    _class: JClass,
    url: JString,
) {
    let url = jstring_to_rust(&mut env, &url);
    with_core((), |core| {
        let _ = core;
    });
    if let Ok(slot) = server_slot().lock() {
        if let Some(server) = slot.as_ref() {
            if let Ok(mut current) = server.state.current_url.lock() {
                *current = url;
            }
        }
    }
}

/// WebView закончил загрузку страницы.
#[no_mangle]
pub extern "system" fn Java_su_ynd_soap_MainActivity_nativeOnPageFinished(
    mut env: JNIEnv,
    _class: JClass,
    url: JString,
) {
    let url = jstring_to_rust(&mut env, &url);
    if let Ok(slot) = server_slot().lock() {
        if let Some(server) = slot.as_ref() {
            if let Ok(mut current) = server.state.current_url.lock() {
                *current = url;
            }
        }
    }
}

/// Возвращает индекс вкладки для URL или -1 для внешнего сайта.
#[no_mangle]
pub extern "system" fn Java_su_ynd_soap_MainActivity_nativeSyncTab(
    mut env: JNIEnv,
    _class: JClass,
    url: JString,
) -> jint {
    let url = jstring_to_rust(&mut env, &url);
    with_core(-1, |core| core.tab_for_url(&url) as jint)
}

/// Пользователь выбрал вкладку. Возвращает URL, `__focus_search__`, пустую
/// строку («уже здесь») или null.
#[no_mangle]
pub extern "system" fn Java_su_ynd_soap_MainActivity_nativeOnTabSelected(
    mut env: JNIEnv,
    _class: JClass,
    index: jint,
    current_url: JString,
) -> jstring {
    let current = jstring_to_rust(&mut env, &current_url);
    let result = with_core(None, |core| Some(core.on_tab_selected(index, &current)));
    match result {
        Some(text) => rust_to_jstring(&mut env, &text),
        None => std::ptr::null_mut(),
    }
}

/// Пункт меню. Возвращает JSON-команду для Java-хоста.
#[no_mangle]
pub extern "system" fn Java_su_ynd_soap_MainActivity_nativeOnMenuAction(
    mut env: JNIEnv,
    _class: JClass,
    action: jint,
    current_url: JString,
    page_title: JString,
) -> jstring {
    let current = jstring_to_rust(&mut env, &current_url);
    let title = jstring_to_rust(&mut env, &page_title);
    let value = with_core(json!({ "toast": "Ядро приложения не запущено" }), |core| {
        core.on_menu_action(action, &current, &title)
    });
    let text = value.to_string();
    rust_to_jstring(&mut env, &text)
}

/// Включена ли Holo-тема (для галочки в меню).
#[no_mangle]
pub extern "system" fn Java_su_ynd_soap_MainActivity_nativeIsHoloTheme(
    _env: JNIEnv,
    _class: JClass,
) -> jboolean {
    let enabled = with_core(true, |core| core.holo_theme_enabled());
    if enabled {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

// ---------------------------------------------------------------------------
// Настройки: инстанция, аккаунт, тихая установка
// ---------------------------------------------------------------------------

/// JSON со всеми настройками и состоянием аккаунта.
#[no_mangle]
pub extern "system" fn Java_su_ynd_soap_MainActivity_nativeGetSettings(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let value = with_core(
        json!({ "ok": false, "error": "Ядро приложения не запущено" }),
        |core| core.settings_json(),
    );
    let text = value.to_string();
    rust_to_jstring(&mut env, &text)
}

/// Сохраняет адрес инстанции. При смене хоста сессия аккаунта сбрасывается.
#[no_mangle]
pub extern "system" fn Java_su_ynd_soap_MainActivity_nativeSetInstance(
    mut env: JNIEnv,
    _class: JClass,
    url: JString,
) -> jstring {
    let url = jstring_to_rust(&mut env, &url);
    let value = with_core(
        json!({ "ok": false, "error": "Ядро приложения не запущено" }),
        |core| core.set_instance(&url),
    );
    if value["ok"].as_bool() == Some(true) {
        if let Ok(slot) = server_slot().lock() {
            if let Some(server) = slot.as_ref() {
                server.state.set_instance(&server.state.core.instance_origin());
            }
        }
    }
    let text = value.to_string();
    rust_to_jstring(&mut env, &text)
}

/// Включает/выключает тихую установку APK через root.
#[no_mangle]
pub extern "system" fn Java_su_ynd_soap_MainActivity_nativeSetSilentInstall(
    mut env: JNIEnv,
    _class: JClass,
    enabled: jboolean,
) -> jstring {
    let value = with_core(
        json!({ "ok": false, "error": "Ядро приложения не запущено" }),
        |core| core.set_silent_install(enabled != JNI_FALSE),
    );
    let text = value.to_string();
    rust_to_jstring(&mut env, &text)
}

/// Вход в аккаунт soap (блокирующий сетевой вызов — Java зовёт из потока).
#[no_mangle]
pub extern "system" fn Java_su_ynd_soap_MainActivity_nativeLogin(
    mut env: JNIEnv,
    _class: JClass,
    login: JString,
    password: JString,
) -> jstring {
    let login = jstring_to_rust(&mut env, &login);
    let password = jstring_to_rust(&mut env, &password);
    let instance = with_core(String::new(), |core| core.instance_origin());
    let value = if instance.is_empty() {
        json!({ "ok": false, "error": "Ядро приложения не запущено" })
    } else {
        match account::login(&instance, &login, &password) {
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

/// Выход из аккаунта soap.
#[no_mangle]
pub extern "system" fn Java_su_ynd_soap_MainActivity_nativeLogout(
    mut env: JNIEnv,
    _class: JClass,
) -> jstring {
    let instance = with_core(String::new(), |core| core.instance_origin());
    let cookie = with_core(String::new(), |core| core.account_cookie());
    if !instance.is_empty() && !cookie.is_empty() {
        let _ = account::logout(&instance, &cookie);
    }
    let value = with_core(
        json!({ "ok": false, "error": "Ядро приложения не запущено" }),
        |core| core.clear_account_session(),
    );
    let text = value.to_string();
    rust_to_jstring(&mut env, &text)
}

// ---------------------------------------------------------------------------
// Загрузки APK из «Софта»
// ---------------------------------------------------------------------------

/// Стартует фоновую загрузку, возвращает id (0 — ошибка).
#[no_mangle]
pub extern "system" fn Java_su_ynd_soap_MainActivity_nativeStartDownload(
    mut env: JNIEnv,
    _class: JClass,
    url: JString,
    dest_path: JString,
    name: JString,
    referer: JString,
) -> jlong {
    let url = jstring_to_rust(&mut env, &url);
    let dest = jstring_to_rust(&mut env, &dest_path);
    let name = jstring_to_rust(&mut env, &name);
    let referer = jstring_to_rust(&mut env, &referer);
    let referer_opt = if referer.trim().is_empty() { None } else { Some(referer.as_str()) };
    match download::start(&url, &dest, &name, referer_opt) {
        Ok(id) => id as jlong,
        Err(_) => 0,
    }
}

/// JSON-статус загрузки по id.
#[no_mangle]
pub extern "system" fn Java_su_ynd_soap_MainActivity_nativeDownloadStatus(
    mut env: JNIEnv,
    _class: JClass,
    id: jlong,
) -> jstring {
    let text = if id <= 0 {
        json!({ "ok": false, "error": "Некорректный id загрузки" }).to_string()
    } else {
        download::status_json(id as u64)
    };
    rust_to_jstring(&mut env, &text)
}

/// Отменяет загрузку.
#[no_mangle]
pub extern "system" fn Java_su_ynd_soap_MainActivity_nativeCancelDownload(
    _env: JNIEnv,
    _class: JClass,
    id: jlong,
) {
    if id > 0 {
        download::cancel(id as u64);
    }
}

/// Удаляет запись о загрузке из реестра ядра.
#[no_mangle]
pub extern "system" fn Java_su_ynd_soap_MainActivity_nativeReleaseDownload(
    _env: JNIEnv,
    _class: JClass,
    id: jlong,
) {
    if id > 0 {
        download::release(id as u64);
    }
}

/// Байты встроенного шрифта Roboto для нативного интерфейса Android 2.3–3.x:
/// 0 — Regular, 1 — Medium, 2 — Bold. На Android 4.0+ Java берёт системный.
#[no_mangle]
pub extern "system" fn Java_su_ynd_soap_MainActivity_nativeFont(
    env: JNIEnv,
    _class: JClass,
    which: jint,
) -> jbyteArray {
    let bytes: &[u8] = match which {
        0 => theme::ROBOTO_REGULAR,
        1 => theme::ROBOTO_MEDIUM,
        _ => theme::ROBOTO_BOLD,
    };
    match env.byte_array_from_slice(bytes) {
        Ok(array) => array.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}
