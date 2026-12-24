//! COM plumbing for the IExplorerCommand shell extension (Windows only).
//!
//! Explorer (via the packaged COM surrogate, dllhost.exe) creates one of
//! the two root command classes declared in `shell/AppxManifest.xml`:
//! `CompressRoot` (a submenu: one-click ZIP/TAR.ZST here, or open the app)
//! for files/folders and `ArchiveRoot` (a submenu) for archive
//! files. Invoke launches the sibling `BoltArc.exe` with every selected
//! path in a single command line.

use crate::{build_command_line, compress_visible, VerbKind, CLSID_ARCHIVE, CLSID_COMPRESS};
use std::cell::Cell;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, AtomicUsize, Ordering};
use windows::core::{implement, IUnknown, Interface, Ref, Result, GUID, HRESULT, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, CLASS_E_NOAGGREGATION, E_NOTIMPL, E_OUTOFMEMORY, E_POINTER, HINSTANCE, HMODULE,
    S_FALSE, S_OK,
};
use windows::Win32::System::Com::{CoTaskMemAlloc, CoTaskMemFree, IBindCtx, IClassFactory};
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::System::Threading::{
    CreateProcessW, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, STARTUPINFOW,
};
use windows::Win32::UI::Shell::{
    IEnumExplorerCommand, IExplorerCommand, IShellItemArray, ECF_DEFAULT, ECF_HASSUBCOMMANDS,
    ECS_ENABLED, ECS_HIDDEN, SIGDN_FILESYSPATH,
};

static MODULE: AtomicUsize = AtomicUsize::new(0);
static OBJECTS: AtomicIsize = AtomicIsize::new(0);
static LOCKS: AtomicIsize = AtomicIsize::new(0);

fn guid_u128(kind: VerbKind) -> GUID {
    // Keep in sync with VerbKind::canonical_guid / AppxManifest.xml.
    GUID::from_u128(match kind {
        VerbKind::CompressRoot => 0x30c7_b395_3df9_4746_ba22_d888_c80f_4eca,
        VerbKind::CompressZipHere => 0xa1f3_c2d4_5e6b_4a7c_8d9e_0f1a_2b3c_4d5e,
        VerbKind::CompressZstHere => 0xb2e4_d3c5_6f7a_4b8d_9e0f_1a2b_3c4d_5e6f,
        VerbKind::Compress => 0xc3d5_e4f6_7a8b_4c9e_af10_2b3c_4d5e_6f70,
        VerbKind::ArchiveRoot => 0x3083_804c_49d4_4caf_888c_4b9a_21db_0c07,
        VerbKind::ExtractHere => 0xe4d4_8a0f_695b_4970_beed_1794_1d92_9eea,
        VerbKind::ExtractToFolder => 0x3660_e52b_c766_4a9a_88f3_9618_6070_8b84,
        VerbKind::Open => 0x5b75_b22f_eab6_43c6_a645_2e4b_0b7d_8cdc,
    })
}

/// Allocate a COM-owned wide string (Explorer frees it with CoTaskMemFree).
fn alloc_pwstr(text: &str) -> Result<PWSTR> {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = wide.len() * 2;
    let ptr = unsafe { CoTaskMemAlloc(bytes) } as *mut u16;
    if ptr.is_null() {
        return Err(E_OUTOFMEMORY.into());
    }
    unsafe { std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len()) };
    Ok(PWSTR(ptr))
}

fn dll_path() -> Option<PathBuf> {
    let module = MODULE.load(Ordering::SeqCst);
    if module == 0 {
        return None;
    }
    let mut buf = vec![0u16; 1024];
    let len = unsafe { GetModuleFileNameW(Some(HMODULE(module as *mut c_void)), &mut buf) };
    if len == 0 {
        return None;
    }
    buf.truncate(len as usize);
    Some(PathBuf::from(String::from_utf16_lossy(&buf)))
}

/// BoltArc.exe lives next to this DLL in the install folder (the sparse
/// package's external location). Fall back to the parent folder, then to a
/// bare name resolved by Windows.
fn exe_path() -> PathBuf {
    if let Some(dll) = dll_path() {
        if let Some(dir) = dll.parent() {
            let sibling = dir.join("BoltArc.exe");
            if sibling.exists() {
                return sibling;
            }
            if let Some(parent) = dir.parent() {
                let up = parent.join("BoltArc.exe");
                if up.exists() {
                    return up;
                }
            }
            return sibling;
        }
    }
    PathBuf::from("BoltArc.exe")
}

fn selection_paths(array: Ref<IShellItemArray>) -> Vec<String> {
    let Some(array) = array.as_ref() else {
        return Vec::new();
    };
    let mut paths = Vec::new();
    unsafe {
        let Ok(count) = array.GetCount() else {
            return paths;
        };
        for i in 0..count {
            let Ok(item) = array.GetItemAt(i) else {
                continue;
            };
            if let Ok(name) = item.GetDisplayName(SIGDN_FILESYSPATH) {
                if let Ok(path) = name.to_string() {
                    if !path.is_empty() {
                        paths.push(path);
                    }
                }
                CoTaskMemFree(Some(name.0 as *const c_void));
            }
        }
    }
    paths
}

fn launch(kind: VerbKind, paths: &[String]) -> Result<()> {
    let exe = exe_path();
    let exe_str = exe.to_string_lossy().to_string();
    let Some(command) = build_command_line(&exe_str, kind, paths) else {
        return Ok(());
    };
    let exe_wide: Vec<u16> = exe_str.encode_utf16().chain(std::iter::once(0)).collect();
    let mut cmd_wide: Vec<u16> = command.encode_utf16().chain(std::iter::once(0)).collect();
    let startup = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut process = PROCESS_INFORMATION::default();
    unsafe {
        CreateProcessW(
            windows::core::PCWSTR(exe_wide.as_ptr()),
            Some(PWSTR(cmd_wide.as_mut_ptr())),
            None,
            None,
            false,
            PROCESS_CREATION_FLAGS(0),
            None,
            windows::core::PCWSTR::null(),
            &startup,
            &mut process,
        )?;
        let _ = CloseHandle(process.hThread);
        let _ = CloseHandle(process.hProcess);
    }
    Ok(())
}

#[implement(IExplorerCommand)]
struct Command(VerbKind);

impl Command {
    fn new(kind: VerbKind) -> Self {
        OBJECTS.fetch_add(1, Ordering::SeqCst);
        Self(kind)
    }
}

impl Drop for Command {
    fn drop(&mut self) {
        OBJECTS.fetch_sub(1, Ordering::SeqCst);
    }
}

impl windows::Win32::UI::Shell::IExplorerCommand_Impl for Command_Impl {
    fn GetTitle(&self, _items: Ref<IShellItemArray>) -> Result<PWSTR> {
        alloc_pwstr(self.0.title())
    }

    fn GetIcon(&self, _items: Ref<IShellItemArray>) -> Result<PWSTR> {
        // BoltArc icon: first icon resource of the app exe (the DLL also
        // embeds the same icon as a fallback if the exe is missing).
        let exe = exe_path();
        if exe.exists() {
            alloc_pwstr(&format!("{},0", exe.to_string_lossy()))
        } else if let Some(dll) = dll_path() {
            alloc_pwstr(&format!("{},0", dll.to_string_lossy()))
        } else {
            alloc_pwstr("BoltArc.exe,0")
        }
    }

    fn GetToolTip(&self, _items: Ref<IShellItemArray>) -> Result<PWSTR> {
        alloc_pwstr(self.0.tooltip())
    }

    fn GetCanonicalName(&self) -> Result<GUID> {
        Ok(guid_u128(self.0))
    }

    fn GetState(
        &self,
        items: Ref<IShellItemArray>,
        _ok_to_be_slow: windows::core::BOOL,
    ) -> Result<u32> {
        let state = match self.0 {
            // Archives get the archive submenu; compress would be noise.
            VerbKind::CompressRoot if !compress_visible(&selection_paths(items)) => ECS_HIDDEN,
            _ => ECS_ENABLED,
        };
        Ok(state.0 as u32)
    }

    fn Invoke(&self, items: Ref<IShellItemArray>, _bind_ctx: Ref<IBindCtx>) -> Result<()> {
        let paths = selection_paths(items);
        launch(self.0, &paths)
    }

    fn GetFlags(&self) -> Result<u32> {
        let flags = if matches!(self.0, VerbKind::ArchiveRoot | VerbKind::CompressRoot) {
            ECF_HASSUBCOMMANDS
        } else {
            ECF_DEFAULT
        };
        Ok(flags.0 as u32)
    }

    fn EnumSubCommands(&self) -> Result<IEnumExplorerCommand> {
        let subs = self.0.subcommands();
        if subs.is_empty() {
            return Err(E_NOTIMPL.into());
        }
        let items: Vec<IExplorerCommand> =
            subs.iter().map(|kind| Command::new(*kind).into()).collect();
        Ok(SubCommands::new(items).into())
    }
}

#[implement(IEnumExplorerCommand)]
struct SubCommands {
    items: Vec<IExplorerCommand>,
    index: Cell<usize>,
}

impl SubCommands {
    fn new(items: Vec<IExplorerCommand>) -> Self {
        OBJECTS.fetch_add(1, Ordering::SeqCst);
        Self {
            items,
            index: Cell::new(0),
        }
    }
}

impl Drop for SubCommands {
    fn drop(&mut self) {
        OBJECTS.fetch_sub(1, Ordering::SeqCst);
    }
}

impl windows::Win32::UI::Shell::IEnumExplorerCommand_Impl for SubCommands_Impl {
    fn Next(
        &self,
        celt: u32,
        commands: *mut Option<IExplorerCommand>,
        fetched: *mut u32,
    ) -> HRESULT {
        if commands.is_null() {
            return E_POINTER;
        }
        let mut done = 0u32;
        let mut index = self.index.get();
        while done < celt && index < self.items.len() {
            unsafe {
                *commands.add(done as usize) = Some(self.items[index].clone());
            }
            index += 1;
            done += 1;
        }
        self.index.set(index);
        if !fetched.is_null() {
            unsafe { *fetched = done };
        }
        if done == celt {
            S_OK
        } else {
            S_FALSE
        }
    }

    fn Skip(&self, celt: u32) -> Result<()> {
        let next = self.index.get().saturating_add(celt as usize);
        if next > self.items.len() {
            self.index.set(self.items.len());
            Err(S_FALSE.into())
        } else {
            self.index.set(next);
            Ok(())
        }
    }

    fn Reset(&self) -> Result<()> {
        self.index.set(0);
        Ok(())
    }

    fn Clone(&self) -> Result<IEnumExplorerCommand> {
        let clone = SubCommands::new(self.items.clone());
        clone.index.set(self.index.get());
        Ok(clone.into())
    }
}

#[implement(IClassFactory)]
struct Factory(VerbKind);

impl Factory {
    fn new(kind: VerbKind) -> Self {
        OBJECTS.fetch_add(1, Ordering::SeqCst);
        Self(kind)
    }
}

impl Drop for Factory {
    fn drop(&mut self) {
        OBJECTS.fetch_sub(1, Ordering::SeqCst);
    }
}

impl windows::Win32::System::Com::IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<IUnknown>,
        riid: *const GUID,
        object: *mut *mut c_void,
    ) -> Result<()> {
        if object.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe { *object = std::ptr::null_mut() };
        if outer.as_ref().is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let command: IExplorerCommand = Command::new(self.0).into();
        let hr = unsafe { command.query(riid, object) };
        hr.ok()
    }

    fn LockServer(&self, lock: windows::core::BOOL) -> Result<()> {
        if lock.as_bool() {
            LOCKS.fetch_add(1, Ordering::SeqCst);
        } else {
            LOCKS.fetch_sub(1, Ordering::SeqCst);
        }
        Ok(())
    }
}

#[no_mangle]
pub extern "system" fn DllMain(
    instance: HINSTANCE,
    _reason: u32,
    _reserved: *mut c_void,
) -> windows::core::BOOL {
    MODULE.store(instance.0 as usize, Ordering::SeqCst);
    windows::core::BOOL(1)
}

#[no_mangle]
pub extern "system" fn DllGetClassObject(
    clsid: *const GUID,
    riid: *const GUID,
    object: *mut *mut c_void,
) -> HRESULT {
    if clsid.is_null() || object.is_null() {
        return E_POINTER;
    }
    unsafe { *object = std::ptr::null_mut() };
    let kind = unsafe {
        if *clsid == guid_u128(VerbKind::CompressRoot) {
            VerbKind::CompressRoot
        } else if *clsid == guid_u128(VerbKind::ArchiveRoot) {
            VerbKind::ArchiveRoot
        } else {
            return windows::Win32::Foundation::CLASS_E_CLASSNOTAVAILABLE;
        }
    };
    let factory: IClassFactory = Factory::new(kind).into();
    unsafe { factory.query(riid, object) }
}

#[no_mangle]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    if OBJECTS.load(Ordering::SeqCst) == 0 && LOCKS.load(Ordering::SeqCst) == 0 {
        S_OK
    } else {
        S_FALSE
    }
}

// Referenced for documentation parity with the manifest; the GUIDs above
// are the compiled form of these strings.
const _: (&str, &str) = (CLSID_COMPRESS, CLSID_ARCHIVE);
