use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc;

use tao::{
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize, Position, Size},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    window::{Fullscreen, Window, WindowBuilder},
};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2Environment,
    ICoreWebView2EnvironmentOptions,
};
use webview2_com::CreateCoreWebView2EnvironmentCompletedHandler;
use windows::core::{HSTRING, PCWSTR};
use wry::{
    MemoryUsageLevel, NewWindowResponse, Rect, Theme, WebView, WebViewBuilder,
    WebViewBuilderExtWindows, WebViewExtWindows,
};

/// Bir sahifada bir vaqtda faol bo'ladigan oynalar soni.
/// Qolgan slotlar (sahifalar) faqat URL sifatida saqlanadi va sahifa
/// ochilganda yaratiladi — shu hisobiga 10, 20, 30+ oyna ham qotmaydi.
const PER_PAGE: usize = 8;
const TOOLBAR_H: f64 = 112.0; // logical piksel

#[derive(Debug)]
enum UserEvent {
    Cmd(String),
    ApplyQuality,
    /// Slotdagi akkaunt holati: (slot indeksi, kirganmi, nom/email, sahifa sarlavhasi)
    Account(usize, bool, String, String),
}

/// Faol (yaratilgan) oyna. WebView2 umumiy muhitda ishlaydi,
/// lekin har bir slot alohida profil nomiga ega (alohida Google akkaunt).
struct SlotRuntime {
    webview: WebView,
}

struct App {
    urls: Vec<Option<String>>,            // slot indeksi -> URL (bo'sh = None)
    runtime: HashMap<usize, SlotRuntime>, // faol oynalar (sahifa almashganda yopilmaydi)
    page: usize,                          // joriy sahifa (0-based)
    cols: String,                         // "auto" | "2" | "3" | "4"
    focused: Option<usize>,               // kattalashtirilgan slot indeksi
    pinned: bool,
    fullscreen: bool,
    quality: String,                      // kichik oynalar sifati: tiny|small|medium|large|hd720|hd1080
    accounts: HashMap<usize, String>,     // slot indeksi -> ulangan Google akkaunt (nom/email)
    titles: HashMap<usize, String>,       // slot indeksi -> YouTube sahifa sarlavhasi
    all_paused: bool,                     // "barchasini pauza" tugmasi holati
    env: ICoreWebView2Environment,        // barcha oynalar uchun bitta umumiy WebView2 muhiti
    low_mem: HashSet<usize>,              // xotirasi "Low" rejimga o'tkazilgan (yashirin) slotlar
    proxy: EventLoopProxy<UserEvent>,     // sifat sozlash uchun kechiktirilgan vazifalar
}

impl App {
    fn new(proxy: EventLoopProxy<UserEvent>, env: ICoreWebView2Environment) -> Self {
        App {
            urls: Vec::new(),
            runtime: HashMap::new(),
            page: 0,
            cols: "auto".to_string(),
            focused: None,
            pinned: false,
            fullscreen: false,
            quality: "small".to_string(), // standart: 240p
            accounts: HashMap::new(),
            titles: HashMap::new(),
            all_paused: false,
            env,
            low_mem: HashSet::new(),
            proxy,
        }
    }

    /// Sahifa yuklangach video sifatini qayta sozlash uchun bir necha marta signal yuboramiz.
    fn schedule_quality(&self) {
        for ms in [3000u64, 7000, 13000] {
            let p = self.proxy.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(ms));
                let _ = p.send_event(UserEvent::ApplyQuality);
            });
        }
    }

    fn pages(&self) -> usize {
        ((self.urls.len() + PER_PAGE - 1) / PER_PAGE).max(1)
    }

    fn page_bounds(&self, page: usize) -> (usize, usize) {
        let start = page * PER_PAGE;
        let end = (start + PER_PAGE).min(self.urls.len());
        (start, end)
    }

    fn slot_url(&self, idx: usize) -> Option<&str> {
        self.urls.get(idx).and_then(|u| u.as_deref())
    }

    fn filled_count(&self) -> usize {
        self.urls.iter().filter(|u| u.is_some()).count()
    }
}

fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn load_launcher_html() -> String {
    let p = exe_dir().join("launcher.html");
    if let Ok(s) = fs::read_to_string(&p) {
        return s;
    }
    include_str!("../../launcher.html").to_string()
}

fn rect(x: i32, y: i32, w: u32, h: u32) -> Rect {
    Rect {
        position: Position::Physical(PhysicalPosition::new(x, y)),
        size: Size::Physical(PhysicalSize::new(w, h)),
    }
}

fn open_in_browser(url: &str) {
    let _ = std::process::Command::new("cmd")
        .args(["/c", "start", "", url])
        .spawn();
}

/* ---------- kiritilgan matnni YouTube manziliga aylantirish ---------- */

fn percent_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

fn normalize_input(raw: &str) -> String {
    let raw = raw.trim();
    if raw.is_empty() {
        return String::new();
    }
    // 11 belgili to'g'ridan-to'g'ri video ID
    if raw.len() == 11 && raw.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return format!("https://www.youtube.com/watch?v={}", raw);
    }

    let candidate = if raw.starts_with("http://") || raw.starts_with("https://") {
        raw.to_string()
    } else {
        format!("https://{}", raw)
    };

    if let Ok(u) = url::Url::parse(&candidate) {
        if let Some(host) = u.host_str() {
            let host = host.trim_start_matches("www.").to_ascii_lowercase();
            if host == "youtu.be" {
                let id = u.path().trim_start_matches('/').split('/').next().unwrap_or("");
                if id.len() >= 11 {
                    return format!("https://www.youtube.com/watch?v={}", &id[..11]);
                }
            }
            if host.ends_with("youtube.com") || host == "youtube-nocookie.com" {
                // shorts / live / embed / v -> oddiy watch sahifasi
                for prefix in ["/shorts/", "/live/", "/embed/", "/v/"] {
                    if let Some(rest) = u.path().strip_prefix(prefix) {
                        let id = rest.split('/').next().unwrap_or("");
                        if id.len() >= 11 {
                            return format!("https://www.youtube.com/watch?v={}", &id[..11]);
                        }
                    }
                }
                if u.path() == "/watch" {
                    if let Some(v) = u.query_pairs().find(|(k, _)| k == "v").map(|(_, v)| v.into_owned()) {
                        return format!("https://www.youtube.com/watch?v={}", v);
                    }
                }
                // playlist va boshqa youtube sahifalari — o'z holida
                return u.to_string();
            }
            // boshqa sayt havolasi — o'z holida ochiladi
            return u.to_string();
        }
    }

    // URL emas — YouTube qidiruv sifatida ochamiz
    format!(
        "https://www.youtube.com/results?search_query={}",
        percent_encode(raw)
    )
}

/* ---------- sozlamalarni saqlash (slots.json) ---------- */

fn config_path() -> PathBuf {
    exe_dir().join("slots.json")
}

fn load_config(app: &mut App) {
    if let Ok(s) = fs::read_to_string(config_path()) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&s) {
            if let Some(c) = v.get("cols").and_then(|c| c.as_str()) {
                if matches!(c, "auto" | "2" | "3" | "4") {
                    app.cols = c.to_string();
                }
            }
            if let Some(p) = v.get("page").and_then(|p| p.as_u64()) {
                app.page = p as usize;
            }
            if let Some(q) = v.get("quality").and_then(|q| q.as_str()) {
                if is_valid_quality(q) {
                    app.quality = q.to_string();
                }
            }
            if let Some(arr) = v.get("slots").and_then(|a| a.as_array()) {
                app.urls = arr
                    .iter()
                    .map(|item| item.as_str().map(|s| s.to_string()))
                    .collect();
                // oxiridagi bo'sh slotlarni tashlaymiz
                while matches!(app.urls.last(), Some(None)) {
                    app.urls.pop();
                }
            }
            if let Some(acc) = v.get("accounts").and_then(|a| a.as_object()) {
                for (k, val) in acc.iter() {
                    if let (Ok(idx), Some(label)) = (k.parse::<usize>(), val.as_str()) {
                        if !label.is_empty() {
                            app.accounts.insert(idx, label.to_string());
                        }
                    }
                }
            }
        }
    }
    let maxp = app.pages().saturating_sub(1);
    if app.page > maxp {
        app.page = maxp;
    }
}

fn save_config(app: &App) {
    let slots: Vec<serde_json::Value> = app
        .urls
        .iter()
        .map(|u| match u {
            Some(u) => serde_json::Value::String(u.clone()),
            None => serde_json::Value::Null,
        })
        .collect();
    let mut accounts = serde_json::Map::new();
    for (idx, label) in app.accounts.iter() {
        accounts.insert((idx + 1).to_string(), serde_json::Value::String(label.clone()));
    }
    let v = serde_json::json!({
        "cols": app.cols,
        "page": app.page,
        "quality": app.quality,
        "slots": slots,
        "accounts": accounts
    });
    let _ = fs::write(config_path(), v.to_string());
}

fn is_valid_quality(q: &str) -> bool {
    matches!(q, "tiny" | "small" | "medium" | "large" | "hd720" | "hd1080")
}

fn quality_label(q: &str) -> &'static str {
    match q {
        "tiny" => "144p",
        "small" => "240p",
        "medium" => "360p",
        "large" => "480p",
        "hd720" => "720p",
        "hd1080" => "1080p",
        _ => "240p",
    }
}

/* ---------- launcher paneli bilan aloqa ---------- */

fn sync_ui(toolbar: &WebView, app: &App) {
    let start = app.page * PER_PAGE;
    let mut slots = Vec::new();
    for j in 0..PER_PAGE {
        let idx = start + j;
        let url = app.slot_url(idx);
        slots.push(serde_json::json!({
            "n": idx + 1,
            "url": url,
            "focused": app.focused == Some(idx),
            "account": app.accounts.get(&idx),
            "title": app.titles.get(&idx),
        }));
    }
    let state = serde_json::json!({
        "page": app.page + 1,
        "pages": app.pages(),
        "slots": slots,
        "cols": app.cols,
        "pinned": app.pinned,
        "total": app.filled_count(),
        "quality": app.quality,
        "paused": app.all_paused,
    });
    let js = format!("window.__state && window.__state({});", state);
    let _ = toolbar.evaluate_script(&js);
}

fn toast_ui(toolbar: &WebView, msg: &str) {
    if let Ok(js_msg) = serde_json::to_string(msg) {
        let js = format!("window.__toast && window.__toast({});", js_msg);
        let _ = toolbar.evaluate_script(&js);
    }
}

/* ---------- umumiy WebView2 muhiti (bitta browser/GPU/network process) ---------- */

fn create_shared_environment() -> Result<ICoreWebView2Environment, String> {
    let data_dir = exe_dir().join("profiles").join("shared");
    let _ = fs::create_dir_all(&data_dir);

    let (tx, rx) = mpsc::channel::<Result<ICoreWebView2Environment, webview2_com::Error>>();
    let options = webview2_com::CoreWebView2EnvironmentOptions::default();
    // - autoplay: 5-30 oyna o'zi ijro etishi uchun
    // - GPU: video dekodlash va chizishni videokartaga yuklash (CPU yengillashadi)
    // - disk kesh: 512 MB kesh SSD/diskka yoziladi, RAM kamroq band bo'ladi
    let args = concat!(
        "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection ",
        "--autoplay-policy=no-user-gesture-required ",
        "--enable-gpu-rasterization ",
        "--enable-zero-copy ",
        "--ignore-gpu-blocklist ",
        "--disk-cache-size=536870912"
    );
    unsafe {
        options.set_additional_browser_arguments(args.to_string());
        CreateCoreWebView2EnvironmentWithOptions(
            PCWSTR::null(),
            &HSTRING::from(data_dir.as_path()),
            &ICoreWebView2EnvironmentOptions::from(options),
            &CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
                move |error_code, environment| {
                    let result = (|| -> Result<ICoreWebView2Environment, webview2_com::Error> {
                        error_code?;
                        environment.ok_or_else(|| {
                            webview2_com::Error::WindowsError(windows::core::Error::new(
                                windows::core::HRESULT(0x80004003u32 as i32),
                                "WebView2 muhiti yaratilmadi",
                            ))
                        })
                    })();
                    let _ = tx.send(result);
                    Ok(())
                },
            )),
        )
        .map_err(|e| e.to_string())?;
    }
    let inner = webview2_com::wait_with_pump(rx).map_err(|e| e.to_string())?;
    inner.map_err(|e| e.to_string())
}

/* ---------- oyna (slot) yaratish ---------- */

fn create_slot(
    window: &Window,
    env: &ICoreWebView2Environment,
    idx: usize,
    url: &str,
) -> Result<SlotRuntime, String> {
    // Bitta umumiy environment + har bir slot uchun alohida profil nomi:
    //   - browser, GPU, network processlar BIR MARTA ishlaydi (xotira tejaladi)
    //   - cookie/localStorage/profile esa slot bo'yicha alohida (har birida o'z akkaunt)
    let wv = WebViewBuilder::new()
        .with_environment(env.clone())
        .with_profile_name(format!("slot-{}", idx + 1))
        .with_url(url)
        .with_autoplay(true)
        .with_theme(Theme::Dark)
        .with_background_color((0, 0, 0, 255))
        .with_bounds(rect(0, 0, 16, 16))
        .with_new_window_req_handler(|url, _features| {
            if url.starts_with("http://") || url.starts_with("https://") {
                open_in_browser(&url);
            }
            NewWindowResponse::Deny
        })
        .build_as_child(window)
        .map_err(|e| e.to_string())?;

    Ok(SlotRuntime { webview: wv })
}

/// Joriy sahifadagi hali yaratilmagan slotlarni yaratadi.
/// Muhim: boshqa sahifalardagi oynalar YOPILMAYDI — ular ishlab turaveradi
/// (faqat ko'rinmas bo'ladi). Oyna faqat foydalanuvchi ✕ bosganda yopiladi.
fn ensure_page_created(window: &Window, app: &mut App) {
    let (start, end) = app.page_bounds(app.page);

    // URL olib tashlangan bo'lsa (xavfsizlik uchun) — tozalab qo'yamiz
    let keys: Vec<usize> = app.runtime.keys().cloned().collect();
    for k in keys {
        if !matches!(app.urls.get(k), Some(Some(_))) {
            if let Some(rt) = app.runtime.remove(&k) {
                drop(rt);
            }
        }
    }

    // Sahifadagi hali yaratilmagan oynalarni yaratamiz
    for i in start..end {
        if let Some(Some(url)) = app.urls.get(i).cloned() {
            if !app.runtime.contains_key(&i) {
                match create_slot(window, &app.env, i, &url) {
                    Ok(rt) => {
                        app.runtime.insert(i, rt);
                    }
                    Err(e) => eprintln!("slot {} ochilmadi: {}", i + 1, e),
                }
            }
        }
    }
}

/* ---------- videolarni pauza/resume qilish (fokus rejimi optimizatsiyasi) ---------- */

const JS_PAUSE: &str = "(function(){document.querySelectorAll('video').forEach(function(v){if(!v.paused){v.setAttribute('data-ytg-was','1');try{v.pause();}catch(e){}}});})();";
const JS_RESUME: &str = "(function(){document.querySelectorAll('video').forEach(function(v){if(v.getAttribute('data-ytg-was')==='1'){v.removeAttribute('data-ytg-was');try{var p=v.play();if(p&&p.catch)p.catch(function(){});}catch(e){}}});})();";

// Kattalashtirilgan (fokus) oynada — maksimal sifat
const JS_QUALITY_HIGH: &str = "(function(){var p=document.getElementById('movie_player');if(p&&p.setPlaybackQualityRange){try{p.setPlaybackQualityRange('highres');p.setPlaybackQuality('hd1080');}catch(e){}}})();";

/// Kichik oynalar uchun sifat cheklovi (strim va oddiy videolar uchun bir xil ishlaydi).
fn js_quality_for(q: &str) -> String {
    format!(
        "(function(){{var p=document.getElementById('movie_player');if(p&&p.setPlaybackQualityRange){{try{{p.setPlaybackQualityRange('{q}');p.setPlaybackQuality('{q}');}}catch(e){{}}}}}})();",
        q = q
    )
}

fn apply_quality(app: &App) {
    let low_js = js_quality_for(&app.quality);
    for (&i, rt) in app.runtime.iter() {
        let js: &str = if app.focused == Some(i) {
            JS_QUALITY_HIGH
        } else {
            &low_js
        };
        let _ = rt.webview.evaluate_script(js);
    }
}

/* ---------- akkauntni aniqlash (launcherda ko'rsatish va eslab qolish) ---------- */

const JS_ACCOUNT: &str = "(function(){try{var logged=false;try{logged=!!(window.ytcfg&&window.ytcfg.get&&window.ytcfg.get('LOGGED_IN'));}catch(e){}var label='';var b=document.getElementById('avatar-btn');if(b){label=b.getAttribute('aria-label')||b.title||'';}if(!label){var img=document.querySelector('ytd-topbar-menu-button-renderer img');if(img){label=img.getAttribute('alt')||'';}}if(!label){var m=document.querySelector('ytd-topbar-menu-button-renderer');if(m){label=m.getAttribute('aria-label')||'';}}if(label){logged=true;}var title='';try{title=document.title||'';}catch(e){}return {logged:logged,label:label,title:title};}catch(e){return {logged:false,label:'',title:''};}})()";

fn check_accounts(app: &App) {
    for (&i, rt) in app.runtime.iter() {
        let proxy = app.proxy.clone();
        let _ = rt.webview.evaluate_script_with_callback(JS_ACCOUNT, move |res| {
            let v: serde_json::Value = serde_json::from_str(&res).unwrap_or(serde_json::Value::Null);
            let logged = v.get("logged").and_then(|b| b.as_bool()).unwrap_or(false);
            let label = v
                .get("label")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_string();
            let title = v
                .get("title")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_string();
            let _ = proxy.send_event(UserEvent::Account(i, logged, label, title));
        });
    }
}

/// Akkaunt va sarlavha holati yangilanganda: xotirada saqlaymiz, slots.json ga yozamiz.
fn handle_account(
    app: &mut App,
    toolbar: &WebView,
    idx: usize,
    logged: bool,
    label: String,
    title: String,
) {
    let new_label = if logged {
        let mut l = label.trim().to_string();
        if let Some(rest) = l.strip_prefix("Google Account:") {
            l = rest.trim().to_string();
        }
        if l.is_empty() {
            "YouTube akkaunt".to_string()
        } else {
            l
        }
    } else {
        String::new()
    };

    let mut changed = if new_label.is_empty() {
        app.accounts.remove(&idx).is_some()
    } else if app.accounts.get(&idx).map(|s| s.as_str()) != Some(new_label.as_str()) {
        app.accounts.insert(idx, new_label);
        true
    } else {
        false
    };

    let title = title.trim().to_string();
    if !title.is_empty() {
        if app.titles.get(&idx).map(|s| s.as_str()) != Some(title.as_str()) {
            app.titles.insert(idx, title);
            changed = true;
        }
    }

    if changed {
        save_config(app);
        sync_ui(toolbar, app);
    }
}

/// Fokusni bekor qiladi va avval pauza qilingan videolarni davom ettiradi.
fn clear_focus(app: &mut App) {
    if let Some(f) = app.focused.take() {
        for (&k, rt) in app.runtime.iter() {
            if k != f {
                let _ = rt.webview.evaluate_script(JS_RESUME);
            }
        }
    }
}

fn toggle_focus(app: &mut App, window: &Window, toolbar: &WebView, idx: usize) {
    if !app.runtime.contains_key(&idx) {
        return;
    }
    if app.focused == Some(idx) {
        clear_focus(app);
    } else {
        // Boshqa barcha oynalardagi videolarni pauza qilamiz — CPU/GPU yengillashadi
        let others: Vec<usize> = app
            .runtime
            .keys()
            .cloned()
            .filter(|&k| k != idx)
            .collect();
        for k in others {
            if let Some(rt) = app.runtime.get(&k) {
                let _ = rt.webview.evaluate_script(JS_PAUSE);
            }
        }
        app.focused = Some(idx);
    }
    apply_quality(app);
    relayout(window, toolbar, app);
    sync_ui(toolbar, app);
}

/* ---------- joylashuv (grid) ---------- */

fn auto_cols(n: usize) -> usize {
    match n {
        0 | 1 => 1,
        2 => 2,
        3 => 3,
        4 => 2,
        5 | 6 => 3,
        _ => 4,
    }
}

fn relayout(window: &Window, toolbar: &WebView, app: &mut App) {
    let size = window.inner_size();
    let sf = window.scale_factor();
    let tb = ((TOOLBAR_H * sf).round() as u32).min(size.height);
    // Launcher webview butun oynani qoplaydi — bo'sh joy ham doim qora bo'ladi
    // (oynalar esa uning ustiga, tb dan pastga joylashtiriladi).
    let _ = toolbar.set_bounds(rect(0, 0, size.width, size.height));

    let content_h = size.height.saturating_sub(tb);
    let (start, end) = app.page_bounds(app.page);
    let active: Vec<usize> = (start..end)
        .filter(|i| app.runtime.contains_key(i))
        .collect();

    // (slot, ko'rinadimi, bounds, xotira "Low" rejimdami)
    let mut actions: Vec<(usize, bool, Option<Rect>, bool)> = Vec::new();
    let in_focus = matches!(app.focused, Some(f) if active.contains(&f));

    if in_focus {
        let f = app.focused.unwrap();
        // Kattalashtirilgan rejim: faqat fokusdagi oyna ko'rinadi, qolganlari
        // yashiriladi va xotirasi "Low" rejimga o'tadi.
        for &i in app.runtime.keys() {
            if i == f {
                actions.push((i, true, Some(rect(0, tb as i32, size.width, content_h)), false));
            } else {
                actions.push((i, false, None, true));
            }
        }
    } else {
        // Boshqa sahifalardagi oynalar yopilmaydi — yashiriladi, ishlab turadi
        // va xotirasi "Low" rejimga o'tkaziladi.
        for &i in app.runtime.keys() {
            if i < start || i >= end {
                actions.push((i, false, None, true));
            }
        }
        let n = active.len();
        if n > 0 && content_h > 0 {
            let cols: usize = match app.cols.as_str() {
                "2" => 2,
                "3" => 3,
                "4" => 4,
                _ => auto_cols(n),
            };
            let cols = cols.min(n).max(1);
            let rows = (n + cols - 1) / cols;
            for (k, &i) in active.iter().enumerate() {
                let c = k % cols;
                let r = k / cols;
                let x0 = (size.width as usize * c / cols) as i32;
                let x1 = (size.width as usize * (c + 1) / cols) as i32;
                let y0 = tb as i32 + (content_h as usize * r / rows) as i32;
                let y1 = tb as i32 + (content_h as usize * (r + 1) / rows) as i32;
                actions.push((
                    i,
                    true,
                    Some(rect(x0, y0, (x1 - x0) as u32, (y1 - y0) as u32)),
                    false,
                ));
            }
        }
    }

    for (i, vis, bounds, low) in actions {
        if let Some(rt) = app.runtime.get(&i) {
            let _ = rt.webview.set_visible(vis);
            if let Some(b) = bounds {
                let _ = rt.webview.set_bounds(b);
            }
            let was_low = app.low_mem.contains(&i);
            if was_low != low {
                let _ = rt.webview.set_memory_usage_level(if low {
                    MemoryUsageLevel::Low
                } else {
                    MemoryUsageLevel::Normal
                });
                if low {
                    app.low_mem.insert(i);
                } else {
                    app.low_mem.remove(&i);
                }
            }
        }
    }
}

/* ---------- launcher buyruqlari ---------- */

fn handle_cmd(msg: &str, window: &Window, toolbar: &WebView, app: &mut App) {
    let msg = msg.trim();

    if let Some(rest) = msg.strip_prefix("add ") {
        let url = normalize_input(rest);
        if url.is_empty() {
            return;
        }
        // Birinchi bo'sh slot; bo'lmasa — yangi slot qo'shamiz (cheksiz)
        let idx = match app.urls.iter().position(|u| u.is_none()) {
            Some(i) => i,
            None => {
                app.urls.push(None);
                app.urls.len() - 1
            }
        };
        app.urls[idx] = Some(url);

        let target_page = idx / PER_PAGE;
        clear_focus(app);
        if target_page != app.page {
            app.page = target_page;
        }

        ensure_page_created(window, app);
        relayout(window, toolbar, app);
        save_config(app);
        sync_ui(toolbar, app);
        app.schedule_quality();
        toast_ui(
            toolbar,
            &format!("Oyna #{} ochildi — Google akkauntni shu oynada kiriting", idx + 1),
        );
    } else if let Some(rest) = msg.strip_prefix("remove ") {
        let n: usize = rest.trim().parse().unwrap_or(0);
        if n >= 1 {
            let idx = n - 1;
            if idx < app.urls.len() && app.urls[idx].is_some() {
                if app.focused == Some(idx) {
                    app.focused = None;
                    for (&k, rt) in app.runtime.iter() {
                        if k != idx {
                            let _ = rt.webview.evaluate_script(JS_RESUME);
                        }
                    }
                }
                if let Some(rt) = app.runtime.remove(&idx) {
                    drop(rt);
                }
                app.low_mem.remove(&idx);
                app.urls[idx] = None;
                while matches!(app.urls.last(), Some(None)) {
                    app.urls.pop();
                }
                let maxp = app.pages().saturating_sub(1);
                if app.page > maxp {
                    app.page = maxp;
                }
                ensure_page_created(window, app);
                relayout(window, toolbar, app);
                save_config(app);
                sync_ui(toolbar, app);
            }
        }
    } else if let Some(rest) = msg.strip_prefix("focus ") {
        let n: usize = rest.trim().parse().unwrap_or(0);
        if n >= 1 {
            toggle_focus(app, window, toolbar, n - 1);
        }
    } else if let Some(rest) = msg.strip_prefix("page ") {
        let p: usize = rest.trim().parse().unwrap_or(0);
        let maxp = app.pages().saturating_sub(1);
        let p = p.min(maxp);
        if p != app.page {
            clear_focus(app);
            app.all_paused = false;
            app.page = p;
            ensure_page_created(window, app);
            relayout(window, toolbar, app);
            save_config(app);
            sync_ui(toolbar, app);
            app.schedule_quality();
        }
    } else if let Some(rest) = msg.strip_prefix("cols ") {
        let v = rest.trim();
        if matches!(v, "auto" | "2" | "3" | "4") {
            app.cols = v.to_string();
            save_config(app);
            relayout(window, toolbar, app);
            sync_ui(toolbar, app);
        }
    } else if msg == "togglepause" {
        app.all_paused = !app.all_paused;
        let js = if app.all_paused { JS_PAUSE } else { JS_RESUME };
        let (start, end) = app.page_bounds(app.page);
        for i in start..end {
            if let Some(rt) = app.runtime.get(&i) {
                let _ = rt.webview.evaluate_script(js);
            }
        }
        sync_ui(toolbar, app);
        toast_ui(
            toolbar,
            if app.all_paused {
                "Joriy sahifadagi barcha videolar pauza qilindi"
            } else {
                "Joriy sahifadagi videolar davom ettirildi"
            },
        );
    } else if msg == "reload" {
        let (start, end) = app.page_bounds(app.page);
        let mut n = 0;
        for i in start..end {
            if let Some(rt) = app.runtime.get(&i) {
                let _ = rt.webview.reload();
                n += 1;
            }
        }
        app.schedule_quality();
        toast_ui(toolbar, &format!("{} oyna yangilanmoqda…", n));
    } else if let Some(rest) = msg.strip_prefix("quality ") {
        let q = rest.trim();
        if is_valid_quality(q) {
            app.quality = q.to_string();
            save_config(app);
            apply_quality(app);
            app.schedule_quality();
            sync_ui(toolbar, app);
            toast_ui(
                toolbar,
                &format!("Kichik oynalar sifati: {} (strim va videolar)", quality_label(q)),
            );
        }
    } else if msg == "pin" {
        app.pinned = !app.pinned;
        window.set_always_on_top(app.pinned);
        sync_ui(toolbar, app);
    } else if msg == "fullscreen" {
        app.fullscreen = !app.fullscreen;
        window.set_fullscreen(if app.fullscreen {
            Some(Fullscreen::Borderless(None))
        } else {
            None
        });
        sync_ui(toolbar, app);
    }
}

fn main() {
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();

    let window = WindowBuilder::new()
        .with_title("YouTube Ko'p Ekran — har oynada alohida Google akkaunt")
        .with_inner_size(LogicalSize::new(1440.0, 900.0))
        .with_min_inner_size(LogicalSize::new(800.0, 500.0))
        .build(&event_loop)
        .expect("Oynani yaratib bo'lmadi");

    // Barcha oynalar uchun BITTA umumiy WebView2 muhiti (xotira tejash)
    let env = create_shared_environment().expect("WebView2 muhitini yaratib bo'lmadi");

    let proxy = event_loop.create_proxy();
    let ipc_proxy = proxy.clone();
    let tick_proxy = proxy.clone();
    let mut app = App::new(proxy, env.clone());
    load_config(&mut app);

    // Har 20 sekundda sifat cheklovini qayta qo'llaymiz — reklama, yangi video yoki
    // strim qayta ulanganda YouTube sifatni "auto"ga qaytarib yuborishi mumkin.
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(20));
        if tick_proxy.send_event(UserEvent::ApplyQuality).is_err() {
            break;
        }
    });

    let launcher_html = load_launcher_html();
    let size = window.inner_size();

    let toolbar = WebViewBuilder::new()
        .with_environment(env.clone())
        .with_profile_name("launcher")
        .with_custom_protocol("ytapp".into(), move |_id, _req| {
            let body: Cow<'static, [u8]> = Cow::Owned(launcher_html.clone().into_bytes());
            http::Response::builder()
                .header("Content-Type", "text/html; charset=utf-8")
                .header("Cache-Control", "no-store")
                .body(body)
                .unwrap()
        })
        .with_url("ytapp://localhost/index.html")
        .with_ipc_handler(move |req| {
            let _ = ipc_proxy.send_event(UserEvent::Cmd(req.body().clone()));
        })
        .with_theme(Theme::Dark)
        .with_background_color((0, 0, 0, 255))
        .with_bounds(rect(0, 0, size.width, size.height))
        .build_as_child(&window)
        .expect("Launcher panelini yaratib bo'lmadi");

    // Joriy sahifadagi saqlangan oynalarni ochamiz; boshqa sahifalar
    // birinchi marta ochilganda yaratiladi va keyin doim ishlab turadi.
    ensure_page_created(&window, &mut app);
    // --all bayrog'i: barcha sahifalardagi oynalarni darhol yaratadi
    if std::env::args().any(|a| a == "--all") {
        let pages = app.pages();
        let cur = app.page;
        for p in 0..pages {
            app.page = p;
            ensure_page_created(&window, &mut app);
        }
        app.page = cur;
    }
    relayout(&window, &toolbar, &mut app);
    sync_ui(&toolbar, &app);
    app.schedule_quality();

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                *control_flow = ControlFlow::Exit;
            }
            Event::WindowEvent {
                event: WindowEvent::Resized(_),
                ..
            } => {
                relayout(&window, &toolbar, &mut app);
            }
            Event::UserEvent(UserEvent::Cmd(msg)) => {
                handle_cmd(&msg, &window, &toolbar, &mut app);
            }
            Event::UserEvent(UserEvent::ApplyQuality) => {
                apply_quality(&app);
                check_accounts(&app);
            }
            Event::UserEvent(UserEvent::Account(idx, logged, label, title)) => {
                handle_account(&mut app, &toolbar, idx, logged, label, title);
            }
            _ => {}
        }
    });
}
