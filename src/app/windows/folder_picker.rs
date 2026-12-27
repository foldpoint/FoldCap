//! Windows 文件夹选择对话框：优先使用 Vista/Win7+ 原生 `IFileOpenDialog`（仅依赖 ole32.dll），
//! 不可用时自动回退到 `SHBrowseForFolderW`（shell32.dll）。

use core::ffi::c_void;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{HWND, MAX_PATH};
use windows_sys::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
    CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows_sys::Win32::UI::Shell::{
    BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW, SHBrowseForFolderW, SHGetPathFromIDListW,
};
use windows_sys::core::{GUID, HRESULT};

use super::to_wide;

const CLSID_FILE_OPEN_DIALOG: GUID = GUID::from_u128(0xdc1c5a9c_e88a_4dde_a5a1_60f82a20aef7);
const IID_IFILE_DIALOG: GUID = GUID::from_u128(0x42f85136_db7e_439c_85f1_e4075d135fc8);

const FOS_PICKFOLDERS: u32 = 0x0000_0020;
const FOS_FORCEFILESYSTEM: u32 = 0x0000_0040;
const FOS_PATHMUSTEXIST: u32 = 0x0000_0800;
const SIGDN_FILESYSPATH: u32 = 0x8005_8000;
const HRESULT_CANCELLED: HRESULT = 0x8007_04C7u32 as i32; // HRESULT_FROM_WIN32(ERROR_CANCELLED)
const RPC_E_CHANGED_MODE: HRESULT = 0x8001_0106u32 as i32;

#[repr(C)]
struct IUnknownVtbl {
    query_interface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

#[repr(C)]
struct IFileDialogVtbl {
    base: IUnknownVtbl,
    // IModalWindow
    show: unsafe extern "system" fn(*mut IFileDialog, HWND) -> HRESULT,
    // IFileDialog (索引 4..20 严格对应 Windows SDK ShObjIdl_core.h)
    _set_file_types: *const c_void,
    _set_file_type_index: *const c_void,
    _get_file_type_index: *const c_void,
    _advise: *const c_void,
    _unadvise: *const c_void,
    set_options: unsafe extern "system" fn(*mut IFileDialog, u32) -> HRESULT,
    get_options: unsafe extern "system" fn(*mut IFileDialog, *mut u32) -> HRESULT,
    _set_default_folder: *const c_void,
    _set_folder: *const c_void,
    _get_folder: *const c_void,
    _get_current_selection: *const c_void,
    _set_file_name: *const c_void,
    _get_file_name: *const c_void,
    set_title: unsafe extern "system" fn(*mut IFileDialog, *const u16) -> HRESULT,
    _set_ok_button_label: *const c_void,
    _set_file_name_label: *const c_void,
    get_result: unsafe extern "system" fn(*mut IFileDialog, *mut *mut IShellItem) -> HRESULT,
}

#[repr(C)]
struct IFileDialog {
    vtbl: *const IFileDialogVtbl,
}

#[repr(C)]
struct IShellItemVtbl {
    base: IUnknownVtbl,
    _bind_to_handler: *const c_void,
    _get_parent: *const c_void,
    get_display_name: unsafe extern "system" fn(*mut IShellItem, u32, *mut *mut u16) -> HRESULT,
}

#[repr(C)]
struct IShellItem {
    vtbl: *const IShellItemVtbl,
}

pub fn pick_folder(owner: HWND, title: &str) -> Option<PathBuf> {
    match pick_folder_modern(owner, title) {
        ModernPick::Selected(path) => Some(path),
        ModernPick::Cancelled => None,
        ModernPick::Unavailable => pick_folder_legacy(owner, title),
    }
}

enum ModernPick {
    Selected(PathBuf),
    Cancelled,
    Unavailable,
}

fn pick_folder_modern(owner: HWND, title: &str) -> ModernPick {
    // SAFETY: 遵循 COM STA 初始化/反初始化与引用计数配对规则。
    unsafe {
        let init_hr = CoInitializeEx(
            null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        );
        let should_uninit = init_hr >= 0;
        if init_hr < 0 && init_hr != RPC_E_CHANGED_MODE {
            return ModernPick::Unavailable;
        }

        let outcome = run_file_dialog(owner, title);

        if should_uninit {
            CoUninitialize();
        }
        outcome
    }
}

unsafe fn run_file_dialog(owner: HWND, title: &str) -> ModernPick {
    let mut raw: *mut c_void = null_mut();
    let hr = unsafe {
        CoCreateInstance(
            &CLSID_FILE_OPEN_DIALOG,
            null_mut(),
            CLSCTX_INPROC_SERVER,
            &IID_IFILE_DIALOG,
            &mut raw,
        )
    };
    if hr < 0 || raw.is_null() {
        return ModernPick::Unavailable;
    }

    let dialog = raw as *mut IFileDialog;
    let vtbl = unsafe { &*(*dialog).vtbl };

    let mut options: u32 = 0;
    let _ = unsafe { (vtbl.get_options)(dialog, &mut options) };
    let _ = unsafe {
        (vtbl.set_options)(
            dialog,
            options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST,
        )
    };
    let wide_title = to_wide(title);
    let _ = unsafe { (vtbl.set_title)(dialog, wide_title.as_ptr()) };

    let show_hr = unsafe { (vtbl.show)(dialog, owner) };
    let outcome = if show_hr == HRESULT_CANCELLED {
        ModernPick::Cancelled
    } else if show_hr < 0 {
        ModernPick::Unavailable
    } else {
        let mut item: *mut IShellItem = null_mut();
        if unsafe { (vtbl.get_result)(dialog, &mut item) } >= 0 && !item.is_null() {
            let item_vtbl = unsafe { &*(*item).vtbl };
            let mut path_ptr: *mut u16 = null_mut();
            let path =
                if unsafe { (item_vtbl.get_display_name)(item, SIGDN_FILESYSPATH, &mut path_ptr) }
                    >= 0
                    && !path_ptr.is_null()
                {
                    let parsed = unsafe { wide_ptr_to_path(path_ptr) };
                    unsafe { CoTaskMemFree(path_ptr as *const c_void) };
                    parsed
                } else {
                    None
                };
            unsafe { (item_vtbl.base.release)(item as *mut c_void) };
            path.map_or(ModernPick::Cancelled, ModernPick::Selected)
        } else {
            ModernPick::Cancelled
        }
    };

    unsafe { (vtbl.base.release)(dialog as *mut c_void) };
    outcome
}

fn pick_folder_legacy(owner: HWND, title: &str) -> Option<PathBuf> {
    let wide_title = to_wide(title);
    // SAFETY: BROWSEINFOW 结构体在调用期间有效，返回的 PIDL 通过 CoTaskMemFree 释放。
    unsafe {
        let mut bi: BROWSEINFOW = std::mem::zeroed();
        bi.hwndOwner = owner;
        bi.lpszTitle = wide_title.as_ptr();
        bi.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE;
        let pidl = SHBrowseForFolderW(&bi);
        if pidl.is_null() {
            return None;
        }
        let mut buf = [0u16; MAX_PATH as usize];
        let ok = SHGetPathFromIDListW(pidl, buf.as_mut_ptr()) != 0;
        CoTaskMemFree(pidl as *const c_void);
        if !ok {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        if len == 0 {
            return None;
        }
        Some(PathBuf::from(OsString::from_wide(&buf[..len])))
    }
}

unsafe fn wide_ptr_to_path(ptr: *const u16) -> Option<PathBuf> {
    let mut len = 0usize;
    while unsafe { *ptr.add(len) } != 0 {
        len += 1;
        if len > 32_768 {
            break;
        }
    }
    if len == 0 {
        return None;
    }
    let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
    Some(PathBuf::from(OsString::from_wide(slice)))
}
