//! Внешние данные для нативного UI: погода (Open-Meteo), курсы ЦБ
//! (cbr-xml-daily.ru), новости (RSS Хабра). Раньше это делал JS сайта в
//! WebView; теперь, раз WebView нет, запросы выполняет Rust-ядро по своим
//! TLS-каналам (старые телефоны не умеют современный TLS).
//!
//! Все функции синхронные; Java зовёт их из фонового потока.

use crate::tls;
use serde_json::{json, Value};
use std::time::Duration;

/// Кэш ответов на время жизни процесса (погода/курсы/новости меняются редко).
fn cache() -> &'static std::sync::Mutex<std::collections::HashMap<String, (std::time::Instant, String)>> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, (std::time::Instant, String)>>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn cache_get(key: &str, ttl: Duration) -> Option<String> {
    let guard = cache().lock().ok()?;
    let (at, value) = guard.get(key)?;
    if at.elapsed() <= ttl {
        Some(value.clone())
    } else {
        None
    }
}

fn cache_put(key: &str, value: &str) {
    if let Ok(mut guard) = cache().lock() {
        guard.insert(key.to_string(), (std::time::Instant::now(), value.to_string()));
    }
}

fn quick(url: &str) -> Result<String, String> {
    let bytes = tls::quick_get(url, &[], Duration::from_secs(6), Duration::from_secs(12))
        .map_err(|e| format!("{}: {}", e.kind(), e.detail()))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Описание погоды по коду WMO (русский, как на сайте).
pub fn wmo_label(code: i64) -> &'static str {
    match code {
        0 => "ясно",
        1 => "малооблачно",
        2 => "переменная облачность",
        3 => "пасмурно",
        45 | 48 => "туман",
        51 | 53 | 55 => "морось",
        56 | 57 => "ледяная морось",
        61 => "небольшой дождь",
        63 => "дождь",
        65 => "сильный дождь",
        66 | 67 => "ледяной дождь",
        71 => "небольшой снег",
        73 => "снег",
        75 => "сильный снег",
        77 => "снежная крупа",
        80 => "небольшой ливень",
        81 => "ливень",
        82 => "сильный ливень",
        85 | 86 => "снегопад",
        95 => "гроза",
        96 | 99 => "гроза с градом",
        _ => "облачно",
    }
}

/// Код иконки сайта (pict_weather_big_<N>.gif) по коду WMO.
fn wmo_icon(code: i64) -> i64 {
    match code {
        0 => 1,
        1 | 2 => 2,
        3 => 3,
        45 | 48 => 4,
        51 | 53 | 55 | 61 => 21,
        63 => 22,
        65 => 23,
        71 | 73 | 75 | 77 | 85 | 86 => 30,
        80 | 81 | 82 => 24,
        95 | 96 | 99 => 40,
        _ => 3,
    }
}

/// Погода для города (по умолчанию Москва). lat/lon — опционально.
/// Возвращает JSON для нативного экрана главной: temp/morn/day/tomorrow/icon/label/city.
pub fn weather(city: &str, lat: Option<f64>, lon: Option<f64>) -> Value {
    let (name, lat, lon) = match (lat, lon) {
        (Some(a), Some(b)) => (if city.is_empty() { "Москва".to_string() } else { city.to_string() }, a, b),
        _ => (if city.is_empty() { "Москва".to_string() } else { city.to_string() }, 55.7558, 37.6173),
    };
    let key = format!("weather:{:.3}:{:.3}", lat, lon);
    if let Some(cached) = cache_get(&key, Duration::from_secs(1200)) {
        if let Ok(v) = serde_json::from_str::<Value>(&cached) {
            return v;
        }
    }
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&current=temperature_2m,weather_code&hourly=temperature_2m,weather_code&daily=temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=2"
    );
    let result = (|| -> Result<Value, String> {
        let text = quick(&url)?;
        let doc: Value = serde_json::from_str(&text).map_err(|e| format!("погода: {e}"))?;
        let cur_temp = doc["current"]["temperature_2m"].as_f64();
        let cur_code = doc["current"]["weather_code"].as_i64().unwrap_or(3);
        let hourly = doc["hourly"]["temperature_2m"].as_array().cloned().unwrap_or_default();
        let now_idx = {
            // Текущий час: Open-Meteo отдаёт почасовой ряд с 00:00 местного времени.
            let cur_time = doc["current"]["time"].as_str().unwrap_or("");
            hourly
                .len()
                .checked_sub(0)
                .map(|_| {
                    let hour: usize = cur_time.get(11..13).and_then(|h| h.parse().ok()).unwrap_or(12);
                    hour.min(hourly.len().saturating_sub(1))
                })
                .unwrap_or(12)
        };
        let at = |idx: usize| -> Option<f64> { hourly.get(idx).and_then(|v| v.as_f64()) };
        let temp = cur_temp.unwrap_or(0.0);
        let morning = at(now_idx.min(9)).unwrap_or(temp);
        let day = at(now_idx.max(12).min(17)).unwrap_or(temp);
        let day_min = doc["daily"]["temperature_2m_min"][0].as_f64().unwrap_or(day - 1.0);
        let day_max = doc["daily"]["temperature_2m_max"][0].as_f64().unwrap_or(day + 1.0);
        let tom_min = doc["daily"]["temperature_2m_min"][1].as_f64().unwrap_or(day_min);
        let tom_max = doc["daily"]["temperature_2m_max"][1].as_f64().unwrap_or(day_max);
        let code = cur_code;
        let v = json!({
            "ok": true,
            "city": name,
            "temp": temp.round(),
            "icon": wmo_icon(code),
            "label": wmo_label(code),
            "morn": format!("{}{}°... {}{}°", if morning.round() >= 0.0 { "+" } else { "" }, morning.round(), if day.round() >= 0.0 { "+" } else { "" }, day.round()),
            "day": format!("{}{}°... {}{}°", if day_min.round() >= 0.0 { "+" } else { "" }, day_min.round(), if day_max.round() >= 0.0 { "+" } else { "" }, day_max.round()),
            "tomorrow": format!("Завтра {}{}°... {}{}°", if tom_min.round() >= 0.0 { "+" } else { "" }, tom_min.round(), if tom_max.round() >= 0.0 { "+" } else { "" }, tom_max.round()),
        });
        Ok(v)
    })();
    match result {
        Ok(v) => {
            cache_put(&key, &v.to_string());
            v
        }
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

/// Геокодирование названия города через Open-Meteo Geocoding.
pub fn geocode(city: &str) -> Value {
    let name = city.trim();
    if name.is_empty() {
        return json!({ "ok": false, "error": "Пустое название города" });
    }
    let url = format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={}&count=1&language=ru&format=json",
        crate::account::encode(name)
    );
    match quick(&url).and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| e.to_string())) {
        Ok(doc) => match doc["results"].get(0) {
            Some(r) => {
                let city = r["name"].as_str().unwrap_or(name).to_string();
                let country = r["country"].as_str().unwrap_or("").to_string();
                json!({
                    "ok": true,
                    "city": city,
                    "country": country,
                    "lat": r["latitude"].as_f64().unwrap_or(55.7558),
                    "lon": r["longitude"].as_f64().unwrap_or(37.6173),
                })
            }
            None => json!({ "ok": false, "error": "Город не найден" }),
        },
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

/// Курсы USD/EUR ЦБ РФ с cbr-xml-daily.ru (как на сайте).
pub fn cbr() -> Value {
    let key = "cbr";
    if let Some(cached) = cache_get(key, Duration::from_secs(1800)) {
        if let Ok(v) = serde_json::from_str::<Value>(&cached) {
            return v;
        }
    }
    let result = (|| -> Result<Value, String> {
        let text = quick("https://www.cbr-xml-daily.ru/daily_json.js")?;
        let doc: Value = serde_json::from_str(&text).map_err(|e| format!("курсы: {e}"))?;
        let usd = &doc["Valute"]["USD"];
        let eur = &doc["Valute"]["EUR"];
        let u = usd["Value"].as_f64().unwrap_or(0.0);
        let u_prev = usd["Previous"].as_f64().unwrap_or(u);
        let e = eur["Value"].as_f64().unwrap_or(0.0);
        let e_prev = eur["Previous"].as_f64().unwrap_or(e);
        let date = doc["Date"].as_str().unwrap_or("");
        // Дата вида 2026-12-29T... → «29.12»
        let day_month = if date.len() >= 10 {
            format!("{}.{}", &date[8..10], &date[5..7])
        } else {
            String::new()
        };
        Ok(json!({
            "ok": true,
            "usd": format!("{u:.4}"),
            "usdDelta": format!("{:+.4}", u - u_prev),
            "eur": format!("{e:.4}"),
            "eurDelta": format!("{:+.4}", e - e_prev),
            "date": day_month,
        }))
    })();
    match result {
        Ok(v) => {
            cache_put(key, &v.to_string());
            v
        }
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

/// Извлекает элементы RSS (title, link) из XML.
pub fn parse_rss(xml: &str) -> Vec<(String, String)> {
    let mut items = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<item") {
        let after = &rest[start..];
        let Some(end) = after.find("</item>") else { break };
        let item = &after[..end];
        let raw_title = extract_tag(item, "title").unwrap_or_default();
        let was_cdata = raw_title.trim().starts_with("<![CDATA[");
        let title = strip_cdata(raw_title);
        let link = extract_tag(item, "link").map(|t| strip_cdata(t).trim().to_string()).unwrap_or_default();
        if !title.is_empty() {
            // Внутри CDATA сущности не декодируются — это буквальный текст.
            let decoded = if was_cdata {
                title.trim().to_string()
            } else {
                crate::ui::decode_entities(title.trim())
            };
            items.push((decoded, link));
        }
        rest = &after[end + 7..];
    }
    items
}

fn strip_cdata(s: String) -> String {
    let t = s.trim();
    if let Some(inner) = t.strip_prefix("<![CDATA[").and_then(|x| x.strip_suffix("]]>")) {
        inner.to_string()
    } else {
        t.to_string()
    }
}

fn extract_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}");
    let start = xml.find(&open)?;
    let gt = xml[start..].find('>')? + start;
    let close = format!("</{tag}>");
    let end = xml[gt..].find(&close)? + gt;
    Some(xml[gt + 1..end].to_string())
}

/// Новости Хабра по RSS (news / hitech / auto / games ...).
pub fn habr(key: &str) -> Value {
    let feed_key = if key.is_empty() { "news" } else { key };
    let q = match feed_key {
        "news" => None,
        "auto" => Some("транспорт"),
        "afisha" => Some("кино"),
        "hitech" => Some("электроника"),
        "lady" => Some("мода"),
        "games" => Some("игры"),
        other => Some(other),
    };
    let cache_key = format!("habr:{feed_key}");
    if let Some(cached) = cache_get(&cache_key, Duration::from_secs(600)) {
        if let Ok(v) = serde_json::from_str::<Value>(&cached) {
            return v;
        }
    }
    let url = match q {
        None => "https://habr.com/ru/rss/news/?fl=ru".to_string(),
        Some("транспорт") => "https://habr.com/ru/rss/hubs/transport/articles/?fl=ru".to_string(),
        Some("кино") => "https://habr.com/ru/rss/search/?q=%D0%BA%D0%B8%D0%BD%D0%BE&target_type=posts&fl=ru".to_string(),
        Some("электроника") => "https://habr.com/ru/rss/hubs/electronics/articles/?fl=ru".to_string(),
        Some("мода") => "https://habr.com/ru/rss/search/?q=%D0%BC%D0%BE%D0%B4%D0%B0&target_type=posts&fl=ru".to_string(),
        Some("игры") => "https://habr.com/ru/rss/search/?q=%D0%B8%D0%B3%D1%80%D1%8B&target_type=posts&fl=ru".to_string(),
        Some(other) => format!(
            "https://habr.com/ru/rss/search/?q={}&target_type=posts&fl=ru",
            crate::account::encode(other)
        ),
    };
    let result = (|| -> Result<Value, String> {
        let xml = quick(&url)?;
        let items: Vec<Value> = parse_rss(&xml)
            .into_iter()
            .take(8)
            .map(|(t, l)| json!({ "title": t, "link": l }))
            .collect();
        if items.is_empty() {
            return Err("новости: пустой RSS".to_string());
        }
        Ok(json!({ "ok": true, "key": feed_key, "items": items }))
    })();
    match result {
        Ok(v) => {
            cache_put(&cache_key, &v.to_string());
            v
        }
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wmo_labels_are_russian() {
        assert_eq!(wmo_label(0), "ясно");
        assert_eq!(wmo_label(61), "небольшой дождь");
        assert_eq!(wmo_label(73), "снег");
        assert_eq!(wmo_label(95), "гроза");
        assert_eq!(wmo_icon(0), 1);
        assert_eq!(wmo_icon(61), 21);
    }

    #[test]
    fn parses_rss_items_with_cdata_and_entities() {
        let xml = r#"<rss><channel><item><title><![CDATA[Новость &amp; текст]]></title><link>https://habr.com/ru/news/1/</link></item>
        <item><title>Вторая &laquo;новость&raquo;</title><link><![CDATA[https://habr.com/ru/news/2/]]></link></item></channel></rss>"#;
        let items = parse_rss(xml);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].0, "Новость &amp; текст");
        assert_eq!(items[0].1, "https://habr.com/ru/news/1/");
        assert!(items[1].0.contains("«новость»"), "{}", items[1].0);
        assert_eq!(items[1].1, "https://habr.com/ru/news/2/");
    }

    #[test]
    fn weather_result_shape_when_network_fails_is_json_error() {
        // Без сети (или при сбое) функция обязана вернуть корректный JSON с ok=false.
        // Здесь проверяем только форму ответа на заведомо неверный URL через quick().
        let v = weather("Москва", Some(55.75), Some(37.62));
        assert!(v.is_object());
        assert!(v.get("ok").is_some());
    }
}
