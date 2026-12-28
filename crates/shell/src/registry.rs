//! 讀寫登錄檔的一個值。

use std::io;

use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;
use windows_core::HSTRING;

fn check(code: WIN32_ERROR) -> io::Result<()> {
    if code == ERROR_SUCCESS { Ok(()) } else { Err(io::Error::from_raw_os_error(code.0 as i32)) }
}

/// 種類與內容；沒有這個機碼或值時是 None。
pub fn read(root: HKEY, path: &str, name: &str) -> io::Result<Option<(REG_VALUE_TYPE, Vec<u8>)>> {
    let (path, name) = (HSTRING::from(path), HSTRING::from(name));
    let mut data = vec![0u8; 1024];
    loop {
        let (mut kind, mut size) = (REG_VALUE_TYPE::default(), data.len() as u32);
        let flags = RRF_RT_ANY | RRF_NOEXPAND;
        let code = unsafe { RegGetValueW(root, &path, &name, flags, Some(&mut kind), Some(data.as_mut_ptr().cast()), Some(&mut size)) };
        match code {
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND | ERROR_KEY_DELETED => return Ok(None),
            ERROR_MORE_DATA => data = vec![0; (size as usize).max(data.len() * 2)],
            code => {
                check(code)?;
                data.truncate(size as usize);
                return Ok(Some((kind, data)));
            }
        }
    }
}

pub fn read_text(root: HKEY, path: &str, name: &str) -> io::Result<Option<String>> {
    Ok(read(root, path, name)?.filter(|(kind, _)| matches!(*kind, REG_SZ | REG_EXPAND_SZ)).map(|(_, data)| {
        let units: Vec<u16> = data.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
        crate::com::text_in(&units)
    }))
}

pub fn read_number(root: HKEY, path: &str, name: &str) -> io::Result<Option<u32>> {
    let found = read(root, path, name)?.filter(|(kind, _)| *kind == REG_DWORD);
    Ok(found.and_then(|(_, data)| data.try_into().ok()).map(u32::from_le_bytes))
}

/// 沒有這個機碼時會建立。
pub fn write(root: HKEY, path: &str, name: &str, kind: REG_VALUE_TYPE, data: &[u8]) -> io::Result<()> {
    let (path, name) = (HSTRING::from(path), HSTRING::from(name));
    check(unsafe { RegSetKeyValueW(root, &path, &name, kind.0, Some(data.as_ptr().cast()), data.len() as u32) })
}

pub fn write_text(root: HKEY, path: &str, name: &str, text: &str) -> io::Result<()> {
    let data: Vec<u8> = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    write(root, path, name, REG_SZ, &data)
}

/// 本來就沒有也算成功。
pub fn delete(root: HKEY, path: &str, name: &str) -> io::Result<()> {
    match unsafe { RegDeleteKeyValueW(root, &HSTRING::from(path), &HSTRING::from(name)) } {
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(()),
        code => check(code),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// 測試用的機碼，丟掉時整個刪除。
    pub struct TestKey(pub String);

    impl TestKey {
        pub fn new() -> Self {
            Self(format!(r"Software\TaskbarPop-test-{:032x}", windows_core::GUID::new().unwrap().to_u128()))
        }
    }

    impl Drop for TestKey {
        fn drop(&mut self) {
            assert!(self.0.starts_with(r"Software\TaskbarPop-test-"));
            let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&self.0)) };
        }
    }

    #[test]
    fn values_survive_the_trip() {
        let key = TestKey::new();
        assert_eq!(read(HKEY_CURRENT_USER, &key.0, "a").unwrap(), None);
        delete(HKEY_CURRENT_USER, &key.0, "a").unwrap();
        let long = "長".repeat(3000);
        for text in ["", "中文 a", &long] {
            write_text(HKEY_CURRENT_USER, &key.0, "a", text).unwrap();
            assert_eq!(read_text(HKEY_CURRENT_USER, &key.0, "a").unwrap().as_deref(), Some(text));
        }
        assert_eq!(read_number(HKEY_CURRENT_USER, &key.0, "a").unwrap(), None);
        write(HKEY_CURRENT_USER, &key.0, "a", REG_DWORD, &7u32.to_le_bytes()).unwrap();
        assert_eq!(read_number(HKEY_CURRENT_USER, &key.0, "a").unwrap(), Some(7));
        assert_eq!(read_text(HKEY_CURRENT_USER, &key.0, "a").unwrap(), None);
        delete(HKEY_CURRENT_USER, &key.0, "a").unwrap();
        assert_eq!(read(HKEY_CURRENT_USER, &key.0, "a").unwrap(), None);
    }
}
