#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use jobdesk::service::{handle, Host};
use serde_json::Value;
use std::sync::Arc;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, State, WebviewWindow,
};

fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}
fn local(url: &tauri::Url) -> bool {
    let origin = (url.scheme(), url.host_str(), url.port());
    matches!(
        origin,
        ("http" | "https", Some("tauri.localhost"), None) | ("tauri", Some("localhost"), None)
    ) || (cfg!(debug_assertions) && matches!(origin, ("http", Some("127.0.0.1"), Some(1420))))
}
#[tauri::command]
async fn desk(
    window: WebviewWindow,
    state: State<'_, Arc<Host>>,
    request: Value,
) -> Result<Value, String> {
    if window.label() != "main" || !local(&window.url().map_err(|_| "窗口未就绪")?) {
        return Err("此页面无权访问工作台".into());
    }
    if request["op"] == "tray" {
        if window.app_handle().tray_by_id("jobdesk").is_none() {
            return Err("系统托盘暂不可用".into());
        }
        window.hide().map_err(|_| "无法隐藏窗口")?;
        return Ok(Value::Null);
    }
    let host = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || handle(&host, request))
        .await
        .map_err(|_| "本次操作中断，请重新核实状态".to_string())?
}
fn tray(app: &tauri::App) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "打开求职工作台", true, None::<&str>)?;
    let exit = MenuItem::with_id(app, "exit", "退出", true, None::<&str>)?;
    let m = Menu::with_items(app, &[&open, &exit])?;
    let mut t = TrayIconBuilder::with_id("jobdesk")
        .tooltip("求职工作台")
        .menu(&m)
        .show_menu_on_left_click(false);
    if let Some(icon) = app.default_window_icon() {
        t = t.icon(icon.clone())
    }
    t.on_menu_event(|app, e| match e.id.as_ref() {
        "open" => show(app),
        "exit" => app.exit(0),
        _ => (),
    })
    .on_tray_icon_event(|t, e| {
        if matches!(
            e,
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
        ) {
            show(t.app_handle())
        }
    })
    .build(app)?;
    Ok(())
}
fn main() {
    if let Some(result) = jobdesk::run_local_worker() {
        if result.is_err() {
            std::process::exit(2);
        }
        return;
    }
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == jobdesk::public_search::WORKER_FLAG)
    {
        jobdesk::public_search::stdio();
        return;
    }
    // Desktop and command-line modes must share this build's identifier.
    // A separate QA build must never fall back to the installed app's data.
    let context = tauri::generate_context!();
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == "--daily-search")
    {
        let Some(root) = std::env::var_os("LOCALAPPDATA") else {
            std::process::exit(2)
        };
        let mut path = std::path::PathBuf::from(root).join(&context.config().identifier);
        if cfg!(debug_assertions) {
            path = path.join("development");
        }
        if jobdesk::service::run_daily(&path, true).is_err() {
            std::process::exit(3)
        }
        return;
    }
    if std::env::args_os().nth(1).is_some_and(|a| a == "--mcp") {
        let root = std::env::var_os("LOCALAPPDATA")
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("USERPROFILE")
                    .map(|p| std::path::PathBuf::from(p).join("AppData").join("Local"))
            });
        if let Some(root) = root {
            let mut path = root.join(&context.config().identifier);
            if cfg!(debug_assertions) {
                path = path.join("development");
            }
            let _ = jobdesk::mcp_transport::stdio(&path);
        }
        return;
    }
    let result = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show(app)))
        .invoke_handler(tauri::generate_handler![desk])
        .plugin(
            tauri::plugin::Builder::<tauri::Wry>::new("navigation")
                .on_navigation(|w, url| w.label() == "main" && local(url))
                .build(),
        )
        .setup(|app| {
            let mut path = app.path().app_local_data_dir()?;
            if cfg!(debug_assertions) {
                path = path.join("development")
            }
            let host = Host::open(&path).map_err(std::io::Error::other)?;
            let host = Arc::new(host);
            if jobdesk::mcp_transport::start(host.clone()).is_err() {
                host.mcp_available(false);
            }
            app.manage(host);
            if let Some(w) = app.get_webview_window("main") {
                if let Ok(Some(m)) = w.current_monitor() {
                    let area = m.work_area().size.to_logical::<f64>(m.scale_factor());
                    let width = (area.width - 26.0).clamp(480.0, 1280.0);
                    let height = (area.height - 66.0).clamp(420.0, 835.0);
                    if width < 1280.0 || height < 835.0 {
                        let _ = w.set_min_size(Some(tauri::LogicalSize::new(
                            width.min(830.0),
                            height.min(570.0),
                        )));
                        let _ = w.set_size(tauri::LogicalSize::new(width, height));
                        let _ = w.center();
                    }
                }
            }
            let _ = tray(app);
            show(app.handle());
            Ok(())
        })
        .run(context);
    if let Err(e) = result {
        rfd::MessageDialog::new()
            .set_title("求职工作台未启动")
            .set_description(format!(
                "请检查本机用户和资料目录。已有资料不会被重置。\n{e}"
            ))
            .show();
    }
}
