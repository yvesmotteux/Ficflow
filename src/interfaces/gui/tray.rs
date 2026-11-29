use super::assets;
use super::background::ControlHandle;

pub struct Tray(platform::Handle);

impl Tray {
    pub fn spawn(control: ControlHandle) -> Option<Self> {
        let icon = match eframe::icon_data::from_png_bytes(assets::ICON_PNG) {
            Ok(icon) => icon,
            Err(err) => {
                log::warn!("couldn't decode the tray icon: {err}");
                return None;
            }
        };
        match platform::spawn(control, icon) {
            Ok(handle) => Some(Self(handle)),
            Err(err) => {
                log::warn!("couldn't show the tray icon: {err}");
                None
            }
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.0.shutdown();
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use ksni::blocking::TrayMethods;
    use ksni::menu::{MenuItem, StandardItem};

    use super::super::background::{Control, ControlHandle};

    pub struct Handle(ksni::blocking::Handle<FicflowTray>);

    impl Handle {
        pub fn shutdown(&self) {
            self.0.shutdown().wait();
        }
    }

    pub struct FicflowTray {
        control: ControlHandle,
        icon: ksni::Icon,
    }

    impl ksni::Tray for FicflowTray {
        fn id(&self) -> String {
            "ficflow".into()
        }

        fn title(&self) -> String {
            "Ficflow".into()
        }

        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            vec![self.icon.clone()]
        }

        fn activate(&mut self, _x: i32, _y: i32) {
            self.control.send(Control::Show);
        }

        fn menu(&self) -> Vec<MenuItem<Self>> {
            vec![
                StandardItem {
                    label: "Open Ficflow".into(),
                    activate: Box::new(|tray: &mut Self| tray.control.send(Control::Show)),
                    ..Default::default()
                }
                .into(),
                MenuItem::Separator,
                StandardItem {
                    label: "Quit".into(),
                    activate: Box::new(|tray: &mut Self| tray.control.send(Control::Quit)),
                    ..Default::default()
                }
                .into(),
            ]
        }
    }

    pub fn spawn(control: ControlHandle, icon: egui::IconData) -> Result<Handle, ksni::Error> {
        let mut argb = icon.rgba;
        for pixel in argb.as_chunks_mut::<4>().0 {
            pixel.rotate_right(1);
        }
        let tray = FicflowTray {
            control,
            icon: ksni::Icon {
                width: icon.width as i32,
                height: icon.height as i32,
                data: argb,
            },
        };
        tray.assume_sni_available(true).spawn().map(Handle)
    }
}

#[cfg(windows)]
mod platform {
    use std::sync::mpsc;
    use std::sync::{Arc, Once};
    use std::thread;

    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, GetMessageW, MSG, PostThreadMessageW, TranslateMessage, WM_QUIT,
    };

    use super::super::background::{Control, ControlHandle};

    const OPEN: &str = "open";
    const QUIT: &str = "quit";

    static HANDLERS: Once = Once::new();

    pub struct Handle {
        thread_id: u32,
    }

    impl Handle {
        pub fn shutdown(&self) {
            unsafe {
                PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0);
            }
        }
    }

    pub fn spawn(control: ControlHandle, icon: egui::IconData) -> Result<Handle, String> {
        let icon =
            Icon::from_rgba(icon.rgba, icon.width, icon.height).map_err(|e| e.to_string())?;
        HANDLERS.call_once(|| {
            let menu_control = control.clone();
            let on_menu: Arc<dyn Fn(MenuEvent) + Send + Sync> =
                Arc::new(move |event: MenuEvent| match event.id.as_ref() {
                    OPEN => menu_control.send(Control::Show),
                    QUIT => menu_control.send(Control::Quit),
                    _ => {}
                });
            MenuEvent::set_event_handler(Some(on_menu));
            TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    control.send(Control::Show);
                }
            }));
        });
        let (ready_tx, ready_rx) = mpsc::channel();
        thread::Builder::new()
            .name("ficflow-tray".into())
            .spawn(move || {
                let menu = Menu::new();
                let built = menu
                    .append_items(&[
                        &MenuItem::with_id(OPEN, "Open Ficflow", true, None),
                        &PredefinedMenuItem::separator(),
                        &MenuItem::with_id(QUIT, "Quit", true, None),
                    ])
                    .map_err(|e| e.to_string())
                    .and_then(|()| {
                        TrayIconBuilder::new()
                            .with_menu(Box::new(menu))
                            .with_menu_on_left_click(false)
                            .with_tooltip("Ficflow")
                            .with_icon(icon)
                            .build()
                            .map_err(|e| e.to_string())
                    });
                let tray = match built {
                    Ok(tray) => tray,
                    Err(err) => {
                        let _ = ready_tx.send(Err(err));
                        return;
                    }
                };
                let _ = ready_tx.send(Ok(unsafe { GetCurrentThreadId() }));
                unsafe {
                    let mut msg: MSG = std::mem::zeroed();
                    while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
                drop(tray);
            })
            .map_err(|e| e.to_string())?;
        let thread_id = ready_rx.recv().map_err(|e| e.to_string())??;
        Ok(Handle { thread_id })
    }
}
