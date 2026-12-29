//! Встраиваемая Holo-тема, брендинг, патчи сайта и преобразование HTML.
//!
//! CSS и JS темы лежат в `assets/holo/` и компилируются внутрь бинарника
//! через `include_str!`. Шрифты Roboto и графика бренда — в `assets/fonts`
//! и `assets/branding`; они отдаются локальным прокси по `/__holo/asset/...`.
//! Поэтому APK не зависит от внешних CDN и работает офлайн (кроме самого
//! сайта, разумеется).

use crate::core::rewrite_origin_for;
use serde_json::json;

pub const HOLO_CSS: &str = include_str!("../assets/holo/holo.css");
pub const HOLO_JS: &str = include_str!("../assets/holo/holo.js");

pub const ROBOTO_REGULAR: &[u8] = include_bytes!("../assets/fonts/Roboto-Regular.ttf");
pub const ROBOTO_MEDIUM: &[u8] = include_bytes!("../assets/fonts/Roboto-Medium.ttf");
pub const ROBOTO_BOLD: &[u8] = include_bytes!("../assets/fonts/Roboto-Bold.ttf");
pub const LOGO_AT: &[u8] = include_bytes!("../assets/branding/logo_at.png");
pub const LARPKATE_ICON: &[u8] = include_bytes!("../assets/branding/larpkate.png");

/// Встроенные файлы, отдаваемые локальным прокси: имя → (Content-Type, байты).
pub fn embedded_asset(name: &str) -> Option<(&'static str, &'static [u8])> {
    match name {
        "roboto-regular.ttf" => Some(("font/ttf", ROBOTO_REGULAR)),
        "roboto-medium.ttf" => Some(("font/ttf", ROBOTO_MEDIUM)),
        "roboto-bold.ttf" => Some(("font/ttf", ROBOTO_BOLD)),
        "logo.png" => Some(("image/png", LOGO_AT)),
        "larpkate.png" => Some(("image/png", LARPKATE_ICON)),
        _ => None,
    }
}

/// Тип страницы soap, используется для `data-sh-page` и точечных CSS-правил.
pub fn page_kind(path: &str) -> &'static str {
    let no_fragment = path.split('#').next().unwrap_or(path);
    let clean = no_fragment.split('?').next().unwrap_or(no_fragment);
    match clean {
        "/" | "/m.html" => "home",
        // index.html — десктопная версия; в приложении она не используется
        // (корень и index.html перенаправляются на m.html), но если откроется
        // напрямую — получит нейтральные стили «other».
        "/index.html" => "other",
        "/search.html" => "search",
        "/chat.html" | "/login.html" | "/register.html" => "chat",
        "/soft.html" => "soft",
        "/about.html" => "about",
        "/help.html" | "/adv.html" => "info",
        _ => "other",
    }
}

/// Регистронезависимый поиск подстроки (для ASCII-тегов в UTF-8 тексте).
/// Приводит к нижнему регистру только ASCII, поэтому байтовые смещения
/// исходной строки сохраняются.
fn find_ci(haystack: &str, needle: &str) -> Option<usize> {
    let hay = haystack.to_ascii_lowercase();
    hay.find(&needle.to_ascii_lowercase())
}

fn replace_first(haystack: &str, from: &str, to: &str) -> String {
    match haystack.find(from) {
        Some(pos) => {
            let mut out = String::with_capacity(haystack.len() + to.len());
            out.push_str(&haystack[..pos]);
            out.push_str(to);
            out.push_str(&haystack[pos + from.len()..]);
            out
        }
        None => haystack.to_string(),
    }
}

/// Заменяет HTML-якорь `<a ...>...</a>`, содержащий `marker`, на `new_anchor`.
fn replace_anchor_by_marker(html: &str, marker: &str, new_anchor: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let marker_lower = marker.to_ascii_lowercase();
    let Some(pos) = lower.find(&marker_lower) else {
        return html.to_string();
    };
    let Some(a_start) = lower[..pos].rfind("<a ") else {
        return html.to_string();
    };
    let Some(rel_end) = lower[pos..].find("</a>") else {
        return html.to_string();
    };
    let a_end = pos + rel_end + 4;
    let mut out = String::with_capacity(html.len() + new_anchor.len());
    out.push_str(&html[..a_start]);
    out.push_str(new_anchor);
    out.push_str(&html[a_end..]);
    out
}

/// Удаляет из HTML якорь `<a ... id="...">...</a>` по маркеру id.
fn remove_anchor_by_id(html: &str, id_marker: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let marker_lower = id_marker.to_ascii_lowercase();
    let Some(pos) = lower.find(&marker_lower) else {
        return html.to_string();
    };
    let Some(a_start) = lower[..pos].rfind("<a ") else {
        return html.to_string();
    };
    let Some(rel_end) = lower[pos..].find("</a>") else {
        return html.to_string();
    };
    let a_end = pos + rel_end + 4;
    let mut out = String::with_capacity(html.len());
    out.push_str(&html[..a_start]);
    out.push_str(&html[a_end..]);
    out
}

/// Удаляет из JS вызов `document.getElementById('<id>')...;` целиком.
fn remove_js_statement(html: &str, start_marker: &str) -> String {
    let Some(pos) = html.find(start_marker) else {
        return html.to_string();
    };
    let Some(rel_semi) = html[pos..].find(';') else {
        return html.to_string();
    };
    let mut out = String::with_capacity(html.len());
    out.push_str(&html[..pos]);
    out.push_str(&html[pos + rel_semi + 1..]);
    out
}

/// Патчи контента сайта под приложение (применяются к HTML до внедрения темы):
///   • главная (`/m.html`): плитка LegacyVK заменяется на LarpKate Mobile (nekxd.fun);
///   • «Софт» (`/soft.html`): LunaStore убирается из вкладок и кода, магазин по
///     умолчанию — OddMarket (LunaStore на апстриме отдаёт таймаут и не нужен).
pub fn patch_site_html(html: &str, page: &str, origin: &str) -> String {
    let mut out = html.to_string();
    if page == "home" {
        let new_anchor = format!(
            "<a href=\"https://nekxd.fun/\" target=\"_blank\"><img src=\"{origin}/__holo/asset/larpkate.png\" alt=\"\" /><span>LarpKate Mobile</span></a>"
        );
        // Ссылка могла быть уже переписана/изменена — ищем по нескольким маркерам.
        let before = out.clone();
        out = replace_anchor_by_marker(&out, "legacyvk.cloudpub.ru", &new_anchor);
        if out == before {
            // На случай смены домена: ищем по тексту LegacyVK в плитке.
            out = replace_anchor_by_marker(&out, "assets/img/custom/legacyvk", &new_anchor);
        }
    } else if page == "soft" {
        // 1. Убираем вкладку LunaStore из разметки.
        out = remove_anchor_by_id(&out, "id=\"tabLuna\"");
        // 2. Убираем обращение к удалённой вкладке в updateTabs(), чтобы JS не падал.
        out = remove_js_statement(&out, "document.getElementById('tabLuna')");
        // 3. Магазин по умолчанию — OddMarket, а не LunaStore.
        out = replace_first(&out, "var STORE = 'luna';", "var STORE = 'oddmarket';");
        // 4. Не даём выбрать luna через ?store=luna.
        out = replace_first(
            &out,
            "if (s === 'oldmarket' || s === 'luna' || s === 'oddmarket') STORE = s;",
            "if (s === 'oldmarket' || s === 'oddmarket') STORE = s;",
        );
        // 5. Оставшиеся видимые упоминания (fallback-подписи) — про OddMarket.
        out = out.replace("LunaStore (Windows)", "OddMarket (Android)");
    }
    out
}

/// Переписывает ссылки на инстанцию, применяет патчи сайта и (если тема
/// включена) внедряет Holo-CSS/JS и конфиг. Вызывается для HTML-ответов.
pub fn rewrite_html(
    html: &str,
    origin: &str,
    instance_origin: &str,
    theme_enabled: bool,
    version: &str,
    page: &str,
) -> String {
    let mut out = rewrite_origin_for(html, origin, instance_origin);
    out = patch_site_html(&out, page, origin);
    if !theme_enabled {
        return out;
    }

    let cfg = json!({
        "version": version,
        "page": page,
        "origin": origin,
        "upstream": instance_origin,
    });

    // В WebKit Android 2.3 нет classList, поэтому класс добавляем через
    // className — иначе тема не включилась бы на минимальной версии Android.
    let head_injection = format!(
        concat!(
            "<script id=\"soap-holo-boot\">(function(){{var d=document.documentElement;",
            "if(!/(^|\\s)soap-holo(\\s|$)/.test(d.className))d.className+=(d.className?' ':'')+'soap-holo';",
            "d.setAttribute('data-sh-page','{}');}})();</script>",
            "<style id=\"soap-holo-style\">{}</style>"
        ),
        page,
        HOLO_CSS
    );

    let body_injection = format!(
        concat!(
            "<script id=\"soap-holo-config\">window.__SOAP_HOLO__={};</script>",
            "<script id=\"soap-holo-script\">{}</script>"
        ),
        cfg,
        HOLO_JS
    );

    if let Some(pos) = find_ci(&out, "</head>") {
        out.insert_str(pos, &head_injection);
    } else {
        out.insert_str(0, &head_injection);
    }

    if let Some(pos) = find_ci(&out, "</body>") {
        out.insert_str(pos, &body_injection);
    } else {
        out.push_str(&body_injection);
    }
    out
}

/// Экранирование текста для вставки в HTML.
pub fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Страница ошибки в стиле Holo. Показывается, когда инстанция недоступна.
/// Кнопка «Повторить» перезагружает текущий URL, «На главную» ведёт на `/m.html`.
pub fn error_page(
    code: u16,
    title: &str,
    message: &str,
    detail: &str,
    path: &str,
    version: &str,
) -> String {
    let code = code.to_string();
    let title = escape_html(title);
    let message = escape_html(message);
    let detail = escape_html(detail);
    let path = escape_html(path);
    let version = escape_html(version);
    format!(
        r##"<!DOCTYPE html>
<html lang="ru" class="soap-holo sh-error">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<title>{title} — Soap</title>
<style>
  @font-face {{ font-family: 'Roboto'; font-style: normal; font-weight: 400; src: url('/__holo/asset/roboto-regular.ttf'); }}
  @font-face {{ font-family: 'Roboto'; font-style: normal; font-weight: 500; src: url('/__holo/asset/roboto-medium.ttf'); }}
  @font-face {{ font-family: 'Roboto'; font-style: normal; font-weight: 700; src: url('/__holo/asset/roboto-bold.ttf'); }}
  html, body {{ margin: 0; padding: 0; background: #0b0f14; color: #e7edf2;
    font-family: Roboto, "Droid Sans", "Helvetica Neue", Arial, sans-serif; -webkit-text-size-adjust: 100%; }}
  * {{ -webkit-box-sizing: border-box; box-sizing: border-box; }}
  .sh-err-bar {{ background: #16212b; background: -webkit-gradient(linear, left top, left bottom, from(#1d2833), color-stop(55%, #121a22), to(#0b1016));
    border-bottom: 2px solid #ff8800; padding: 12px 16px; overflow: hidden; }}
  .sh-err-bar .logo {{ float: left; width: 32px; height: 32px; margin-right: 10px; display: block; }}
  .sh-err-bar b {{ display: block; margin-left: 42px; font-size: 17px; line-height: 20px; font-weight: 700; color: #ffffff; }}
  .sh-err-bar span {{ display: block; margin-left: 42px; color: #9fb0bf; font-size: 11px; line-height: 16px; }}
  .wrap {{ max-width: 560px; margin: 0 auto; padding: 28px 16px 40px; }}
  .card {{ background: #141b23; border: 1px solid #243240; border-radius: 3px; -webkit-border-radius: 3px;
    -webkit-box-shadow: 0 2px 8px rgba(0,0,0,.45); box-shadow: 0 2px 8px rgba(0,0,0,.45); overflow: hidden; }}
  .card-head {{ padding: 14px 16px 10px; border-bottom: 1px solid #1f2c38; }}
  .badge {{ display: inline-block; background: rgba(255,136,0,.14); color: #ff9a2e;
    border: 1px solid rgba(255,136,0,.45); border-radius: 2px; -webkit-border-radius: 2px; padding: 2px 8px; font-size: 11px;
    font-weight: 700; letter-spacing: .6px; margin-bottom: 10px; }}
  h1 {{ margin: 0; font-size: 22px; font-weight: 400; color: #ffffff; line-height: 1.25; }}
  .body {{ padding: 14px 16px 18px; }}
  p {{ margin: 0 0 12px; font-size: 14px; line-height: 1.55; color: #b9c6d2; }}
  .detail {{ background: #0d1319; border-left: 3px solid #ff8800; padding: 8px 10px;
    font-family: Roboto, "Droid Sans", monospace; font-size: 12px; line-height: 1.5; color: #8fa3b4; word-wrap: break-word; margin: 0 0 16px; }}
  .btns {{ margin-top: 4px; }}
  .btn {{ -webkit-appearance: none; appearance: none; border: none; border-radius: 2px; -webkit-border-radius: 2px; cursor: pointer;
    font-family: Roboto, "Droid Sans", Arial, sans-serif; font-size: 14px; font-weight: 500; line-height: 1.2;
    padding: 12px 20px; text-decoration: none; display: inline-block; margin: 0 8px 8px 0; }}
  .btn-primary {{ background: #ff8800; color: #1a0f02; }}
  .btn-primary:active {{ background: #e07800; }}
  .btn-ghost {{ background: transparent; color: #ff9a2e; border: 1px solid #6b4520; }}
  .btn-ghost:active {{ background: rgba(255,136,0,.12); }}
  .hint {{ margin-top: 12px; color: #748595; font-size: 12px; line-height: 1.55; }}
  .foot {{ text-align: center; color: #566573; font-size: 11px; margin-top: 22px; }}
</style>
</head>
<body>
  <div class="sh-err-bar">
    <img class="logo" src="/__holo/asset/logo.png" alt="Soap">
    <b>Soap</b>
    <span>soap.ynd.su</span>
  </div>
  <main class="wrap">
    <section class="card">
      <div class="card-head">
        <div class="badge">ОШИБКА {code}</div>
        <h1>{title}</h1>
      </div>
      <div class="body">
        <p>{message}</p>
        <div class="detail">{detail}</div>
        <div class="btns">
          <button class="btn btn-primary" type="button" onclick="location.reload()">Повторить</button>
          <a class="btn btn-ghost" href="/m.html">На главную</a>
        </div>
        <div class="hint">Проверьте подключение к интернету. Если сайт открывается в браузере, а здесь нет — попробуйте повторить через несколько секунд.</div>
      </div>
    </section>
    <div class="foot">Soap {version} · запрошен путь {path}</div>
  </main>
</body>
</html>"##
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::DEFAULT_INSTANCE;

    #[test]
    fn page_kinds() {
        assert_eq!(page_kind("/m.html"), "home");
        assert_eq!(page_kind("/"), "home");
        assert_eq!(page_kind("/index.html?full=1"), "other");
        assert_eq!(page_kind("/search.html?q=x"), "search");
        assert_eq!(page_kind("/chat.html"), "chat");
        assert_eq!(page_kind("/login.html?tab=reg"), "chat");
        assert_eq!(page_kind("/soft.html?store=luna"), "soft");
        assert_eq!(page_kind("/about.html"), "about");
        assert_eq!(page_kind("/help.html"), "info");
        assert_eq!(page_kind("/unknown"), "other");
    }

    #[test]
    fn html_gets_theme_and_rewritten_links() {
        let html = "<html><head><title>x</title></head><body><a href=\"https://soap.ynd.su/chat.html\">chat</a></body></html>";
        let out = rewrite_html(html, "http://127.0.0.1:5555", DEFAULT_INSTANCE, true, "2.5.0", "home");
        assert!(out.contains("http://127.0.0.1:5555/chat.html"));
        assert!(!out.contains("href=\"https://soap.ynd.su"));
        assert!(out.contains("id=\"soap-holo-style\""));
        assert!(out.contains("id=\"soap-holo-script\""));
        assert!(out.contains("data-sh-page','home'"));
        assert!(out.contains("\"version\":\"2.5.0\""));
        // Стили и скрипт должны оказаться до закрывающих тегов.
        assert!(out.find("soap-holo-style").unwrap() < out.find("</head>").unwrap());
        assert!(out.find("soap-holo-script").unwrap() < out.find("</body>").unwrap());
    }

    #[test]
    fn custom_instance_is_rewritten_and_configured() {
        let html = "<html><head></head><body><a href=\"https://my.soap.test/m.html\">m</a></body></html>";
        let out = rewrite_html(html, "http://127.0.0.1:5555", "https://my.soap.test", true, "2.5.0", "other");
        assert!(out.contains("http://127.0.0.1:5555/m.html"));
        assert!(out.contains("\"upstream\":\"https://my.soap.test\""));
    }

    #[test]
    fn theme_disabled_still_rewrites_links_and_patches_site() {
        let html = "<html><head></head><body><a href=\"https://soap.ynd.su/m.html\">m</a><td><a href=\"https://legacyvk.cloudpub.ru/\" target=\"_blank\"><span>LegacyVK</span></a></td></body></html>";
        let out = rewrite_html(html, "http://127.0.0.1:5555", DEFAULT_INSTANCE, false, "2.5.0", "home");
        assert!(out.contains("http://127.0.0.1:5555/m.html"));
        assert!(!out.contains("soap-holo-style"));
        assert!(!out.contains("soap-holo-script"));
        assert!(!out.contains("LegacyVK"));
        assert!(out.contains("LarpKate Mobile"));
    }

    #[test]
    fn home_replaces_legacyvk_with_larpkate() {
        let html = r#"<table><tr>
<td><a href="soft.html?store=oddmarket"><img src="assets/img/icons/oldmarket.png" alt="" /><span>OddMarket</span></a></td>
<td><a href="https://legacyvk.cloudpub.ru/" target="_blank"><img src="assets/img/custom/legacyvk_16.png" alt="" /><span>LegacyVK</span></a></td>
</tr></table>"#;
        let origin = "http://127.0.0.1:5555";
        let out = patch_site_html(html, "home", origin);
        assert!(!out.contains("legacyvk"));
        assert!(!out.contains("LegacyVK"));
        assert!(out.contains("href=\"https://nekxd.fun/\""));
        assert!(out.contains("http://127.0.0.1:5555/__holo/asset/larpkate.png"));
        assert!(out.contains("<span>LarpKate Mobile</span>"));
        assert!(out.contains("OddMarket"), "соседняя плитка не должна пострадать");
        // Идемпотентность: повторный проход ничего не ломает.
        let again = patch_site_html(&out, "home", origin);
        assert_eq!(out, again);
    }

    #[test]
    fn soft_removes_lunastore_tab_and_script() {
        let html = r##"<div id="softTabs"> <a href="#" id="tabLuna" onclick="return switchStore('luna');">LunaStore (Windows)</a><a href="#" id="tabOld" onclick="return switchStore('oldmarket');">OldMarket (Android)</a><a href="#" id="tabOdd" onclick="return switchStore('oddmarket');">OddMarket (Android)</a> </div>
<script>
var STORE = 'luna';
function storeTitle() {
  if (STORE === 'oldmarket') return 'OldMarket (Android)';
  if (STORE === 'oddmarket') return 'OddMarket (Android)';
  return 'LunaStore (Windows)';
}
function updateTabs() {
  document.getElementById('tabLuna').className = (STORE === 'luna') ? 'active' : '';
  document.getElementById('tabOld').className = (STORE === 'oldmarket') ? 'active' : '';
  document.getElementById('tabOdd').className = (STORE === 'oddmarket') ? 'active' : '';
}
(function () {
  var s = getParam('store');
  if (s === 'oldmarket' || s === 'luna' || s === 'oddmarket') STORE = s;
})();
</script>"##;
        let out = patch_site_html(html, "soft", "http://127.0.0.1:5555");
        assert!(!out.contains("tabLuna"), "вкладка и обращение к ней должны быть удалены: {out}");
        assert!(!out.contains("LunaStore"), "видимых упоминаний LunaStore быть не должно: {out}");
        assert!(out.contains("var STORE = 'oddmarket';"));
        assert!(out.contains("if (s === 'oldmarket' || s === 'oddmarket') STORE = s;"));
        assert!(out.contains("id=\"tabOld\""));
        assert!(out.contains("id=\"tabOdd\""));
        assert!(out.contains("document.getElementById('tabOld')"));
        assert!(out.contains("document.getElementById('tabOdd')"));
    }

    #[test]
    fn missing_closing_tags_still_work() {
        let out = rewrite_html("<p>привет</p>", "http://127.0.0.1:5555", DEFAULT_INSTANCE, true, "2.5.0", "other");
        assert!(out.contains("soap-holo-style"));
        assert!(out.contains("soap-holo-script"));
    }

    #[test]
    fn error_page_escapes_input_and_uses_brand() {
        let page = error_page(502, "<Bad>", "a & b", "\"detail\"", "/x?y=1", "2.5.0");
        assert!(page.contains("&lt;Bad&gt;"));
        assert!(page.contains("a &amp; b"));
        assert!(page.contains("&quot;detail&quot;"));
        assert!(page.contains("Повторить"));
        assert!(page.contains("Soap 2.5.0"));
        assert!(!page.contains("Soap Holo"));
        assert!(page.contains("/__holo/asset/logo.png"));
        assert!(page.contains("@font-face"));
    }

    #[test]
    fn embedded_assets_exist() {
        assert!(embedded_asset("roboto-regular.ttf").unwrap().1.len() > 100_000);
        assert!(embedded_asset("roboto-bold.ttf").unwrap().1.len() > 100_000);
        assert!(embedded_asset("larpkate.png").unwrap().1.starts_with(b"\x89PNG"));
        assert!(embedded_asset("logo.png").unwrap().1.starts_with(b"\x89PNG"));
        assert!(embedded_asset("../secret").is_none());
    }

    #[test]
    fn css_uses_roboto_and_hides_luna_fallback() {
        assert!(HOLO_CSS.contains("roboto-regular.ttf"));
        assert!(HOLO_CSS.contains("font-family: 'Roboto'"));
        assert!(HOLO_CSS.contains("#tabLuna"));
        assert!(!HOLO_CSS.contains("var(--"));
        assert!(!HOLO_CSS.contains("display: flex"));
    }
}
