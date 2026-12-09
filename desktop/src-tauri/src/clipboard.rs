//! Shares copied text with connected phones.
//!
//! Windows, X11 and most Wayland desktops have no portable "clipboard changed" event, so one thread checks the text once
//! a second and owns the clipboard handle (on Linux the program that set the clipboard must stay alive to hand it out).
//! Text that a password manager marked as private is never sent.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

/// Longer text is not sent or accepted (the phone and the Mac use the same limit).
pub const MAX_CHARS: usize = 100_000;

struct Incoming {
    text: String,
    sensitive: bool,
}

pub struct Clipboard {
    /// Off until the window has loaded the settings, so nothing is sent before the person's choice is known.
    enabled: AtomicBool,
    tx: Mutex<Option<mpsc::Sender<Incoming>>>,
}

impl Clipboard {
    pub fn new() -> Self {
        Clipboard { enabled: AtomicBool::new(false), tx: Mutex::new(None) }
    }

    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Relaxed);
    }

    /// Starts the watcher. `send` gets each newly copied text.
    pub fn start(self: &Arc<Self>, send: impl Fn(String) + Send + 'static) {
        let (tx, rx) = mpsc::channel::<Incoming>();
        *self.tx.lock().unwrap() = Some(tx);
        let me = self.clone();
        std::thread::Builder::new()
            .name("clipboard".into())
            .spawn(move || {
                let mut cb = match arboard::Clipboard::new() {
                    Ok(cb) => cb,
                    Err(e) => {
                        log::warn!("clipboard unavailable: {e}");
                        return;
                    }
                };
                // What was there at start-up counts as seen: only text copied from now on is sent.
                let mut last: Option<String> = cb.get_text().ok();
                let mut last_seq = change_number();
                loop {
                    match rx.recv_timeout(Duration::from_secs(1)) {
                        Ok(clip) => {
                            if write(&mut cb, &clip) {
                                last = Some(clip.text);
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            // Where the system counts clipboard changes, skip reading (and briefly locking) an unchanged one.
                            let seq = change_number();
                            if seq.is_some() && seq == last_seq {
                                continue;
                            }
                            last_seq = seq;
                            let Ok(text) = cb.get_text() else { continue };
                            if last.as_deref() == Some(text.as_str()) {
                                continue;
                            }
                            last = Some(text.clone());
                            if me.enabled.load(Ordering::Relaxed) && sendable(&text) && !marked_private() {
                                send(text);
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
            })
            .ok();
    }

    /// Text a phone sent: put it on this computer's clipboard. Returns false when sharing is off or the text is unusable.
    pub fn receive(&self, text: String, sensitive: bool) -> bool {
        if !self.enabled.load(Ordering::Relaxed) || !sendable(&text) {
            return false;
        }
        match self.tx.lock().unwrap().as_ref() {
            Some(tx) => tx.send(Incoming { text, sensitive }).is_ok(),
            None => false,
        }
    }
}

pub fn sendable(text: &str) -> bool {
    !text.trim().is_empty() && text.chars().count() <= MAX_CHARS
}

fn write(cb: &mut arboard::Clipboard, clip: &Incoming) -> bool {
    if clip.sensitive {
        // Keeps a password or code out of clipboard history and cloud clipboard where the system supports it.
        #[cfg(target_os = "windows")]
        {
            use arboard::SetExtWindows;
            return cb.set().exclude_from_history().exclude_from_cloud().text(clip.text.clone()).is_ok();
        }
        #[cfg(target_os = "linux")]
        {
            use arboard::SetExtLinux;
            return cb.set().exclude_from_history().text(clip.text.clone()).is_ok();
        }
    }
    cb.set_text(clip.text.clone()).is_ok()
}

#[cfg(target_os = "windows")]
fn change_number() -> Option<u32> {
    clipboard_win::seq_num().map(|n| n.get())
}

#[cfg(not(target_os = "windows"))]
fn change_number() -> Option<u32> {
    None
}

/// Windows: password managers add this format to copied passwords so clipboard tools leave them alone.
#[cfg(target_os = "windows")]
fn marked_private() -> bool {
    clipboard_win::register_format("ExcludeClipboardContentFromMonitorProcessing")
        .map(|f| clipboard_win::is_format_avail(f.get()))
        .unwrap_or(false)
}

#[cfg(not(target_os = "windows"))]
fn marked_private() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_text_within_the_limit_is_sent() {
        assert!(sendable("hello"));
        assert!(!sendable(""));
        assert!(!sendable("  \n"));
        assert!(sendable(&"é".repeat(MAX_CHARS)));
        assert!(!sendable(&"a".repeat(MAX_CHARS + 1)));
    }
}
