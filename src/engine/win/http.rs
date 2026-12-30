//! One HTTPS request with WinHTTP, for the update (section 19).
//!
//! This is the only module of the program that opens a connection. Windows
//! does the encryption, checks the server's certificate and finds the proxy.
//! `winhttp.dll` is loaded at call time and only from the system directory:
//! a program that never looks for an update never loads it, and a file of
//! that name next to the program is never used.

use core::ffi::c_void;

use windows::Win32::Foundation::GetLastError;

use super::dynlib::{RawSymbol, SystemLibrary};
use super::wide;

type Handle = *mut c_void;

type Open = unsafe extern "system" fn(*const u16, u32, *const u16, *const u16, u32) -> Handle;
type Connect = unsafe extern "system" fn(Handle, *const u16, u16, u32) -> Handle;
type OpenRequest = unsafe extern "system" fn(
    Handle,
    *const u16,
    *const u16,
    *const u16,
    *const u16,
    *const *const u16,
    u32,
) -> Handle;
type SetOption = unsafe extern "system" fn(Handle, u32, *const c_void, u32) -> i32;
type SetTimeouts = unsafe extern "system" fn(Handle, i32, i32, i32, i32) -> i32;
type SendRequest =
    unsafe extern "system" fn(Handle, *const u16, u32, *const c_void, u32, u32, usize) -> i32;
type ReceiveResponse = unsafe extern "system" fn(Handle, *mut c_void) -> i32;
type QueryHeaders =
    unsafe extern "system" fn(Handle, u32, *const u16, *mut c_void, *mut u32, *mut u32) -> i32;
type ReadData = unsafe extern "system" fn(Handle, *mut c_void, u32, *mut u32) -> i32;
type CloseHandle = unsafe extern "system" fn(Handle) -> i32;

const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
const WINHTTP_OPTION_DISABLE_FEATURE: u32 = 63;
const WINHTTP_DISABLE_COOKIES: u32 = 0x1;
const WINHTTP_DISABLE_AUTHENTICATION: u32 = 0x4;
const WINHTTP_OPTION_SECURE_PROTOCOLS: u32 = 84;
const SECURE_PROTOCOL_TLS1_2: u32 = 0x800;
const SECURE_PROTOCOL_TLS1_3: u32 = 0x2000;
const WINHTTP_OPTION_REDIRECT_POLICY: u32 = 88;
const REDIRECT_DISALLOW_HTTPS_TO_HTTP: u32 = 1;
const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;

/// Where a request goes.
#[derive(Debug, Clone, Copy)]
pub struct Target<'a> {
    /// The server's name.
    pub host: &'a str,
    /// Its port.
    pub port: u16,
    /// False only in the tests, which talk to a server of their own.
    pub secure: bool,
    /// The path on the server, starting with `/`.
    pub path: &'a str,
}

/// Why a request gave no content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpError {
    /// Windows could not finish the request; the code is the Windows error.
    Windows(u32),
    /// The server answered with this status instead of 200.
    Status(u32),
    /// The receiver asked to stop.
    Stopped,
}

struct WinHttp {
    _library: SystemLibrary,
    open: Open,
    connect: Connect,
    open_request: OpenRequest,
    set_option: SetOption,
    set_timeouts: SetTimeouts,
    send_request: SendRequest,
    receive_response: ReceiveResponse,
    query_headers: QueryHeaders,
    read_data: ReadData,
    close_handle: CloseHandle,
}

impl WinHttp {
    fn load() -> Result<WinHttp, u32> {
        let library = SystemLibrary::load("winhttp.dll")?;
        let open = library.symbol(c"WinHttpOpen")?;
        let connect = library.symbol(c"WinHttpConnect")?;
        let open_request = library.symbol(c"WinHttpOpenRequest")?;
        let set_option = library.symbol(c"WinHttpSetOption")?;
        let set_timeouts = library.symbol(c"WinHttpSetTimeouts")?;
        let send_request = library.symbol(c"WinHttpSendRequest")?;
        let receive_response = library.symbol(c"WinHttpReceiveResponse")?;
        let query_headers = library.symbol(c"WinHttpQueryHeaders")?;
        let read_data = library.symbol(c"WinHttpReadData")?;
        let close_handle = library.symbol(c"WinHttpCloseHandle")?;
        // SAFETY: each export has the documented signature named by the
        // target type; the library stays loaded for the life of the value.
        unsafe {
            Ok(WinHttp {
                _library: library,
                open: core::mem::transmute::<RawSymbol, Open>(open),
                connect: core::mem::transmute::<RawSymbol, Connect>(connect),
                open_request: core::mem::transmute::<RawSymbol, OpenRequest>(open_request),
                set_option: core::mem::transmute::<RawSymbol, SetOption>(set_option),
                set_timeouts: core::mem::transmute::<RawSymbol, SetTimeouts>(set_timeouts),
                send_request: core::mem::transmute::<RawSymbol, SendRequest>(send_request),
                receive_response: core::mem::transmute::<RawSymbol, ReceiveResponse>(
                    receive_response,
                ),
                query_headers: core::mem::transmute::<RawSymbol, QueryHeaders>(query_headers),
                read_data: core::mem::transmute::<RawSymbol, ReadData>(read_data),
                close_handle: core::mem::transmute::<RawSymbol, CloseHandle>(close_handle),
            })
        }
    }

    fn owned(&self, handle: Handle) -> Result<Owned<'_>, HttpError> {
        if handle.is_null() {
            Err(last_error())
        } else {
            Ok(Owned { api: self, handle })
        }
    }

    fn set_number(&self, handle: &Owned<'_>, option: u32, value: u32) -> Result<(), HttpError> {
        // SAFETY: the handle is live; the buffer is a DWORD of the size
        // passed, as these options ask for.
        let ok = unsafe {
            (self.set_option)(
                handle.handle,
                option,
                (&raw const value).cast(),
                size_of::<u32>() as u32,
            )
        };
        if ok == 0 { Err(last_error()) } else { Ok(()) }
    }
}

/// A WinHTTP handle that is closed on drop.
struct Owned<'a> {
    api: &'a WinHttp,
    handle: Handle,
}

impl Drop for Owned<'_> {
    fn drop(&mut self) {
        // SAFETY: the handle is owned by this value and closed once.
        let _ = unsafe { (self.api.close_handle)(self.handle) };
    }
}

fn last_error() -> HttpError {
    // SAFETY: reads the calling thread's last-error value.
    HttpError::Windows(unsafe { GetLastError() }.0)
}

/// Sends a GET request and hands the content to `receive`, piece by piece,
/// until it returns false. Sends `user_agent` and `Accept: <accept>` and
/// nothing else about the PC or the user: no cookies and no sign-in.
/// Redirects are followed, but never from HTTPS to HTTP.
///
/// `Ok` does not mean that everything arrived: WinHTTP takes a connection
/// that ends early for the end of the content. The caller has to check it.
pub fn get(
    user_agent: &str,
    target: Target<'_>,
    accept: &str,
    receive: &mut dyn FnMut(&[u8]) -> bool,
) -> Result<(), HttpError> {
    let api = WinHttp::load().map_err(HttpError::Windows)?;
    let agent = wide(user_agent).map_err(HttpError::Windows)?;
    let host = wide(target.host).map_err(HttpError::Windows)?;
    let path = wide(target.path).map_err(HttpError::Windows)?;
    let verb = wide("GET").map_err(HttpError::Windows)?;
    let headers = wide(format!("Accept: {accept}\r\n")).map_err(HttpError::Windows)?;
    // Without the NUL at the end.
    let headers_length = headers.len().saturating_sub(1) as u32;

    // SAFETY: `agent` is NUL-terminated; the access type wants no proxy
    // names; no flags: every call below returns when it is finished.
    let session = api.owned(unsafe {
        (api.open)(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            core::ptr::null(),
            core::ptr::null(),
            0,
        )
    })?;
    // SAFETY: the session handle is live. Name, connection, sending and
    // receiving each get a limit, in milliseconds.
    if unsafe { (api.set_timeouts)(session.handle, 15_000, 15_000, 30_000, 30_000) } == 0 {
        return Err(last_error());
    }
    // Windows 10 allows older protocols by default and does not know the
    // newest one everywhere.
    let modern = SECURE_PROTOCOL_TLS1_2 | SECURE_PROTOCOL_TLS1_3;
    if api
        .set_number(&session, WINHTTP_OPTION_SECURE_PROTOCOLS, modern)
        .is_err()
    {
        api.set_number(
            &session,
            WINHTTP_OPTION_SECURE_PROTOCOLS,
            SECURE_PROTOCOL_TLS1_2,
        )?;
    }
    api.set_number(
        &session,
        WINHTTP_OPTION_REDIRECT_POLICY,
        REDIRECT_DISALLOW_HTTPS_TO_HTTP,
    )?;
    // SAFETY: the session handle is live and `host` is NUL-terminated.
    let connection =
        api.owned(unsafe { (api.connect)(session.handle, host.as_ptr(), target.port, 0) })?;
    // SAFETY: the connection handle is live; `verb` and `path` are
    // NUL-terminated; NULL stands for the default version, no referrer and
    // no list of types (the Accept header is given below).
    let request = api.owned(unsafe {
        (api.open_request)(
            connection.handle,
            verb.as_ptr(),
            path.as_ptr(),
            core::ptr::null(),
            core::ptr::null(),
            core::ptr::null(),
            if target.secure {
                WINHTTP_FLAG_SECURE
            } else {
                0
            },
        )
    })?;
    api.set_number(
        &request,
        WINHTTP_OPTION_DISABLE_FEATURE,
        WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION,
    )?;
    // SAFETY: the request handle is live; `headers` holds `headers_length`
    // characters; the request has no body and no context value.
    let sent = unsafe {
        (api.send_request)(
            request.handle,
            headers.as_ptr(),
            headers_length,
            core::ptr::null(),
            0,
            0,
            0,
        )
    };
    if sent == 0 {
        return Err(last_error());
    }
    // SAFETY: the request was sent; the second parameter is reserved.
    if unsafe { (api.receive_response)(request.handle, core::ptr::null_mut()) } == 0 {
        return Err(last_error());
    }
    let mut status = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: the response has arrived; the buffer is a DWORD of the size
    // passed, as WINHTTP_QUERY_FLAG_NUMBER asks for.
    let known = unsafe {
        (api.query_headers)(
            request.handle,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            core::ptr::null(),
            (&raw mut status).cast(),
            &raw mut size,
            core::ptr::null_mut(),
        )
    };
    if known == 0 {
        return Err(last_error());
    }
    if status != 200 {
        return Err(HttpError::Status(status));
    }
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let mut read = 0u32;
        // SAFETY: the buffer is writable for the number of bytes passed;
        // `read` is a valid out pointer.
        let ok = unsafe {
            (api.read_data)(
                request.handle,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
                &raw mut read,
            )
        };
        if ok == 0 {
            return Err(last_error());
        }
        let piece = buffer.get(..read as usize).unwrap_or_default();
        if piece.is_empty() {
            return Ok(());
        }
        if !receive(piece) {
            return Err(HttpError::Stopped);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// Answers one request on this PC and returns what it was asked.
    fn serve(answer: Vec<u8>) -> (u16, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("address").port();
        let thread = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut request = Vec::new();
            let mut byte = [0u8; 1];
            while !request.ends_with(b"\r\n\r\n") {
                if stream.read(&mut byte).expect("read") == 0 {
                    break;
                }
                request.push(byte[0]);
            }
            let _ = stream.write_all(&answer);
            String::from_utf8_lossy(&request).into_owned()
        });
        (port, thread)
    }

    fn target(port: u16) -> Target<'static> {
        Target {
            host: "127.0.0.1",
            port,
            secure: false,
            path: "/a/file?x=1",
        }
    }

    #[test]
    fn the_content_arrives_whole_and_little_is_told() {
        let content: Vec<u8> = (0..300_000u32).map(|n| (n % 251) as u8).collect();
        let mut answer = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nSet-Cookie: a=b\r\n\r\n",
            content.len()
        )
        .into_bytes();
        answer.extend_from_slice(&content);
        let (port, server) = serve(answer);
        let mut got = Vec::new();
        let result = get("CleanCraft", target(port), "text/plain", &mut |piece| {
            got.extend_from_slice(piece);
            true
        });
        assert_eq!(result, Ok(()));
        assert_eq!(got, content);
        let request = server.join().expect("server");
        assert!(
            request.starts_with("GET /a/file?x=1 HTTP/1.1\r\n"),
            "{request}"
        );
        let mut names: Vec<String> = request
            .lines()
            .skip(1)
            .filter_map(|line| line.split_once(':'))
            .map(|(name, _)| name.to_ascii_lowercase())
            .collect();
        names.sort();
        assert_eq!(names, ["accept", "connection", "host", "user-agent"]);
        assert!(request.contains("User-Agent: CleanCraft\r\n"));
    }

    #[test]
    fn an_error_status_a_stop_and_a_missing_certificate_are_errors() {
        let (port, _server) =
            serve(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_vec());
        let mut ignore = |_: &[u8]| true;
        assert_eq!(
            get("CleanCraft", target(port), "text/plain", &mut ignore),
            Err(HttpError::Status(404))
        );
        let (port, _server) = serve(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nabc".to_vec());
        // The caller has to notice that seven bytes are missing.
        assert_eq!(
            get("CleanCraft", target(port), "text/plain", &mut ignore),
            Ok(())
        );
        let (port, _server) = serve(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc".to_vec());
        assert_eq!(
            get("CleanCraft", target(port), "text/plain", &mut |_| false),
            Err(HttpError::Stopped)
        );
        // A plain server where an encrypted one is expected.
        let (port, _server) = serve(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".to_vec());
        let secure = Target {
            secure: true,
            ..target(port)
        };
        drop(std::net::TcpStream::connect(("127.0.0.1", port)));
        assert!(matches!(
            get("CleanCraft", secure, "text/plain", &mut ignore),
            Err(HttpError::Windows(_))
        ));
    }
}
