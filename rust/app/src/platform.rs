//! Windows integration the window needs (the Electron `dialog` and `shell`
//! calls in `src/main.js`): file and folder pickers, opening a folder,
//! showing a file selected in Explorer, and the Documents folder.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle, WindowHandle,
};
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree};
use windows_sys::Win32::UI::Shell::{
    FOLDERID_Documents, ILCreateFromPathW, ILFree, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
    SHOpenFolderAndSelectItems, ShellExecuteW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SW_SHOWNORMAL, SystemParametersInfoW};

use crate::jobs::SUPPORTED_EXTENSIONS;
use crate::strings;

fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain(Some(0)).collect()
}

/// The user's Documents folder (follows OneDrive/folder redirection), where
/// the first dialog opens, like Electron's `app.getPath('documents')`.
pub fn documents_dir() -> Option<PathBuf> {
    unsafe {
        let mut raw = std::ptr::null_mut();
        let hr = SHGetKnownFolderPath(&FOLDERID_Documents, KF_FLAG_DEFAULT as u32, std::ptr::null_mut(), &mut raw);
        if hr < 0 || raw.is_null() {
            return None;
        }
        let len = (0..).take_while(|&i| *raw.add(i) != 0).count();
        let path = String::from_utf16_lossy(std::slice::from_raw_parts(raw, len));
        CoTaskMemFree(raw as *const _);
        Some(PathBuf::from(path))
    }
}

/// Windows "Animation effects" (Settings > Accessibility > Visual effects),
/// the counterpart of `prefers-reduced-motion` in the Electron UI.
pub fn animations_enabled() -> bool {
    let mut enabled: i32 = 1;
    let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&mut enabled as *mut i32).cast(), 0) };
    ok == 0 || enabled != 0
}

/// Parent for the modal dialogs: the main window's raw handles, copied out
/// so they can outlive the borrow of `slint::Window`. The window outlives
/// every (modal, blocking) dialog it parents.
struct DialogParent {
    window: RawWindowHandle,
    display: RawDisplayHandle,
}

impl DialogParent {
    fn of(window: &slint::Window) -> Option<DialogParent> {
        let handle = window.window_handle();
        Some(DialogParent {
            window: handle.window_handle().ok()?.as_raw(),
            display: handle.display_handle().ok()?.as_raw(),
        })
    }
}

impl HasWindowHandle for DialogParent {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        Ok(unsafe { WindowHandle::borrow_raw(self.window) })
    }
}

impl HasDisplayHandle for DialogParent {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(unsafe { DisplayHandle::borrow_raw(self.display) })
    }
}

fn dialog(parent: &slint::Window, title: &str, start: &Path) -> rfd::FileDialog {
    let dialog = rfd::FileDialog::new().set_title(title).set_directory(start);
    match DialogParent::of(parent) {
        Some(owner) => dialog.set_parent(&owner),
        None => dialog,
    }
}

pub fn pick_files(parent: &slint::Window, start: &Path) -> Vec<PathBuf> {
    dialog(parent, strings::DIALOG_SELECT_FILES, start)
        .add_filter(strings::FILTER_DOCUMENTS, &SUPPORTED_EXTENSIONS)
        .add_filter(strings::FILTER_ALL, &["*"])
        .pick_files()
        .unwrap_or_default()
}

pub fn pick_folder(parent: &slint::Window, start: &Path) -> Option<PathBuf> {
    dialog(parent, strings::DIALOG_SELECT_OUTPUT, start).pick_folder()
}

/// Opens a folder in Explorer. Only existing folders.
pub fn open_folder(dir: &str) -> Result<(), String> {
    if !Path::new(dir).is_dir() {
        return Err(strings::ERR_NOT_FOLDER.to_string());
    }
    let (verb, file) = (wide("open"), wide(dir));
    let result = unsafe {
        ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL)
    };
    // ShellExecute reports success as a value above 32.
    if result as usize > 32 {
        Ok(())
    } else {
        Err(format!("{} ({dir}, código {})", strings::ERR_NOT_FOLDER, result as usize))
    }
}

/// Opens Explorer on the file's folder with the file selected.
pub fn reveal_file(file: &str) -> Result<(), String> {
    let path = wide(file);
    unsafe {
        // Already initialized on the UI thread (winit's drag-and-drop needs
        // OLE); this only covers being called before that.
        CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let item = ILCreateFromPathW(path.as_ptr());
        if item.is_null() {
            return Err(strings::ERR_NOT_FOUND.to_string());
        }
        let hr = SHOpenFolderAndSelectItems(item, 0, std::ptr::null(), 0);
        ILFree(item);
        if hr < 0 { Err(format!("{} (HRESULT {hr:#010x})", strings::ERR_NOT_FOUND)) } else { Ok(()) }
    }
}
