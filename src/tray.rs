//! Nebula's icon beside the clock, and what the taskbar tells the window.

#[cfg(target_os = "windows")]
mod platform {
    use std::{cell::Cell, cell::RefCell, mem::size_of, ptr::null, ptr::null_mut};

    use tao::event_loop::EventLoopProxy;
    use windows_sys::{
        w,
        Win32::{
            Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
            System::LibraryLoader::GetModuleHandleW,
            UI::{
                Shell::{
                    DefSubclassProc, SetWindowSubclass, Shell_NotifyIconGetRect, Shell_NotifyIconW,
                    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
                    NOTIFYICONDATAW, NOTIFYICONIDENTIFIER,
                },
                WindowsAndMessaging::{
                    AppendMenuW, ChangeWindowMessageFilterEx, CreatePopupMenu, CreateWindowExW,
                    DestroyMenu, DestroyWindow, GetCursorPos, GetSystemMetrics, LoadIconW,
                    LoadImageW, PostMessageW, RegisterWindowMessageW, SetForegroundWindow,
                    TrackPopupMenu, HICON, IDI_APPLICATION, IMAGE_ICON, LR_SHARED, MF_STRING,
                    MSGFLT_ALLOW, SM_CXSMICON, SM_CYSMICON, TPM_NONOTIFY, TPM_RETURNCMD,
                    TPM_RIGHTBUTTON, WM_APP, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WS_POPUP,
                },
            },
        },
    };

    use crate::app::AppEvent;

    const SUBCLASS_ID: usize = 0x4e42;
    const ICON_ID: u32 = 1;
    /// Sent by the icon, with the mouse message in `lparam`.
    const ICON_MESSAGE: u32 = WM_APP + 0x4e;
    /// The icon `build.rs` embeds in the executable.
    const APP_ICON_RESOURCE: usize = 1;
    const OPEN: usize = 1;
    const QUIT: usize = 2;
    const NEW_WINDOW: usize = 3;

    #[derive(Clone, Copy, Default)]
    struct Messages {
        /// Explorer started again and forgot every icon.
        taskbar_created: u32,
        /// The window got a new taskbar button, which has no overlay yet.
        button_created: u32,
    }

    thread_local! {
        /// The window procedure runs on the thread that set these, which is the event loop's.
        static PROXY: RefCell<Option<EventLoopProxy<AppEvent>>> = const { RefCell::new(None) };
        static MESSAGES: Cell<Messages> = const {
            Cell::new(Messages { taskbar_created: 0, button_created: 0 })
        };
        static MENU_OWNER: Cell<HWND> = const { Cell::new(null_mut()) };
    }

    fn send(event: AppEvent) {
        PROXY.with_borrow(|proxy| {
            if let Some(proxy) = proxy {
                let _ = proxy.send_event(event);
            }
        });
    }

    /// Listens to the taskbar. Call once, from the event loop's thread.
    pub fn watch(window: isize, proxy: EventLoopProxy<AppEvent>) {
        PROXY.set(Some(proxy));
        // SAFETY: `window` is alive and belongs to this thread, and `on_message` is a plain
        // function that matches SUBCLASSPROC.
        unsafe {
            let messages = Messages {
                taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
                button_created: RegisterWindowMessageW(w!("TaskbarButtonCreated")),
            };
            MESSAGES.set(messages);
            // Otherwise Explorer cannot reach a copy that runs as administrator.
            for message in [
                messages.taskbar_created,
                messages.button_created,
                ICON_MESSAGE,
            ] {
                ChangeWindowMessageFilterEx(window as HWND, message, MSGFLT_ALLOW, null_mut());
            }
            SetWindowSubclass(window as HWND, Some(on_message), SUBCLASS_ID, 0);
        }
    }

    unsafe extern "system" fn on_message(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _: usize,
        _: usize,
    ) -> LRESULT {
        let messages = MESSAGES.get();
        if message == ICON_MESSAGE {
            match lparam as u32 {
                WM_LBUTTONUP => send(AppEvent::ShowWindow),
                WM_RBUTTONUP => show_menu(window),
                _ => {}
            }
            return 0;
        }
        if message != 0 && message == messages.taskbar_created {
            send(AppEvent::TaskbarCreated);
        } else if message != 0 && message == messages.button_created {
            send(AppEvent::TaskbarButtonCreated);
        }
        DefSubclassProc(window, message, wparam, lparam)
    }

    /// Where to open the menu: at the mouse, or at the icon when it was opened by keyboard.
    fn menu_position(window: HWND) -> POINT {
        let icon = NOTIFYICONIDENTIFIER {
            cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: window,
            uID: ICON_ID,
            ..Default::default()
        };
        let mut cursor = POINT::default();
        let mut area = RECT::default();
        // SAFETY: `icon` is complete, and all three outlive the calls.
        let is_known = unsafe {
            GetCursorPos(&mut cursor);
            Shell_NotifyIconGetRect(&icon, &mut area) >= 0
        };
        if is_known {
            place_menu(cursor, area)
        } else {
            cursor
        }
    }

    fn place_menu(cursor: POINT, icon: RECT) -> POINT {
        let is_on_icon = (icon.left..=icon.right).contains(&cursor.x)
            && (icon.top..=icon.bottom).contains(&cursor.y);
        if is_on_icon {
            return cursor;
        }
        POINT {
            x: (icon.left + icon.right) / 2,
            y: (icon.top + icon.bottom) / 2,
        }
    }

    fn show_menu(window: HWND) {
        let owner = MENU_OWNER.get();
        if owner.is_null() {
            return;
        }
        let position = menu_position(window);
        // SAFETY: the menu is destroyed after use, and `owner` is only cleared on this thread.
        let choice = unsafe {
            let menu = CreatePopupMenu();
            AppendMenuW(menu, MF_STRING, OPEN, w!("Open Nebula"));
            AppendMenuW(menu, MF_STRING, NEW_WINDOW, w!("New window"));
            AppendMenuW(menu, MF_STRING, QUIT, w!("Quit"));
            // Without this and the empty message, clicking elsewhere does not close the menu.
            SetForegroundWindow(owner);
            let choice = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                position.x,
                position.y,
                0,
                owner,
                null(),
            );
            PostMessageW(owner, WM_NULL, 0, 0);
            DestroyMenu(menu);
            choice
        };
        match choice as usize {
            OPEN => send(AppEvent::ShowWindow),
            NEW_WINDOW => send(AppEvent::NewWindow),
            QUIT => send(AppEvent::Quit),
            _ => {}
        }
    }

    fn load_icon() -> HICON {
        // SAFETY: shared icons belong to Windows and are never destroyed here.
        unsafe {
            let icon = LoadImageW(
                GetModuleHandleW(null()),
                APP_ICON_RESOURCE as *const u16,
                IMAGE_ICON,
                GetSystemMetrics(SM_CXSMICON),
                GetSystemMetrics(SM_CYSMICON),
                LR_SHARED,
            );
            if icon.is_null() {
                LoadIconW(null_mut(), IDI_APPLICATION)
            } else {
                icon
            }
        }
    }

    /// Writes as much of `text` as fits before the closing zero, without cutting a character.
    fn write_tip(text: &str, tip: &mut [u16]) {
        let mut at = 0;
        for c in text.chars() {
            if at + c.len_utf16() >= tip.len() {
                break;
            }
            at += c.encode_utf16(&mut tip[at..]).len();
        }
    }

    /// The icon. It is there for as long as this is.
    pub struct Tray {
        window: HWND,
        /// Opening the menu brings its owner to the front, which must not raise Nebula itself.
        menu_owner: HWND,
        icon: HICON,
        tooltip: String,
    }

    impl Tray {
        /// Fails when there is no taskbar to put it on, or its menu could not open.
        pub fn new(window: isize, tooltip: String) -> Option<Self> {
            // SAFETY: a plain hidden window of a class Windows provides.
            let menu_owner = unsafe {
                CreateWindowExW(
                    0,
                    w!("STATIC"),
                    null(),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    null_mut(),
                    null_mut(),
                    GetModuleHandleW(null()),
                    null(),
                )
            };
            if menu_owner.is_null() {
                return None;
            }
            let tray = Self {
                window: window as HWND,
                menu_owner,
                icon: load_icon(),
                tooltip,
            };
            MENU_OWNER.set(menu_owner);
            tray.ensure().then_some(tray)
        }

        fn data(&self) -> NOTIFYICONDATAW {
            let mut data = NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.window,
                uID: ICON_ID,
                uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP,
                uCallbackMessage: ICON_MESSAGE,
                hIcon: self.icon,
                ..Default::default()
            };
            write_tip(&self.tooltip, &mut data.szTip);
            data
        }

        /// Makes sure the icon is on the taskbar, and says whether it is.
        pub fn ensure(&self) -> bool {
            let data = self.data();
            // SAFETY: `data` is complete and outlives both calls.
            unsafe {
                Shell_NotifyIconW(NIM_MODIFY, &data) != 0 || Shell_NotifyIconW(NIM_ADD, &data) != 0
            }
        }

        pub fn set_tooltip(&mut self, tooltip: String) {
            if tooltip != self.tooltip {
                self.tooltip = tooltip;
                self.ensure();
            }
        }
    }

    impl Drop for Tray {
        fn drop(&mut self) {
            MENU_OWNER.set(null_mut());
            // SAFETY: both were made by `new` on this thread.
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &self.data());
                DestroyWindow(self.menu_owner);
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_long_tooltip_is_cut_between_characters() {
            let tip = |text: &str| {
                let mut units = [0; 6];
                write_tip(text, &mut units);
                assert_eq!(units[5], 0);
                let end = units.iter().position(|unit| *unit == 0).unwrap();
                String::from_utf16(&units[..end]).unwrap()
            };
            assert_eq!(tip("abc"), "abc");
            assert_eq!(tip("abcdefgh"), "abcde");
            assert_eq!(tip("abcd\u{1f319}"), "abcd");
            assert_eq!(tip("abc\u{1f319}"), "abc\u{1f319}");
        }

        #[test]
        fn the_menu_opens_at_the_icon_without_a_mouse() {
            let icon = RECT {
                left: 100,
                top: 200,
                right: 120,
                bottom: 240,
            };
            let place = |x, y| {
                let at = place_menu(POINT { x, y }, icon);
                (at.x, at.y)
            };
            assert_eq!(place(105, 230), (105, 230));
            assert_eq!(place(5, 5), (110, 220));
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod platform {
    use tao::event_loop::EventLoopProxy;

    use crate::app::AppEvent;

    pub fn watch(_: isize, _: EventLoopProxy<AppEvent>) {}

    pub struct Tray;

    impl Tray {
        pub fn new(_: isize, _: String) -> Option<Self> {
            None
        }

        pub fn ensure(&self) -> bool {
            false
        }

        pub fn set_tooltip(&mut self, _: String) {}
    }
}

pub use platform::{watch, Tray};
