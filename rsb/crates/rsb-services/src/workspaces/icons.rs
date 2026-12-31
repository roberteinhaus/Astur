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
use rsb_core::pixels::{IMAGE_KEY_PREFIX, RgbaImage};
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

/// Added to a key: the picture for a dark bar, and for a light one.
pub(crate) const FOR_BARS: [(&str, bool); 2] = [("@dark", true), ("@light", false)];

/// The icon with an eighth of its side as room around it. One that would sink
/// into the bar gets a soft edge there, light on a dark bar and dark on a light
/// one: most of what shows of it is about as dark, or as light, as the bar.
pub(crate) fn for_bar(icon: &RgbaImage, dark: bool) -> RgbaImage {
    let (w, h) = (icon.width as usize, icon.height as usize);
    let pad = (w.max(h) / 8).max(1);
    let (cw, ch) = (w + 2 * pad, h + 2 * pad);
    let (mut shown, mut sunk) = (0u64, 0u64);
    let mut alpha = vec![0f32; cw * ch];
    let mut out = vec![0u8; cw * ch * 4];
    for (i, px) in icon.data.as_chunks::<4>().0.iter().enumerate() {
        let at = (i / w + pad) * cw + i % w + pad;
        let [r, g, b, a] = px.map(u64::from);
        // Premultiplied, so the brightness is a share of the alpha.
        let bright = (213 * r + 715 * g + 72 * b) / 1000;
        shown += a;
        if (dark && bright * 100 < a * 22) || (!dark && bright * 100 > a * 85) {
            sunk += a;
        }
        alpha[at] = a as f32 / 255.0;
        out[at * 4..at * 4 + 4].copy_from_slice(px);
    }
    if sunk * 2 > shown {
        let reach = pad.div_ceil(2);
        for _ in 0..2 {
            alpha = blur(&alpha, cw, 1, cw, ch, reach);
            alpha = blur(&alpha, 1, cw, ch, cw, reach);
        }
        let (tone, strength) = if dark { (255.0, 0.7) } else { (0.0, 0.5) };
        for (px, edge) in out.as_chunks_mut::<4>().0.iter_mut().zip(alpha) {
            let under = (2.0 * edge).min(1.0) * strength * (1.0 - f32::from(px[3]) / 255.0);
            for c in &mut px[..3] {
                *c = (f32::from(*c) + tone * under).round().min(255.0) as u8;
            }
            px[3] = (f32::from(px[3]) + 255.0 * under).round().min(255.0) as u8;
        }
    }
    RgbaImage::new(cw as u32, ch as u32, out).expect("the data fits the size")
}

/// The mean of `reach` values to either side along lines of `len` values
/// `step` apart; `lines` of them, `next` apart. Beyond the ends is 0.
fn blur(from: &[f32], next: usize, step: usize, len: usize, lines: usize, reach: usize) -> Vec<f32> {
    let mut to = vec![0f32; from.len()];
    for line in 0..lines {
        for i in 0..len {
            let near = i.saturating_sub(reach)..(i + reach + 1).min(len);
            let sum: f32 = near.map(|k| from[line * next + k * step]).sum();
            to[line * next + i * step] = sum / (2 * reach + 1) as f32;
        }
    }
    to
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
            Some(image) => {
                for (suffix, dark) in FOR_BARS {
                    out.publish_image(format!("{key}{suffix}").into(), for_bar(&image, dark));
                }
                out.publish_image(key, image);
            }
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

    /// A square of `rgb` filling 32 x 32.
    fn square(rgb: [u8; 3]) -> RgbaImage {
        let [r, g, b] = rgb;
        RgbaImage::new(32, 32, [r, g, b, 255].repeat(32 * 32)).unwrap()
    }

    /// The pixel in the middle of the room to the left of the icon.
    fn beside(icon: &RgbaImage) -> [u8; 4] {
        icon.data[(20 * 40 + 2) * 4..][..4].try_into().unwrap()
    }

    #[test]
    fn only_an_icon_that_would_sink_into_the_bar_gets_an_edge() {
        let (black, white, red) = (square([12, 12, 12]), square([250, 250, 250]), square([239, 57, 57]));
        for (icon, dark, edge) in [
            (&black, true, true),
            (&black, false, false),
            (&white, true, false),
            (&white, false, true),
            (&red, true, false),
            (&red, false, false),
        ] {
            let made = for_bar(icon, dark);
            assert_eq!((made.width, made.height), (40, 40), "every icon is the same size with its room");
            let [r, g, b, a] = beside(&made);
            assert_eq!(a > 40, edge, "alpha {a}");
            assert!(r <= a && g <= a && b <= a, "premultiplied");
            if edge {
                assert_eq!(r > 40, dark, "light on a dark bar, dark on a light one: {r}");
            }
            // The icon itself is untouched, and the edge fades out.
            assert_eq!(made.data[(20 * 40 + 20) * 4..][..4], icon.data[..4]);
            assert!(made.data[3] < a.max(1), "the corner is fainter than the side");
        }
        // Nothing to see, nothing to do.
        let empty = RgbaImage::new(8, 8, vec![0; 256]).unwrap();
        assert!(for_bar(&empty, true).data.iter().all(|v| *v == 0));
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
