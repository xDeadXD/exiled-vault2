use super::{codec::XML_LIMIT, xml, Result};
use serde::Serialize;
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};
const ERROR: &str = "Choose a local file that is available on this device.";

pub fn checked(path: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        let s = path.to_string_lossy();
        if !path.is_absolute()
            || s.starts_with(r"\\")
            || !s.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            || s[2..].contains(':')
        {
            return Err(ERROR);
        }
        for p in path.ancestors() {
            let a = fs::symlink_metadata(p)
                .map_err(|_| ERROR)?
                .file_attributes();
            if a & (0x400 | 0x1000 | 0x40000 | 0x400000) != 0 {
                return Err(ERROR);
            }
        }
    }
    #[cfg(not(windows))]
    if fs::symlink_metadata(path).map_err(|_| ERROR)?.is_symlink() {
        return Err(ERROR);
    }
    Ok(())
}

pub fn open(path: &Path) -> Result<(File, u64)> {
    open_checked(path, false)
}
pub fn file_identity(path: &Path) -> Result<u64> {
    open_checked(path, true).map(|(_, id)| id)
}
fn open_checked(path: &Path, metadata_only: bool) -> Result<(File, u64)> {
    checked(path)?;
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        if metadata_only {
            opts.access_mode(windows::Win32::Storage::FileSystem::FILE_READ_ATTRIBUTES.0);
        }
        opts.custom_flags(0x00200000).share_mode(1);
    }
    let f = opts.open(path).map_err(|_| ERROR)?;
    if !f.metadata().is_ok_and(|m| m.is_file()) {
        return Err(ERROR);
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::{
            Foundation::HANDLE,
            Storage::FileSystem::{
                GetFileInformationByHandle, GetFinalPathNameByHandleW, BY_HANDLE_FILE_INFORMATION,
                VOLUME_NAME_DOS,
            },
        };
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // The borrowed file owns this handle for the duration of the query.
        unsafe { GetFileInformationByHandle(HANDLE(f.as_raw_handle()), &mut info) }
            .map_err(|_| ERROR)?;
        if info.nNumberOfLinks != 1 || info.dwFileAttributes & 0x400 != 0 {
            return Err(ERROR);
        }
        // Validate the handle itself after opening, including any raced parent junctions.
        let mut name = vec![0u16; 32768];
        let len = unsafe {
            GetFinalPathNameByHandleW(HANDLE(f.as_raw_handle()), &mut name, VOLUME_NAME_DOS)
        } as usize;
        if len == 0 || len >= name.len() {
            return Err(ERROR);
        }
        let resolved = String::from_utf16(&name[..len]).map_err(|_| ERROR)?;
        let expected = path.to_str().ok_or(ERROR)?.replace('/', "\\");
        if !resolved
            .strip_prefix(r"\\?\")
            .is_some_and(|v| v.eq_ignore_ascii_case(&expected))
        {
            return Err(ERROR);
        }
        Ok((
            f,
            (info.nFileIndexHigh as u64) << 32 | info.nFileIndexLow as u64,
        ))
    }
    #[cfg(not(windows))]
    Ok((f, 0))
}
pub fn read(path: &Path, max: usize, identity: Option<u64>) -> Result<Vec<u8>> {
    let (f, id) = open(path)?;
    if identity.is_some_and(|expected| expected != id)
        || f.metadata().map_err(|_| ERROR)?.len() > max as u64
    {
        return Err(ERROR);
    }
    let mut bytes = Vec::new();
    f.take(max as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ERROR)?;
    if bytes.len() > max {
        return Err(ERROR);
    }
    Ok(bytes)
}
pub fn read_xml(path: &Path, id: Option<u64>) -> Result<String> {
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("xml"))
    {
        return Err(ERROR);
    }
    String::from_utf8(read(path, XML_LIMIT, id)?).map_err(|_| ERROR)
}
#[derive(Serialize, Debug)]
pub struct Installation {
    pub version: String,
    pub architecture: String,
}

pub fn inspect(root: &Path) -> Option<Installation> {
    let bytes = read(&root.join("manifest.xml"), 1048576, None).ok()?;
    let m = xml::document(std::str::from_utf8(&bytes).ok()?).ok()?;
    let version = m.one("Version").ok()??.get("number");
    if m.name != "PoBVersion"
        || version.is_empty()
        || version.len() > 24
        || !version.split('.').all(|s| s.parse::<u32>().is_ok())
    {
        return None;
    }
    for name in [
        "Launch.lua",
        "lua51.dll",
        "lua-utf8.dll",
        "Modules/Build.lua",
    ] {
        open(&root.join(name)).ok()?;
    }
    let (mut exe, _) = open(&root.join("Path of Building-PoE2.exe")).ok()?;
    let mut header = [0u8; 64];
    exe.read_exact(&mut header).ok()?;
    if &header[..2] != b"MZ" {
        return None;
    }
    exe.seek(SeekFrom::Start(
        u32::from_le_bytes(header[60..].try_into().ok()?) as u64,
    ))
    .ok()?;
    exe.read_exact(&mut header[..6]).ok()?;
    if &header[..4] != b"PE\0\0" {
        return None;
    }
    let arch = match u16::from_le_bytes([header[4], header[5]]) {
        0x8664 => "x64",
        0x14c => "x86",
        0xaa64 => "ARM64",
        _ => return None,
    };
    Some(Installation {
        version: version.to_owned(),
        architecture: arch.to_owned(),
    })
}
pub fn detect() -> Option<Installation> {
    let mut paths = Vec::<PathBuf>::new();
    #[cfg(windows)]
    {
        use winreg::{enums::*, RegKey};
        for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
            for view in [KEY_WOW64_32KEY, KEY_WOW64_64KEY] {
                let Ok(key) = RegKey::predef(hive).open_subkey_with_flags(
                    r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
                    KEY_READ | view,
                ) else {
                    continue;
                };
                for name in key.enum_keys().take(4096).flatten() {
                    let Ok(app) = key.open_subkey_with_flags(name, KEY_READ | view) else {
                        continue;
                    };
                    if app.get_value::<String, _>("DisplayName").as_deref().ok()
                        == Some("Path of Building Community (PoE2)")
                    {
                        if let Ok(path) = app.get_value::<String, _>("InstallLocation") {
                            paths.push(PathBuf::from(path.trim_matches('"')))
                        }
                    }
                }
            }
        }
    }
    for (var, sub) in [
        ("APPDATA", ""),
        ("LOCALAPPDATA", "Programs"),
        ("ProgramFiles", ""),
    ] {
        if let Some(base) = std::env::var_os(var) {
            paths.push(
                PathBuf::from(base)
                    .join(sub)
                    .join("Path of Building Community (PoE2)"),
            )
        }
    }
    paths.iter().find_map(|p| inspect(p))
}
