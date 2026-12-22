use std::borrow::Cow;
use std::fs;
use std::path::PathBuf;

use tao::{
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize, Position, Size},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::{Fullscreen, Window, WindowBuilder},
};
use wry::{NewWindowResponse, Rect, WebContext, WebView, WebViewBuilder};

const SLOT_COUNT: usize = 8;
const TOOLBAR_H: f64 = 108.0; // logical piksel

#[derive(Debug)]
enum UserEvent {
    Cmd(String),
}

struct Slot {
    url: Option<String>,
    webview: Option<WebView>,
    context: Option<WebContext>, // WebView ishlashi uchun saqlanadi (alohida profil)
}

impl Slot {
    fn empty() -> Self {
        Slot { url: None, webview: None, context: None }
    }
}

struct App {
    slots: Vec<Slot>,
    cols: String, // "auto" | "2" | "3" | "4"
    focused: Option<usize>,
    pinned: bool,
    fullscreen: bool,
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
            if let Some(arr) = v.get("slots").and_then(|a| a.as_array()) {
                for (i, item) in arr.iter().take(SLOT_COUNT).enumerate() {
                    if let Some(u) = item.as_str() {
                        app.slots[i].url = Some(u.to_string());
                    }
                }
            }
        }
    }
}

fn save_config(app: &App) {
    let arr: Vec<serde_json::Value> = app
        .slots
        .iter()
        .map(|s| match &s.url {
            Some(u) => serde_json::Value::String(u.clone()),
            None => serde_json::Value::Null,
        })
        .collect();
    let v = serde_json::json!({ "cols": app.cols, "slots": arr });
    let _ = fs::write(config_path(), v.to_string());
}

/* ---------- launcher paneli bilan aloqa ---------- */

fn sync_ui(toolbar: &WebView, app: &App) {
    let slots: Vec<serde_json::Value> = app
        .slots
        .iter()
        .enumerate()
        .map(|(i, s)| {
            serde_json::json!({
                "n": i + 1,
                "url": s.url,
                "focused": app.focused == Some(i)
            })
        })
        .collect();
    let state = serde_json::json!({
        "slots": slots,
        "cols": app.cols,
        "pinned": app.pinned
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

/* ---------- oyna (slot) yaratish ---------- */

fn create_slot_webview(
    window: &Window,
    app: &mut App,
    idx: usize,
    url: &str,
) -> Result<(), String> {
    let profile_dir = exe_dir().join("profiles").join(format!("slot-{}", idx + 1));
    let _ = fs::create_dir_all(&profile_dir);

    // Har bir slot — alohida profil: o'z cookie'lari, o'z Google akkaunti
    let mut ctx = WebContext::new(Some(profile_dir));

    let wv = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_url(url)
        .with_autoplay(true)
        .with_background_color((0, 0, 0, 255))
        .with_new_window_req_handler(|url, _features| {
            if url.starts_with("http://") || url.starts_with("https://") {
                open_in_browser(&url);
            }
            NewWindowResponse::Deny
        })
        .build_as_child(window)
        .map_err(|e| e.to_string())?;

    app.slots[idx].url = Some(url.to_string());
    app.slots[idx].webview = Some(wv);
    app.slots[idx].context = Some(ctx);
    Ok(())
}

/* ---------- joylashuv (grid) ---------- */

fn relayout(window: &Window, toolbar: &WebView, app: &App) {
    let size = window.inner_size();
    let sf = window.scale_factor();
    let tb = ((TOOLBAR_H * sf).round() as u32).min(size.height);
    let _ = toolbar.set_bounds(rect(0, 0, size.width, tb));

    let content_h = size.height.saturating_sub(tb);
    let active: Vec<usize> = (0..SLOT_COUNT)
        .filter(|&i| app.slots[i].webview.is_some())
        .collect();

    // Bitta oyna kattalashtirilgan rejim
    if let Some(f) = app.focused {
        for &i in &active {
            if let Some(wv) = &app.slots[i].webview {
                if i == f {
                    let _ = wv.set_visible(true);
                    let _ = wv.set_bounds(rect(0, tb as i32, size.width, content_h));
                } else {
                    let _ = wv.set_visible(false);
                }
            }
        }
        return;
    }

    for &i in &active {
        if let Some(wv) = &app.slots[i].webview {
            let _ = wv.set_visible(true);
        }
    }

    let n = active.len();
    if n == 0 || content_h == 0 {
        return;
    }

    let cols: usize = match app.cols.as_str() {
        "2" => 2,
        "3" => 3,
        "4" => 4,
        _ => match n {
            1 => 1,
            2 => 2,
            3 => 3,
            4 => 2,
            5 | 6 => 3,
            _ => 4,
        },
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
        if let Some(wv) = &app.slots[i].webview {
            let _ = wv.set_bounds(rect(x0, y0, (x1 - x0) as u32, (y1 - y0) as u32));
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
        let free = (0..SLOT_COUNT).find(|&i| app.slots[i].webview.is_none());
        match free {
            Some(idx) => match create_slot_webview(window, app, idx, &url) {
                Ok(()) => {
                    save_config(app);
                    relayout(window, toolbar, app);
                    sync_ui(toolbar, app);
                    toast_ui(toolbar, &format!("Oyna #{} ochildi — Google akkauntni shu oynada kiriting", idx + 1));
                }
                Err(e) => toast_ui(toolbar, &format!("Oynani ochib bo'lmadi: {}", e)),
            },
            None => toast_ui(toolbar, "8 ta oyna to'la — avval bittasini ✕ bilan o'chiring"),
        }
    } else if let Some(rest) = msg.strip_prefix("remove ") {
        let n: usize = rest.trim().parse().unwrap_or(0);
        if (1..=SLOT_COUNT).contains(&n) {
            let idx = n - 1;
            app.slots[idx].webview = None; // webview avval yopiladi
            app.slots[idx].context = None; // keyin profil konteksti
            app.slots[idx].url = None;
            if app.focused == Some(idx) {
                app.focused = None;
            }
            save_config(app);
            relayout(window, toolbar, app);
            sync_ui(toolbar, app);
        }
    } else if let Some(rest) = msg.strip_prefix("focus ") {
        let n: usize = rest.trim().parse().unwrap_or(0);
        if (1..=SLOT_COUNT).contains(&n) {
            let idx = n - 1;
            if app.slots[idx].webview.is_some() {
                app.focused = if app.focused == Some(idx) { None } else { Some(idx) };
                relayout(window, toolbar, app);
                sync_ui(toolbar, app);
            }
        }
    } else if let Some(rest) = msg.strip_prefix("cols ") {
        let v = rest.trim();
        if matches!(v, "auto" | "2" | "3" | "4") {
            app.cols = v.to_string();
            save_config(app);
            relayout(window, toolbar, app);
            sync_ui(toolbar, app);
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
        .with_title("YouTube Ko'p Ekran — 8 ta oyna, har biri alohida akkaunt")
        .with_inner_size(LogicalSize::new(1440.0, 900.0))
        .with_min_inner_size(LogicalSize::new(800.0, 500.0))
        .build(&event_loop)
        .expect("Oynani yaratib bo'lmadi");

    let mut app = App {
        slots: (0..SLOT_COUNT).map(|_| Slot::empty()).collect(),
        cols: "auto".to_string(),
        focused: None,
        pinned: false,
        fullscreen: false,
    };
    load_config(&mut app);

    let proxy = event_loop.create_proxy();
    let launcher_html = load_launcher_html();
    let size = window.inner_size();

    let toolbar = WebViewBuilder::new()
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
            let _ = proxy.send_event(UserEvent::Cmd(req.body().clone()));
        })
        .with_background_color((0, 0, 0, 255))
        .with_bounds(rect(0, 0, size.width, (TOOLBAR_H * window.scale_factor()).round() as u32))
        .build_as_child(&window)
        .expect("Launcher panelini yaratib bo'lmadi");

    // Saqlangan oynalarni qayta ochish
    for i in 0..SLOT_COUNT {
        if let Some(url) = app.slots[i].url.clone() {
            if let Err(e) = create_slot_webview(&window, &mut app, i, &url) {
                app.slots[i].url = None;
                eprintln!("slot {} ochilmadi: {}", i + 1, e);
            }
        }
    }

    relayout(&window, &toolbar, &app);
    sync_ui(&toolbar, &app);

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
                relayout(&window, &toolbar, &app);
            }
            Event::UserEvent(UserEvent::Cmd(msg)) => {
                handle_cmd(&msg, &window, &toolbar, &mut app);
            }
            _ => {}
        }
    });
}
