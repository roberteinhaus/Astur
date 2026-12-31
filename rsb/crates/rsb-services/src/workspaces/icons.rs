// Added by Robert Einhaus in 2026 (fork of Page011/Astur).
//! Which programs are on a workspace, as icons: the window handles a
//! GlazeWM-compatible server sends are mapped to one image key per program.
//!
//! The key says which program it is, so the model can name it at once and the
//! picture follows from a thread of its own: the shell may read a slow or gone
//! disk for it, and the workspaces must not wait. Program names and paths stay
//! in here; a widget only sees keys and pictures.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use rsb_core::fnv::fnv1a64;
use rsb_core::pixels::IMAGE_KEY_PREFIX;
use windows::Win32::Foundation::{ERROR_SUCCESS, HWND};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
use windows::core::PWSTR;

use super::model::Model;
use crate::Publisher;
use crate::real::apps::{MAX_ID_CHARS, icon_of_app, icon_of_file, launchable_id};
use crate::win::Owned;

/// Programs shown per workspace at most; a widget usually shows fewer.
const MAX_APPS: usize = 16;

/// What a window belongs to: the app id Windows groups it by on the taskbar
/// (a store app, a web app, a program that set one), and its program file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Program {
    id: Option<String>,
    file: Option<String>,
}

impl Program {
    /// Two windows of one program share a key: by app id, else by file.
    fn key(&self) -> Option<Arc<str>> {
        let name = self.id.as_ref().or(self.file.as_ref())?.to_lowercase();
        Some(format!("{IMAGE_KEY_PREFIX}workspaces/{:016x}", fnv1a64(name.as_bytes())).into())
    }
}

/// The app id a window carries itself, as the taskbar reads it. No message is
/// sent to the window.
fn window_app_id(hwnd: HWND) -> Option<String> {
    // SAFETY: plain shell calls; a dead handle is an error.
    let value = unsafe { SHGetPropertyStoreForWindow::<IPropertyStore>(hwnd).ok()?.GetValue(&PKEY_AppUserModel_ID) };
    Some(value.ok()?.to_string()).filter(|id| launchable_id(id, MAX_ID_CHARS))
}

fn program_of(hwnd: HWND, pid: u32) -> Program {
    let mut program = Program { id: window_app_id(hwnd), file: None };
    // SAFETY: plain flag and id; the handle closes on drop.
    let Ok(process) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else { return program };
    let process = Owned(process);
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    if program.id.is_none() {
        // SAFETY: `buf` and `len` describe a writable buffer. Not a packaged app: an error code.
        let r = unsafe { GetApplicationUserModelId(process.get(), &mut len, Some(PWSTR(buf.as_mut_ptr()))) };
        if r == ERROR_SUCCESS {
            // `len` counts the closing zero.
            let id = String::from_utf16_lossy(&buf[..(len as usize).saturating_sub(1).min(buf.len())]);
            program.id = Some(id).filter(|id| launchable_id(id, MAX_ID_CHARS));
        }
        len = buf.len() as u32;
    }
    // SAFETY: as above.
    if unsafe { QueryFullProcessImageNameW(process.get(), PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len) }
        .is_ok()
    {
        program.file = Some(String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())]));
    }
    program
}

/// Loads pictures until the sender is gone. An app id with no entry in the
/// apps folder falls back to the program file, which always has some icon.
fn load(jobs: Receiver<(Arc<str>, Program)>, out: Publisher) {
    // SAFETY: balanced below when it succeeded; this thread is its own apartment.
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    for (key, program) in jobs {
        let image = (program.id.as_deref().and_then(|id| icon_of_app(id).ok()))
            .or_else(|| program.file.as_deref().and_then(|f| icon_of_file(f).ok()));
        match image {
            Some(image) => out.publish_image(key, image),
            None => log::debug!("workspaces: a program has no icon"),
        }
    }
    if com.is_ok() {
        // SAFETY: balances the successful CoInitializeEx above.
        unsafe { CoUninitialize() };
    }
}

/// The programs of the windows seen so far, for one connection.
pub(crate) struct Icons {
    /// By window and process: a window handle is reused after its window is gone.
    seen: HashMap<(i64, u32), Option<Arc<str>>>,
    asked: HashSet<Arc<str>>,
    /// None when the thread could not be started: keys without pictures.
    jobs: Option<Sender<(Arc<str>, Program)>>,
}

impl Icons {
    pub(crate) fn new(out: &Publisher) -> Icons {
        let (tx, rx) = channel();
        let out = out.clone();
        let started = std::thread::Builder::new().name("rsb-ws-icons".into()).spawn(move || load(rx, out));
        Icons { seen: HashMap::new(), asked: HashSet::new(), jobs: started.ok().map(|_| tx) }
    }

    /// Fills in `apps` of every workspace from its windows.
    pub(crate) fn fill(&mut self, model: &mut Model) {
        let mut now = HashMap::new();
        for ws in model.monitors.iter_mut().flat_map(|m| &mut m.workspaces) {
            let mut keys = Vec::new();
            for &h in &ws.windows {
                let hwnd = HWND(h as isize as *mut core::ffi::c_void);
                let mut pid = 0u32;
                // SAFETY: a live out pointer; a dead handle leaves 0.
                unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
                if pid == 0 {
                    continue;
                }
                let known = self.seen.get(&(h, pid)).cloned();
                let key = known.unwrap_or_else(|| self.ask(program_of(hwnd, pid)));
                now.insert((h, pid), key.clone());
                keys.extend(key);
            }
            ws.apps = one_each(keys);
        }
        self.seen = now;
    }

    fn ask(&mut self, program: Program) -> Option<Arc<str>> {
        let key = program.key()?;
        if self.asked.insert(key.clone())
            && let Some(jobs) = &self.jobs
        {
            let _ = jobs.send((key.clone(), program));
        }
        Some(key)
    }
}

/// Each program once, in the order of its first window.
fn one_each(keys: Vec<Arc<str>>) -> Vec<Arc<str>> {
    let mut out: Vec<Arc<str>> = Vec::new();
    for k in keys {
        if out.len() < MAX_APPS && !out.contains(&k) {
            out.push(k);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_shows_once_per_workspace_in_window_order() {
        let k = |s: &str| -> Arc<str> { s.into() };
        assert_eq!(one_each(vec![k("b"), k("a"), k("b"), k("c")]), [k("b"), k("a"), k("c")]);
        assert_eq!(one_each((0..40).map(|i| k(&i.to_string())).collect()).len(), MAX_APPS);
    }

    #[test]
    fn the_key_goes_by_app_id_then_by_file_and_ignores_case() {
        let p = |id: Option<&str>, file: &str| Program { id: id.map(str::to_string), file: Some(file.into()) }.key();
        let edge = p(None, r"C:\Apps\Edge.exe");
        assert_eq!(edge, p(None, r"c:\apps\edge.EXE"));
        assert_ne!(edge, p(Some("Mail.App"), r"C:\Apps\Edge.exe"), "a web app is not its browser");
        assert_eq!(Program::default().key(), None);
        assert!(edge.unwrap().starts_with("rsb-image:workspaces/"), "the hub drops any other prefix");
    }

    #[test]
    fn this_process_is_found_and_its_file_has_an_icon() {
        let me = std::process::id();
        let program = program_of(HWND::default(), me);
        let file = program.file.clone().expect("our own program file");
        assert!(file.to_lowercase().ends_with(".exe"), "{file}");
        assert!(program.key().is_some());
        // SAFETY: balanced below.
        let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let icon = icon_of_file(&file).expect("every program has some icon");
        assert!(icon.width >= 16 && icon.width == icon.height);
        assert!(icon_of_app("no.such.app_0000000000000!App").is_err());
        if com.is_ok() {
            // SAFETY: balances the successful call above.
            unsafe { CoUninitialize() };
        }
    }
}
