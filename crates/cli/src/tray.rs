//! The background app's tray icon: a menu with "Open settings" and "Quit".
//!
//! On Linux the icon is a StatusNotifierItem served over D-Bus from a worker
//! thread, so nothing but a channel is needed here. Windows and macOS want a
//! real event loop on the main thread.

use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

/// The app icon at 64x64, as raw RGBA (made from packaging/fetchcord.png).
const ICON: &[u8] = include_bytes!("../../../packaging/tray-64.rgba");

pub enum Action {
    OpenSettings,
    Quit,
}

enum Signal {
    Menu(MenuEvent),
    Tray(TrayIconEvent),
    /// Remove the icon and end the program with this exit code.
    Stop(i32),
}

type Stopper = Box<dyn Fn(i32) -> bool + Send + Sync>;
static STOP: std::sync::OnceLock<Stopper> = std::sync::OnceLock::new();

/// End the program from the thread that owns the tray icon, so the icon is
/// taken down first and the exit happens where the system expects it.
/// Exiting from another thread while that one is inside its event loop can
/// crash on Windows and leaves a dead icon behind.
///
/// Returns false when no tray is running; the caller then exits itself.
pub fn stop(code: i32) -> bool {
    STOP.get().is_some_and(|stop| stop(code))
}

fn build() -> Result<TrayIcon, String> {
    let menu = Menu::new();
    let open = MenuItem::with_id("open", "Open settings", true, None);
    let quit = MenuItem::with_id("quit", "Quit FetchCord", true, None);
    menu.append(&open).and_then(|()| menu.append(&quit)).map_err(|e| e.to_string())?;
    let icon = Icon::from_rgba(ICON.to_vec(), 64, 64).map_err(|e| e.to_string())?;
    TrayIconBuilder::new()
        .with_id("fetchcord")
        .with_tooltip("FetchCord")
        .with_icon(icon)
        .with_menu(Box::new(menu))
        // A left click opens the settings; the menu is on the right button.
        .with_menu_on_left_click(false)
        .build()
        .map_err(|e| e.to_string())
}

fn action(signal: Signal) -> Option<Action> {
    match signal {
        Signal::Menu(event) if event.id.0 == "open" => Some(Action::OpenSettings),
        Signal::Menu(event) if event.id.0 == "quit" => Some(Action::Quit),
        Signal::Tray(TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }) => {
            Some(Action::OpenSettings)
        }
        _ => None,
    }
}

/// Show the tray icon and hand each choice to `on`. Returns only when the
/// tray cannot be shown (a desktop without one); the caller then carries on
/// without it.
#[cfg(not(any(windows, target_os = "macos")))]
pub fn run(on: impl Fn(Action) + 'static) -> Result<(), String> {
    let (send, receive) = std::sync::mpsc::channel();
    let (menu_send, stopper) = (send.clone(), send.clone());
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event| {
        let _ = menu_send.send(Signal::Menu(event));
    })));
    TrayIconEvent::set_event_handler(Some(move |event| {
        let _ = send.send(Signal::Tray(event));
    }));
    let tray = build()?;
    let _ = STOP.set(Box::new(move |code| stopper.send(Signal::Stop(code)).is_ok()));
    while let Ok(signal) = receive.recv() {
        if let Signal::Stop(code) = signal {
            drop(tray);
            std::process::exit(code);
        }
        if let Some(action) = action(signal) {
            on(action);
        }
    }
    Err("the tray stopped".to_owned())
}

#[cfg(any(windows, target_os = "macos"))]
pub fn run(on: impl Fn(Action) + 'static) -> Result<(), String> {
    use tao::event::{Event, StartCause};
    use tao::event_loop::{ControlFlow, EventLoopBuilder};

    #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
    let mut event_loop = EventLoopBuilder::<Signal>::with_user_event().build();
    #[cfg(target_os = "macos")]
    {
        // A menu bar item only: no Dock icon, never the frontmost app.
        use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
        event_loop.set_activation_policy(ActivationPolicy::Accessory);
    }
    let proxy = event_loop.create_proxy();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event| {
        let _ = proxy.send_event(Signal::Menu(event));
    })));
    let proxy = event_loop.create_proxy();
    TrayIconEvent::set_event_handler(Some(move |event| {
        let _ = proxy.send_event(Signal::Tray(event));
    }));

    let proxy = std::sync::Mutex::new(event_loop.create_proxy());
    let _ = STOP.set(Box::new(move |code| {
        proxy.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).send_event(Signal::Stop(code)).is_ok()
    }));

    let mut tray = None;
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            // Take the icon down, then let the loop end the program itself.
            Event::UserEvent(Signal::Stop(code)) => {
                tray = None;
                *control_flow = ControlFlow::ExitWithCode(code);
                return;
            }
            // macOS wants the icon made only once the loop is running.
            Event::NewEvents(StartCause::Init) => match build() {
                Ok(icon) => tray = Some(icon),
                Err(e) => eprintln!("no tray icon: {e}"),
            },
            Event::UserEvent(signal) => {
                if let Some(action) = action(signal) {
                    on(action);
                }
            }
            _ => {}
        }
        let _ = &tray; // kept alive for as long as the loop runs
    })
}
