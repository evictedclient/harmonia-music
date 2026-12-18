//! Single-instance guard for the background/tray app.
//!
//! On Windows the first process claims a per-session named mutex and waits on
//! a named auto-reset event. A later launch signals that event (so the running
//! app restores its main window) and exits before starting Tauri, Soloist or
//! the sync WebSocket.

#[cfg(target_os = "windows")]
mod imp {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::time::Duration;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{
        CloseHandle, GetLastError, BOOL, ERROR_ALREADY_EXISTS, HANDLE, WAIT_OBJECT_0,
    };
    use windows::Win32::System::Threading::{
        CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE,
        INFINITE,
    };

    const MUTEX_NAME: &str = "Local\\app.harmonia.desktop.instance";
    const SHOW_EVENT_NAME: &str = "Local\\app.harmonia.desktop.show";

    fn wide(name: &str) -> Vec<u16> {
        OsStr::new(name)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    pub enum Acquired {
        /// This process owns the instance; listens for later launches.
        Primary(ShowListener),
        /// Another process is already running; call `notify_existing`.
        Secondary,
        /// The guard could not be created; continue as a normal launch.
        Unavailable,
    }

    pub struct ShowListener {
        event: isize,
    }

    impl ShowListener {
        /// Run `on_show` each time a second launch signals the running app.
        pub fn listen(self, on_show: impl Fn() + Send + 'static) {
            let event = self.event;
            let _ = std::thread::Builder::new()
                .name("harmonia-show-listener".into())
                .spawn(move || {
                    let handle = HANDLE(event as *mut core::ffi::c_void);
                    loop {
                        let wait = unsafe { WaitForSingleObject(handle, INFINITE) };
                        if wait != WAIT_OBJECT_0 {
                            break;
                        }
                        on_show();
                    }
                });
        }
    }

    /// Claim the per-session instance mutex. The first process keeps the mutex
    /// handle for its lifetime; later processes get `Secondary`.
    pub fn acquire() -> Acquired {
        let mutex_name = wide(MUTEX_NAME);
        let mutex = match unsafe { CreateMutexW(None, BOOL(1), PCWSTR(mutex_name.as_ptr())) } {
            Ok(handle) => handle,
            Err(error) => {
                tracing::warn!(%error, "could not create single-instance mutex; continuing");
                return Acquired::Unavailable;
            }
        };
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            let _ = unsafe { CloseHandle(mutex).is_ok() };
            return Acquired::Secondary;
        }
        // HANDLE is Copy and has no Drop; skipping CloseHandle keeps the
        // mutex open until the process exits.
        let _ = mutex;

        let event_name = wide(SHOW_EVENT_NAME);
        match unsafe { CreateEventW(None, BOOL(0), BOOL(0), PCWSTR(event_name.as_ptr())) } {
            Ok(event) => Acquired::Primary(ShowListener {
                event: event.0 as isize,
            }),
            Err(error) => {
                tracing::warn!(%error, "could not create show event; continuing without it");
                Acquired::Unavailable
            }
        }
    }

    /// Ask the running first instance to restore its main window.
    pub fn notify_existing() -> bool {
        let event_name = wide(SHOW_EVENT_NAME);
        for attempt in 0..20 {
            match unsafe { OpenEventW(EVENT_MODIFY_STATE, BOOL(0), PCWSTR(event_name.as_ptr())) } {
                Ok(event) => {
                    let signaled = unsafe { SetEvent(event) }.is_ok();
                    let _ = unsafe { CloseHandle(event).is_ok() };
                    return signaled;
                }
                Err(_) if attempt < 19 => std::thread::sleep(Duration::from_millis(25)),
                Err(_) => return false,
            }
        }
        false
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    pub enum Acquired {
        Primary(ShowListener),
        Secondary,
        Unavailable,
    }

    pub struct ShowListener;

    impl ShowListener {
        pub fn listen(self, _on_show: impl Fn() + Send + 'static) {}
    }

    pub fn acquire() -> Acquired {
        Acquired::Unavailable
    }

    pub fn notify_existing() -> bool {
        false
    }
}

pub use imp::{acquire, notify_existing, Acquired};
