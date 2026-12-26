#![cfg(windows)]
#![allow(non_snake_case)]

use lsenext_core::{
    ask_yes_no, clear_state, copy_picked_links, create_links_from_paths, drop_picked_links,
    inspect_link, is_link, load_state, replace_link_with, save_sources, show_error, show_info,
    LinkKind, SelectionState,
};
use std::ffi::c_void;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
#[cfg(feature = "diagnostics")]
use std::process::Command;
use std::sync::OnceLock;
use windows::core::{implement, Interface, GUID, HRESULT, HSTRING, PCSTR, PWSTR};
use windows::Win32::Foundation::{
    BOOL, CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_NOTIMPL, E_OUTOFMEMORY,
    E_POINTER, HINSTANCE, HMODULE, S_FALSE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoTaskMemAlloc, CoTaskMemFree, IBindCtx, IClassFactory, IClassFactory_Impl,
    CLSCTX_INPROC_SERVER,
};
use windows::Win32::System::LibraryLoader::{DisableThreadLibraryCalls, GetModuleFileNameW};
use windows::Win32::UI::Shell::{
    FOS_PICKFOLDERS, IEnumExplorerCommand, IEnumExplorerCommand_Impl, IExplorerCommand,
    IExplorerCommand_Impl, IFileOpenDialog, IShellItem, IShellItemArray, ECF_DEFAULT, ECF_HASSUBCOMMANDS,
    ECS_DISABLED, ECS_ENABLED, ECS_HIDDEN, SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
};

pub const CLSID_LSENEXT_FILE_ROOT: GUID = GUID::from_u128(0x32ad61d5_1919_4582_95dc_d9eb0bb6e000);
pub const CLSID_LSENEXT_PICK_SOURCE: GUID = GUID::from_u128(0x32ad61d5_1919_4582_95dc_d9eb0bb6e001);
pub const CLSID_LSENEXT_DROP_SYMLINK: GUID =
    GUID::from_u128(0x32ad61d5_1919_4582_95dc_d9eb0bb6e002);
pub const CLSID_LSENEXT_DROP_RELATIVE_SYMLINK: GUID =
    GUID::from_u128(0x32ad61d5_1919_4582_95dc_d9eb0bb6e009);
pub const CLSID_LSENEXT_DROP_JUNCTION: GUID =
    GUID::from_u128(0x32ad61d5_1919_4582_95dc_d9eb0bb6e003);
pub const CLSID_LSENEXT_CLEAR_SOURCE: GUID =
    GUID::from_u128(0x32ad61d5_1919_4582_95dc_d9eb0bb6e004);
pub const CLSID_LSENEXT_DIRECTORY_ROOT: GUID =
    GUID::from_u128(0x32ad61d5_1919_4582_95dc_d9eb0bb6e005);
pub const CLSID_LSENEXT_BACKGROUND_ROOT: GUID =
    GUID::from_u128(0x32ad61d5_1919_4582_95dc_d9eb0bb6e006);
pub const CLSID_LSENEXT_DIAGNOSTICS: GUID = GUID::from_u128(0x32ad61d5_1919_4582_95dc_d9eb0bb6e007);
pub const CLSID_LSENEXT_DROP_HARDLINK: GUID =
    GUID::from_u128(0x32ad61d5_1919_4582_95dc_d9eb0bb6e008);
pub const CLSID_LSENEXT_CREATE_SYMBOLIC: GUID =
    GUID::from_u128(0x32ad61d5_1919_4582_95dc_d9eb0bb6e00a);
pub const CLSID_LSENEXT_CREATE_RELATIVE_SYMBOLIC: GUID =
    GUID::from_u128(0x32ad61d5_1919_4582_95dc_d9eb0bb6e00b);
pub const CLSID_LSENEXT_CREATE_JUNCTION: GUID =
    GUID::from_u128(0x32ad61d5_1919_4582_95dc_d9eb0bb6e00c);
pub const CLSID_LSENEXT_CREATE_HARDLINK: GUID =
    GUID::from_u128(0x32ad61d5_1919_4582_95dc_d9eb0bb6e00d);
pub const CLSID_LSENEXT_DROP_LINK_COPY: GUID =
    GUID::from_u128(0x32ad61d5_1919_4582_95dc_d9eb0bb6e00e);
pub const CLSID_LSENEXT_REPLACE_LINK: GUID =
    GUID::from_u128(0x32ad61d5_1919_4582_95dc_d9eb0bb6e00f);
pub const CLSID_LSENEXT_INSPECT_LINK: GUID =
    GUID::from_u128(0x32ad61d5_1919_4582_95dc_d9eb0bb6e010);

static MODULE_PATH: OnceLock<PathBuf> = OnceLock::new();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootKind {
    File,
    Directory,
    Background,
}

impl RootKind {
    pub const fn clsid(&self) -> GUID {
        match self {
            Self::File => CLSID_LSENEXT_FILE_ROOT,
            Self::Directory => CLSID_LSENEXT_DIRECTORY_ROOT,
            Self::Background => CLSID_LSENEXT_BACKGROUND_ROOT,
        }
    }

    pub fn from_clsid(guid: &GUID) -> Option<Self> {
        match *guid {
            CLSID_LSENEXT_FILE_ROOT => Some(Self::File),
            CLSID_LSENEXT_DIRECTORY_ROOT => Some(Self::Directory),
            CLSID_LSENEXT_BACKGROUND_ROOT => Some(Self::Background),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandKind {
    PickSource,
    DropSymbolic,
    DropRelativeSymbolic,
    DropJunction,
    DropHardLink,
    CreateSymbolic,
    CreateRelativeSymbolic,
    CreateJunction,
    CreateHardLink,
    DropLinkCopy,
    ReplaceLink,
    InspectLink,
    ClearSource,
    #[cfg(feature = "diagnostics")]
    Diagnostics,
}

impl CommandKind {
    pub const fn clsid(&self) -> GUID {
        match self {
            Self::PickSource => CLSID_LSENEXT_PICK_SOURCE,
            Self::DropSymbolic => CLSID_LSENEXT_DROP_SYMLINK,
            Self::DropRelativeSymbolic => CLSID_LSENEXT_DROP_RELATIVE_SYMLINK,
            Self::DropJunction => CLSID_LSENEXT_DROP_JUNCTION,
            Self::DropHardLink => CLSID_LSENEXT_DROP_HARDLINK,
            Self::CreateSymbolic => CLSID_LSENEXT_CREATE_SYMBOLIC,
            Self::CreateRelativeSymbolic => CLSID_LSENEXT_CREATE_RELATIVE_SYMBOLIC,
            Self::CreateJunction => CLSID_LSENEXT_CREATE_JUNCTION,
            Self::CreateHardLink => CLSID_LSENEXT_CREATE_HARDLINK,
            Self::DropLinkCopy => CLSID_LSENEXT_DROP_LINK_COPY,
            Self::ReplaceLink => CLSID_LSENEXT_REPLACE_LINK,
            Self::InspectLink => CLSID_LSENEXT_INSPECT_LINK,
            Self::ClearSource => CLSID_LSENEXT_CLEAR_SOURCE,
            #[cfg(feature = "diagnostics")]
            Self::Diagnostics => CLSID_LSENEXT_DIAGNOSTICS,
        }
    }

    pub fn from_clsid(guid: &GUID) -> Option<Self> {
        match *guid {
            CLSID_LSENEXT_PICK_SOURCE => Some(Self::PickSource),
            CLSID_LSENEXT_DROP_SYMLINK => Some(Self::DropSymbolic),
            CLSID_LSENEXT_DROP_RELATIVE_SYMLINK => Some(Self::DropRelativeSymbolic),
            CLSID_LSENEXT_DROP_JUNCTION => Some(Self::DropJunction),
            CLSID_LSENEXT_DROP_HARDLINK => Some(Self::DropHardLink),
            CLSID_LSENEXT_CREATE_SYMBOLIC => Some(Self::CreateSymbolic),
            CLSID_LSENEXT_CREATE_RELATIVE_SYMBOLIC => Some(Self::CreateRelativeSymbolic),
            CLSID_LSENEXT_CREATE_JUNCTION => Some(Self::CreateJunction),
            CLSID_LSENEXT_CREATE_HARDLINK => Some(Self::CreateHardLink),
            CLSID_LSENEXT_DROP_LINK_COPY => Some(Self::DropLinkCopy),
            CLSID_LSENEXT_REPLACE_LINK => Some(Self::ReplaceLink),
            CLSID_LSENEXT_INSPECT_LINK => Some(Self::InspectLink),
            CLSID_LSENEXT_CLEAR_SOURCE => Some(Self::ClearSource),
            #[cfg(feature = "diagnostics")]
            CLSID_LSENEXT_DIAGNOSTICS => Some(Self::Diagnostics),
            _ => None,
        }
    }

    const fn is_drop(&self) -> bool {
        matches!(
            self,
            Self::DropSymbolic
                | Self::DropRelativeSymbolic
                | Self::DropJunction
                | Self::DropHardLink
                | Self::DropLinkCopy
        )
    }

    pub const fn title(&self) -> &'static str {
        match self {
            Self::PickSource => "Pick Link Source",
            Self::DropSymbolic => LinkKind::Symbolic.drop_title(),
            Self::DropRelativeSymbolic => LinkKind::RelativeSymbolic.drop_title(),
            Self::DropJunction => LinkKind::Junction.drop_title(),
            Self::DropHardLink => LinkKind::HardLink.drop_title(),
            Self::CreateSymbolic => LinkKind::Symbolic.create_title(),
            Self::CreateRelativeSymbolic => LinkKind::RelativeSymbolic.create_title(),
            Self::CreateJunction => LinkKind::Junction.create_title(),
            Self::CreateHardLink => LinkKind::HardLink.create_title(),
            Self::DropLinkCopy => "Drop Copy of Link",
            Self::ReplaceLink => "Replace Link Target...",
            Self::InspectLink => "Inspect Link",
            Self::ClearSource => "Clear Link Source",
            #[cfg(feature = "diagnostics")]
            Self::Diagnostics => "Debug Diagnostics",
        }
    }
}

#[implement(IExplorerCommand)]
struct RootCommand {
    kind: RootKind,
}

#[implement(IExplorerCommand)]
struct MenuCommand {
    kind: CommandKind,
}

#[implement(IEnumExplorerCommand)]
struct CommandEnum {
    commands: Vec<IExplorerCommand>,
    index: std::cell::Cell<usize>,
}

impl IExplorerCommand_Impl for RootCommand_Impl {
    fn GetTitle(&self, _items: Option<&IShellItemArray>) -> windows::core::Result<PWSTR> {
        alloc_pwstr("LSENext")
    }

    fn GetIcon(&self, _items: Option<&IShellItemArray>) -> windows::core::Result<PWSTR> {
        icon_path()
            .and_then(|path| path.to_str().map(alloc_pwstr))
            .unwrap_or_else(|| Err(E_NOTIMPL.into()))
    }

    fn GetToolTip(&self, _items: Option<&IShellItemArray>) -> windows::core::Result<PWSTR> {
        alloc_pwstr("LSENext")
    }

    fn GetCanonicalName(&self) -> windows::core::Result<GUID> {
        Ok(self.kind.clsid())
    }

    fn GetState(
        &self,
        _items: Option<&IShellItemArray>,
        _ok_to_be_slow: BOOL,
    ) -> windows::core::Result<u32> {
        // An empty submenu would be a dead end: a folder background offers
        // nothing until a source is picked.
        let state = if menu_command_kinds(self.kind, load_state().ok().flatten()).is_empty() {
            ECS_HIDDEN
        } else {
            ECS_ENABLED
        };
        Ok(state.0 as u32)
    }

    fn Invoke(
        &self,
        _items: Option<&IShellItemArray>,
        _bind_ctx: Option<&IBindCtx>,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn GetFlags(&self) -> windows::core::Result<u32> {
        Ok((ECF_DEFAULT.0 | ECF_HASSUBCOMMANDS.0) as u32)
    }

    fn EnumSubCommands(&self) -> windows::core::Result<IEnumExplorerCommand> {
        enumerate_commands(self.kind)
    }
}

impl IExplorerCommand_Impl for MenuCommand_Impl {
    fn GetTitle(&self, _items: Option<&IShellItemArray>) -> windows::core::Result<PWSTR> {
        alloc_pwstr(self.kind.title())
    }

    fn GetIcon(&self, _items: Option<&IShellItemArray>) -> windows::core::Result<PWSTR> {
        icon_path()
            .and_then(|path| path.to_str().map(alloc_pwstr))
            .unwrap_or_else(|| Err(E_NOTIMPL.into()))
    }

    fn GetToolTip(&self, items: Option<&IShellItemArray>) -> windows::core::Result<PWSTR> {
        self.GetTitle(items)
    }

    fn GetCanonicalName(&self) -> windows::core::Result<GUID> {
        Ok(self.kind.clsid())
    }

    fn GetState(
        &self,
        items: Option<&IShellItemArray>,
        _ok_to_be_slow: BOOL,
    ) -> windows::core::Result<u32> {
        let state = match self.kind {
            CommandKind::PickSource => ECS_ENABLED,
            #[cfg(feature = "diagnostics")]
            CommandKind::Diagnostics => ECS_ENABLED,
            kind if kind.is_drop() && !has_single_target(items) => ECS_DISABLED,
            CommandKind::DropSymbolic
            | CommandKind::DropRelativeSymbolic
            | CommandKind::ClearSource => {
                if load_state().ok().flatten().is_some() {
                    ECS_ENABLED
                } else {
                    ECS_DISABLED
                }
            }
            CommandKind::DropJunction => {
                if load_state()
                    .ok()
                    .flatten()
                    .map(|state| LinkKind::Junction.supports_sources(&state.sources))
                    .unwrap_or(false)
                {
                    ECS_ENABLED
                } else {
                    ECS_HIDDEN
                }
            }
            CommandKind::DropHardLink => {
                if load_state()
                    .ok()
                    .flatten()
                    .map(|state| LinkKind::HardLink.supports_sources(&state.sources))
                    .unwrap_or(false)
                {
                    ECS_ENABLED
                } else {
                    ECS_HIDDEN
                }
            }
            CommandKind::DropLinkCopy => {
                // Checking every item could slow the menu down for a large
                // pick. Anything that is not a link is reported on use.
                const CHECKED: usize = 16;
                let all_links = load_state().ok().flatten().is_some_and(|state| {
                    state.sources.iter().take(CHECKED).all(|source| is_link(&source.path))
                });
                if all_links {
                    ECS_ENABLED
                } else {
                    ECS_HIDDEN
                }
            }
            CommandKind::ReplaceLink | CommandKind::InspectLink => {
                if single_item_path(items).is_ok_and(|path| is_link(&path)) {
                    ECS_ENABLED
                } else {
                    ECS_HIDDEN
                }
            }
            CommandKind::CreateSymbolic | CommandKind::CreateRelativeSymbolic => ECS_ENABLED,
            CommandKind::CreateJunction => {
                if items_all_dirs(items) {
                    ECS_ENABLED
                } else {
                    ECS_HIDDEN
                }
            }
            CommandKind::CreateHardLink => {
                if items_all_files(items) {
                    ECS_ENABLED
                } else {
                    ECS_HIDDEN
                }
            }
        };
        Ok(state.0 as u32)
    }

    fn Invoke(
        &self,
        items: Option<&IShellItemArray>,
        _bind_ctx: Option<&IBindCtx>,
    ) -> windows::core::Result<()> {
        let result: Result<(), String> = match self.kind {
            CommandKind::PickSource => pick_sources(items),
            CommandKind::DropSymbolic => drop_links(items, LinkKind::Symbolic),
            CommandKind::DropRelativeSymbolic => drop_links(items, LinkKind::RelativeSymbolic),
            CommandKind::DropJunction => drop_links(items, LinkKind::Junction),
            CommandKind::DropHardLink => drop_links(items, LinkKind::HardLink),
            CommandKind::CreateSymbolic => create_links_from_selection(items, LinkKind::Symbolic),
            CommandKind::CreateRelativeSymbolic => {
                create_links_from_selection(items, LinkKind::RelativeSymbolic)
            }
            CommandKind::CreateJunction => {
                create_links_from_selection(items, LinkKind::Junction)
            }
            CommandKind::CreateHardLink => {
                create_links_from_selection(items, LinkKind::HardLink)
            }
            CommandKind::DropLinkCopy => drop_link_copies(items),
            CommandKind::ReplaceLink => replace_selected_link(items),
            CommandKind::InspectLink => inspect_selected_link(items),
            CommandKind::ClearSource => clear_state().map(|_| ()).map_err(|err| err.to_string()),
            #[cfg(feature = "diagnostics")]
            CommandKind::Diagnostics => {
                run_helper_command("diagnostics").map_err(|err| err.to_string())
            }
        };

        // The user has been told, so this counts as handled. Some file managers
        // show a second, meaningless error when a failure is returned.
        if let Err(err) = result {
            show_error(&err);
        }
        Ok(())
    }

    fn GetFlags(&self) -> windows::core::Result<u32> {
        Ok(ECF_DEFAULT.0 as u32)
    }

    fn EnumSubCommands(&self) -> windows::core::Result<IEnumExplorerCommand> {
        Err(E_NOTIMPL.into())
    }
}

impl IEnumExplorerCommand_Impl for CommandEnum_Impl {
    fn Next(
        &self,
        celt: u32,
        puicommand: *mut Option<IExplorerCommand>,
        pceltfetched: *mut u32,
    ) -> HRESULT {
        if puicommand.is_null() {
            return E_POINTER;
        }

        let start = self.index.get();
        let remaining = self.commands.len().saturating_sub(start);
        let take = remaining.min(celt as usize);

        unsafe {
            for slot in 0..take {
                *puicommand.add(slot) = Some(self.commands[start + slot].clone());
            }
            for slot in take..celt as usize {
                *puicommand.add(slot) = None;
            }
            if !pceltfetched.is_null() {
                *pceltfetched = take as u32;
            }
        }

        self.index.set(start + take);
        if take == celt as usize {
            windows::core::HRESULT(0)
        } else {
            S_FALSE
        }
    }

    fn Skip(&self, celt: u32) -> windows::core::Result<()> {
        let next = self.index.get().saturating_add(celt as usize);
        if next <= self.commands.len() {
            self.index.set(next);
            Ok(())
        } else {
            Err(E_FAIL.into())
        }
    }

    fn Reset(&self) -> windows::core::Result<()> {
        self.index.set(0);
        Ok(())
    }

    fn Clone(&self) -> windows::core::Result<IEnumExplorerCommand> {
        Ok(CommandEnum {
            commands: self.commands.clone(),
            index: std::cell::Cell::new(self.index.get()),
        }
        .into())
    }
}

#[implement(IClassFactory)]
struct ClassFactory {
    kind: FactoryKind,
}

#[derive(Clone, Copy)]
enum FactoryKind {
    Root(RootKind),
    Menu(CommandKind),
}

impl IClassFactory_Impl for ClassFactory_Impl {
    fn CreateInstance(
        &self,
        outer: Option<&windows::core::IUnknown>,
        riid: *const GUID,
        object: *mut *mut c_void,
    ) -> windows::core::Result<()> {
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        if object.is_null() || riid.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe {
            *object = std::ptr::null_mut();
        }

        let command: IExplorerCommand = match self.kind {
            FactoryKind::Root(kind) => RootCommand { kind }.into(),
            FactoryKind::Menu(kind) => MenuCommand { kind }.into(),
        };
        unsafe {
            command.query(riid, object).ok()?;
        }
        Ok(())
    }

    fn LockServer(&self, _lock: BOOL) -> windows::core::Result<()> {
        Ok(())
    }
}

#[no_mangle]
pub unsafe extern "system" fn DllMain(
    module: HINSTANCE,
    reason: u32,
    _reserved: *mut c_void,
) -> BOOL {
    if reason == 1 {
        let _ = DisableThreadLibraryCalls(module);
        if let Some(path) = module_path(module) {
            let _ = MODULE_PATH.set(path);
        }
    }
    BOOL(1)
}

#[no_mangle]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    S_FALSE
}

#[no_mangle]
pub extern "system" fn DllGetClassObject(
    rclsid: *const GUID,
    riid: *const GUID,
    object: *mut *mut c_void,
) -> HRESULT {
    if rclsid.is_null() || riid.is_null() || object.is_null() {
        return E_POINTER;
    }
    unsafe {
        *object = std::ptr::null_mut();
    }

    let kind = unsafe {
        if let Some(root) = RootKind::from_clsid(&*rclsid) {
            FactoryKind::Root(root)
        } else if let Some(cmd) = CommandKind::from_clsid(&*rclsid) {
            FactoryKind::Menu(cmd)
        } else {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
    };

    let factory: IClassFactory = ClassFactory { kind }.into();
    unsafe { factory.query(riid, object).ok().into() }
}

#[no_mangle]
pub extern "system" fn DllRegisterServer() -> HRESULT {
    E_NOTIMPL
}

#[no_mangle]
pub extern "system" fn DllUnregisterServer() -> HRESULT {
    E_NOTIMPL
}

#[no_mangle]
pub extern "system" fn LSENextVersion() -> PCSTR {
    PCSTR(concat!("LSENext ", env!("CARGO_PKG_VERSION"), "\0").as_ptr())
}

fn enumerate_commands(root_kind: RootKind) -> windows::core::Result<IEnumExplorerCommand> {
    let commands = menu_command_kinds(root_kind, load_state().ok().flatten())
        .into_iter()
        .map(|kind| MenuCommand { kind }.into())
        .collect();

    Ok(CommandEnum {
        commands,
        index: std::cell::Cell::new(0),
    }
    .into())
}

pub fn menu_command_kinds(root_kind: RootKind, state: Option<SelectionState>) -> Vec<CommandKind> {
    let mut commands = match root_kind {
        RootKind::File | RootKind::Directory => vec![CommandKind::PickSource],
        RootKind::Background => Vec::new(),
    };
    if root_kind == RootKind::File {
        commands.extend([
            CommandKind::CreateSymbolic,
            CommandKind::CreateRelativeSymbolic,
            CommandKind::CreateJunction,
            CommandKind::CreateHardLink,
        ]);
        if has_one_source(&state) {
            commands.push(CommandKind::ReplaceLink);
        }
        commands.push(CommandKind::InspectLink);
        #[cfg(feature = "diagnostics")]
        commands.push(CommandKind::Diagnostics);
        return commands;
    }
    let on_folder = root_kind == RootKind::Directory;
    let can_replace = on_folder && has_one_source(&state);
    if let Some(state) = state {
        commands.push(CommandKind::DropSymbolic);
        commands.push(CommandKind::DropRelativeSymbolic);
        if LinkKind::Junction.supports_sources(&state.sources) {
            commands.push(CommandKind::DropJunction);
        }
        if LinkKind::HardLink.supports_sources(&state.sources) {
            commands.push(CommandKind::DropHardLink);
        }
        commands.push(CommandKind::DropLinkCopy);
        if can_replace {
            commands.push(CommandKind::ReplaceLink);
        }
        commands.push(CommandKind::ClearSource);
    }
    if on_folder {
        commands.push(CommandKind::InspectLink);
    }
    #[cfg(feature = "diagnostics")]
    commands.push(CommandKind::Diagnostics);
    commands
}

fn has_one_source(state: &Option<SelectionState>) -> bool {
    state.as_ref().is_some_and(|state| state.sources.len() == 1)
}

#[cfg(feature = "diagnostics")]
fn run_helper_command(command: &str) -> Result<(), std::io::Error> {
    let helper = helper_path().unwrap_or_else(|| PathBuf::from("lsenext-helper.exe"));
    Command::new(helper).arg(command).spawn()?;
    Ok(())
}

fn helper_path() -> Option<PathBuf> {
    MODULE_PATH.get().and_then(|path| {
        path.parent()
            .map(|parent| parent.join("lsenext-helper.exe"))
    })
}

fn icon_path() -> Option<PathBuf> {
    MODULE_PATH.get().and_then(|path| {
        path.parent()
            .map(|parent| parent.join("Assets\\LSENext.ico"))
    })
}

fn module_path(module: HINSTANCE) -> Option<PathBuf> {
    let mut buffer = [0u16; 32768];
    let module = HMODULE(module.0);
    let len = unsafe { GetModuleFileNameW(Some(&module), &mut buffer) };
    if len == 0 {
        return None;
    }
    Some(PathBuf::from(String::from_utf16_lossy(
        &buffer[..len as usize],
    )))
}

fn pick_sources(items: Option<&IShellItemArray>) -> Result<(), String> {
    let paths = shell_item_paths(items).map_err(|err| err.message().to_string())?;
    save_sources(&paths)
        .map(|_| ())
        .map_err(|err| err.to_string())
}

fn drop_links(items: Option<&IShellItemArray>, kind: LinkKind) -> Result<(), String> {
    let target = single_item_path(items)?;
    drop_picked_links(kind, &target, &require_helper()?).map_err(|err| err.to_string())
}

fn drop_link_copies(items: Option<&IShellItemArray>) -> Result<(), String> {
    let target = single_item_path(items)?;
    copy_picked_links(&target, &require_helper()?).map_err(|err| err.to_string())
}

fn inspect_selected_link(items: Option<&IShellItemArray>) -> Result<(), String> {
    let path = single_item_path(items)?;
    match inspect_link(&path).map_err(|err| err.to_string())? {
        Some(link) => show_info(&format!("{}\n\n{}", path.display(), link)),
        None => show_info(&format!("{}\n\nThis is not a link.", path.display())),
    }
    Ok(())
}

fn replace_selected_link(items: Option<&IShellItemArray>) -> Result<(), String> {
    let link = single_item_path(items)?;
    let state = load_state().map_err(|err| err.to_string())?;
    let sources = state.map(|state| state.sources).unwrap_or_default();
    let [source] = sources.as_slice() else {
        return Err("Pick exactly one link source before replacing a link.".to_string());
    };
    let current = inspect_link(&link)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("This is not a link: {}", link.display()))?;
    let question = format!(
        "Replace this link?\n\n{}\n\n{}\n\nNew target:\n{}",
        link.display(),
        current,
        source.path.display(),
    );
    if !ask_yes_no("LSENext", &question) {
        return Ok(());
    }
    replace_link_with(&link, &source.path, &require_helper()?).map_err(|err| err.to_string())
}

fn single_item_path(items: Option<&IShellItemArray>) -> Result<PathBuf, String> {
    let mut paths = shell_item_paths(items).map_err(|err| err.message().to_string())?;
    match paths.pop() {
        Some(path) if paths.is_empty() => Ok(path),
        _ => Err("Select exactly one item.".to_string()),
    }
}

fn require_helper() -> Result<PathBuf, String> {
    helper_path()
        .ok_or_else(|| "cannot locate LSENext helper next to the shell extension".to_string())
}

/// Whether a drop has one unambiguous destination. An unknown selection counts
/// as single, because `Invoke` checks again.
fn has_single_target(items: Option<&IShellItemArray>) -> bool {
    items
        .and_then(|items| unsafe { items.GetCount() }.ok())
        .is_none_or(|count| count <= 1)
}

fn shell_item_paths(items: Option<&IShellItemArray>) -> windows::core::Result<Vec<PathBuf>> {
    let items = items.ok_or_else(|| {
        windows::core::Error::new(E_FAIL, "Explorer did not provide a selected item.")
    })?;
    let count = unsafe { items.GetCount() }?;
    let mut paths = Vec::with_capacity(count as usize);
    for index in 0..count {
        let item = unsafe { items.GetItemAt(index) }?;
        paths.push(shell_item_path(&item)?);
    }
    Ok(paths)
}

fn shell_item_path(item: &IShellItem) -> windows::core::Result<PathBuf> {
    // SAFETY: on success the shell returns a NUL-terminated string allocated
    // with CoTaskMemAlloc. It is copied before being freed exactly once.
    unsafe {
        let raw = item.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = std::ffi::OsString::from_wide(raw.as_wide());
        CoTaskMemFree(Some(raw.as_ptr() as _));
        Ok(PathBuf::from(path))
    }
}

fn alloc_pwstr(text: &str) -> windows::core::Result<PWSTR> {
    let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    let bytes = wide.len() * std::mem::size_of::<u16>();
    let ptr = unsafe { CoTaskMemAlloc(bytes) as *mut u16 };
    if ptr.is_null() {
        return Err(E_OUTOFMEMORY.into());
    }
    unsafe {
        ptr.copy_from_nonoverlapping(wide.as_ptr(), wide.len());
    }
    Ok(PWSTR::from_raw(ptr))
}

fn items_all_dirs(items: Option<&IShellItemArray>) -> bool {
    let paths = match shell_item_paths(items) {
        Ok(paths) => paths,
        Err(_) => return false,
    };
    !paths.is_empty() && paths.iter().all(|p| p.is_dir())
}

fn items_all_files(items: Option<&IShellItemArray>) -> bool {
    let paths = match shell_item_paths(items) {
        Ok(paths) => paths,
        Err(_) => return false,
    };
    !paths.is_empty() && paths.iter().all(|p| p.is_file())
}

fn folder_item(path: &Path) -> windows::core::Result<IShellItem> {
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(path), None) }
}

/// Asks for a folder, starting in `start` when that folder can be opened.
fn pick_folder(start: Option<&Path>) -> Result<Option<PathBuf>, String> {
    const CLSID_FILEOPENDIALOG: GUID =
        GUID::from_u128(0xDC1C5A9C_E88A_4dde_A5A1_60F82A20AEF7);

    const HRESULT_CANCELLED: windows::core::HRESULT =
        windows::core::HRESULT(0x800704C7u32 as i32);

    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&CLSID_FILEOPENDIALOG, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("failed to create folder picker: {}", e))?;

        dialog
            .SetOptions(FOS_PICKFOLDERS)
            .map_err(|e| format!("failed to set folder picker options: {}", e))?;

        // Only a convenience, so the picker still opens if this fails.
        if let Some(folder) = start.and_then(|path| folder_item(path).ok()) {
            let _ = dialog.SetFolder(&folder);
        }

        match dialog.Show(None) {
            Ok(()) => {}
            Err(e) => {
                if e.code() == HRESULT_CANCELLED {
                    return Ok(None);
                }
                return Err(format!("folder picker error: {}", e));
            }
        }

        let item = dialog
            .GetResult()
            .map_err(|e| format!("failed to get selected folder: {}", e))?;

        shell_item_path(&item)
            .map(Some)
            .map_err(|e| format!("failed to get folder path: {}", e))
    }
}

fn create_links_from_selection(
    items: Option<&IShellItemArray>,
    kind: LinkKind,
) -> Result<(), String> {
    let source_paths = shell_item_paths(items).map_err(|err| err.message().to_string())?;
    if source_paths.is_empty() {
        return Err("no files selected".to_string());
    }
    let target = match pick_folder(source_paths[0].parent())? {
        Some(target) => target,
        None => return Ok(()),
    };
    create_links_from_paths(kind, &target, &source_paths, &require_helper()?)
        .map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lsenext_core::PickedSource;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

    #[allow(unused_mut)]
    fn with_diagnostics(mut commands: Vec<CommandKind>) -> Vec<CommandKind> {
        #[cfg(feature = "diagnostics")]
        commands.push(CommandKind::Diagnostics);
        commands
    }

    #[test]
    fn file_sources_do_not_offer_directory_junctions() {
        let state = SelectionState {
            picked_at_unix: 42,
            sources: vec![PickedSource {
                path: PathBuf::from(r"C:\src\file.txt"),
                is_dir: false,
            }],
        };
        assert_eq!(
            menu_command_kinds(RootKind::Directory, Some(state)),
            with_diagnostics(vec![
                CommandKind::PickSource,
                CommandKind::DropSymbolic,
                CommandKind::DropRelativeSymbolic,
                CommandKind::DropHardLink,
                CommandKind::DropLinkCopy,
                CommandKind::ReplaceLink,
                CommandKind::ClearSource,
                CommandKind::InspectLink,
            ])
        );
    }

    #[test]
    fn directory_sources_offer_directory_junctions() {
        let state = SelectionState {
            picked_at_unix: 42,
            sources: vec![PickedSource {
                path: PathBuf::from(r"C:\src\folder"),
                is_dir: true,
            }],
        };
        assert_eq!(
            menu_command_kinds(RootKind::Directory, Some(state)),
            with_diagnostics(vec![
                CommandKind::PickSource,
                CommandKind::DropSymbolic,
                CommandKind::DropRelativeSymbolic,
                CommandKind::DropJunction,
                CommandKind::DropLinkCopy,
                CommandKind::ReplaceLink,
                CommandKind::ClearSource,
                CommandKind::InspectLink,
            ])
        );
    }

    #[test]
    fn background_without_a_pick_offers_nothing() {
        assert_eq!(menu_command_kinds(RootKind::Background, None), with_diagnostics(vec![]));
    }

    #[test]
    fn folder_picker_can_start_in_a_real_folder() {
        let folder = std::env::temp_dir().join(format!("lsenext-資料-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let found = folder_item(&folder).and_then(|item| shell_item_path(&item));
        let missing = folder_item(&folder.join("missing"));
        std::fs::remove_dir(&folder).unwrap();
        assert_eq!(found.unwrap().file_name(), folder.file_name());
        assert!(missing.is_err());
    }

    #[test]
    fn no_state_shows_pick_source_and_inspect() {
        assert_eq!(
            menu_command_kinds(RootKind::Directory, None),
            with_diagnostics(vec![CommandKind::PickSource, CommandKind::InspectLink])
        );
    }

    #[test]
    fn file_root_shows_pick_source_and_create_links() {
        assert_eq!(
            menu_command_kinds(RootKind::File, None),
            with_diagnostics(vec![
                CommandKind::PickSource,
                CommandKind::CreateSymbolic,
                CommandKind::CreateRelativeSymbolic,
                CommandKind::CreateJunction,
                CommandKind::CreateHardLink,
                CommandKind::InspectLink,
            ])
        );
    }

    #[test]
    fn background_root_only_shows_drop_commands() {
        let state = SelectionState {
            picked_at_unix: 42,
            sources: vec![PickedSource {
                path: PathBuf::from(r"C:\src\folder"),
                is_dir: true,
            }],
        };
        assert_eq!(
            menu_command_kinds(RootKind::Background, Some(state)),
            with_diagnostics(vec![
                CommandKind::DropSymbolic,
                CommandKind::DropRelativeSymbolic,
                CommandKind::DropJunction,
                CommandKind::DropLinkCopy,
                CommandKind::ClearSource,
            ])
        );
    }

    #[test]
    fn file_background_sources_offer_hard_links() {
        let state = SelectionState {
            picked_at_unix: 42,
            sources: vec![PickedSource {
                path: PathBuf::from(r"C:\src\file.txt"),
                is_dir: false,
            }],
        };
        assert_eq!(
            menu_command_kinds(RootKind::Background, Some(state)),
            with_diagnostics(vec![
                CommandKind::DropSymbolic,
                CommandKind::DropRelativeSymbolic,
                CommandKind::DropHardLink,
                CommandKind::DropLinkCopy,
                CommandKind::ClearSource,
            ])
        );
    }

    #[test]
    fn mixed_sources_only_offer_symbolic_links() {
        let state = SelectionState {
            picked_at_unix: 42,
            sources: vec![
                PickedSource {
                    path: PathBuf::from(r"C:\src\file.txt"),
                    is_dir: false,
                },
                PickedSource {
                    path: PathBuf::from(r"C:\src\folder"),
                    is_dir: true,
                },
            ],
        };
        assert_eq!(
            menu_command_kinds(RootKind::Directory, Some(state)),
            with_diagnostics(vec![
                CommandKind::PickSource,
                CommandKind::DropSymbolic,
                CommandKind::DropRelativeSymbolic,
                CommandKind::DropLinkCopy,
                CommandKind::ClearSource,
                CommandKind::InspectLink,
            ])
        );
    }
}
