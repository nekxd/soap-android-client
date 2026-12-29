//! Нативный UI-движок Soap: разбор HTML страниц сайта в плоский список
//! блоков и спанов (JSON) для собственного рендерера на Canvas в Java.
//!
//! WebView не используется: Rust забирает страницы/API у инстанции, парсит
//! HTML и CSS-классы в модель `begin/p/spans/end`, а Java-сторона раскладывает
//! текст по строкам через Paint, рисует карточки, кнопки, поля и картинки и
//! сообщает ядру о нажатиях (`act`) — ядро решает, что делать дальше.
//!
//! Модуль не зависит от Android и покрыт юнит-тестами.

use serde_json::{json, Value};

// ---------------------------------------------------------------------------
// HTML-парсер (терпимый к битому HTML, как браузер)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct Node {
    /// Имя тега в нижнем регистре; для текстовых узлов — "#text".
    pub tag: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<usize>,
    pub text: String,
    pub parent: Option<usize>,
}

impl Node {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

pub struct Document {
    pub nodes: Vec<Node>,
    pub root: usize,
}

const VOID_TAGS: &[&str] = &[
    "br", "img", "input", "meta", "link", "hr", "area", "base", "col", "embed", "param", "source",
    "track", "wbr",
];

pub fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            if let Some(semi) = text[i..].find(';').filter(|&p| p <= 12) {
                let ent = &text[i + 1..i + semi];
                let replacement: Option<String> = match ent {
                    "amp" => Some("&".into()),
                    "lt" => Some("<".into()),
                    "gt" => Some(">".into()),
                    "quot" => Some("\"".into()),
                    "apos" => Some("'".into()),
                    "nbsp" => Some(" ".into()),
                    "laquo" => Some("«".into()),
                    "raquo" => Some("»".into()),
                    "mdash" => Some("—".into()),
                    "ndash" => Some("–".into()),
                    "hellip" => Some("…".into()),
                    "copy" => Some("©".into()),
                    "middot" => Some("·".into()),
                    "bull" => Some("•".into()),
                    "times" => Some("×".into()),
                    "rarr" => Some("→".into()),
                    "larr" => Some("←".into()),
                    "rsaquo" => Some("›".into()),
                    "lsaquo" => Some("‹".into()),
                    "star" => Some("★".into()),
                    _ => {
                        if let Some(hex) = ent.strip_prefix("#x").or_else(|| ent.strip_prefix("#X")) {
                            u32::from_str_radix(hex, 16).ok().and_then(char::from_u32).map(|c| c.to_string())
                        } else if let Some(dec) = ent.strip_prefix('#') {
                            dec.parse::<u32>().ok().and_then(char::from_u32).map(|c| c.to_string())
                        } else {
                            None
                        }
                    }
                };
                if let Some(rep) = replacement {
                    out.push_str(&rep);
                    i += semi + 1;
                    continue;
                }
            }
        }
        // Копируем байт как есть (UTF-8 последовательности не ломаются, т.к. '&' — ASCII).
        let ch_len = text[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        out.push_str(&text[i..i + ch_len]);
        i += ch_len;
    }
    out
}

fn is_name_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b':' || b == b'_'
}

/// Разбирает HTML в дерево. Возвращает документ с узлом `#document`.
pub fn parse_html(html: &str) -> Document {
    let mut nodes: Vec<Node> = vec![Node {
        tag: "#document".into(),
        attrs: Vec::new(),
        children: Vec::new(),
        text: String::new(),
        parent: None,
    }];
    let mut stack: Vec<usize> = vec![0];
    let bytes = html.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;

    fn push_text(nodes: &mut Vec<Node>, stack: &[usize], raw: &str) {
        let text = decode_entities(raw);
        if text.trim().is_empty() && !text.contains(' ') {
            return;
        }
        if text.trim().is_empty() {
            // Пробельный текстовый узел сохраняем как один пробел (важен для инлайна).
            let parent = *stack.last().unwrap_or(&0);
            nodes.push(Node {
                tag: "#text".into(),
                attrs: Vec::new(),
                children: Vec::new(),
                text: " ".into(),
                parent: Some(parent),
            });
            let id = nodes.len() - 1;
            nodes[parent].children.push(id);
            return;
        }
        let parent = *stack.last().unwrap_or(&0);
        nodes.push(Node {
            tag: "#text".into(),
            attrs: Vec::new(),
            children: Vec::new(),
            text,
            parent: Some(parent),
        });
        let id = nodes.len() - 1;
        nodes[parent].children.push(id);
    }

    while i < len {
        if bytes[i] != b'<' {
            let start = i;
            while i < len && bytes[i] != b'<' {
                i += 1;
            }
            push_text(&mut nodes, &stack, &html[start..i]);
            continue;
        }
        // Комментарий / doctype / CDATA
        if html[i..].starts_with("<!--") {
            match html[i + 4..].find("-->") {
                Some(pos) => i = i + 4 + pos + 3,
                None => break,
            }
            continue;
        }
        if html[i..].starts_with("<!") || html[i..].starts_with("<?") {
            match html[i..].find('>') {
                Some(pos) => i = i + pos + 1,
                None => break,
            }
            continue;
        }
        if html[i..].starts_with("</") {
            let start = i + 2;
            let mut j = start;
            while j < len && is_name_char(bytes[j]) {
                j += 1;
            }
            let name = html[start..j].to_ascii_lowercase();
            if let Some(pos) = html[j..].find('>') {
                i = j + pos + 1;
            } else {
                break;
            }
            // Закрываем ближайший открытый тег с этим именем (автозакрытие лишних).
            if let Some(pos) = stack.iter().rposition(|&id| nodes[id].tag == name) {
                if pos > 0 {
                    stack.truncate(pos);
                }
            }
            continue;
        }
        // Открывающий тег
        let start = i + 1;
        let mut j = start;
        while j < len && is_name_char(bytes[j]) {
            j += 1;
        }
        if j == start {
            // Просто символ '<'
            push_text(&mut nodes, &stack, "<");
            i += 1;
            continue;
        }
        let name = html[start..j].to_ascii_lowercase();
        // Атрибуты
        let mut attrs: Vec<(String, String)> = Vec::new();
        let mut self_closing = false;
        loop {
            while j < len && (bytes[j] as char).is_whitespace() {
                j += 1;
            }
            if j >= len {
                break;
            }
            if bytes[j] == b'>' {
                j += 1;
                break;
            }
            if bytes[j] == b'/' {
                self_closing = true;
                j += 1;
                continue;
            }
            let astart = j;
            while j < len && !(bytes[j] as char).is_whitespace() && bytes[j] != b'=' && bytes[j] != b'>' && bytes[j] != b'/' {
                j += 1;
            }
            let aname = html[astart..j].to_ascii_lowercase();
            while j < len && (bytes[j] as char).is_whitespace() {
                j += 1;
            }
            let mut aval = String::new();
            if j < len && bytes[j] == b'=' {
                j += 1;
                while j < len && (bytes[j] as char).is_whitespace() {
                    j += 1;
                }
                if j < len && (bytes[j] == b'"' || bytes[j] == b'\'') {
                    let q = bytes[j];
                    j += 1;
                    let vstart = j;
                    while j < len && bytes[j] != q {
                        j += 1;
                    }
                    aval = decode_entities(&html[vstart..j]);
                    if j < len {
                        j += 1;
                    }
                } else {
                    let vstart = j;
                    while j < len && !(bytes[j] as char).is_whitespace() && bytes[j] != b'>' {
                        j += 1;
                    }
                    aval = decode_entities(&html[vstart..j]);
                }
            }
            if !aname.is_empty() {
                attrs.push((aname, aval));
            }
        }
        i = j;

        // Автозакрытие «необязательных» закрывающих тегов.
        let auto_close: &[&str] = match name.as_str() {
            // Блочный тег закрывает незакрытый <p>, но не наоборот.
            "p" => &["p"],
            "div" | "h1" | "h2" | "h3" | "h4" | "ul" | "ol" | "table" | "form" | "section"
            | "header" | "footer" | "article" | "main" | "nav" | "blockquote" => &["p"],
            "li" => &["li", "p"],
            "dt" | "dd" => &["dt", "dd"],
            "td" | "th" => &["td", "th"],
            "tr" => &["td", "th", "tr"],
            "option" => &["option"],
            _ => &[],
        };
        if !auto_close.is_empty() {
            while stack.len() > 1 {
                let top = &nodes[*stack.last().unwrap()].tag;
                if name == "tr" && (top == "td" || top == "th") {
                    // закрыть ячейку и строку
                    stack.pop();
                    continue;
                }
                if auto_close.contains(&top.as_str()) {
                    stack.pop();
                } else {
                    break;
                }
            }
        }

        let parent = *stack.last().unwrap_or(&0);
        nodes.push(Node {
            tag: name.clone(),
            attrs,
            children: Vec::new(),
            text: String::new(),
            parent: Some(parent),
        });
        let id = nodes.len() - 1;
        nodes[parent].children.push(id);

        // Сырой текст для script/style/textarea/title
        if name == "script" || name == "style" || name == "textarea" || name == "title" {
            let close = format!("</{name}");
            let lower = html[i..].to_ascii_lowercase();
            let end = lower.find(&close).map(|p| i + p).unwrap_or(len);
            let raw = &html[i..end];
            if !raw.trim().is_empty() {
                nodes.push(Node {
                    tag: "#text".into(),
                    attrs: Vec::new(),
                    children: Vec::new(),
                    text: decode_entities(raw),
                    parent: Some(id),
                });
                let tid = nodes.len() - 1;
                nodes[id].children.push(tid);
            }
            i = match lower.find('>') {
                Some(p) => i + p + 1,
                None => len,
            };
            // Закрывающий тег уже пропущен вместе с содержимым — узел не кладём в стек.
            continue;
        }

        if !self_closing && !VOID_TAGS.contains(&name.as_str()) {
            stack.push(id);
        }
    }
    Document { nodes, root: 0 }
}

// ---------------------------------------------------------------------------
// Цвета и инлайн-стили
// ---------------------------------------------------------------------------

/// Парсит цвет `#rgb`, `#rrggbb`, `#aarrggbb` или `rgb(...)` в 0xRRGGBB.
pub fn parse_color(value: &str) -> Option<u32> {
    let v = value.trim().to_ascii_lowercase();
    if let Some(hex) = v.strip_prefix('#') {
        let h = hex.trim();
        if h.len() == 3 && h.chars().all(|c| c.is_ascii_hexdigit()) {
            let r = u8::from_str_radix(&h[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&h[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&h[2..3], 16).ok()? * 17;
            return Some(((r as u32) << 16) | ((g as u32) << 8) | b as u32);
        }
        if h.len() == 6 && h.chars().all(|c| c.is_ascii_hexdigit()) {
            return u32::from_str_radix(h, 16).ok();
        }
        if h.len() == 8 && h.chars().all(|c| c.is_ascii_hexdigit()) {
            // #AARRGGBB — альфа отбрасывается
            return u32::from_str_radix(&h[2..], 16).ok();
        }
        return None;
    }
    if let Some(inner) = v.strip_prefix("rgb(").and_then(|s| s.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split(',').map(|p| p.trim()).collect();
        if parts.len() >= 3 {
            let r: u32 = parts[0].parse().ok()?;
            let g: u32 = parts[1].parse().ok()?;
            let b: u32 = parts[2].parse().ok()?;
            return Some(((r & 255) << 16) | ((g & 255) << 8) | (b & 255));
        }
    }
    match v.as_str() {
        "white" => Some(0xffffff),
        "black" => Some(0x000000),
        "red" => Some(0xff0000),
        "green" => Some(0x008000),
        "blue" => Some(0x0000ff),
        "gray" | "grey" => Some(0x808080),
        _ => None,
    }
}

/// Разбирает `style="a: b; c: d"` в пары (свойство, значение).
pub fn parse_style_attr(style: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for part in style.split(';') {
        if let Some((k, v)) = part.split_once(':') {
            let k = k.trim().to_ascii_lowercase();
            let v = v.trim().to_string();
            if !k.is_empty() && !v.is_empty() {
                out.push((k, v));
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Модель блоков
// ---------------------------------------------------------------------------

/// Стиль текста внутри спана.
#[derive(Clone, Debug)]
pub struct TextStyle {
    pub size: f32,
    pub color: u32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    /// Ссылочная/акцентная подсветка.
    pub link: bool,
}

impl TextStyle {
    fn new(size: f32, color: u32) -> Self {
        TextStyle {
            size,
            color,
            bold: false,
            italic: false,
            underline: false,
            link: false,
        }
    }
}

/// Строитель блоков: накапливает инлайн-спаны в текущий абзац и сбрасывает
/// его при встрече блочного элемента.
pub struct Builder {
    pub blocks: Vec<Value>,
    spans: Vec<Value>,
    pub origin: String,      // локальный прокси, например http://127.0.0.1:41234
    pub instance: String,    // адрес инстанции
    /// Глубина вложенности форм/карточек.
    cards: Vec<CardStyle>,
    pub page: String,
    pub last_was_block: bool,
    pending_space: bool,
}

#[derive(Clone, Debug, Default)]
pub struct CardStyle {
    pub bg: Option<u32>,
    pub border: Option<u32>,
    pub accent: Option<u32>,
    pub radius: f32,
    pub pad: f32,
}

impl Builder {
    pub fn new(origin: &str, instance: &str, page: &str) -> Self {
        Builder {
            blocks: Vec::new(),
            spans: Vec::new(),
            origin: origin.to_string(),
            instance: instance.to_string(),
            cards: Vec::new(),
            page: page.to_string(),
            last_was_block: false,
            pending_space: false,
        }
    }

    pub fn flush_para(&mut self, style: &ParaStyle) {
        // Убираем хвостовые пробелы.
        while let Some(last) = self.spans.last_mut() {
            if last.get("t").is_some() {
                let t = last["t"].as_str().unwrap_or("").trim_end().to_string();
                if t.is_empty() {
                    self.spans.pop();
                    continue;
                }
                last["t"] = json!(t);
            }
            break;
        }
        if self.spans.is_empty() {
            return;
        }
        let spans = std::mem::take(&mut self.spans);
        let mut p = json!({ "k": "p", "spans": spans });
        if let Some(sz) = style.size {
            p["sz"] = json!(sz);
        }
        if let Some(c) = style.color {
            p["c"] = json!(format!("#{:06x}", c));
        }
        if let Some(align) = style.align.clone() {
            p["align"] = json!(align);
        }
        if let Some(mt) = style.mt {
            p["mt"] = json!(mt);
        }
        if let Some(mb) = style.mb {
            p["mb"] = json!(mb);
        }
        if let Some(lh) = style.lh {
            p["lh"] = json!(lh);
        }
        if style.heading {
            p["h"] = json!(style.heading_level);
        }
        self.blocks.push(p);
        self.last_was_block = true;
    }

    pub fn push_span(&mut self, span: Value) {
        self.spans.push(span);
    }

    pub fn push_block(&mut self, block: Value) {
        self.blocks.push(block);
    }

    pub fn text_span(&mut self, text: &str, style: &TextStyle, action: Option<Value>) {
        if text.is_empty() {
            return;
        }
        let mut s = json!({ "t": text });
        if (style.size - 14.0).abs() > 0.01 {
            s["sz"] = json!(style.size);
        }
        s["c"] = json!(format!("#{:06x}", style.color));
        if style.bold {
            s["b"] = json!(1);
        }
        if style.italic {
            s["i"] = json!(1);
        }
        if style.underline || style.link {
            s["u"] = json!(1);
        }
        if let Some(act) = action {
            s["act"] = act;
        }
        self.spans.push(s);
    }

    pub fn start_card(&mut self, style: CardStyle) {
        self.cards.push(style.clone());
        let mut b = json!({ "k": "begin" });
        if let Some(bg) = style.bg {
            b["bg"] = json!(format!("#{:06x}", bg));
        }
        if let Some(border) = style.border {
            b["bd"] = json!(format!("#{:06x}", border));
        }
        if let Some(accent) = style.accent {
            b["ac"] = json!(format!("#{:06x}", accent));
        }
        if style.radius > 0.0 {
            b["r"] = json!(style.radius);
        }
        if style.pad > 0.0 {
            b["pad"] = json!(style.pad);
        }
        self.blocks.push(b);
    }

    pub fn end_card(&mut self) {
        if self.cards.pop().is_some() {
            self.blocks.push(json!({ "k": "end" }));
        }
    }

    /// Закрывает все незакрытые карточки (на случай исключений в обходе).
    pub fn finish(mut self, style: &ParaStyle) -> Vec<Value> {
        self.flush_para(style);
        while !self.cards.is_empty() {
            self.end_card();
        }
        self.blocks
    }
}

#[derive(Clone, Debug, Default)]
pub struct ParaStyle {
    pub size: Option<f32>,
    pub color: Option<u32>,
    pub align: Option<String>,
    pub mt: Option<f32>,
    pub mb: Option<f32>,
    pub lh: Option<f32>,
    pub heading: bool,
    pub heading_level: u32,
}

/// Контекст обхода: что наследуется по дереву.
#[derive(Clone, Debug)]
struct Ctx {
    style: TextStyle,
    align: Option<String>,
    in_link: Option<Value>,
    hidden_depth: u32,
}

/// Таблица стилей по классам (упрощённый аналог Holo-темы для нативного UI).
struct ClassStyle {
    bg: Option<u32>,
    border: Option<u32>,
    accent: Option<u32>,
    radius: f32,
    pad: f32,
    size: Option<f32>,
    color: Option<u32>,
    bold: Option<bool>,
    uppercase: bool,
    align: Option<String>,
    mt: Option<f32>,
    mb: Option<f32>,
    /// Карточка (begin/end) вокруг содержимого.
    card: bool,
}

impl Default for ClassStyle {
    fn default() -> Self {
        ClassStyle {
            bg: None,
            border: None,
            accent: None,
            radius: 0.0,
            pad: 0.0,
            size: None,
            color: None,
            bold: None,
            uppercase: false,
            align: None,
            mt: None,
            mb: None,
            card: false,
        }
    }
}

/// Возвращает стиль по CSS-классам элемента (первое совпадение выигрывает;
/// список упорядочен от частного к общему).
fn class_style(classes: &[&str], page: &str) -> ClassStyle {
    let mut st = ClassStyle::default();
    let has = |name: &str| classes.iter().any(|c| *c == name);
    // Карточки-контейнеры
    if has("about-text") || has("help-intro-text") || has("info-card") || has("contact-card")
        || has("feature-item") || has("faq-item") || has("box") || has("appIn") || has("res")
        || has("m-sec-content") && false
    {
        st.card = true;
        st.bg = Some(0x141b23);
        st.border = Some(0x243240);
        st.radius = 3.0;
        st.pad = 12.0;
        st.mt = Some(10.0);
        st.mb = Some(10.0);
    }
    if has("m-sec-content") {
        st.card = true;
        st.bg = Some(0x111920);
        st.border = Some(0x263747);
        st.radius = 3.0;
        st.pad = 11.0;
        st.mb = Some(10.0);
    }
    if has("appCard") || has("appIn") {
        st.card = true;
        st.bg = Some(0x111920);
        st.border = Some(0x263747);
        st.radius = 3.0;
        st.pad = 12.0;
        st.mt = Some(8.0);
        st.mb = Some(8.0);
    }
    if has("res") {
        st.card = true;
        st.bg = Some(0x111920);
        st.border = Some(0x263747);
        st.radius = 3.0;
        st.pad = 12.0;
        st.mt = Some(10.0);
        st.mb = Some(0.0);
    }
    if has("box") || has("faq-item") {
        st.pad = 12.0;
    }
    if has("contact-card") || has("feature-item") {
        st.accent = Some(0x33b5e5);
    }
    // Заголовки секций
    if has("m-sec-title") || has("box-title") {
        st.bg = Some(0x16202b);
        st.border = Some(0x263747);
        st.accent = Some(0x33b5e5);
        st.radius = 3.0;
        st.pad = 10.0;
        st.size = Some(12.0);
        st.color = Some(0x66d3f0);
        st.bold = Some(true);
        st.uppercase = true;
        st.mt = Some(12.0);
        st.mb = Some(0.0);
    }
    if has("page-title") {
        st.size = Some(22.0);
        st.color = Some(0xffffff);
        st.bold = Some(false);
        st.mt = Some(10.0);
        st.mb = Some(10.0);
    }
    if has("feature-item") && false {
        st.size = Some(12.0);
    }
    if has("pg-crumbs") || has("breadcrumbs-wrap") {
        st.size = Some(12.0);
        st.color = Some(0x8fa3b4);
        st.mt = Some(4.0);
        st.mb = Some(6.0);
    }
    if has("m-footer") || has("pg-footer") {
        st.size = Some(12.0);
        st.color = Some(0x8fa3b4);
        st.align = Some("center".into());
        st.mt = Some(12.0);
    }
    if has("m-search-hints") {
        st.size = Some(12.0);
        st.color = Some(0xb3c7d7);
    }
    if has("m-weather-box") {
        st.card = true;
        st.bg = Some(0x111920);
        st.border = Some(0x263747);
        st.radius = 3.0;
        st.pad = 12.0;
        st.mb = Some(10.0);
    }
    if has("m-weather-val") {
        st.size = Some(30.0);
        st.color = Some(0xffffff);
        st.bold = Some(false);
    }
    if has("m-weather-label") || has("m-weather-details") {
        st.size = Some(12.5);
        st.color = Some(0xb9c6d2);
    }
    if has("m-currency-row") {
        st.size = Some(16.0);
        st.color = Some(0xffffff);
        st.bold = Some(true);
    }
    if has("m-currency-date") {
        st.size = Some(12.0);
        st.color = Some(0x8fa3b4);
    }
    if has("m-currency-delta-pos") {
        st.color = Some(0x99cc00);
        st.bold = Some(true);
    }
    if has("m-currency-delta-neg") {
        st.color = Some(0xff5252);
        st.bold = Some(true);
    }
    if has("m-news-item") {
        st.size = Some(13.5);
        st.color = Some(0x7fd0f0);
        st.mt = Some(4.0);
    }
    if has("m-news-cat") {
        st.size = Some(12.0);
        st.color = Some(0x8fa3b4);
        st.mt = Some(8.0);
    }
    if has("m-app-row") || has("m-phone-apps") || has("m-projects-grid") {
        st.size = Some(13.5);
        st.color = Some(0xcbd9e5);
    }
    if has("m-sec-sublink") || has("m-sec-title-link") {
        st.size = Some(11.0);
        st.color = Some(0x66d3f0);
        st.bold = Some(false);
        st.uppercase = false;
    }
    if has("faq-question") {
        st.size = Some(14.0);
        st.color = Some(0xe9f1f7);
        st.bold = Some(true);
        st.mt = Some(8.0);
    }
    if has("faq-answer") {
        st.size = Some(13.5);
        st.color = Some(0xb9c6d2);
        st.mb = Some(8.0);
    }
    if has("faq-section") {
        st.size = Some(15.0);
        st.color = Some(0x66d3f0);
        st.bold = Some(true);
        st.mt = Some(14.0);
        st.mb = Some(6.0);
    }
    if has("hint") || has("mNote") {
        st.size = Some(12.0);
        st.color = Some(0x8297a9);
    }
    if has("mErr") {
        st.color = Some(0xff5252);
    }
    if has("mOk") {
        st.color = Some(0x99cc00);
    }
    if has("chatTitle") || has("chatTitle2") {
        st.size = Some(15.0);
        st.bold = Some(true);
        st.color = Some(0xffffff);
    }
    // Чат
    if has("msg") {
        st.size = Some(13.5);
        st.color = Some(0xd5e0e9);
        st.mt = Some(4.0);
    }
    if has("sys") {
        st.size = Some(12.5);
        st.color = Some(0x8fa3b4);
        st.align = Some("center".into());
        st.mt = Some(4.0);
    }
    if has("tm") {
        st.size = Some(11.5);
        st.color = Some(0x7f93a5);
    }
    if has("nk") {
        st.bold = Some(true);
        st.color = Some(0x66d3f0);
    }
    if page == "about" && has("page-title") {
        st.accent = Some(0xff8800);
        st.pad = 8.0;
        st.bg = Some(0x121a22);
    }
    let _ = has;
    st
}

fn attr_classes(node: &Node) -> Vec<&str> {
    node.attr("class")
        .map(|c| c.split_whitespace().collect())
        .unwrap_or_default()
}

fn is_hidden_attr(node: &Node) -> bool {
    if node.attr("hidden").is_some() {
        return true;
    }
    if let Some(style) = node.attr("style") {
        let lower = style.to_ascii_lowercase().replace(' ', "");
        if lower.contains("display:none") || lower.contains("visibility:hidden") {
            return true;
        }
    }
    false
}

const SKIP_TAGS: &[&str] = &[
    "script", "style", "noscript", "head", "title", "meta", "link", "svg", "iframe", "object",
    "embed", "canvas", "video", "audio", "template", "select", "option",
];

const BLOCK_TAGS: &[&str] = &[
    "div", "p", "h1", "h2", "h3", "h4", "h5", "h6", "section", "article", "header", "footer",
    "main", "nav", "ul", "ol", "li", "table", "tbody", "thead", "blockquote", "pre", "center",
    "hr", "dl", "dt", "dd", "fieldset", "figure", "form",
];

fn is_block_tag(tag: &str) -> bool {
    BLOCK_TAGS.contains(&tag)
}

const INLINE_TAGS: &[&str] = &[
    "a", "b", "strong", "i", "em", "span", "font", "small", "big", "u", "s", "sup", "sub", "code",
    "label", "time", "mark", "abbr", "cite", "q", "ins", "del", "var", "kbd",
];

fn is_inline_tag(tag: &str) -> bool {
    INLINE_TAGS.contains(&tag)
}

/// Разбирает элемент `input` в спан (текстовое поле, кнопка, чекбокс).
fn input_span(node: &Node) -> Option<Value> {
    let ty = node.attr("type").unwrap_or("text").to_ascii_lowercase();
    let id = node.attr("id").or_else(|| node.attr("name")).unwrap_or("").to_string();
    let value = node.attr("value").unwrap_or("").to_string();
    let placeholder = node.attr("placeholder").unwrap_or("").to_string();
    match ty.as_str() {
        "submit" | "button" | "reset" => {
            let label = if value.is_empty() { "OK".to_string() } else { value };
            let mut s = json!({ "btn": label });
            if let Some(onclick) = node.attr("onclick") {
                s["onclick"] = json!(onclick);
            }
            Some(s)
        }
        "checkbox" => {
            let checked = node.attr("checked").is_some();
            Some(json!({ "chk": id, "on": if checked { 1 } else { 0 } }))
        }
        "hidden" => None,
        _ => {
            let pw = ty == "password";
            let mut s = json!({ "in": if id.is_empty() { format!("input{}", node.children.len()) } else { id.clone() } });
            s["v"] = json!(value);
            s["ph"] = json!(placeholder);
            if pw {
                s["pw"] = json!(1);
            }
            if let Some(name) = node.attr("name") {
                s["name"] = json!(name);
            }
            Some(s)
        }
    }
}

/// URL → действие `go` (внутренние ссылки переписываются на локальный прокси).
pub fn link_action(href: &str, origin: &str, instance: &str) -> Option<Value> {
    let h = href.trim();
    if h.is_empty() || h == "#" || h.starts_with("javascript:") {
        return None;
    }
    let mut url = if h.starts_with('/') {
        format!("{instance}{h}")
    } else if let Some(rest) = h.strip_prefix("//") {
        format!("https://{rest}")
    } else {
        h.to_string()
    };
    // Ссылки могли уже быть переписаны на локальный прокси.
    if let Some(rest) = url.strip_prefix(origin) {
        url = format!("{instance}{rest}");
    }
    Some(json!({ "go": url }))
}

/// Достаёт текст узла рекурсивно (для подписей кнопок и т.п.).
fn inner_text(doc: &Document, id: usize) -> String {
    let mut out = String::new();
    fn walk(doc: &Document, id: usize, out: &mut String, depth: usize) {
        if depth > 16 {
            return;
        }
        let node = &doc.nodes[id];
        if node.tag == "#text" {
            out.push_str(&node.text);
            return;
        }
        if SKIP_TAGS.contains(&node.tag.as_str()) {
            return;
        }
        for &c in &node.children {
            walk(doc, c, out, depth + 1);
        }
    }
    walk(doc, id, &mut out, 0);
    let t = out.split_whitespace().collect::<Vec<_>>().join(" ");
    t
}

/// Контекст обхода: origin/instance + таблица классов + флаги.
pub struct Extractor<'a> {
    pub doc: &'a Document,
    pub builder: Builder,
    pub max_depth: u32,
}

impl<'a> Extractor<'a> {
    pub fn new(doc: &'a Document, origin: &str, instance: &str, page: &str) -> Self {
        Extractor {
            doc,
            builder: Builder::new(origin, instance, page),
            max_depth: 80,
        }
    }

    pub fn run(mut self) -> Vec<Value> {
        let ctx = Ctx {
            style: TextStyle::new(14.0, 0xe8eef4),
            align: None,
            in_link: None,
            hidden_depth: 0,
        };
        self.walk(self.doc.root, &ctx, 0);
        let default = ParaStyle::default();
        let builder = std::mem::replace(&mut self.builder, Builder::new("", "", ""));
        builder.finish(&default)
    }

    fn walk(&mut self, id: usize, ctx: &Ctx, depth: u32) {
        if depth > self.max_depth {
            return;
        }
        let doc = self.doc;
        let node = &doc.nodes[id];
        if node.tag == "#text" {
            let text = collapse_ws(&node.text);
            if text.is_empty() {
                return;
            }
            let mut st = ctx.style.clone();
            let _ = &mut st;
            let b = &mut self.builder;
            // Добавляем пробел между соседними спанами, если он был в тексте.
            let leading = node.text.starts_with(char::is_whitespace);
            let trailing = node.text.ends_with(char::is_whitespace);
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return;
            }
            let prev_text = b
                .spans
                .last()
                .map(|s| s.get("t").is_some() || s.get("img").is_some() || s.get("btn").is_some() || s.get("in").is_some())
                .unwrap_or(false);
            let text_out = if leading && prev_text {
                format!(" {trimmed}")
            } else {
                trimmed.to_string()
            };
            let _ = trailing;
            b.text_span(&text_out, &st, ctx.in_link.clone());
            return;
        }
        if node.tag == "#document" {
            for &c in &node.children {
                self.walk(c, ctx, depth + 1);
            }
            return;
        }
        if SKIP_TAGS.contains(&node.tag.as_str()) || is_hidden_attr(node) {
            return;
        }
        // Служебные блоки сайта, которые в нативном UI не нужны: шапка/подвал/
        // хлебные крошки/старая строка поиска (у главной своя нативная строка).
        if node.tag == "header" || node.tag == "footer" || node.tag == "nav" {
            return;
        }
        let node_classes = attr_classes(node);
        for cls in &node_classes {
            if matches!(
                *cls,
                "top-header" | "m-header" | "m-subbar" | "m-footer" | "pg-footer" | "pg-crumbs"
                    | "breadcrumbs-wrap" | "m-search-wrap" | "footer" | "top-nav" | "m-search-lens"
            ) {
                return;
            }
        }
        if node.tag == "a" {
            if let Some(href) = node.attr("href") {
                let h = href.to_ascii_lowercase();
                if h.contains("index.html") || (h.starts_with('#') && node.attr("onclick").is_none() && h == "#") {
                    // ??????? ??????? ? ?????? ????? ??? ??????????? ?? ?????.
                    if h.contains("index.html") {
                        return;
                    }
                }
            }
        }
        if node.tag == "br" {
            let st = ctx.style.clone();
            let b = &mut self.builder;
            b.push_span(json!({ "br": 1 }));
            let _ = st;
            return;
        }
        if node.tag == "img" {
            let src_raw = node.attr("src").unwrap_or("").trim().to_string();
            if src_raw.is_empty() {
                return;
            }
            // ????????????? ???????? ????? ?????????? ? ?????????? URL ?????????.
            let src = if src_raw.starts_with("http://") || src_raw.starts_with("https://") {
                src_raw.clone()
            } else if let Some(rest) = src_raw.strip_prefix("//") {
                format!("https://{rest}")
            } else if src_raw.starts_with('/') {
                format!("{}{}", self.builder.instance, src_raw)
            } else {
                format!("{}/{}", self.builder.instance, src_raw)
            };
            let w = node.attr("width").and_then(|v| v.parse::<f32>().ok());
            let h = node.attr("height").and_then(|v| v.parse::<f32>().ok());
            let mut span = json!({ "img": src });
            if let Some(w) = w {
                if w >= 8.0 && w <= 400.0 {
                    span["w"] = json!(w);
                }
            }
            if let Some(h) = h {
                if h >= 8.0 && h <= 400.0 {
                    span["h"] = json!(h);
                }
            }
            if let Some(act) = ctx.in_link.clone().or_else(|| {
                node.parent
                    .and_then(|p| doc.nodes[p].attr("href"))
                    .and_then(|h| link_action(h, &self.builder.origin, &self.builder.instance))
            }) {
                span["act"] = act;
            }
            self.builder.push_span(span);
            return;
        }
        if node.tag == "input" {
            if let Some(span) = input_span(node) {
                let mut span = span;
                if span.get("btn").is_some() {
                    // Кнопка: ищем форму и её onsubmit.
                    let mut cur = node.parent;
                    let mut form_onsubmit = String::new();
                    let mut d = 0;
                    while let Some(pid) = cur {
                        if d > 8 {
                            break;
                        }
                        if doc.nodes[pid].tag == "form" {
                            form_onsubmit = doc.nodes[pid].attr("onsubmit").unwrap_or("").to_string();
                            break;
                        }
                        cur = doc.nodes[pid].parent;
                        d += 1;
                    }
                    let onclick = node.attr("onclick").unwrap_or("").to_string();
                    if !form_onsubmit.is_empty() {
                        span["submit"] = json!(form_onsubmit);
                    } else if !onclick.is_empty() {
                        span["onclick"] = json!(onclick);
                    }
                    // ????? ????????? ????????? ??????????? ????? ? ???????? ????????.
                    let js = if !form_onsubmit.is_empty() { form_onsubmit.as_str() } else { onclick.as_str() };
                    let page_kind = self.builder.page.clone();
                    if let Some(act) = classify_js(js, &page_kind) {
                        span["act"] = act;
                    }
                }
                self.builder.push_span(span);
            }
            return;
        }
        if node.tag == "textarea" {
            let id = node.attr("id").or_else(|| node.attr("name")).unwrap_or("text").to_string();
            let ph = node.attr("placeholder").unwrap_or("").to_string();
            self.builder.push_span(json!({ "in": id, "v": "", "ph": ph }));
            return;
        }
        if node.tag == "hr" {
            self.builder.push_block(json!({ "k": "sep", "mt": 10, "mb": 10 }));
            return;
        }

        let mut classes = attr_classes(node);
        let mut cst = class_style(&classes, &self.builder.page);
        // Инлайн-стиль имеет приоритет над классом.
        let mut inline_color: Option<u32> = None;
        let mut inline_bg: Option<u32> = None;
        let mut inline_bold: Option<bool> = None;
        let mut inline_size: Option<f32> = None;
        let mut push_color = false;
        if let Some(style) = node.attr("style") {
            for (k, v) in parse_style_attr(style) {
                match k.as_str() {
                    "color" => {
                        if let Some(c) = parse_color(&v) {
                            inline_color = Some(c);
                            push_color = true;
                        }
                    }
                    "background" | "background-color" => {
                        if let Some(c) = parse_color(&v) {
                            inline_bg = Some(c);
                        }
                    }
                    "font-weight" => {
                        if v == "bold" || v == "700" || v == "600" {
                            inline_bold = Some(true);
                        } else if v == "normal" || v == "400" {
                            inline_bold = Some(false);
                        }
                    }
                    "font-size" => {
                        if let Some(px) = v.trim().trim_end_matches("px").trim().parse::<f32>().ok() {
                            if (9.0..=40.0).contains(&px) {
                                inline_size = Some(px);
                            }
                        }
                    }
                    "text-align" => cst.align = Some(v.trim().to_ascii_lowercase()),
                    _ => {}
                }
            }
        }
        // Тёмная тема: светлые инлайн-цвета сайта (#00468c и т.п.) заменяем на Holo-акценты.
        if let Some(c) = inline_color {
            if luminance(c) < 0.42 {
                inline_color = Some(0x66d3f0);
            }
        }
        if let Some(c) = inline_bg {
            if luminance(c) > 0.6 {
                inline_bg = Some(0x141b23);
            }
        }
        let _ = &mut classes;

        // Инлайновый элемент
        if is_inline_tag(&node.tag) {
            let mut style = ctx.style.clone();
            let mut link = ctx.in_link.clone();
            let mut bold = false;
            match node.tag.as_str() {
                "b" | "strong" => bold = true,
                "i" | "em" => style.italic = true,
                "u" => style.underline = true,
                "small" => style.size = (style.size - 2.0).max(10.0),
                "big" => style.size = (style.size + 2.0).min(26.0),
                "code" => style.size = (style.size - 1.0).max(11.0),
                _ => {}
            }
            if bold {
                style.bold = true;
            }
            if node.tag == "a" {
                style.link = true;
                style.underline = true;
                if style.color == 0xe8eef4 {
                    style.color = 0x66d3f0;
                }
                if let Some(href) = node.attr("href") {
                    link = link_action(href, &self.builder.origin, &self.builder.instance);
                } else {
                    link = None;
                }
                if link.is_none() {
                    if let Some(onclick) = node.attr("onclick") {
                        let page_kind = self.builder.page.clone();
                        link = classify_js(onclick, &page_kind);
                    }
                }
            }
            if node.tag == "font" {
                if let Some(c) = node.attr("color").and_then(parse_color) {
                    style.color = if luminance(c) < 0.42 { 0x66d3f0 } else { c };
                }
            }
            if let Some(c) = inline_color {
                style.color = c;
                let _ = push_color;
            }
            if let Some(sz) = inline_size {
                style.size = sz;
            }
            if let Some(b) = inline_bold {
                style.bold = b;
            }
            let _ = &mut link;
            let child_ctx = Ctx {
                style,
                align: ctx.align.clone(),
                in_link: link,
                hidden_depth: ctx.hidden_depth,
            };
            for &c in &node.children {
                self.walk(c, &child_ctx, depth + 1);
            }
            return;
        }

        // Блочный элемент: сначала закрываем текущий абзац.
        let mut para = ParaStyle::default();
        para.heading_level = match node.tag.as_str() {
            "h1" => 1,
            "h2" => 2,
            "h3" => 3,
            _ => 0,
        };
        let is_heading = para.heading_level > 0;
        if is_heading {
            para.heading = true;
            if cst.size.is_none() {
                cst.size = Some(match para.heading_level {
                    1 => 21.0,
                    2 => 16.0,
                    3 => 14.0,
                    _ => 13.0,
                });
            }
            // Заголовок наследует цвет родителя (например, бирюзовый у faq-section);
            // цвет по умолчанию: h1 — белый, h2/h3 — бирюзовый акцент Holo.
            if cst.color.is_none() && ctx.style.color == 0xe8eef4 {
                cst.color = Some(if para.heading_level <= 1 { 0xf0f6fb } else { 0x66d3f0 });
            }
            cst.bold.get_or_insert(true);
        }
        if let Some(sz) = cst.size {
            para.size = Some(sz);
        }
        if let Some(c) = cst.color {
            para.color = Some(c);
        }
        if let Some(a) = cst.align.clone().or_else(|| ctx.align.clone()) {
            para.align = Some(a);
        }
        if let Some(mt) = cst.mt {
            para.mt = Some(mt);
        }
        if let Some(mb) = cst.mb {
            para.mb = Some(mb);
        }
        let parent_style = ctx.style.clone();
        let _ = &parent_style;
        self.builder.flush_para(&ParaStyle::default());

        if cst.uppercase {
            self.builder.push_block(json!({ "k": "sp", "h": cst.mt.unwrap_or(10.0).max(6.0) }));
        }

        let card = cst.card;
        if card {
            self.builder.start_card(CardStyle {
                bg: inline_bg.or(cst.bg),
                border: cst.border,
                accent: cst.accent,
                radius: cst.radius,
                pad: cst.pad,
            });
        }

        // Заголовки секций и оформленные абзацы: сразу оформляем как «p» с
        // атрибутами (bg/accent/uppercase), а не как карточку.
        let decorated = !card
            && (cst.uppercase
                || cst.accent.is_some()
                || matches!(classes.iter().any(|c| *c == "page-title"), true)
                || (cst.bg.is_some() && cst.pad > 0.0));
        let mut styled_para = para.clone();
        if decorated {
            styled_para.size = cst.size.or(styled_para.size);
            styled_para.color = cst.color.or(styled_para.color);
            styled_para.align = cst.align.clone().or(styled_para.align);
            styled_para.mt = cst.mt.or(styled_para.mt);
            styled_para.mb = cst.mb.or(styled_para.mb);
        }

        let mut child_style = parent_style.clone();
        if let Some(sz) = cst.size {
            child_style.size = sz;
        }
        if let Some(c) = cst.color {
            child_style.color = c;
        }
        if let Some(b) = cst.bold {
            child_style.bold = b;
        }
        if cst.uppercase {
            // Для uppercased-заголовков поднимаем регистр текста (Java получит готовый текст).
            child_style.bold = true;
            child_style.size = cst.size.unwrap_or(child_style.size);
            child_style.color = cst.color.unwrap_or(child_style.color);
        }
        if let Some(c) = inline_color {
            child_style.color = c;
        }
        if let Some(sz) = inline_size {
            child_style.size = sz;
        }
        if let Some(b) = inline_bold {
            child_style.bold = b;
        }
        let child_ctx = Ctx {
            style: child_style,
            align: cst.align.clone().or_else(|| ctx.align.clone()),
            in_link: if node.tag == "a" {
                node.attr("href")
                    .and_then(|h| link_action(h, &self.builder.origin, &self.builder.instance))
            } else {
                ctx.in_link.clone()
            },
            hidden_depth: ctx.hidden_depth,
        };

        // Содержимое-картинка-и-подпись (плитки проектов, игры) — таблицы/строки.
        let is_table_row = node.tag == "tr";
        let before = self.builder.blocks.len();
        if cst.uppercase && !card {
            // Заголовок: узел может содержать ссылку-подзаголовок справа.
            self.emit_title(node, &child_ctx, &styled_para, &cst, depth);
        } else {
            for &c in &node.children {
                self.walk(c, &child_ctx, depth + 1);
            }
            self.builder.flush_para(&styled_para);
        }

        // Оформление декоративного абзаца: переносим bg/accent на блок «p».
        if decorated && !cst.uppercase {
            let from = before;
            self.builder.blocks[from..].iter_mut().for_each(|b| {
                if b.get("k").and_then(|k| k.as_str()) == Some("p") {
                    if let Some(bg) = inline_bg.or(cst.bg) {
                        b["bg"] = json!(format!("#{:06x}", bg));
                    }
                    if let Some(ac) = cst.accent {
                        b["ac"] = json!(format!("#{:06x}", ac));
                    }
                    if cst.pad > 0.0 {
                        b["pad"] = json!(cst.pad);
                    }
                    if cst.radius > 0.0 {
                        b["r"] = json!(cst.radius);
                    }
                }
            });
        }
        let _ = is_table_row;

        if card {
            self.builder.end_card();
        }
        let _ = parent_style;
    }

    /// Заголовок секции: основной текст слева, необязательная ссылка-подзаголовок
    /// (например, «ПОГОДА (Москва) сменить город») выводится в той же строке.
    fn emit_title(&mut self, node: &Node, ctx: &Ctx, para: &ParaStyle, cst: &ClassStyle, depth: u32) {
        let doc = self.doc;
        let mut st = ctx.style.clone();
        if let Some(c) = cst.color {
            st.color = c;
        }
        if let Some(b) = cst.bold {
            st.bold = b;
        }
        if let Some(sz) = cst.size {
            st.size = sz;
        }
        // Дочерние узлы разделяем на «обычный текст» и ссылки-подзаголовки.
        let mut main_spans: Vec<Value> = Vec::new();
        let mut sub_spans: Vec<Value> = Vec::new();
        let mut sub_style = st.clone();
        sub_style.size = 11.5;
        sub_style.bold = false;
        sub_style.color = 0x66d3f0;
        sub_style.link = true;
        sub_style.underline = false;
        // Если заголовок — ссылка целиком (Игры OpenVK), оставляем её активной.
        let title_link = node
            .attr("href")
            .and_then(|h| link_action(h, &self.builder.origin, &self.builder.instance));
        for &c in &node.children {
            self.collect_inline(c, ctx, &mut main_spans, &mut sub_spans, &sub_style, &title_link, 0);
        }
        let _ = depth;
        let _ = doc;
        // Текст основного заголовка — в верхний регистр.
        for s in main_spans.iter_mut() {
            if let Some(t) = s.get("t").and_then(|t| t.as_str()) {
                s["t"] = json!(t.to_uppercase());
            }
        }
        let mut spans = main_spans;
        spans.extend(sub_spans);
        if spans.is_empty() {
            return;
        }
        let mut p = json!({ "k": "p", "spans": spans, "title": 1 });
        if let Some(bg) = cst.bg {
            p["bg"] = json!(format!("#{:06x}", bg));
        }
        if let Some(ac) = cst.accent {
            p["ac"] = json!(format!("#{:06x}", ac));
        }
        if cst.pad > 0.0 {
            p["pad"] = json!(cst.pad);
        }
        if cst.radius > 0.0 {
            p["r"] = json!(cst.radius);
        }
        if let Some(mt) = cst.mt.or(para.mt) {
            p["mt"] = json!(mt);
        }
        if let Some(mb) = para.mb {
            p["mb"] = json!(mb);
        }
        self.builder.push_block(p);
    }

    #[allow(clippy::too_many_arguments)]
    fn collect_inline(
        &self,
        id: usize,
        ctx: &Ctx,
        main: &mut Vec<Value>,
        sub: &mut Vec<Value>,
        sub_style: &TextStyle,
        title_link: &Option<Value>,
        depth: u32,
    ) {
        if depth > 10 {
            return;
        }
        let doc = self.doc;
        let node = &doc.nodes[id];
        if node.tag == "#text" {
            let text = collapse_ws(&node.text);
            if text.is_empty() {
                return;
            }
            let mut st = ctx.style.clone();
            if let Some(c) = parse_inline_color(node, &doc.nodes[id]) {
                st.color = c;
            }
            let t = text.trim();
            let t = if !main.is_empty() && node.text.starts_with(char::is_whitespace) {
                format!(" {t}")
            } else {
                t.to_string()
            };
            let mut span = json!({ "t": t, "c": format!("#{:06x}", st.color) });
            if st.bold {
                span["b"] = json!(1);
            }
            if let Some(link) = title_link.clone() {
                span["act"] = link;
            }
            main.push(span);
            return;
        }
        if node.tag == "a" {
            let mut st = sub_style.clone();
            if let Some(c) = parse_inline_color(node, node) {
                st.color = c;
            }
            let mut act = node
                .attr("href")
                .and_then(|h| link_action(h, &self.builder.origin, &self.builder.instance));
            if act.is_none() {
                if let Some(onclick) = node.attr("onclick") {
                    act = classify_js(onclick, &self.builder.page);
                }
            }
            let mut buf = String::new();
            fn text_of(doc: &Document, id: usize, buf: &mut String, depth: usize) {
                if depth > 8 {
                    return;
                }
                let n = &doc.nodes[id];
                if n.tag == "#text" {
                    buf.push_str(&n.text);
                } else if !SKIP_TAGS.contains(&n.tag.as_str()) {
                    for &c in &n.children {
                        text_of(doc, c, buf, depth + 1);
                    }
                }
            }
            text_of(doc, id, &mut buf, 0);
            let t = buf.split_whitespace().collect::<Vec<_>>().join(" ");
            if t.is_empty() {
                return;
            }
            let mut span = json!({ "t": t, "c": format!("#{:06x}", st.color), "u": 1, "sz": st.size });
            if let Some(act) = act.or_else(|| title_link.clone()) {
                span["act"] = act;
            }
            sub.push(span);
            return;
        }
        if node.tag == "b" || node.tag == "strong" {
            let mut st = ctx.style.clone();
            st.bold = true;
            let mut buf = String::new();
            fn text_of(doc: &Document, id: usize, buf: &mut String, depth: usize) {
                if depth > 8 {
                    return;
                }
                let n = &doc.nodes[id];
                if n.tag == "#text" {
                    buf.push_str(&n.text);
                } else if !SKIP_TAGS.contains(&n.tag.as_str()) {
                    for &c in &n.children {
                        text_of(doc, c, buf, depth + 1);
                    }
                }
            }
            text_of(doc, id, &mut buf, 0);
            let t = buf.split_whitespace().collect::<Vec<_>>().join(" ");
            if t.is_empty() {
                return;
            }
            let mut span = json!({ "t": t, "c": format!("#{:06x}", st.color), "b": 1 });
            if let Some(link) = title_link.clone() {
                span["act"] = link;
            }
            main.push(span);
            return;
        }
        for &c in &node.children {
            self.collect_inline(c, ctx, main, sub, sub_style, title_link, depth + 1);
        }
    }
}

fn parse_inline_color(node: &Node, _any: &Node) -> Option<u32> {
    let style = node.attr("style")?;
    for (k, v) in parse_style_attr(style) {
        if k == "color" {
            let c = parse_color(&v)?;
            return Some(if luminance(c) < 0.42 { 0x66d3f0 } else { c });
        }
    }
    None
}

/// Схлопывает повторяющиеся пробелы/переводы строк в один пробел.
pub fn collapse_ws(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut prev_space = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    out
}

/// Относительная яркость цвета 0..1.
fn luminance(c: u32) -> f32 {
    let r = ((c >> 16) & 255) as f32 / 255.0;
    let g = ((c >> 8) & 255) as f32 / 255.0;
    let b = (c & 255) as f32 / 255.0;
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Утилита для страниц: экранирование текста.
pub fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Классификатор действий (onclick / onsubmit) → команды ядра для нативного UI
// ---------------------------------------------------------------------------

/// Превращает JS-обработчик сайта в команду для нативного слоя.
/// Поддерживаются: поиск (checkMobileSearch), чат (switchRoom, goLogin,
/// sendMessage, chatLogout, applyNick, mention), софт (switchStore, setCat,
/// setPlat, doSoftSearch, gotoPage), главная (changeWeatherCity).
pub fn classify_js(js: &str, page: &str) -> Option<Value> {
    let j = js.trim();
    if j.is_empty() {
        return None;
    }
    let low = j.to_ascii_lowercase();
    // 1. Поиск на главной: checkMobileSearch(this)
    if low.contains("checkmobilesearch") {
        return Some(json!({ "op": "search_home", "q": "mq" }));
    }
    // 2. Софт
    if let Some(name) = js_string_arg(j, "switchStore") {
        return Some(json!({ "op": "soft_store", "store": name }));
    }
    if let Some(code) = js_string_arg(j, "setCat") {
        return Some(json!({ "op": "soft_cat", "cat": code }));
    }
    if let Some(code) = js_string_arg(j, "setPlat") {
        return Some(json!({ "op": "soft_plat", "plat": code }));
    }
    if low.starts_with("doSoftSearch") || low.contains("return dosoftsearch") {
        return Some(json!({ "op": "soft_search", "q": "softQ" }));
    }
    if let Some(n) = js_number_arg(j, "gotoPage") {
        return Some(json!({ "op": "soft_page", "page": n }));
    }
    // 3. Главная
    if low.contains("changeweathercity") {
        return Some(json!({ "op": "weather_city" }));
    }
    // 4. Чат
    if let Some(room) = js_string_arg(j, "switchRoom") {
        return Some(json!({ "op": "chat_room", "room": room }));
    }
    if low.contains("chatlogout") {
        return Some(json!({ "op": "chat_logout" }));
    }
    if low.contains("sendmessage") {
        return Some(json!({ "op": "chat_send" }));
    }
    if low.contains("applynick") {
        return Some(json!({ "op": "chat_nick" }));
    }
    if low.contains("dologin") {
        return Some(json!({ "op": "account_login" }));
    }
    if low.contains("doreg") {
        return Some(json!({ "op": "account_register" }));
    }
    if low.contains("gologin") {
        let tab = if js.contains("'reg'") || js.contains("\"reg\"") { "reg" } else { "login" };
        return Some(json!({ "op": "chat_login", "tab": tab }));
    }
    if let Some(nick) = js_string_arg(j, "mention") {
        return Some(json!({ "op": "chat_mention", "nick": nick }));
    }
    if low.contains("smiley") || low.contains("insertsmiley") || low.contains("smile") {
        if let Some(sm) = js_string_arg(j, "insertSmiley") {
            return Some(json!({ "op": "chat_smiley", "smiley": sm }));
        }
        return Some(json!({ "op": "chat_smiley_button" }));
    }
    // 5. Вкладки поиска: tab=...
    if page == "search" {
        if let Some(tab) = js_string_arg(j, "searchTab") {
            return Some(json!({ "op": "search_tab", "tab": tab }));
        }
    }
    let _ = page;
    None
}

/// Достаёт первый строковый аргумент вызова `name('arg')` / `name("arg")`.
fn js_string_arg(js: &str, name: &str) -> Option<String> {
    let idx = js.find(name)?;
    let rest = &js[idx + name.len()..];
    let open = rest.find('(')?;
    let after = rest[open + 1..].trim_start();
    let quote = after.chars().next()?;
    if quote != '\'' && quote != '"' {
        return None;
    }
    let inner = &after[1..];
    let end = inner.find(quote)?;
    Some(inner[..end].to_string())
}

/// Достаёт первый числовой аргумент вызова `name(123)`.
fn js_number_arg(js: &str, name: &str) -> Option<i64> {
    let idx = js.find(name)?;
    let rest = &js[idx + name.len()..];
    let open = rest.find('(')?;
    let after = rest[open + 1..].trim_start();
    let mut num = String::new();
    for ch in after.chars() {
        if ch.is_ascii_digit() {
            num.push(ch);
        } else {
            break;
        }
    }
    num.parse().ok()
}

/// Описание мягкого сообщения для нативного UI (вместо веб-страницы).
pub fn message_page(title: &str, text: &str, origin: &str, instance: &str, version: &str) -> Value {
    json!({
        "ok": true,
        "title": title,
        "url": format!("{instance}/m.html"),
        "html": format!(
            "<html><body><div class=\"m-sec-title\">{}</div><div class=\"about-text\"><p>{}</p></div></body></html>",
            esc(title),
            esc(text)
        ),
        "origin": origin,
        "version": version,
    })
}

/// Заглушка страницы ошибки в виде HTML (используется, если нативный рендерер
/// получает ответ сети с ошибкой).
pub fn error_html(title: &str, message: &str, detail: &str, version: &str) -> String {
    format!(
        "<html><body><div class=\"page-title\">{}</div><div class=\"about-text\"><p>{}</p><p class=\"hint\">{}</p><p class=\"hint\">Soap {} · {}</p></div></body></html>",
        esc(title),
        esc(message),
        esc(detail),
        esc(version),
        esc(&format!("https://soap.ynd.su"))
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nested_html_and_auto_closes() {
        let doc = parse_html("<div><p>один<p>два</div><ul><li>a<li>b</ul>");
        // document > div > (p один, p два), ul > (li a, li b)
        let root = &doc.nodes[0];
        let tags: Vec<&str> = root.children.iter().map(|&c| doc.nodes[c].tag.as_str()).collect();
        assert_eq!(tags, vec!["div", "ul"]);
        let div = &doc.nodes[root.children[0]];
        assert_eq!(div.children.len(), 2);
        assert_eq!(doc.nodes[div.children[0]].tag, "p");
        assert_eq!(doc.nodes[div.children[1]].tag, "p");
        let ul = &doc.nodes[root.children[1]];
        assert_eq!(ul.children.len(), 2);
    }

    #[test]
    fn decodes_entities_and_skips_scripts() {
        let doc = parse_html("<p>a &amp; b &laquo;c&raquo; &#8212; d</p><script>var x = '<p>no</p>';</script><p>ok</p>");
        let mut texts = Vec::new();
        for n in &doc.nodes {
            if n.tag == "#text" && !n.parent.map(|p| doc.nodes[p].tag == "script").unwrap_or(false) {
                texts.push(n.text.clone());
            }
        }
        assert!(texts.iter().any(|t| t.contains("a & b «c» — d")), "texts: {texts:?}");
        assert!(!texts.iter().any(|t| t.contains("var x")), "скрипты не попадают в текст");
    }

    #[test]
    fn parse_colors_variants() {
        assert_eq!(parse_color("#fff"), Some(0xffffff));
        assert_eq!(parse_color("#33b5e5"), Some(0x33b5e5));
        assert_eq!(parse_color("#ccff8800"), Some(0xff8800));
        assert_eq!(parse_color("rgb(51, 181, 229)"), Some(0x33b5e5));
        assert_eq!(parse_color("red"), Some(0xff0000));
        assert_eq!(parse_color("nonsense"), None);
    }

    #[test]
    fn parse_style_attribute() {
        let v = parse_style_attr("color: #00468c; font-weight: bold; margin:0");
        assert_eq!(v[0], ("color".into(), "#00468c".into()));
        assert_eq!(v[1], ("font-weight".into(), "bold".into()));
        assert_eq!(v[2], ("margin".into(), "0".into()));
    }

    #[test]
    fn link_action_rewrites_local_and_external() {
        let act = link_action("/chat.html", "http://127.0.0.1:41234", "https://soap.ynd.su").unwrap();
        assert_eq!(act["go"], "https://soap.ynd.su/chat.html");
        let act = link_action("http://127.0.0.1:41234/m.html", "http://127.0.0.1:41234", "https://soap.ynd.su").unwrap();
        assert_eq!(act["go"], "https://soap.ynd.su/m.html");
        let act = link_action("https://habr.com/", "http://127.0.0.1:41234", "https://soap.ynd.su").unwrap();
        assert_eq!(act["go"], "https://habr.com/");
        assert!(link_action("#", "x", "y").is_none());
        assert!(link_action("javascript:void(0)", "x", "y").is_none());
    }

    #[test]
    fn extracts_paragraphs_and_styled_blocks() {
        let html = r#"<html><body>
            <div class="page-title">Заголовок страницы</div>
            <div class="about-text"><p>Первый <b>жирный</b> абзац со <a href="https://example.org/">ссылкой</a>.</p><p style="color: #00468c">Синий текст</p></div>
            <div class="faq-section"><h3>Вопрос?</h3><div class="faq-answer">Ответ.</div></div>
        </body></html>"#;
        let doc = parse_html(html);
        let ex = Extractor::new(&doc, "http://127.0.0.1:41234", "https://soap.ynd.su", "about");
        let blocks = ex.run();
        let begin = blocks.iter().find(|b| b["k"] == "begin").expect("карточка about-text");
        assert_eq!(begin["bg"], "#141b23");
        let end = blocks.iter().find(|b| b["k"] == "end").expect("закрытие карточки");
        let _ = end;
        let paras: Vec<&Value> = blocks.iter().filter(|b| b["k"] == "p").collect();
        assert!(paras.len() >= 3, "ожидаются абзацы: {paras:?}");
        // Ищем абзац «Первый жирный абзац со ссылкой.»
        let first = paras
            .iter()
            .find(|p| p["spans"].as_array().map(|a| a.iter().any(|s| s["t"].as_str().unwrap_or("").contains("Первый"))).unwrap_or(false))
            .expect("абзац «Первый …»");
        let spans = first["spans"].as_array().unwrap();
        let joined: String = spans.iter().filter_map(|s| s["t"].as_str()).collect::<Vec<_>>().join("|");
        assert!(joined.contains("Первый"), "joined: {joined}");
        assert!(spans.iter().any(|s| s["b"] == 1 && s["t"].as_str().unwrap_or("").contains("жирный")));
        assert!(spans.iter().any(|s| s["u"] == 1 && s["act"]["go"] == "https://example.org/"));
        // Синий инлайн-цвет заменён на Holo-акцент.
        let blue = paras.iter().find(|p| p["spans"][0]["t"].as_str().unwrap_or("").contains("Синий")).unwrap();
        assert_eq!(blue["spans"][0]["c"], "#66d3f0");
        // Заголовок FAQ — бирюзовый жирный.
        let faq = paras.iter().find(|p| p["spans"][0]["t"].as_str().unwrap_or("").contains("Вопрос")).unwrap();
        assert_eq!(faq["spans"][0]["b"], 1);
        assert_eq!(faq["spans"][0]["c"], "#66d3f0");
    }

    #[test]
    fn section_title_keeps_sublink_inline() {
        let html = r##"<div class="m-sec-title">Погода <span>(Москва)</span> <a class="m-sec-sublink" href="#" onclick="changeWeatherCity()">сменить город</a></div>"##;
        let doc = parse_html(html);
        let ex = Extractor::new(&doc, "http://127.0.0.1:41234", "https://soap.ynd.su", "home");
        let blocks = ex.run();
        let title = blocks.iter().find(|b| b["title"] == 1).expect("заголовок секции");
        let spans = title["spans"].as_array().unwrap();
        let texts: Vec<&str> = spans.iter().filter_map(|s| s["t"].as_str()).collect();
        assert_eq!(texts[0], "ПОГОДА");
        assert!(texts.iter().any(|t| t.contains("сменить город")), "texts: {texts:?}");
        assert_eq!(title["bg"], "#16202b");
        assert_eq!(title["ac"], "#33b5e5");
    }

    #[test]
    fn form_inputs_and_buttons_become_spans() {
        let html = r#"<form onsubmit="return checkMobileSearch(this);"><input type="text" name="q" id="mq" placeholder="Поиск в Интернете"><input type="submit" value="Найти"></form>"#;
        let doc = parse_html(html);
        let ex = Extractor::new(&doc, "http://127.0.0.1:41234", "https://soap.ynd.su", "home");
        let blocks = ex.run();
        let p = blocks.iter().find(|b| b["k"] == "p").unwrap();
        let spans = p["spans"].as_array().unwrap();
        assert!(spans.iter().any(|s| s["in"] == "mq" && s["ph"] == "Поиск в Интернете"));
        assert!(spans.iter().any(|s| s["btn"] == "Найти" && s["submit"].as_str().unwrap_or("").contains("checkMobileSearch")));
    }
}
