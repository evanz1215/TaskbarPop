//! 用 Windows 內建的 WinHTTP 取得一個網址。

use std::ffi::c_void;

use windows::Win32::Networking::WinHttp::*;
use windows_core::{HSTRING, PCWSTR, w};

/// 只限制多久沒有動靜，不限制總共多久：網路慢時安裝檔要下載很久。
const SILENCE_MS: i32 = 60_000;

pub struct Answer {
    pub status: u32,
    pub location: Option<String>,
    pub body: Box<dyn Body>,
}

pub trait Body {
    /// 讀一段，0 代表沒有了。
    fn read(&mut self, buffer: &mut [u8]) -> Result<usize, String>;
}

/// 不能自己跟著轉址：每一次轉到哪裡都要檢查。會等，所以在別的執行緒呼叫。
pub trait Web: Send + Sync {
    fn get(&self, address: &str) -> Result<Answer, String>;
}

struct Handle(*mut c_void);

impl Handle {
    fn new(handle: *mut c_void) -> Result<Self, String> {
        if handle.is_null() { Err(windows_core::Error::from_thread().message()) } else { Ok(Self(handle)) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

struct Connection {
    // 關閉的順序：先要求，再連線，最後是整個工作階段。
    request: Handle,
    _connection: Handle,
    _session: Handle,
}

impl Body for Connection {
    fn read(&mut self, buffer: &mut [u8]) -> Result<usize, String> {
        let mut read = 0;
        unsafe { WinHttpReadData(self.request.0, buffer.as_mut_ptr().cast(), buffer.len() as u32, &mut read) }.map_err(|e| e.message())?;
        Ok(read as usize)
    }
}

pub struct WinHttp;

impl Web for WinHttp {
    fn get(&self, address: &str) -> Result<Answer, String> {
        get(address).map_err(|error| if error.is_empty() { "The server did not answer.".into() } else { error })
    }
}

fn get(address: &str) -> Result<Answer, String> {
    let message = |error: windows_core::Error| error.message();
    let url: Vec<u16> = address.encode_utf16().collect();
    let mut parts = URL_COMPONENTS {
        dwStructSize: size_of::<URL_COMPONENTS>() as u32,
        dwHostNameLength: u32::MAX,
        dwUrlPathLength: u32::MAX,
        ..Default::default()
    };
    unsafe {
        WinHttpCrackUrl(&url, 0, &mut parts).map_err(message)?;
        let host = HSTRING::from_wide(std::slice::from_raw_parts(parts.lpszHostName.0, parts.dwHostNameLength as usize));
        // 沒有另外要求時，後面的 ?… 也在這裡面。
        let path = HSTRING::from_wide(std::slice::from_raw_parts(parts.lpszUrlPath.0, parts.dwUrlPathLength as usize));
        let session = Handle::new(WinHttpOpen(w!("TaskbarPop"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))?;
        WinHttpSetTimeouts(session.0, SILENCE_MS, SILENCE_MS, SILENCE_MS, SILENCE_MS).map_err(message)?;
        let connection = Handle::new(WinHttpConnect(session.0, &host, parts.nPort, 0))?;
        let secure = parts.nScheme == WINHTTP_INTERNET_SCHEME_HTTPS;
        let flags = if secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
        let request =
            Handle::new(WinHttpOpenRequest(connection.0, w!("GET"), &path, PCWSTR::null(), PCWSTR::null(), std::ptr::null(), flags))?;
        let never = WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_le_bytes();
        WinHttpSetOption(Some(request.0), WINHTTP_OPTION_REDIRECT_POLICY, Some(&never)).map_err(message)?;
        WinHttpSetOption(Some(request.0), WINHTTP_OPTION_DISABLE_FEATURE, Some(&WINHTTP_DISABLE_COOKIES.to_le_bytes())).map_err(message)?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(message)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(message)?;

        let (mut status, mut length) = (0u32, size_of::<u32>() as u32);
        let query = WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER;
        WinHttpQueryHeaders(request.0, query, PCWSTR::null(), Some((&raw mut status).cast()), &mut length, std::ptr::null_mut()).map_err(message)?;
        let mut location = vec![0u16; 8192];
        let mut length = size_of_val(&location[..]) as u32;
        let buffer = Some(location.as_mut_ptr().cast());
        let found = WinHttpQueryHeaders(request.0, WINHTTP_QUERY_LOCATION, PCWSTR::null(), buffer, &mut length, std::ptr::null_mut()).is_ok();
        let location = found.then(|| String::from_utf16_lossy(&location[..length as usize / 2]));
        Ok(Answer { status, location, body: Box::new(Connection { request, _connection: connection, _session: session }) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// 只在這台電腦上連線。
    #[test]
    fn answers_and_redirects_are_reported_as_they_are() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let requests = std::thread::spawn(move || {
            let mut requests = Vec::new();
            for answer in ["200 OK\r\nContent-Length: 5\r\n\r\nhello", "302 Found\r\nLocation: http://other.test/a?b\r\nContent-Length: 0\r\n\r\n", ""] {
                let (mut client, _) = server.accept().unwrap();
                let mut request = [0; 4096];
                let length = client.read(&mut request).unwrap();
                requests.push(String::from_utf8_lossy(&request[..length]).to_string());
                if !answer.is_empty() {
                    write!(client, "HTTP/1.1 {answer}").unwrap();
                }
            }
            requests
        });
        let mut first = WinHttp.get(&format!("http://127.0.0.1:{port}/x/y?z=1")).unwrap();
        let mut buffer = [0; 100];
        assert_eq!((first.status, first.location), (200, None));
        assert_eq!(first.body.read(&mut buffer), Ok(5));
        assert_eq!(&buffer[..5], b"hello");
        assert_eq!(first.body.read(&mut buffer), Ok(0));
        let second = WinHttp.get(&format!("http://127.0.0.1:{port}/")).unwrap();
        assert_eq!((second.status, second.location.as_deref()), (302, Some("http://other.test/a?b")));
        assert!(WinHttp.get(&format!("http://127.0.0.1:{port}/")).is_err());
        let requests = requests.join().unwrap();
        assert!(requests[0].starts_with("GET /x/y?z=1 HTTP/1.1\r\n"), "{}", requests[0]);
        assert!(requests[0].contains("User-Agent: TaskbarPop\r\n"));
    }
}
