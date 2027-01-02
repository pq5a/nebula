//! Windows shortcuts, the folders they are in, and the details written in a program's file.
//! Everything here takes names with any letters, which Windows' own script objects do not.

use std::{
    ffi::{c_void, CStr, OsStr, OsString},
    fs,
    iter::once,
    marker::PhantomData,
    mem::transmute,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::OnceLock,
};

use windows_sys::{
    core::{w, BOOL, GUID, HRESULT, PCWSTR, PWSTR},
    Win32::{
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_APARTMENTTHREADED,
        },
        System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32},
        UI::Shell::{
            FOLDERID_Desktop, FOLDERID_Programs, FOLDERID_RoamingAppData, SHGetKnownFolderPath,
            ShellLink as SHELL_LINK_CLASS,
        },
    },
};

/// The longest path Windows allows, in UTF-16 units.
const MAX_PATH_UNITS: usize = 32_768;
const MAX_DESCRIPTION_UNITS: usize = 1024;

const IID_SHELL_LINK: GUID = GUID::from_u128(0x000214f9_0000_0000_c000_000000000046);
const IID_PERSIST_FILE: GUID = GUID::from_u128(0x0000010b_0000_0000_c000_000000000046);

pub fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain(once(0)).collect()
}

fn until_zero(units: &[u16]) -> OsString {
    let length = units.iter().position(|unit| *unit == 0);
    OsString::from_wide(&units[..length.unwrap_or(units.len())])
}

/// One of the user's folders, wherever Windows or the user has moved it.
pub fn known_folder(id: &GUID) -> Option<PathBuf> {
    let mut text = null_mut();
    // SAFETY: on success `text` is a NUL-terminated string, which is read before it is freed.
    // Freeing a null pointer does nothing.
    unsafe {
        let result = SHGetKnownFolderPath(id, 0, null_mut(), &mut text);
        let dir = (result >= 0 && !text.is_null()).then(|| {
            let length = (0..).take_while(|at| *text.add(*at) != 0).count();
            PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(
                text, length,
            )))
        });
        CoTaskMemFree(text.cast());
        dir
    }
}

/// Where shortcuts to Nebula are looked for. A folder Windows does not name is left out.
#[derive(Debug, Default)]
pub struct Folders {
    pub desktop: Option<PathBuf>,
    /// The Start menu's list of programs. Its subfolders count too.
    pub programs: Option<PathBuf>,
    /// Programs the user pinned to the taskbar.
    pub taskbar: Option<PathBuf>,
}

impl Folders {
    pub fn of_user() -> Self {
        Self {
            desktop: known_folder(&FOLDERID_Desktop),
            programs: known_folder(&FOLDERID_Programs),
            taskbar: known_folder(&FOLDERID_RoamingAppData).map(|dir| {
                dir.join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar")
            }),
        }
    }

    /// Every shortcut file in them. Folders that cannot be read are passed over.
    pub fn link_files(&self) -> Vec<PathBuf> {
        let mut found = Vec::new();
        for (dir, is_deep) in [
            (&self.desktop, false),
            (&self.programs, true),
            (&self.taskbar, false),
        ] {
            if let Some(dir) = dir {
                add_links(dir, is_deep, &mut found);
            }
        }
        found
    }
}

fn add_links(dir: &Path, is_deep: bool, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        // A link to another folder is neither, so the search cannot leave `dir`.
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() && is_deep {
            add_links(&path, true, found);
        } else if kind.is_file()
            && path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("lnk"))
        {
            found.push(path);
        }
    }
}

/// The functions every COM object starts with. Windows lays them out in this order.
#[repr(C)]
struct Unknown {
    query: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    _add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

/// `IShellLinkW`. The functions Nebula does not use are only there to keep the places.
#[repr(C)]
struct ShellLinkTable {
    _unknown: Unknown,
    get_path: unsafe extern "system" fn(*mut c_void, PWSTR, i32, *mut c_void, u32) -> HRESULT,
    _get_id_list: usize,
    _set_id_list: usize,
    get_description: unsafe extern "system" fn(*mut c_void, PWSTR, i32) -> HRESULT,
    set_description: unsafe extern "system" fn(*mut c_void, PCWSTR) -> HRESULT,
    _get_working_directory: usize,
    set_working_directory: unsafe extern "system" fn(*mut c_void, PCWSTR) -> HRESULT,
    _get_arguments: usize,
    _set_arguments: usize,
    _get_hotkey: usize,
    _set_hotkey: usize,
    _get_show_command: usize,
    _set_show_command: usize,
    _get_icon_location: usize,
    set_icon_location: unsafe extern "system" fn(*mut c_void, PCWSTR, i32) -> HRESULT,
    _set_relative_path: usize,
    _resolve: usize,
    set_path: unsafe extern "system" fn(*mut c_void, PCWSTR) -> HRESULT,
}

/// `IPersistFile`, which reads and writes the file a shortcut is kept in.
#[repr(C)]
struct PersistFileTable {
    _unknown: Unknown,
    _get_class_id: usize,
    _is_dirty: usize,
    load: unsafe extern "system" fn(*mut c_void, PCWSTR, u32) -> HRESULT,
    save: unsafe extern "system" fn(*mut c_void, PCWSTR, i32) -> HRESULT,
    _save_completed: usize,
    _get_current_file: usize,
}

/// A COM object with the functions in `T`, let go of when dropped.
struct Object<T> {
    pointer: *mut c_void,
    table: PhantomData<T>,
}

impl<T> Object<T> {
    fn table(&self) -> &T {
        // SAFETY: a COM object starts with a pointer to its table, which lives as long as it does.
        unsafe { &**self.pointer.cast::<*const T>() }
    }
}

impl<T> Drop for Object<T> {
    fn drop(&mut self) {
        // SAFETY: every table starts with the ones in `Unknown`, and this is the only release.
        unsafe { ((**self.pointer.cast::<*const Unknown>()).release)(self.pointer) };
    }
}

fn check(result: HRESULT, what: &str) -> Result<(), String> {
    if result < 0 {
        return Err(format!("could not {what} (error {result:#010x})"));
    }
    Ok(())
}

/// Makes COM usable on this thread for as long as it lives.
struct Com {
    must_end: bool,
}

impl Com {
    fn start() -> Self {
        // SAFETY: paired with the call in `drop`. Failing means that it was started another way.
        let result = unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) };
        Self {
            must_end: result >= 0,
        }
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.must_end {
            // SAFETY: this thread started COM in `start`.
            unsafe { CoUninitialize() };
        }
    }
}

/// A shortcut in memory.
struct Shortcut {
    link: Object<ShellLinkTable>,
    file: Object<PersistFileTable>,
    // Dropped last, as the objects above need it.
    _com: Com,
}

impl Shortcut {
    fn new() -> Result<Self, String> {
        let com = Com::start();
        let mut pointer = null_mut();
        // SAFETY: the class and interface belong together, and `pointer` takes the result.
        let result = unsafe {
            CoCreateInstance(
                &SHELL_LINK_CLASS,
                null_mut(),
                CLSCTX_INPROC_SERVER,
                &IID_SHELL_LINK,
                &mut pointer,
            )
        };
        check(result, "use Windows' shortcuts")?;
        let link = Object::<ShellLinkTable> {
            pointer,
            table: PhantomData,
        };
        let mut pointer = null_mut();
        // SAFETY: as above, asked of a live object.
        let result =
            unsafe { (link.table()._unknown.query)(link.pointer, &IID_PERSIST_FILE, &mut pointer) };
        check(result, "use shortcut files")?;
        let file = Object::<PersistFileTable> {
            pointer,
            table: PhantomData,
        };
        Ok(Self {
            link,
            file,
            _com: com,
        })
    }

    fn open(path: &Path) -> Result<Self, String> {
        let shortcut = Self::new()?;
        let name = wide(path);
        // SAFETY: the object is alive, and the name ends in a zero. Zero means reading.
        let result =
            unsafe { (shortcut.file.table().load)(shortcut.file.pointer, name.as_ptr(), 0) };
        check(result, "read a shortcut")?;
        Ok(shortcut)
    }

    /// Makes it start `exe`. Anything else it holds stays as it is.
    fn point_at(&self, exe: &Path) -> Result<(), String> {
        let (path, folder) = (wide(exe), wide(exe.parent().unwrap_or(Path::new(""))));
        let (table, link) = (self.link.table(), self.link.pointer);
        // SAFETY: the object is alive, and every text ends in a zero and outlives its call.
        unsafe {
            check(
                (table.set_path)(link, path.as_ptr()),
                "set a shortcut's target",
            )?;
            check(
                (table.set_working_directory)(link, folder.as_ptr()),
                "set a shortcut's folder",
            )?;
            check(
                (table.set_icon_location)(link, path.as_ptr(), 0),
                "set a shortcut's icon",
            )
        }
    }

    fn save(&self, path: &Path) -> Result<(), String> {
        let name = wide(path);
        // SAFETY: the object is alive, and the name ends in a zero.
        let result = unsafe { (self.file.table().save)(self.file.pointer, name.as_ptr(), 1) };
        check(result, "save a shortcut")
    }
}

/// Whether Windows can read shortcuts at all. Without that, no list of them means anything.
pub fn can_read() -> Result<(), String> {
    Shortcut::new().map(|_| ())
}

/// Where a shortcut leads, and its description. The target is empty if it is not a file.
pub fn read(path: &Path) -> Result<(PathBuf, String), String> {
    let shortcut = Shortcut::open(path)?;
    let (table, link) = (shortcut.link.table(), shortcut.link.pointer);
    let mut target = vec![0u16; MAX_PATH_UNITS];
    let mut description = vec![0u16; MAX_DESCRIPTION_UNITS];
    // SAFETY: the object is alive, and each buffer is passed with its real length.
    unsafe {
        check(
            (table.get_path)(
                link,
                target.as_mut_ptr(),
                target.len() as i32,
                null_mut(),
                0,
            ),
            "read a shortcut's target",
        )?;
        check(
            (table.get_description)(link, description.as_mut_ptr(), description.len() as i32),
            "read a shortcut's description",
        )?;
    }
    Ok((
        until_zero(&target).into(),
        until_zero(&description).to_string_lossy().into_owned(),
    ))
}

/// Writes a new shortcut, in place of any file with that name.
pub fn create(path: &Path, exe: &Path, description: &str) -> Result<(), String> {
    let shortcut = Shortcut::new()?;
    shortcut.point_at(exe)?;
    let text = wide(description);
    // SAFETY: the object is alive, and the text ends in a zero.
    let result =
        unsafe { (shortcut.link.table().set_description)(shortcut.link.pointer, text.as_ptr()) };
    check(result, "describe a shortcut")?;
    shortcut.save(path)
}

/// Makes a shortcut the user has start `exe` instead. It keeps everything else about it.
pub fn repoint(path: &Path, exe: &Path) -> Result<(), String> {
    let shortcut = Shortcut::open(path)?;
    shortcut.point_at(exe)?;
    shortcut.save(path)
}

/// The three functions Windows reads a file's details with.
struct VersionFunctions {
    size: unsafe extern "system" fn(PCWSTR, *mut u32) -> u32,
    read: unsafe extern "system" fn(PCWSTR, u32, u32, *mut c_void) -> BOOL,
    query: unsafe extern "system" fn(*const c_void, PCWSTR, *mut *mut c_void, *mut u32) -> BOOL,
}

/// Loaded from Windows' own folder only. Linked the usual way, a file of that name beside Nebula,
/// which is often in the downloads folder, would be run instead.
fn version_functions() -> Option<&'static VersionFunctions> {
    static FUNCTIONS: OnceLock<Option<VersionFunctions>> = OnceLock::new();
    let load = || {
        // SAFETY: the names end in a zero, and each function has the type Windows documents. The
        // library stays loaded.
        unsafe {
            let library =
                LoadLibraryExW(w!("version.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if library.is_null() {
                return None;
            }
            let find = |name: &CStr| GetProcAddress(library, name.as_ptr().cast());
            Some(VersionFunctions {
                size: transmute::<
                    unsafe extern "system" fn() -> isize,
                    unsafe extern "system" fn(PCWSTR, *mut u32) -> u32,
                >(find(c"GetFileVersionInfoSizeW")?),
                read: transmute::<
                    unsafe extern "system" fn() -> isize,
                    unsafe extern "system" fn(PCWSTR, u32, u32, *mut c_void) -> BOOL,
                >(find(c"GetFileVersionInfoW")?),
                query: transmute::<
                    unsafe extern "system" fn() -> isize,
                    unsafe extern "system" fn(
                        *const c_void,
                        PCWSTR,
                        *mut *mut c_void,
                        *mut u32,
                    ) -> BOOL,
                >(find(c"VerQueryValueW")?),
            })
        }
    };
    FUNCTIONS.get_or_init(load).as_ref()
}

/// What a program's file says about itself. Empty if it says nothing.
#[derive(Debug, Default, PartialEq)]
pub struct Details {
    pub version: String,
    pub product: String,
    pub description: String,
}

pub fn details(exe: &Path) -> Details {
    let Some(functions) = version_functions() else {
        return Details::default();
    };
    let name = wide(exe);
    // SAFETY: the name ends in a zero, and the buffer is as long as Windows asked for.
    let data = unsafe {
        let length = (functions.size)(name.as_ptr(), null_mut());
        // In whole numbers, so that it is aligned for every part.
        let mut data = vec![0u32; (length as usize).div_ceil(4)];
        if length == 0 || (functions.read)(name.as_ptr(), 0, length, data.as_mut_ptr().cast()) == 0
        {
            return Details::default();
        }
        data
    };
    let Some(language) = language(&data) else {
        return Details::default();
    };
    let text = |key: &str| {
        let (found, length) = query(&data, &format!(r"\StringFileInfo\{language}\{key}"))?;
        // SAFETY: Windows gives a place inside `data` and its length in UTF-16 units.
        let units = unsafe { std::slice::from_raw_parts(found.cast::<u16>(), length) };
        Some(until_zero(units).to_string_lossy().into_owned())
    };
    Details {
        version: text("FileVersion").unwrap_or_default(),
        product: text("ProductName").unwrap_or_default(),
        description: text("FileDescription").unwrap_or_default(),
    }
}

/// The name of the first language the texts are in, such as `040904b0`.
fn language(data: &[u32]) -> Option<String> {
    let (found, length) = query(data, r"\VarFileInfo\Translation")?;
    if length < 4 {
        return None;
    }
    // SAFETY: the place holds at least four bytes, which are two numbers.
    let [language, code_page] = unsafe { found.cast::<[u16; 2]>().read_unaligned() };
    Some(format!("{language:04x}{code_page:04x}"))
}

/// The place and length of one part of a file's details.
fn query(data: &[u32], part: &str) -> Option<(*const c_void, usize)> {
    let functions = version_functions()?;
    let part = wide(part);
    let (mut found, mut length) = (null_mut(), 0);
    // SAFETY: `data` was filled by Windows, and the name ends in a zero.
    let is_there =
        unsafe { (functions.query)(data.as_ptr().cast(), part.as_ptr(), &mut found, &mut length) };
    (is_there != 0 && !found.is_null()).then_some((found.cast_const(), length as usize))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup;

    /// A folder of this test's own, removed afterwards.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(test: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("nebula-lnk-{}-{test}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_shortcut_keeps_names_with_any_letters() {
        let root = Scratch::new("letters");
        let dir = root.0.join("\u{141}ukasz \u{661f}\u{96f2}");
        fs::create_dir_all(&dir).unwrap();
        let (exe, link) = (dir.join("Nebula.exe"), dir.join("Nebula.lnk"));
        fs::write(&exe, "").unwrap();
        create(&link, &exe, "Nebula \u{2014} \u{141}").unwrap();
        let (target, description) = read(&link).unwrap();
        assert!(setup::same_path(&target, &exe), "{}", target.display());
        assert_eq!(description, "Nebula \u{2014} \u{141}");
    }

    #[test]
    fn a_shortcut_can_lead_somewhere_else_and_keeps_its_description() {
        let root = Scratch::new("repoint");
        let (old, new) = (root.0.join("old.exe"), root.0.join("new.exe"));
        fs::write(&old, "").unwrap();
        fs::write(&new, "").unwrap();
        let link = root.0.join("a.lnk");
        create(&link, &old, "mine").unwrap();
        repoint(&link, &new).unwrap();
        let (target, description) = read(&link).unwrap();
        assert!(setup::same_path(&target, &new));
        assert_eq!(description, "mine");
    }

    #[test]
    fn a_file_that_is_no_shortcut_is_an_error() {
        let root = Scratch::new("broken");
        let link = root.0.join("a.lnk");
        fs::write(&link, "not a shortcut").unwrap();
        assert!(read(&link).is_err());
        assert!(read(&root.0.join("gone.lnk")).is_err());
        can_read().unwrap();
    }

    #[test]
    fn only_shortcut_files_are_listed_and_only_programs_has_subfolders() {
        let root = Scratch::new("list");
        let folders = Folders {
            desktop: Some(root.0.join("desktop")),
            programs: Some(root.0.join("programs")),
            taskbar: None,
        };
        for file in [
            r"desktop\a.lnk",
            r"desktop\b.lnk_old",
            r"desktop\sub\c.lnk",
            r"programs\d.LNK",
            r"programs\sub\e.lnk",
            r"programs\f.txt",
        ] {
            let path = root.0.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        }
        let mut found: Vec<_> = folders
            .link_files()
            .iter()
            .map(|path| path.file_name().unwrap().to_owned())
            .collect();
        found.sort();
        assert_eq!(found, ["a.lnk", "d.LNK", "e.lnk"]);
    }

    #[test]
    fn a_programs_details_are_read() {
        let found = details(&setup::system_exe("ping.exe"));
        assert!(found.product.contains("Windows"), "{found:?}");
        assert!(!found.version.is_empty() && !found.description.is_empty());

        // The build gives the tests the same details as Nebula itself.
        assert!(setup::is_nebula(&std::env::current_exe().unwrap()));

        let root = Scratch::new("details");
        let file = root.0.join("Nebula.exe");
        fs::write(&file, "not a program").unwrap();
        assert_eq!(details(&file), Details::default());
        assert_eq!(details(&root.0.join("gone.exe")), Details::default());
    }
}
