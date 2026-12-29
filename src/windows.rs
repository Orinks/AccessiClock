use anyhow::{Context, Result, bail, ensure};
use std::{
    ptr::null_mut,
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};
use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

pub fn startup(enabled: bool, portable: bool) -> Result<()> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")?;
    if enabled {
        let flag = if portable { " --portable" } else { "" };
        let command = format!("\"{}\"{flag}", std::env::current_exe()?.display());
        key.set_value("AccessiClock", &command)?;
    } else if let Err(e) = key.delete_value("AccessiClock")
        && e.kind() != std::io::ErrorKind::NotFound
    {
        return Err(e.into());
    }
    Ok(())
}

fn shortcut(text: &str) -> Result<(u32, u32)> {
    let mut parts = text.split('+').map(|s| s.trim().to_ascii_uppercase());
    let key = parts.next_back().context("Missing shortcut key")?;
    let mut mods = MOD_NOREPEAT;
    for part in parts {
        mods |= match part.as_str() {
            "CTRL" => MOD_CONTROL,
            "ALT" => MOD_ALT,
            "SHIFT" => MOD_SHIFT,
            "WIN" => MOD_WIN,
            _ => bail!("Unknown modifier {part}"),
        };
    }
    ensure!(
        mods != MOD_NOREPEAT && key.len() == 1 && key.as_bytes()[0].is_ascii_alphanumeric(),
        "Use a modifier and a letter or digit, e.g. Ctrl+Alt+T"
    );
    Ok((mods, key.as_bytes()[0].into()))
}

pub struct Hotkey {
    stop: mpsc::Sender<()>,
    event: Receiver<()>,
    handle: Option<thread::JoinHandle<()>>,
}
impl Hotkey {
    pub fn register(text: &str) -> Result<Self> {
        let (mods, key) = shortcut(text)?;
        let (ready, started) = mpsc::channel();
        let (notify, event) = mpsc::sync_channel(1);
        let (stop, rx) = mpsc::channel();
        let handle = thread::spawn(move || {
            // SAFETY: thread-owned registration with no HWND. PeekMessage writes
            // only to a live MSG and cleanup runs on this same thread.
            unsafe {
                if RegisterHotKey(null_mut(), 1, mods, key) == 0 {
                    let _ = ready.send(Err(std::io::Error::last_os_error()));
                    return;
                }
                let _ = ready.send(Ok(()));
                let mut msg = MSG::default();
                while matches!(
                    rx.recv_timeout(Duration::from_millis(40)),
                    Err(mpsc::RecvTimeoutError::Timeout)
                ) {
                    if PeekMessageW(&mut msg, null_mut(), WM_HOTKEY, WM_HOTKEY, PM_REMOVE) != 0 {
                        let _ = notify.try_send(());
                    }
                }
                UnregisterHotKey(null_mut(), 1);
            }
        });
        started
            .recv()?
            .context("Cannot register the global shortcut")?;
        Ok(Self {
            stop,
            event,
            handle: Some(handle),
        })
    }
    pub fn pressed(&self) -> bool {
        self.event.try_recv().is_ok()
    }
}
impl Drop for Hotkey {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

// Reader discovery may block. Keep the reader on its own thread, without
// delaying the GUI or the clock's audio engine. No SAPI fallback for status.
pub fn announce_status(message: &str) {
    use prismer::{Backend, Features, Prism};
    static STATUS: std::sync::OnceLock<mpsc::SyncSender<String>> = std::sync::OnceLock::new();
    let sender = STATUS.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel::<String>(8);
        thread::spawn(move || {
            let Ok(prism) = Prism::new() else { return };
            let mut reader: Option<Backend<'_>> = None;
            while let Ok(text) = rx.recv() {
                if !reader
                    .as_ref()
                    .is_some_and(|b| b.supports(Features::IS_SUPPORTED_AT_RUNTIME))
                {
                    reader = prism
                        .acquire_best()
                        .ok()
                        .filter(|b| b.supports(Features::IS_SCREEN_READER));
                }
                if let Some(b) = &reader {
                    let _ = b.speak(&text, false);
                }
            }
        });
        tx
    });
    let _ = sender.try_send(message.to_owned());
}
