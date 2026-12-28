//! 用戶端把要求寫進具名管道後就關閉，常駐程式讀到結尾為止。只有同一個使用者能連。

use std::io;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use taskbarpop_core::request::Request;
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::*;
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::IO::*;
use windows::Win32::System::Pipes::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
use windows_core::HSTRING;

use crate::com::to_io;
use crate::error_log;
use crate::handle::Handle;
use crate::instance::{sid_text, user_id};

const CONNECT_TIMEOUT: Duration = Duration::from_millis(500);
const CONNECT_RETRY: Duration = Duration::from_millis(10);
const READ_TIMEOUT: Duration = Duration::from_secs(1);
const SERVER_RETRY: Duration = Duration::from_secs(1);
const MAX_BYTES: usize = 4096;

fn full_name(name: &str) -> HSTRING {
    HSTRING::from(format!(r"\\.\pipe\{name}"))
}

/// 送出要求，回傳接收的程序 id；連不上時是 None。
pub fn send(name: &str, request: &Request) -> Option<u32> {
    let pipe = connect(&full_name(name))?;
    unsafe {
        let mut server = 0;
        GetNamedPipeServerProcessId(pipe.0, &mut server).ok()?;
        // 使用者點的是這個程序，要由它把「可以拿到焦點」的資格讓給常駐程式。
        let _ = AllowSetForegroundWindow(server);
        WriteFile(pipe.0, Some(request.encode().as_bytes()), None, None).ok()?;
        Some(server)
    }
}

fn connect(name: &HSTRING) -> Option<Handle> {
    let waiting = Instant::now();
    loop {
        // 對方只能知道我們是誰，不能用我們的身分做事。
        let flags = SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION;
        let access = GENERIC_WRITE.0 | READ_CONTROL.0;
        match unsafe { CreateFileW(name, access, FILE_SHARE_NONE, None, OPEN_EXISTING, flags, None) } {
            Ok(pipe) => {
                let pipe = Handle(pipe);
                // 別的使用者可能搶先用了這個名稱。
                return is_own(&pipe).then_some(pipe);
            }
            Err(_) if waiting.elapsed() < CONNECT_TIMEOUT => std::thread::sleep(CONNECT_RETRY),
            Err(_) => return None,
        }
    }
}

fn is_own(pipe: &Handle) -> bool {
    unsafe {
        let (mut owner, mut descriptor) = (PSID::default(), PSECURITY_DESCRIPTOR::default());
        let code = GetSecurityInfo(
            pipe.0,
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&mut owner),
            None,
            None,
            None,
            Some(&mut descriptor),
        );
        if code != ERROR_SUCCESS {
            return false;
        }
        let owner = sid_text(owner);
        LocalFree(Some(HLOCAL(descriptor.0)));
        owner.is_ok_and(|owner| user_id().is_ok_and(|user| user == owner))
    }
}

/// 一直接收要求，丟掉時停止。
pub struct Listener {
    stop: Arc<Handle>,
    thread: Option<JoinHandle<()>>,
}

impl Listener {
    /// received 會在背景執行緒上呼叫。
    pub fn start(name: &str, received: impl Fn(Request) + Send + 'static) -> io::Result<Self> {
        let stop = Arc::new(event()?);
        let (signal, name) = (stop.clone(), full_name(name));
        let thread = std::thread::spawn(move || {
            while !is_set(&signal) {
                if let Err(error) = listen(&name, &received, &signal) {
                    error_log::write(error);
                    unsafe { WaitForSingleObject(signal.0, SERVER_RETRY.as_millis() as u32) };
                }
            }
        });
        Ok(Self { stop, thread: Some(thread) })
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = unsafe { SetEvent(self.stop.0) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn event() -> io::Result<Handle> {
    unsafe { CreateEventW(None, true, false, None) }.map(Handle).map_err(to_io)
}

fn is_set(event: &Handle) -> bool {
    unsafe { WaitForSingleObject(event.0, 0) == WAIT_OBJECT_0 }
}

/// 收到停止的通知才正常回來。
fn listen(name: &HSTRING, received: &impl Fn(Request), stop: &Handle) -> io::Result<()> {
    let pipe = create(name)?;
    loop {
        if !accept(&pipe, stop)? {
            return Ok(());
        }
        let text = read(&pipe, stop);
        let _ = unsafe { DisconnectNamedPipe(pipe.0) };
        if let Some(request) = text.and_then(|text| Request::decode(&text)) {
            received(request);
        }
    }
}

fn create(name: &HSTRING) -> io::Result<Handle> {
    let user = user_id()?;
    let rules = HSTRING::from(format!("O:{user}D:P(A;;GA;;;{user})"));
    unsafe {
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(&rules, SDDL_REVISION_1, &mut descriptor, None).map_err(to_io)?;
        let security = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        let mode = PIPE_ACCESS_INBOUND | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE;
        let kind = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
        let pipe = CreateNamedPipeW(name, mode, kind, 1, 0, MAX_BYTES as u32, 0, Some(&security));
        let error = io::Error::last_os_error();
        LocalFree(Some(HLOCAL(descriptor.0)));
        if pipe.is_invalid() { Err(error) } else { Ok(Handle(pipe)) }
    }
}

/// 有人連上時是 true，要停止時是 false。
fn accept(pipe: &Handle, stop: &Handle) -> io::Result<bool> {
    let ready = event()?;
    let mut pending = OVERLAPPED { hEvent: ready.0, ..Default::default() };
    let code = match unsafe { ConnectNamedPipe(pipe.0, Some(&mut pending)) } {
        Ok(()) => return Ok(true),
        Err(error) => error,
    };
    // 在等待之前就連上了；NO_DATA 是連上又已經關閉，資料還讀得到。
    if [ERROR_PIPE_CONNECTED, ERROR_NO_DATA].iter().any(|known| code.code() == known.to_hresult()) {
        return Ok(true);
    }
    if code.code() != ERROR_IO_PENDING.to_hresult() {
        return Err(to_io(code));
    }
    match finish(pipe, &mut pending, stop, u32::MAX) {
        Done::Bytes(_) => Ok(true),
        Done::Stopped | Done::TimedOut => Ok(false),
        Done::Failed(error) if error.code() == ERROR_NO_DATA.to_hresult() => Ok(true),
        Done::Failed(error) => Err(to_io(error)),
    }
}

/// 連上卻不送資料的用戶端不能擋住後面的人。
fn read(pipe: &Handle, stop: &Handle) -> Option<String> {
    let started = Instant::now();
    let mut buffer = vec![0u8; MAX_BYTES];
    let mut length = 0;
    while length < buffer.len() {
        let ready = event().ok()?;
        let mut pending = OVERLAPPED { hEvent: ready.0, ..Default::default() };
        let failed = unsafe { ReadFile(pipe.0, Some(&mut buffer[length..]), None, Some(&mut pending)) }.err();
        let done = match failed {
            Some(error) if error.code() != ERROR_IO_PENDING.to_hresult() => Done::Failed(error),
            _ => finish(pipe, &mut pending, stop, READ_TIMEOUT.saturating_sub(started.elapsed()).as_millis() as u32),
        };
        match done {
            Done::Bytes(count) => length += count,
            Done::Failed(error) if error.code() == ERROR_BROKEN_PIPE.to_hresult() => {
                return String::from_utf8(buffer[..length].to_vec()).ok();
            }
            _ => return None,
        }
    }
    None
}

enum Done {
    Bytes(usize),
    Stopped,
    TimedOut,
    Failed(windows_core::Error),
}

/// 等到動作結束。一定要等它真的結束或取消才能回來：在那之前 Windows 還會寫入 pending。
fn finish(pipe: &Handle, pending: &mut OVERLAPPED, stop: &Handle, timeout: u32) -> Done {
    unsafe {
        let woken = WaitForMultipleObjects(&[pending.hEvent, stop.0], false, timeout);
        let mut count = 0;
        if woken != WAIT_OBJECT_0 {
            let _ = CancelIoEx(pipe.0, Some(pending));
            let _ = GetOverlappedResult(pipe.0, pending, &mut count, true);
            return if woken == WAIT_TIMEOUT { Done::TimedOut } else { Done::Stopped };
        }
        match GetOverlappedResult(pipe.0, pending, &mut count, true) {
            Ok(()) => Done::Bytes(count as usize),
            Err(error) => Done::Failed(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{Receiver, channel};

    fn name() -> String {
        format!("TaskbarPop-test-{:032x}", windows_core::GUID::new().unwrap().to_u128())
    }

    fn listen(name: &str) -> (Listener, Receiver<Request>) {
        let (sender, receiver) = channel();
        (Listener::start(name, move |request| sender.send(request).unwrap()).unwrap(), receiver)
    }

    fn next(received: &Receiver<Request>) -> Request {
        received.recv_timeout(Duration::from_secs(5)).unwrap()
    }

    #[test]
    fn requests_arrive_in_order_and_the_sender_learns_the_process_id() {
        let name = name();
        let (_listener, received) = listen(&name);
        let requests = [
            Request::Group { id: "ai-design".into(), started: 639_000_000_000_000_000 },
            Request::Settings(Some("dev".into())),
            Request::Settings(None),
            Request::CheckUpdate,
            Request::UpdateNow,
            Request::CancelUpdate,
            Request::Exit,
        ];
        for request in &requests {
            assert_eq!(send(&name, request), Some(std::process::id()));
        }
        for request in requests {
            assert_eq!(next(&received), request);
        }
    }

    #[test]
    fn sending_without_a_listener_reports_failure() {
        let name = name();
        assert_eq!(send(&name, &Request::Exit), None);
        drop(listen(&name));
        assert_eq!(send(&name, &Request::Exit), None);
    }

    #[test]
    fn silent_or_talkative_client_does_not_block_the_next_one() {
        let name = name();
        let (_listener, received) = listen(&name);
        let silent = connect(&full_name(&name)).unwrap();
        while send(&name, &Request::Exit).is_none() {}
        assert_eq!(next(&received), Request::Exit);
        drop(silent);
        let id = "a".repeat(MAX_BYTES);
        send(&name, &Request::Group { id, started: 1 });
        while send(&name, &Request::CheckUpdate).is_none() {}
        assert_eq!(next(&received), Request::CheckUpdate);
    }

    #[test]
    fn the_name_belongs_to_the_first_listener() {
        let name = name();
        let (_listener, _received) = listen(&name);
        while connect(&full_name(&name)).is_none() {}
        assert!(create(&full_name(&name)).is_err());
    }
}
