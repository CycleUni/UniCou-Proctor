//! The exam window: a borderless, always-on-top, full-screen WebView2 (wry) with no address bar, no extensions and a
//! throw-away profile (incognito). Navigation is limited to the exam site's origin.
use crate::shell::{Notice, Shell};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use tao::{
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    window::{Fullscreen, WindowBuilder},
};
use url::Url;
use wry::WebViewBuilder;

enum Cmd {
    Open(String),
    Notice(Notice),
    Protect(bool),
    AllowOthers(bool),
    Refocus,
    Quit,
}

#[derive(Clone)]
pub struct WindowShell {
    proxy: EventLoopProxy<Cmd>,
    focused: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
}

impl Shell for WindowShell {
    fn open(&self, url: &str) {
        let _ = self.proxy.send_event(Cmd::Open(url.to_owned()));
    }
    fn focused(&self) -> bool {
        self.focused.load(Ordering::Relaxed)
    }
    fn notice(&self, n: Notice) {
        let _ = self.proxy.send_event(Cmd::Notice(n));
    }
    fn closed(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }
    fn protect_capture(&self, on: bool) {
        let _ = self.proxy.send_event(Cmd::Protect(on));
    }
    fn allow_other_apps(&self, on: bool) {
        let _ = self.proxy.send_event(Cmd::AllowOthers(on));
    }
    fn refocus(&self) {
        let _ = self.proxy.send_event(Cmd::Refocus);
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn page(title: &str, lines: &[String]) -> String {
    let items: String = lines.iter().map(|l| format!("<li>{}</li>", esc(l))).collect();
    format!(
        "<meta charset=utf-8><body style=\"font:20px system-ui;margin:0;display:grid;place-items:center;height:100vh;background:#111;color:#fff\">\
         <div style=\"max-width:640px\"><h1>{}</h1><ul>{}</ul></div></body>",
        esc(title),
        items
    )
}

/// Runs in every page of the exam window before its own scripts: removes the cheap routes out of the page.
const HARDEN_JS: &str = r#"(()=>{
const stop=e=>{e.preventDefault();e.stopPropagation();};
['contextmenu','dragstart','drop','dragover'].forEach(t=>addEventListener(t,stop,true));
addEventListener('keydown',e=>{const k=(e.key||'').toLowerCase();
 if(e.key==='F12'||e.key==='PrintScreen'||(e.ctrlKey&&['p','s','u','o'].includes(k))||(e.ctrlKey&&e.shiftKey&&['i','j','c'].includes(k)))stop(e);},true);
window.print=()=>{};
})();"#;

fn overlay_script(text: Option<&str>) -> String {
    match text {
        None => "document.getElementById('__proctor')?.remove();".into(),
        Some(t) => format!(
            "(()=>{{let d=document.getElementById('__proctor');if(!d){{d=document.createElement('div');d.id='__proctor';\
             d.style.cssText='position:fixed;inset:0;z-index:2147483647;background:rgba(0,0,0,.88);color:#fff;display:grid;place-items:center;font:24px system-ui;text-align:center';\
             document.documentElement.appendChild(d)}}d.textContent={};}})()",
            serde_json::to_string(t).unwrap()
        ),
    }
}

/// `links` also receives `unicou-proctor://` URLs the OS hands to a running app (macOS delivers them as events, not arguments).
/// The window stays hidden until a session needs it.
/// Builds the window and runs the event loop on the calling (main) thread until it ends. `work` receives the
/// shell and runs the session on a worker thread; when it returns, the window closes.
pub fn run<F>(links: std::sync::mpsc::Sender<String>, work: F) -> !
where
    F: FnOnce(WindowShell) + Send + 'static,
{
    let event_loop = EventLoopBuilder::<Cmd>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title("UniCou Proctor")
        .with_decorations(false)
        .with_always_on_top(true)
        .with_fullscreen(Some(Fullscreen::Borderless(None)))
        .with_visible(false)
        .build(&event_loop)
        .expect("window");

    let origin: Arc<Mutex<Option<String>>> = Arc::default();
    let nav_origin = origin.clone();
    let builder = WebViewBuilder::new()
        .with_html(page("UniCou Proctor", &["正在準備考試環境…".to_string()]))
        .with_incognito(true)
        .with_devtools(false)
        .with_initialization_script(HARDEN_JS)
        .with_download_started_handler(|_, _| false)
        .with_drag_drop_handler(|_| true)
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .with_navigation_handler(move |u| match Url::parse(&u) {
            Ok(url) if url.scheme() == "about" || url.scheme() == "data" => true,
            Ok(url) => nav_origin.lock().unwrap().as_deref() == Some(url.origin().ascii_serialization().as_str()),
            Err(_) => false,
        });
    #[cfg(windows)]
    let builder = {
        use wry::WebViewBuilderExtWindows;
        // No F5/Ctrl+F/Ctrl+P/zoom etc. from the browser itself, and no built-in right-click menu.
        builder.with_browser_accelerator_keys(false).with_default_context_menus(false)
    };
    let webview = builder.build(&window).expect("webview");

    let shell = WindowShell {
        proxy: event_loop.create_proxy(),
        focused: Arc::new(AtomicBool::new(true)),
        closed: Arc::new(AtomicBool::new(false)),
    };
    let (focused, closed, quit_proxy) = (shell.focused.clone(), shell.closed.clone(), shell.proxy.clone());
    std::thread::spawn(move || {
        work(shell);
        let _ = quit_proxy.send_event(Cmd::Quit);
    });

    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(Cmd::Open(url)) => {
                window.set_visible(true);
                if let Ok(u) = Url::parse(&url) {
                    *origin.lock().unwrap() = Some(u.origin().ascii_serialization());
                    let _ = webview.load_url(u.as_str());
                }
            }
            Event::UserEvent(Cmd::Notice(n)) => {
                if matches!(n, Notice::Preflight(_)) {
                    window.set_visible(true);
                }
                let _ = match n {
                    Notice::None => webview.evaluate_script(&overlay_script(None)),
                    Notice::Preflight(lines) => webview.load_html(&page("開始考試前，請先處理以下事項", &lines)),
                    Notice::Locked => webview.evaluate_script(&overlay_script(Some("考試已鎖定，請舉手請老師解鎖"))),
                    Notice::LinkWarning => webview.evaluate_script(&overlay_script(Some("與伺服器的連線不穩，請檢查網路"))),
                };
            }
            Event::UserEvent(Cmd::Protect(on)) => window.set_content_protection(on),
            Event::UserEvent(Cmd::AllowOthers(on)) => window.set_always_on_top(!on),
            Event::UserEvent(Cmd::Refocus) => window.set_focus(),
            Event::UserEvent(Cmd::Quit) => {
                closed.store(true, Ordering::Relaxed);
                *flow = ControlFlow::Exit;
            }
            Event::Opened { urls } => {
                for u in urls {
                    let _ = links.send(u.to_string());
                }
            }
            Event::WindowEvent { event: WindowEvent::Focused(f), .. } => focused.store(f, Ordering::Relaxed),
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {} // closing is the server's/teacher's call, not Alt+F4's
            _ => {}
        }
    })
}
