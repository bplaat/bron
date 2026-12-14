/*
 * Copyright (c) 2025-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! A minimal replacement for the [directories](https://crates.io/crates/directories) crate

#![allow(unused)]

use std::path::PathBuf;

#[cfg(not(any(unix, windows)))]
compile_error!("Unsupported platform");

// MARK: Windows
#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) mod windows {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

    use super::*;

    #[repr(C)]
    #[derive(PartialEq, Eq)]
    pub(crate) struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoTaskMemFree(pv: *mut std::ffi::c_void);
    }

    #[allow(clippy::upper_case_acronyms)]
    #[derive(Default)]
    pub(crate) struct LPWSTR(*mut u16);
    impl LPWSTR {
        pub(crate) const fn as_mut_ptr(&mut self) -> *mut *mut u16 {
            &mut self.0
        }
    }
    impl std::fmt::Display for LPWSTR {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            if self.0.is_null() {
                return Ok(());
            }
            let mut len = 0;
            // SAFETY: self.0 is a valid non-null Windows wide string pointer (checked above); scanning until the null terminator is safe.
            unsafe {
                while *self.0.add(len) != 0 {
                    len += 1;
                }
            }
            // SAFETY: self.0 is non-null and len is the number of valid u16 code units before the null terminator.
            let str = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(self.0, len) });
            write!(f, "{str}")
        }
    }
    impl Drop for LPWSTR {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: self.0 is a non-null pointer previously allocated by SHGetKnownFolderPath via COM and not yet freed.
                unsafe { CoTaskMemFree(self.0 as *mut std::ffi::c_void) };
            }
        }
    }

    const KF_FLAG_DEFAULT: u32 = 0x00000000;
    #[cfg(not(target_vendor = "winxp"))]
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHGetKnownFolderPath(
            rfid: *const Guid,
            dwFlags: u32,
            hToken: *const std::ffi::c_void,
            ppszPath: *mut *mut u16,
        ) -> i32;
    }

    /// SHGetKnownFolderPath came with Windows Vista, so Windows XP loads it at runtime and gets
    /// the folder by its CSIDL when it's missing.
    #[cfg(target_vendor = "winxp")]
    #[allow(non_snake_case)]
    unsafe fn SHGetKnownFolderPath(
        rfid: *const Guid,
        dwFlags: u32,
        hToken: *const std::ffi::c_void,
        ppszPath: *mut *mut u16,
    ) -> i32 {
        const CSIDL_LOCAL_APPDATA: i32 = 0x1c;
        const CSIDL_APPDATA: i32 = 0x1a;
        const CSIDL_DESKTOPDIRECTORY: i32 = 0x10;
        const CSIDL_MYMUSIC: i32 = 0x0d;
        const MAX_PATH: usize = 260;
        const E_FAIL: i32 = 0x80004005u32 as i32;
        const E_OUTOFMEMORY: i32 = 0x8007000Eu32 as i32;
        #[link(name = "shell32")]
        unsafe extern "system" {
            fn SHGetFolderPathW(
                hwnd: *mut std::ffi::c_void,
                csidl: i32,
                hToken: *const std::ffi::c_void,
                dwFlags: u32,
                pszPath: *mut u16,
            ) -> i32;
        }
        #[link(name = "ole32")]
        unsafe extern "system" {
            fn CoTaskMemAlloc(size: usize) -> *mut std::ffi::c_void;
        }

        type GetKnownFolderPath = unsafe extern "system" fn(
            *const Guid,
            u32,
            *const std::ffi::c_void,
            *mut *mut u16,
        ) -> i32;

        static FUNCTION: std::sync::OnceLock<Option<GetKnownFolderPath>> =
            std::sync::OnceLock::new();
        let function = FUNCTION.get_or_init(|| {
            // SAFETY: shell32 is held by the executable's imports, the export has this signature.
            unsafe {
                let module = GetModuleHandleA(c"shell32.dll".as_ptr());
                let address = GetProcAddress(module, c"SHGetKnownFolderPath".as_ptr());
                (!address.is_null()).then(|| {
                    std::mem::transmute::<*const std::ffi::c_void, GetKnownFolderPath>(address)
                })
            }
        });
        if let Some(function) = function {
            // SAFETY: the caller passes valid arguments for SHGetKnownFolderPath.
            return unsafe { function(rfid, dwFlags, hToken, ppszPath) };
        }

        // SAFETY: rfid points to a valid GUID.
        let rfid = unsafe { &*rfid };
        let Some(csidl) = [
            (&FOLDERID_LOCAL_APPDATA, CSIDL_LOCAL_APPDATA),
            (&FOLDERID_ROAMING_APPDATA, CSIDL_APPDATA),
            (&FOLDERID_DESKTOP, CSIDL_DESKTOPDIRECTORY),
            (&FOLDERID_MUSIC, CSIDL_MYMUSIC),
        ]
        .into_iter()
        .find_map(|(id, csidl)| (id == rfid).then_some(csidl)) else {
            return E_FAIL;
        };
        let mut path = [0u16; MAX_PATH];
        // SAFETY: path has room for the MAX_PATH code units SHGetFolderPathW writes at most.
        let result =
            unsafe { SHGetFolderPathW(std::ptr::null_mut(), csidl, hToken, 0, path.as_mut_ptr()) };
        if result < 0 {
            return result;
        }
        // Return it in task memory like SHGetKnownFolderPath, with its null terminator
        let len = path.iter().position(|&c| c == 0).unwrap_or(MAX_PATH - 1) + 1;
        // SAFETY: the allocation has room for len code units, ppszPath is a valid output pointer.
        unsafe {
            let copy = CoTaskMemAlloc(len * size_of::<u16>()).cast::<u16>();
            if copy.is_null() {
                return E_OUTOFMEMORY;
            }
            std::ptr::copy_nonoverlapping(path.as_ptr(), copy, len);
            *ppszPath = copy;
        }
        0
    }

    pub(crate) const FOLDERID_LOCAL_APPDATA: Guid = Guid {
        data1: 0xF1B32785,
        data2: 0x6FBA,
        data3: 0x4FCF,
        data4: [0x9D, 0x55, 0x7B, 0x8E, 0x7F, 0x15, 0x70, 0x91],
    };
    pub(crate) const FOLDERID_ROAMING_APPDATA: Guid = Guid {
        data1: 0x3EB685DB,
        data2: 0x65F9,
        data3: 0x4CF6,
        data4: [0xA0, 0x3A, 0xE3, 0xEF, 0x65, 0x72, 0x9F, 0x3D],
    };
    pub(crate) const FOLDERID_DESKTOP: Guid = Guid {
        data1: 0xB4BFCC3A,
        data2: 0xDB2C,
        data3: 0x424C,
        data4: [0xB0, 0x29, 0x7F, 0xE9, 0x9A, 0x87, 0xC6, 0x41],
    };
    pub(crate) const FOLDERID_MUSIC: Guid = Guid {
        data1: 0x4BD8D571,
        data2: 0x6D19,
        data3: 0x48D3,
        data4: [0xBE, 0x97, 0x42, 0x22, 0x20, 0x08, 0x0E, 0x43],
    };

    pub(crate) fn get_known_folder_path(folder_id: &Guid) -> PathBuf {
        let mut path = LPWSTR::default();
        // SAFETY: folder_id is a valid GUID reference; path.as_mut_ptr() provides a valid output pointer; null token means current user.
        unsafe {
            SHGetKnownFolderPath(
                folder_id,
                KF_FLAG_DEFAULT,
                std::ptr::null(),
                path.as_mut_ptr(),
            )
        };
        PathBuf::from(path.to_string())
    }

    const TOKEN_QUERY: u32 = 0x0008;
    const TOKEN_IS_APP_CONTAINER: u32 = 29;
    const ERROR_SUCCESS: i32 = 0;
    const ERROR_INSUFFICIENT_BUFFER: i32 = 122;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        #[cfg(not(any(target_vendor = "winxp", target_vendor = "win7")))]
        fn GetCurrentPackageFamilyName(length: *mut u32, name: *mut u16) -> i32;
        fn GetModuleHandleA(name: *const i8) -> *mut std::ffi::c_void;
        fn GetProcAddress(
            module: *mut std::ffi::c_void,
            name: *const i8,
        ) -> *const std::ffi::c_void;
    }
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn OpenProcessToken(
            process: *mut std::ffi::c_void,
            access: u32,
            token: *mut *mut std::ffi::c_void,
        ) -> i32;
        fn GetTokenInformation(
            token: *mut std::ffi::c_void,
            class: u32,
            information: *mut std::ffi::c_void,
            length: u32,
            return_length: *mut u32,
        ) -> i32;
    }

    fn is_app_container() -> bool {
        let mut token = std::ptr::null_mut();
        // SAFETY: GetCurrentProcess returns a pseudo-handle and token points to writable storage.
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
            return false;
        }
        // SAFETY: OpenProcessToken returned a token handle that nothing else owns.
        let token = unsafe { OwnedHandle::from_raw_handle(token) };
        let mut is_app_container = 0u32;
        let mut length = 0;
        // SAFETY: token is a valid token handle and is_app_container is a writable u32 buffer.
        let success = unsafe {
            GetTokenInformation(
                token.as_raw_handle(),
                TOKEN_IS_APP_CONTAINER,
                (&raw mut is_app_container).cast(),
                size_of::<u32>() as u32,
                &mut length,
            )
        } != 0;
        success && is_app_container != 0
    }

    fn package_family_name() -> Option<String> {
        type GetName = unsafe extern "system" fn(*mut u32, *mut u16) -> i32;
        #[cfg(not(any(target_vendor = "winxp", target_vendor = "win7")))]
        let get_name: GetName = GetCurrentPackageFamilyName;
        #[cfg(any(target_vendor = "winxp", target_vendor = "win7"))]
        let get_name = {
            static GET_NAME: std::sync::OnceLock<Option<GetName>> = std::sync::OnceLock::new();
            let get_name = GET_NAME.get_or_init(|| {
                // SAFETY: kernel32 is held by the executable's imports. The export is optional
                // because Windows 7 has no package identity and no AppContainer processes.
                unsafe {
                    let module = GetModuleHandleA(c"kernel32.dll".as_ptr());
                    if module.is_null() {
                        return None;
                    }
                    let address = GetProcAddress(module, c"GetCurrentPackageFamilyName".as_ptr());
                    (!address.is_null())
                        .then(|| std::mem::transmute::<*const std::ffi::c_void, GetName>(address))
                }
            });
            (*get_name)?
        };
        let mut length = 0;
        // SAFETY: Querying the required length with a null buffer is allowed.
        if unsafe { get_name(&mut length, std::ptr::null_mut()) } != ERROR_INSUFFICIENT_BUFFER {
            return None;
        }
        let mut name = vec![0u16; length as usize];
        // SAFETY: name has room for length code units including the null terminator.
        if unsafe { get_name(&mut length, name.as_mut_ptr()) } != ERROR_SUCCESS {
            return None;
        }
        Some(String::from_utf16_lossy(
            &name[..length.saturating_sub(1) as usize],
        ))
    }

    /// Returns the AppData folder, sandboxed MSIX apps can only write in their own package folders
    pub(crate) fn get_app_data_path(folder_id: &Guid) -> PathBuf {
        static PACKAGE_DIR: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
        let package_dir = PACKAGE_DIR.get_or_init(|| {
            if !is_app_container() {
                return None;
            }
            package_family_name().map(|name| {
                // Inside an AppContainer the local AppData folder already points to the
                // package's AC folder
                let local = get_known_folder_path(&FOLDERID_LOCAL_APPDATA);
                let package_dir = std::path::Path::new("Packages").join(name);
                match local.parent() {
                    Some(parent) if local.ends_with(package_dir.join("AC")) => parent.to_owned(),
                    _ => local.join(package_dir),
                }
            })
        });
        match package_dir {
            Some(package_dir) if *folder_id == FOLDERID_ROAMING_APPDATA => {
                package_dir.join("RoamingState")
            }
            Some(package_dir) => package_dir.join("LocalState"),
            None => get_known_folder_path(folder_id),
        }
    }
}

// MARK: Android
#[cfg(target_os = "android")]
#[allow(unsafe_code)]
pub(crate) mod android {
    use std::path::PathBuf;

    use jni::objects::{JObject, JString};
    use jni::strings::JNIStr;
    use jni::{Env, jni_sig, jni_str};

    pub(crate) struct Paths {
        pub(crate) cache: PathBuf,
        pub(crate) files: PathBuf,
    }

    impl Paths {
        pub(crate) fn new() -> Option<Self> {
            ndk_context::with_context(|env, context| {
                Ok(Self {
                    cache: path(env, context, jni_str!("getCacheDir"))?,
                    files: path(env, context, jni_str!("getFilesDir"))?,
                })
            })
            .ok()
        }
    }

    fn path(env: &mut Env, context: &JObject, method: &JNIStr) -> jni::errors::Result<PathBuf> {
        let file = env
            .call_method(context, method, jni_sig!("()Ljava/io/File;"), &[])?
            .l()?;
        let path = env
            .call_method(
                &file,
                jni_str!("getAbsolutePath"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        // SAFETY: File.getAbsolutePath returned a String in this JNI frame.
        let path = unsafe { JString::from_raw(env, path.into_raw()) };
        Ok(PathBuf::from(path.try_to_string(env)?))
    }
}

#[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
fn xdg_dir(name: &str, fallback: PathBuf) -> PathBuf {
    std::env::var_os(name)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or(fallback)
}

// MARK: BaseDirs
/// Provides paths of user-invisible standard directories
pub struct BaseDirs {
    #[cfg(target_os = "android")]
    paths: android::Paths,
    #[cfg(not(target_os = "android"))]
    home_dir: PathBuf,
}

impl BaseDirs {
    /// Creates a BaseDirs struct which holds the paths to user-invisible directories
    ///
    /// On Android this returns `None` when no Context is registered through `ndk-context`.
    pub fn new() -> Option<Self> {
        Some(Self {
            #[cfg(target_os = "android")]
            paths: android::Paths::new()?,
            #[cfg(not(target_os = "android"))]
            home_dir: std::env::home_dir()?,
        })
    }

    /// Returns the path to the user's home directory, not available on sandboxed Android and iOS
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub fn home_dir(&self) -> PathBuf {
        self.home_dir.clone()
    }

    /// Returns the path to the user's cache directory
    pub fn cache_dir(&self) -> PathBuf {
        cfg_select! {
            target_os = "android" => self.paths.cache.clone(),
            all(unix, not(target_vendor = "apple")) => {
                xdg_dir("XDG_CACHE_HOME", self.home_dir.join(".cache"))
            }
            target_vendor = "apple" => self.home_dir.join("Library").join("Caches"),
            windows => windows::get_app_data_path(&windows::FOLDERID_LOCAL_APPDATA),
            _ => unreachable!(),
        }
    }

    /// Returns the path to the user's config directory
    pub fn config_dir(&self) -> PathBuf {
        cfg_select! {
            target_os = "android" => self.paths.files.clone(),
            all(unix, not(target_vendor = "apple")) => {
                xdg_dir("XDG_CONFIG_HOME", self.home_dir.join(".config"))
            }
            target_vendor = "apple" => self.home_dir.join("Library").join("Application Support"),
            windows => windows::get_app_data_path(&windows::FOLDERID_ROAMING_APPDATA),
            _ => unreachable!(),
        }
    }

    /// Returns the path to the user's data directory
    pub fn data_dir(&self) -> PathBuf {
        cfg_select! {
            target_os = "android" => self.paths.files.clone(),
            all(unix, not(target_vendor = "apple")) => {
                xdg_dir("XDG_DATA_HOME", self.home_dir.join(".local").join("share"))
            }
            target_vendor = "apple" => self.home_dir.join("Library").join("Application Support"),
            windows => windows::get_app_data_path(&windows::FOLDERID_ROAMING_APPDATA),
            _ => unreachable!(),
        }
    }

    /// Returns the path to the user's local data directory
    pub fn data_local_dir(&self) -> PathBuf {
        cfg_select! {
            windows => windows::get_app_data_path(&windows::FOLDERID_LOCAL_APPDATA),
            _ => self.data_dir(),
        }
    }

    /// Returns the path to the user's executable directory, only available on Linux and BSD,
    /// not available on sandboxed Android and iOS
    // Const-compatible on macOS and Windows, but reads the environment on Linux.
    #[allow(clippy::missing_const_for_fn)]
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub fn executable_dir(&self) -> Option<PathBuf> {
        cfg_select! {
            all(unix, not(target_vendor = "apple")) => Some(xdg_dir(
                "XDG_BIN_HOME",
                self.home_dir.join(".local").join("bin"),
            )),
            _ => None,
        }
    }
}

#[cfg(all(test, target_os = "android"))]
mod android_tests {
    #[test]
    fn requires_registered_context() {
        assert!(super::BaseDirs::new().is_none());
    }
}

// MARK: ProjectDirs
/// Computes the location of cache, config or data directories for a specific application
pub struct ProjectDirs {
    base_dirs: BaseDirs,
    project_path: PathBuf,
}

impl ProjectDirs {
    /// Creates a ProjectDirs struct from values describing the project
    pub fn from(qualifier: &str, organization: &str, application: &str) -> Option<Self> {
        Self::from_path(cfg_select! {
            // Mobile apps are sandboxed, so their directories already belong to the app
            any(target_os = "android", target_os = "ios") => PathBuf::new(),
            all(unix, not(target_vendor = "apple")) => PathBuf::from(application),
            target_vendor = "apple" => {
                PathBuf::from(format!("{qualifier}.{organization}.{application}"))
            }
            windows => PathBuf::from(organization).join(application),
            _ => unreachable!(),
        })
    }

    /// Creates a ProjectDirs struct from a project path. This is strongly discouraged, as its results will not follow operating system standards.
    pub fn from_path(project_path: PathBuf) -> Option<Self> {
        Some(Self {
            base_dirs: BaseDirs::new()?,
            project_path,
        })
    }

    /// Returns the path to the project's cache directory
    pub fn cache_dir(&self) -> PathBuf {
        self.base_dirs.cache_dir().join(&self.project_path)
    }

    /// Returns the path to the project's config directory
    pub fn config_dir(&self) -> PathBuf {
        self.base_dirs.config_dir().join(&self.project_path)
    }

    /// Returns the path to the project's data directory
    pub fn data_dir(&self) -> PathBuf {
        self.base_dirs.data_dir().join(&self.project_path)
    }

    /// Returns the path to the project's local data directory
    pub fn data_local_dir(&self) -> PathBuf {
        self.base_dirs.data_local_dir().join(&self.project_path)
    }
}

// MARK: UserDirs
/// Provides paths of user-facing standard directories, not available on sandboxed Android and iOS
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub struct UserDirs {
    home_dir: PathBuf,
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
impl UserDirs {
    /// Creates a UserDirs struct which holds the paths to user-facing directories
    pub fn new() -> Option<Self> {
        let home_dir = std::env::home_dir()?;
        Some(Self { home_dir })
    }

    /// Returns the path to the user's desktop directory
    pub fn desktop_dir(&self) -> PathBuf {
        cfg_select! {
            windows => windows::get_known_folder_path(&windows::FOLDERID_DESKTOP),
            _ => self.home_dir.join("Desktop"),
        }
    }

    /// Returns the path to the user's audio directory
    pub fn audio_dir(&self) -> PathBuf {
        cfg_select! {
            all(unix, not(target_vendor = "apple")) => {
                let xdg_music = std::env::var("XDG_MUSIC_DIR").map(PathBuf::from);
                xdg_music.unwrap_or_else(|_| self.home_dir.join("Music"))
            }
            target_vendor = "apple" => self.home_dir.join("Music"),
            windows => windows::get_known_folder_path(&windows::FOLDERID_MUSIC),
            _ => unreachable!(),
        }
    }
}
