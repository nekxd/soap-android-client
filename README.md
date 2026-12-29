# Soap

Нативный Android-клиент для **soap.ynd.su** с дизайном **Android Holo Dark** и ядром на **Rust**.

- **Готовый APK:** [`dist/Soap-2.5.apk`](dist/Soap-2.5.apk) (~9,5 МБ, подписан отладочным ключом)
- **Пакет:** `su.ynd.soap`, версия **2.5** (`versionCode 25`)
- **Минимальная ОС:** Android **2.3.3** (API 10, Gingerbread)
- **Целевая ОС:** Android **7.0** (API 24, Nougat) — `targetSdkVersion 24`
- **ABI в одном APK:** `armeabi`, `armeabi-v7a`, `arm64-v8a`, `x86`, `x86_64`
- **Подписи:** v1 (JAR — обязательна для Android 2.3) + v2 + v3
- **Для старых телефонов:** WebView общается с ядром по **HTTP** на `127.0.0.1`,
  современный TLS (и HTTPS, и HTTP-инстанции) делает Rust-ядро — Android 2.3.3
  не спотыкается о новые шифры и сертификаты.

> В окружении сборки не было Android-устройства/эмулятора: APK проверен статически
> (`scripts/verify_apk.py`), а ядро и Holo-тема — на desktop-сборке того же Rust-кода
> (живой soap.ynd.su, загрузка APK по https и http, Playwright). Перед публикацией
> стоит установить APK на реальные устройства (особенно Android 2.3.3).

---

## Что нового в 2.5

- Название приложения — **Soap** (пакет `su.ynd.soap`, `versionCode 25`).
- **Иконка приложения** — зелёная «soap for Android» (от пользователя).
- **Логотип в приложении** — оранжевый `@` в стиле сайта (в шапке, на странице ошибки,
  в акцентах интерфейса); название рядом — Roboto.
- **Шрифт Roboto** в нативном интерфейсе (на Android 2.3–3.x берётся из ядра, на 4.0+ —
  системный) и на веб-страницах (`@font-face`, файлы отдаёт локальный прокси).
- **Скачивание программ из «Софта» прямо в приложении**: клик по «Скачать» перехватывается,
  Rust-ядро качает APK (TLS, редиректы, прогресс, отмена), файл сохраняется в
  `filesDir/downloads`, доступен в меню «Загрузки».
- **Тихая установка через root** — переключатель в «Настройках»: после загрузки
  выполняется `su -c pm install -r -d <apk>`. Если root/установка не сработали —
  предлагается обычный установщик (на Android 7+ через собственный `ContentProvider`,
  без `FileUriExposedException`).
- **Настройки**: своя **инстанция soap** (например `https://soap.example.org` или
  `http://...` для старого телефона/локальной инстанции) и **вход в аккаунт soap**
  (логин/пароль → `POST account.php`, cookie сессии хранится в ядре и подставляется во
  все запросы к инстанции, поэтому чат и сайт «узнают» аккаунт; выход — `action=logout`).
- **LunaStore убран**, вместо плитки **LegacyVK** на главной — **LarpKate Mobile (nekxd.fun)**.
- Улучшения: `pauseTimers/resumeTimers` WebView в фоне, кэш статики, оптимизированный
  рендер, прокручиваемое меню на маленьких экранах, установка APK на API 24+,
  поддержка пользовательских инстанций по http и https.
- **Windows XP-клиент не делался** (по уточнению).

---

## Возможности

- Сайт открывается через **локальный HTTP-прокси на Rust** (`127.0.0.1:<случайный порт>`):
  HTTPS/HTTP-запросы к инстанции, переписывание ссылок/`Set-Cookie`/`Location`,
  вставка Holo-темы, понятная страница ошибки связи.
- **Классический Holo Dark интерфейс**: шапка с логотипом `@` и названием Soap, вкладки
  **Главная / Поиск / Чат / Софт** с оранжевым индикатором, Holo-прогресс, overflow-меню (⋮).
- **Встроенная Holo-тема сайта** (тёмная палитра Holo, синие акценты, карточки, чат,
  поиск, софт, «О компании»/«Помощь», Roboto). Сгенерирована под старый WebKit 533:
  без CSS-переменных/flex/grid, с `-webkit-gradient` и префиксами.
- **Меню (⋮):** Обновить, Настройки, Добавить в закладки, Закладки, тема Holo, Поделиться,
  Открыть в браузере, Загрузки, Аккаунт/Войти, О приложении, Очистить закладки,
  zapret2 (для РФ), Выход.
- **Закладки и настройки** — `filesDir/settings.json` (ядро на Rust).
- **JS-мост `SoapHolo`**: `openExternal(url)`, `toast(text)`, `getVersion()`,
  `download(url, title, referer)`.
- Внешние ссылки открываются в браузере устройства; кнопка «Назад» — история WebView.

### Адаптации под сайт и старые телефоны

- `User-Agent` старого WebView **не пробрасывается**: прокси всегда отправляет современный
  мобильный Chrome-UA с меткой `Soap/2.5`, иначе Cloudflare может ответить 403.
- `/` и `/index.html` → `/m.html`; `/soft.html` без `store` → `?store=oddmarket`;
  `?store=luna` → `oddmarket` (LunaStore отдаёт таймаут на апстриме и убран из приложения).
- Плитка «Все проекты» на главной: `LegacyVK` → **LarpKate Mobile** (`https://nekxd.fun/`),
  иконка отдаётся локальным прокси `/__holo/asset/larpkate.png`.
- `classList` в теме и boot-скрипте не используется (его нет в WebKit Android 2.3).
- Своя инстанция может быть `http://host[:port]` (без пути) — например, для локального
  зеркала или устройства без современного TLS. Схема запросов: WebView → `http://127.0.0.1`
  → Rust → `http(s)://инстанция`.

---

## Архитектура

```
WebView (Java)  ──HTTP──▶  127.0.0.1:<port>  (Rust: src/proxy.rs)
                                  │
                                  ├─ src/tls.rs       HTTP/1.1 + TLS (rustls), стриминг
                                  ├─ src/theme.rs     Holo-CSS/JS, шрифты, патчи сайта, ошибки
                                  ├─ src/core.rs      вкладки, меню, закладки, инстанция, аккаунт
                                  ├─ src/account.rs   вход/выход (account.php, cookie сессии)
                                  ├─ src/download.rs  фоновые загрузки APK (стриминг на диск)
                                  ├─ src/settings.rs  settings.json
                                  └─ src/android_compat.rs  API 9 shim для ARMv5/x86
                                  │
                                  ▼ http(s)
                            <инстанция> (по умолчанию https://soap.ynd.su)
```

- **`src/lib.rs`** — JNI для `su.ynd.soap.MainActivity` (`libsoap.so`): запуск/остановка,
  вкладки, меню, настройки (`nativeGetSettings`, `nativeSetInstance`, `nativeSetSilentInstall`,
  `nativeLogin`, `nativeLogout`), загрузки (`nativeStartDownload`, `nativeDownloadStatus`,
  `nativeCancelDownload`, `nativeReleaseDownload`), шрифт (`nativeFont`).
- **`src/tls.rs`** — собственный HTTP/1.1-клиент: `send()` читает только заголовки,
  тело — в память (`read_body_to_vec`) или потоково на диск (`stream_body_to`, с прогрессом
  и отменой); поддержка http/https, IPv4/IPv6, chunked, `Content-Length`, закрытия соединения.
- **`src/download.rs`** — реестр загрузок `id → состояние` (получено/всего/ошибка/путь),
  поток на загрузку, ручные редиректы (до 6), запись в `.part` и атомарное переименование,
  лимит 400 МБ, отмена.
- **`src/account.rs`** — `login()`: `POST {instance}/account.php` (`action=login&login&password`),
  сбор `Set-Cookie`, проверка `account.php?action=me`, возврат логина/ника/cookie;
  `logout()`: `action=logout` с cookie. Cookie затем добавляется к запросам прокси.
- **`src/theme.rs`** — `rewrite_html` (переписывание ссылок на инстанцию, патчи сайта,
  внедрение темы), `patch_site_html` (LarpKate вместо LegacyVK; удаление LunaStore из
  `soft.html` и его JS), встроенные ассеты (`/__holo/asset/...`: Roboto TTF, `logo.png`,
  `larpkate.png`), Holo-страница ошибки.
- **`android/`** — тонкий Java-хост (API 10+): `MainActivity`, `HoloBridge`/`HoloBridge17`,
  `SoapSettings`, `SoapDownloads`, `SoapFileProvider`, `SoapTypefaces`, `ZapretManager`.
- **`scripts/`** — генерация темы/брендинга/иконок, сборка APK, проверка APK.

### Почему две реализации TLS-провайдера

| ABI | Rust-цель | TLS-провайдер | Особенности |
|-----|-----------|---------------|-------------|
| `armeabi` | `arm-linux-androideabi` (ARMv5TE, soft-float) | `rustls-rustcrypto` (чистый Rust) | `ring` не собирается под ARMv5; фича `tls-rustcrypto`; счётчики загрузок 32-битные (нет `AtomicU64`) |
| `armeabi-v7a` | `armv7-linux-androideabi` | `ring` | `-march=armv7-a -mthumb -mfpu=vfpv3-d16 -mfloat-abi=softfp` для C/asm `ring` |
| `arm64-v8a` | `aarch64-linux-android` | `ring` | API 21+ |
| `x86` | `i686-linux-android` | `ring` | API 9 stubs |
| `x86_64` | `x86_64-linux-android` | `ring` | API 21+ |

Чистый Rust-провайдер `rustls-rustcrypto` проверен на живом `soap.ynd.su` (загрузка страниц
и APK). Rust-ядро собирается с фичей `tls-rustcrypto` для `armeabi` и с `ring` для остальных.

### Совместимость с Android 2.3.3 (API 10)

- Prebuilt `std` для 32-битных Android ссылается на отсутствующие в bionic API 9 функции
  `posix_memalign`, `getauxval` (ARM), `dl_iterate_phdr` — в `src/android_compat.rs` они
  реализованы поверх `memalign` (API 3), `/proc/self/auxv` и заглушки backtrace. Линковка
  с `-Wl,-z,defs`; `scripts/verify_apk.py` сверяет динамические символы с библиотеками API 9.
- В `C:\Android\Sdk\ndk\27.2.12479018\...\sysroot\usr\lib\arm-linux-androideabi\9\` и
  `...\i686-linux-android\9\` скопированы библиотеки и crt-объекты из **NDK r10e**
  (`platforms/android-9/arch-{arm,x86}/usr/lib`). NDK r27 не содержит API ниже 21.
  Обёртки линкера — `scripts/toolchains/*.cmd`.
- `armeabi` имеет атрибуты ARMv5TE/soft-float; `classes.dex` — версии 035 (Dalvik 2.3),
  собран `d8 --min-api 10`.
- В Java нет API выше 10 без проверки версии: `JavascriptInterface`-аннотация — только в
  `HoloBridge17` (загружается через reflection при `SDK_INT >= 17`), `content://` для
  установки APK — при `SDK_INT >= 24`, Roboto из ядра — при `SDK_INT < 14`.
- Приложение общается с ядром по HTTP (`127.0.0.1`), поэтому старый WebView не делает
  собственных HTTPS-запросов к сайту. Иконки/шрифты/логотип тоже отдаются локально.

---

## Holo-тема и holo-web

Палитра, градиенты и состояния нажатия — по **holo-web** (Zachary Yaro, MIT,
<https://github.com/zmyaro/holo-web>). `assets/holo/holo.css` генерируется
`scripts/build_legacy_css.py` из `scripts/holo-modern.css` + `scripts/holo-legacy-fixes.css`:
подстановка CSS-переменных, замена flex/grid на table/inline-block/float, `-webkit-`
префиксы, старый `-webkit-gradient()`, `@-webkit-keyframes`, `@font-face` Roboto,
скрытие `#tabLuna`, правки about/help и плитки LarpKate.

После правки исходников темы: `python scripts/build_legacy_css.py` (или пересборка APK).

---

## zapret2 (обход DPI для пользователей в РФ)

В APK встроен **zapret2 v1.0.9** (<https://github.com/bol-van/zapret2>, **GPLv2**):
`assets/zapret2/bin/{armeabi-v7a,arm64-v8a,x86,x86_64}/nfqws2`, `lua/*.lua`, `LICENSE.txt`,
`config.default`. Пункт меню «zapret2 (обход DPI)» появляется только для региона РФ.

Ограничения: нужны root (`su`) и NFQUEUE; в NFQUEUE идёт только трафик приложения
(`-m owner --uid-owner <UID>`); бинарника для `armeabi` нет; бинарники собраны под API 21+
и на Android 2.3 не запустятся; на реальном рутированном устройстве не тестировалось.
zapret2 распространяется по GPLv2 — исходники по ссылке выше (тег `v1.0.9`).

---

## Сборка

### Требования

- Rust 1.101 с целями `arm-linux-androideabi`, `armv7-linux-androideabi`,
  `aarch64-linux-android`, `i686-linux-android`, `x86_64-linux-android`;
- Android SDK: `platforms/android-35/android.jar`, `build-tools/35.0.0`, `ndk/27.2.12479018`
  с добавленными библиотеками **API 9** из NDK r10e в sysroot (см. выше);
- JDK 17, Python 3 (+ Pillow для `scripts/make_icons.py` / `make_brand_assets.py`).

### Команды

```powershell
python scripts\build_apk.py                    # тема → 5 .so → ресурсы → dex → APK → подпись
python scripts\build_apk.py --skip-native --skip-css   # быстрая пересборка Java/ресурсов
python scripts\verify_apk.py                   # статическая проверка APK
cargo test                                     # 58 тестов ядра (ring)
cargo test --no-default-features --features tls-rustcrypto   # тесты с RustCrypto-провайдером
cargo run --bin soap-server -- --port 8765     # desktop-версия ядра для отладки темы
```

Промежуточные файлы — в `%TEMP%\opencode\soap-build` и `%TEMP%\opencode\soap-target`
(`aapt2`/`lld` на Windows не понимают кириллицу в пути). `scripts/make_brand_assets.py`
готовит `logo_at.png`, `larpkate.png` и иконки лаунчера из `assets/branding/*`.

### Подпись

Отладочный ключ — `android/soap-holo.keystore` (alias `soapholo`, пароли `android`).
Для публикации замените его на свой (команда `keytool` — в `scripts/build_apk.py`).

### Установка

```powershell
adb install -r dist\Soap-2.5.apk
```

---

## Структура проекта

```
Cargo.toml, Cargo.lock           Rust-ядро (cdylib libsoap + rlib + bin soap-server)
src/
  lib.rs                         JNI для su.ynd.soap.MainActivity
  core.rs                        вкладки, меню, закладки, инстанция, аккаунт, настройки
  proxy.rs                       локальный HTTP-прокси, редиректы, ассеты
  tls.rs                         HTTP/1.1 + TLS (rustls), стриминг, http/https
  download.rs                    фоновые загрузки APK (прогресс, отмена, редиректы)
  account.rs                     вход/выход в аккаунт soap (account.php)
  theme.rs                       Holo-тема, патчи сайта (LarpKate, без LunaStore), ошибки
  settings.rs                    settings.json
  android_compat.rs              posix_memalign/getauxval/dl_iterate_phdr для API 10
  bin/soap-server.rs             desktop-сервер для отладки
assets/holo/holo.css, holo.js    тема (CSS генерируется, JS правится вручную)
assets/fonts/                    Roboto Regular/Medium/Bold/Light + LICENSE (Apache 2.0)
assets/branding/                 logo_site.png (исходный @), logo_at.png, icon.png, larpkate.png
scripts/                         build_apk.py, verify_apk.py, build_legacy_css.py,
                                 holo-modern.css, holo-legacy-fixes.css, make_brand_assets.py,
                                 make_icons.py, toolchains/*.cmd
android/                         AndroidManifest, res/, java/su/ynd/soap/, assets/zapret2/
dist/Soap-2.5.apk                готовый подписанный APK (в git не хранится — см. Releases)
```

---

## Проверено

- `cargo test` — **58 тестов** (ядро, прокси, TLS-парсер, загрузки с редиректами и ошибками,
  вход в аккаунт на тестовом сервере, патчи сайта, тема, настройки) в обоих режимах TLS.
- Живой прокси на desktop: `/m.html` (плитка LarpKate, без LegacyVK), `/soft.html`
  (только OldMarket/OddMarket, по умолчанию OddMarket), `/search.html`, `/chat.html`,
  `/login.html`, `/about.html`, `/help.html`, `/__holo/asset/*` (Roboto, логотип, иконка).
- Перехват «Скачать» в Playwright: JS вызывает `SoapHolo.download(url, 'aLogcat', referer)`.
- Реальная загрузка через Rust-ядро: `aLogcat-2.6.1.apk` по HTTPS (148 064 байта) с
  `lime.alwaysdata.net` и `notPipe` по HTTP с `api.oldmarket.xyz` (318 195 байт, валидный ZIP).
- `scripts/verify_apk.py` на `dist/Soap-2.5.apk`: `su.ynd.soap`, versionCode 25, 2.5,
  minSdk 10, targetSdk 24, все 5 ABI, 18 JNI-функций в каждом `libsoap.so`, нет
  неразрешённых символов вне API 9 (arm/x86), `armeabi` — ARMv5TE, zapret2, Roboto/логотип,
  подпись v1+v2+v3 — **все проверки пройдены**.
- Не проверялось: запуск APK на реальном Android 2.3.3 / 7.0 / эмуляторе, тихая установка
  через root на живом устройстве, вход в реальный аккаунт soap (проверен на тестовом сервере
  и на реальном `account.php` с неверным паролем).

## Лицензии

- Soap — MIT.
- Holo-тема вдохновлена **holo-web** © Zachary Yaro, MIT.
- **zapret2** © bol-van и участники, GPLv2 (см. `android/assets/zapret2/LICENSE.txt`).
- **Roboto** © Google, Apache License 2.0 (`assets/fonts/LICENSE.txt`).
- Rust-крейты: `rustls`, `ring`, `rustls-rustcrypto`, `webpki-roots`, `jni`, `serde`, `serde_json`.
