use std::cell::UnsafeCell;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::win32::{FileTime, Handle, SystemTimeToFileTime, WindowsSystemTime, wide};

const WINHTTP_ACCESS_TYPE_NO_PROXY: u32 = 1;
const WINHTTP_FLAG_ASYNC: u32 = 0x1000_0000;
const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
const WINHTTP_OPTION_CONNECT_RETRIES: u32 = 4;
const WINHTTP_OPTION_CONTEXT_VALUE: u32 = 45;
const WINHTTP_OPTION_DISABLE_FEATURE: u32 = 63;
const WINHTTP_OPTION_SECURE_PROTOCOLS: u32 = 84;
const WINHTTP_OPTION_REJECT_USERPWD_IN_URL: u32 = 100;
const WINHTTP_DISABLE_COOKIES: u32 = 1;
const WINHTTP_DISABLE_REDIRECTS: u32 = 2;
const WINHTTP_DISABLE_AUTHENTICATION: u32 = 4;
const WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2: u32 = 0x800;
const WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3: u32 = 0x2000;
const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
const WINHTTP_QUERY_LOCATION: u32 = 33;
const WINHTTP_QUERY_RETRY_AFTER: u32 = 36;
const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;
const ICU_REJECT_USERPWD: u32 = 0x4000;
const ERROR_INSUFFICIENT_BUFFER: i32 = 122;
const ERROR_WINHTTP_TIMEOUT: i32 = 12002;
const ERROR_WINHTTP_NAME_NOT_RESOLVED: i32 = 12007;
const ERROR_WINHTTP_CANNOT_CONNECT: i32 = 12029;
const ERROR_WINHTTP_CONNECTION_ERROR: i32 = 12030;
const ERROR_WINHTTP_RESEND_REQUEST: i32 = 12032;
const ERROR_WINHTTP_SECURE_FAILURE: i32 = 12175;
const MAX_RESPONSE: usize = 16 * 1024 * 1024;
const MAX_HEADER: u32 = 16 * 1024;
const MAX_REDIRECTS: u32 = 3;
const MAX_RETRIES: u32 = 2;
const FILE_TIME_UNIX_EPOCH: u64 = 116_444_736_000_000_000;
const CALLBACK_HANDLE_CLOSING: u32 = 0x0000_0800;
const CALLBACK_HEADERS_AVAILABLE: u32 = 0x0002_0000;
const CALLBACK_READ_COMPLETE: u32 = 0x0008_0000;
const CALLBACK_REQUEST_ERROR: u32 = 0x0020_0000;
const CALLBACK_SENDREQUEST_COMPLETE: u32 = 0x0040_0000;
const CALLBACK_MASK: u32 = CALLBACK_HANDLE_CLOSING
    | CALLBACK_HEADERS_AVAILABLE
    | CALLBACK_READ_COMPLETE
    | CALLBACK_REQUEST_ERROR
    | CALLBACK_SENDREQUEST_COMPLETE;
const WAIT_TIMEOUT: u32 = 0x0000_0102;
const WAIT_FAILED: u32 = 0xffff_ffff;
const READ_BUFFER_SIZE: usize = 64 * 1024;

#[link(name = "winhttp")]
unsafe extern "system" {
    fn WinHttpOpen(
        agent: *const u16,
        access_type: u32,
        proxy: *const u16,
        bypass: *const u16,
        flags: u32,
    ) -> Handle;
    fn WinHttpCloseHandle(handle: Handle) -> i32;
    fn WinHttpSetStatusCallback(
        handle: Handle,
        callback: Option<StatusCallback>,
        flags: u32,
        reserved: usize,
    ) -> isize;
    fn WinHttpSetOption(handle: Handle, option: u32, buffer: *const c_void, length: u32) -> i32;
    fn WinHttpSetTimeouts(
        handle: Handle,
        resolve: i32,
        connect: i32,
        send: i32,
        receive: i32,
    ) -> i32;
    fn WinHttpConnect(session: Handle, host: *const u16, port: u16, reserved: u32) -> Handle;
    fn WinHttpOpenRequest(
        connection: Handle,
        verb: *const u16,
        path: *const u16,
        version: *const u16,
        referer: *const u16,
        accept: *const *const u16,
        flags: u32,
    ) -> Handle;
    fn WinHttpSendRequest(
        request: Handle,
        headers: *const u16,
        headers_length: u32,
        optional: *mut c_void,
        optional_length: u32,
        total_length: u32,
        context: usize,
    ) -> i32;
    fn WinHttpReceiveResponse(request: Handle, reserved: *mut c_void) -> i32;
    fn WinHttpQueryHeaders(
        request: Handle,
        level: u32,
        name: *const u16,
        buffer: *mut c_void,
        length: *mut u32,
        index: *mut u32,
    ) -> i32;
    fn WinHttpReadData(request: Handle, buffer: *mut c_void, length: u32, read: *mut u32) -> i32;
    fn WinHttpCrackUrl(
        url: *const u16,
        url_length: u32,
        flags: u32,
        components: *mut UrlComponents,
    ) -> i32;
    fn WinHttpTimeToSystemTime(time: *const u16, system_time: *mut WindowsSystemTime) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {

    fn CreateEventW(
        attributes: *mut c_void,
        manual_reset: i32,
        initial_state: i32,
        name: *const u16,
    ) -> Handle;
    fn SetEvent(event: Handle) -> i32;
    fn ResetEvent(event: Handle) -> i32;
    fn WaitForMultipleObjects(
        count: u32,
        handles: *const Handle,
        wait_all: i32,
        milliseconds: u32,
    ) -> u32;
    fn CloseHandle(handle: Handle) -> i32;
}

#[repr(C)]
struct UrlComponents {
    size: u32,
    scheme: *mut u16,
    scheme_length: u32,
    scheme_id: i32,
    host: *mut u16,
    host_length: u32,
    port: u16,
    user: *mut u16,
    user_length: u32,
    password: *mut u16,
    password_length: u32,
    path: *mut u16,
    path_length: u32,
    extra: *mut u16,
    extra_length: u32,
}

type StatusCallback = unsafe extern "system" fn(Handle, usize, u32, *mut c_void, u32);

#[repr(C)]
#[derive(Clone, Copy)]
struct AsyncResult {
    operation: usize,
    error: u32,
}

struct Event(Handle);

impl Event {
    fn new() -> Result<Self, TransportError> {
        let event = unsafe { CreateEventW(null_mut(), 1, 0, null()) };
        if event.is_null() {
            Err(TransportError::from_os("EVENT_CREATE"))
        } else {
            Ok(Self(event))
        }
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

struct AsyncState {
    sent: Event,
    headers: Event,
    read: Event,
    error: Event,
    failure: Mutex<Option<AsyncResult>>,
    read_bytes: AtomicUsize,
    read_buffer: UnsafeCell<Box<[u8]>>,
}

unsafe impl Send for AsyncState {}
unsafe impl Sync for AsyncState {}

impl AsyncState {
    fn new() -> Result<Self, TransportError> {
        Ok(Self {
            sent: Event::new()?,
            headers: Event::new()?,
            read: Event::new()?,
            error: Event::new()?,
            failure: Mutex::new(None),
            read_bytes: AtomicUsize::new(0),
            read_buffer: UnsafeCell::new(vec![0u8; READ_BUFFER_SIZE].into_boxed_slice()),
        })
    }

    fn wait(&self, event: Handle, deadline: Instant) -> Result<(), TransportError> {
        let left = remaining(deadline)?;
        let milliseconds = left
            .as_millis()
            .saturating_add(1)
            .min((u32::MAX - 1) as u128) as u32;
        let handles = [event, self.error.0];
        let result = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, milliseconds) };
        match result {
            0 => remaining(deadline).map(|_| ()),
            1 => {
                let failure =
                    self.failure
                        .lock()
                        .ok()
                        .and_then(|value| *value)
                        .unwrap_or(AsyncResult {
                            operation: 0,
                            error: 0,
                        });
                let operation = match failure.operation {
                    1 => "HTTP_RECEIVE",
                    3 => "HTTP_READ",
                    5 => "HTTP_SEND",
                    _ => "ASYNC_REQUEST",
                };
                Err(TransportError::from_code(operation, failure.error as i32))
            }
            WAIT_TIMEOUT => Err(TransportError::new(
                "DEADLINE_EXCEEDED",
                "The monotonic deadline expired",
            )),
            WAIT_FAILED => Err(TransportError::from_os("ASYNC_WAIT")),
            _ => Err(TransportError::new("ASYNC_WAIT", "Unexpected wait result")),
        }
    }
}

unsafe extern "system" fn status_callback(
    _handle: Handle,
    context: usize,
    status: u32,
    information: *mut c_void,
    length: u32,
) {
    if context == 0 {
        return;
    }
    if status == CALLBACK_HANDLE_CLOSING {
        unsafe {
            drop(Arc::from_raw(context as *const AsyncState));
        }
        return;
    }
    let state = unsafe { &*(context as *const AsyncState) };
    let event = match status {
        CALLBACK_SENDREQUEST_COMPLETE => Some(&state.sent),
        CALLBACK_HEADERS_AVAILABLE => Some(&state.headers),
        CALLBACK_READ_COMPLETE => {
            state.read_bytes.store(length as usize, Ordering::Release);
            Some(&state.read)
        }
        CALLBACK_REQUEST_ERROR => {
            let result = if information.is_null() || (length as usize) < size_of::<AsyncResult>() {
                AsyncResult {
                    operation: 0,
                    error: 0,
                }
            } else {
                unsafe { *(information as *const AsyncResult) }
            };
            if let Ok(mut failure) = state.failure.lock() {
                *failure = Some(result);
            }
            Some(&state.error)
        }
        _ => None,
    };
    if let Some(event) = event {
        unsafe {
            SetEvent(event.0);
        }
    }
}

struct AsyncRequest {
    handle: Handle,
    state: Arc<AsyncState>,
    context: usize,
}

impl AsyncRequest {
    fn new(handle: Handle) -> Result<Self, TransportError> {
        if handle.is_null() {
            return Err(TransportError::from_os("HTTP_OPEN_REQUEST"));
        }
        let state = Arc::new(AsyncState::new()?);
        let context = Arc::into_raw(Arc::clone(&state)) as usize;
        if unsafe {
            WinHttpSetOption(
                handle,
                WINHTTP_OPTION_CONTEXT_VALUE,
                &context as *const usize as *const c_void,
                size_of::<usize>() as u32,
            )
        } == 0
        {
            let error = TransportError::from_os("TRANSPORT_CONTEXT");
            unsafe {
                WinHttpCloseHandle(handle);
                drop(Arc::from_raw(context as *const AsyncState));
            }
            return Err(error);
        }
        if unsafe { WinHttpSetStatusCallback(handle, Some(status_callback), CALLBACK_MASK, 0) }
            == -1
        {
            let error = TransportError::from_os("TRANSPORT_CALLBACK");
            unsafe {
                WinHttpCloseHandle(handle);
                drop(Arc::from_raw(context as *const AsyncState));
            }
            return Err(error);
        }
        Ok(Self {
            handle,
            state,
            context,
        })
    }
}

impl Drop for AsyncRequest {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.handle);
        }
    }
}

struct InternetHandle(Handle);

impl InternetHandle {
    fn new(handle: Handle, operation: &'static str) -> Result<Self, TransportError> {
        if handle.is_null() {
            Err(TransportError::from_os(operation))
        } else {
            Ok(Self(handle))
        }
    }
}

impl Drop for InternetHandle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}

#[derive(Debug, Clone)]
pub struct TransportError {
    pub code: &'static str,
    pub message: String,
}

impl TransportError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    fn from_os(operation: &'static str) -> Self {
        let number = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
        Self::from_code(operation, number)
    }

    fn from_code(operation: &'static str, number: i32) -> Self {
        let code = match number {
            ERROR_WINHTTP_SECURE_FAILURE => "CERTIFICATE_VALIDATION",
            ERROR_WINHTTP_TIMEOUT => "DEADLINE_EXCEEDED",
            ERROR_WINHTTP_NAME_NOT_RESOLVED
            | ERROR_WINHTTP_CANNOT_CONNECT
            | ERROR_WINHTTP_CONNECTION_ERROR
            | ERROR_WINHTTP_RESEND_REQUEST => "TEMPORARY_NETWORK",
            _ => operation,
        };
        Self::new(code, format!("{code}: Windows error {number}"))
    }

    fn temporary(&self) -> bool {
        self.code == "TEMPORARY_NETWORK" || self.code == "DEADLINE_EXCEEDED"
    }
}

#[derive(Clone, Debug)]
struct ParsedUrl {
    host: String,
    port: u16,
    target: String,
}

impl ParsedUrl {
    fn parse(value: &str) -> Result<Self, TransportError> {
        if value.len() > 32768 || value.chars().any(|character| character.is_control()) {
            return Err(TransportError::new(
                "URL_REJECTED",
                "The URL length or characters are invalid",
            ));
        }
        let url = wide(value);
        let mut components: UrlComponents = unsafe { zeroed() };
        components.size = size_of::<UrlComponents>() as u32;
        components.scheme_length = u32::MAX;
        components.host_length = u32::MAX;
        components.user_length = u32::MAX;
        components.password_length = u32::MAX;
        components.path_length = u32::MAX;
        components.extra_length = u32::MAX;
        if unsafe {
            WinHttpCrackUrl(
                url.as_ptr(),
                (url.len() - 1) as u32,
                ICU_REJECT_USERPWD,
                &mut components,
            )
        } == 0
        {
            return Err(TransportError::new(
                "URL_REJECTED",
                "WinHTTP rejected the URL or its user-info",
            ));
        }
        let scheme = component(components.scheme, components.scheme_length)?;
        if !scheme.eq_ignore_ascii_case("https") {
            return Err(TransportError::new(
                "HTTPS_REQUIRED",
                "Only HTTPS URLs are accepted",
            ));
        }
        if components.user_length != 0 || components.password_length != 0 {
            return Err(TransportError::new(
                "URL_SECRET_REJECTED",
                "Credentials in URLs are forbidden",
            ));
        }
        let host = component(components.host, components.host_length)?.to_lowercase();
        if host.is_empty()
            || host.len() > 253
            || host.chars().any(|character| character.is_whitespace())
        {
            return Err(TransportError::new(
                "URL_REJECTED",
                "The URL host is invalid",
            ));
        }
        let path = component(components.path, components.path_length)?;
        let extra = component(components.extra, components.extra_length)?;
        let extra = extra.split('#').next().unwrap_or_default();
        let target = format!("{}{extra}", if path.is_empty() { "/" } else { &path });
        if target.encode_utf16().count() > 16384 {
            return Err(TransportError::new(
                "URL_REJECTED",
                "The URL path is too long",
            ));
        }
        Ok(Self {
            host,
            port: if components.port == 0 {
                443
            } else {
                components.port
            },
            target,
        })
    }

    fn redirect(&self, location: &str) -> Result<Self, TransportError> {
        if location.is_empty()
            || location.len() > 32768
            || location.chars().any(|character| character.is_control())
        {
            return Err(TransportError::new(
                "REDIRECT_REJECTED",
                "The redirect location is invalid",
            ));
        }
        if location.starts_with('/') && !location.starts_with("//") {
            let mut result = self.clone();
            result.target = location.split('#').next().unwrap_or_default().to_string();
            return Ok(result);
        }
        let absolute = if location.starts_with("//") {
            format!("https:{location}")
        } else if location.contains("://") {
            location.to_string()
        } else {
            let path = self.target.split('?').next().unwrap_or("/");
            let directory = path.rsplit_once('/').map_or("/", |(prefix, _)| prefix);
            format!("https://{}:{}{directory}/{location}", self.host, self.port)
        };
        Self::parse(&absolute)
            .map_err(|error| TransportError::new("REDIRECT_REJECTED", error.message))
    }
}

fn component(pointer: *const u16, length: u32) -> Result<String, TransportError> {
    if length == 0 {
        return Ok(String::new());
    }
    if pointer.is_null() || length > 32768 {
        return Err(TransportError::new(
            "URL_REJECTED",
            "WinHTTP returned an invalid URL component",
        ));
    }
    let data = unsafe { std::slice::from_raw_parts(pointer, length as usize) };
    String::from_utf16(data)
        .map_err(|_| TransportError::new("URL_REJECTED", "The URL is not valid UTF-16"))
}

fn set_option(handle: Handle, option: u32, value: u32) -> Result<(), TransportError> {
    if unsafe {
        WinHttpSetOption(
            handle,
            option,
            &value as *const u32 as *const c_void,
            size_of::<u32>() as u32,
        )
    } == 0
    {
        Err(TransportError::from_os("TRANSPORT_OPTIONS"))
    } else {
        Ok(())
    }
}

fn remaining(deadline: Instant) -> Result<Duration, TransportError> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|duration| !duration.is_zero())
        .ok_or_else(|| TransportError::new("DEADLINE_EXCEEDED", "The monotonic deadline expired"))
}

fn set_timeouts(handle: Handle, deadline: Instant) -> Result<(), TransportError> {
    let remaining = remaining(deadline)?;
    let milliseconds = remaining
        .as_millis()
        .saturating_add(1)
        .min(i32::MAX as u128) as i32;
    if unsafe {
        WinHttpSetTimeouts(
            handle,
            milliseconds,
            milliseconds,
            milliseconds,
            milliseconds,
        )
    } == 0
    {
        Err(TransportError::from_os("TRANSPORT_TIMEOUTS"))
    } else {
        Ok(())
    }
}

fn status(request: Handle) -> Result<u32, TransportError> {
    let mut status = 0u32;
    let mut length = size_of::<u32>() as u32;
    if unsafe {
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            &mut status as *mut u32 as *mut c_void,
            &mut length,
            null_mut(),
        )
    } == 0
    {
        Err(TransportError::from_os("HTTP_HEADERS"))
    } else {
        Ok(status)
    }
}

fn header(request: Handle, which: u32) -> Result<Option<String>, TransportError> {
    let mut buffer = vec![0u16; 256];
    loop {
        let mut length = (buffer.len() * 2) as u32;
        if unsafe {
            WinHttpQueryHeaders(
                request,
                which,
                null(),
                buffer.as_mut_ptr().cast(),
                &mut length,
                null_mut(),
            )
        } != 0
        {
            let used = (length as usize / 2).min(buffer.len());
            let used = buffer[..used]
                .iter()
                .position(|value| *value == 0)
                .unwrap_or(used);
            return String::from_utf16(&buffer[..used]).map(Some).map_err(|_| {
                TransportError::new("HTTP_HEADERS", "A response header is not UTF-16")
            });
        }
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() == Some(ERROR_INSUFFICIENT_BUFFER) {
            if length > MAX_HEADER {
                return Err(TransportError::new(
                    "HEADERS_LIMIT",
                    "The response header exceeds the prototype limit",
                ));
            }
            buffer.resize((length as usize / 2).saturating_add(1), 0);
            continue;
        }
        if error.raw_os_error() == Some(12150) {
            return Ok(None);
        }
        return Err(TransportError::from_os("HTTP_HEADERS"));
    }
}

fn retry_delay(value: &str) -> Result<Duration, TransportError> {
    let value = value.trim();
    if let Ok(seconds) = value.parse::<u64>() {
        return Ok(Duration::from_secs(seconds));
    }
    let value = wide(value);
    let mut system_time: WindowsSystemTime = unsafe { zeroed() };
    if unsafe { WinHttpTimeToSystemTime(value.as_ptr(), &mut system_time) } == 0 {
        return Err(TransportError::new(
            "RETRY_AFTER_INVALID",
            "Retry-After is neither seconds nor an HTTP-date",
        ));
    }
    let mut file_time: FileTime = unsafe { zeroed() };
    if unsafe { SystemTimeToFileTime(&system_time, &mut file_time) } == 0 {
        return Err(TransportError::new(
            "RETRY_AFTER_INVALID",
            "The HTTP-date cannot be converted",
        ));
    }
    let ticks = ((file_time.high as u64) << 32) | file_time.low as u64;
    let seconds = ticks.saturating_sub(FILE_TIME_UNIX_EPOCH) / 10_000_000;
    let target = UNIX_EPOCH + Duration::from_secs(seconds);
    Ok(target
        .duration_since(SystemTime::now())
        .unwrap_or(Duration::ZERO))
}

fn retryable_status(status: u32) -> bool {
    matches!(status, 429 | 502 | 503 | 504)
}

fn read_body(request: &AsyncRequest, deadline: Instant) -> Result<Vec<u8>, TransportError> {
    let mut result = Vec::new();
    let buffer = unsafe { &mut *request.state.read_buffer.get() };
    loop {
        let wanted =
            READ_BUFFER_SIZE.min(MAX_RESPONSE.saturating_add(1).saturating_sub(result.len()));
        if wanted == 0 {
            return Err(TransportError::new(
                "RESPONSE_LIMIT",
                "The response exceeds 16 MiB",
            ));
        }
        if unsafe { ResetEvent(request.state.read.0) } == 0 {
            return Err(TransportError::from_os("EVENT_RESET"));
        }
        set_timeouts(request.handle, deadline)?;
        if unsafe {
            WinHttpReadData(
                request.handle,
                buffer.as_mut_ptr().cast(),
                wanted as u32,
                null_mut(),
            )
        } == 0
        {
            return Err(TransportError::from_os("HTTP_READ"));
        }
        request.state.wait(request.state.read.0, deadline)?;
        let read = request.state.read_bytes.load(Ordering::Acquire);
        if read > wanted {
            return Err(TransportError::new(
                "HTTP_READ",
                "WinHTTP returned an invalid read length",
            ));
        }
        if read == 0 {
            break;
        }
        result.extend_from_slice(&buffer[..read]);
        if result.len() > MAX_RESPONSE {
            return Err(TransportError::new(
                "RESPONSE_LIMIT",
                "The response exceeds 16 MiB",
            ));
        }
        remaining(deadline)?;
    }
    Ok(result)
}

pub struct TransportReport {
    pub status: Option<u32>,
    pub body_length: usize,
    pub prototype_body_match: bool,
    pub requests: u32,
    pub retries: u32,
    pub redirects: u32,
    pub elapsed_ms: u128,
}

impl TransportReport {
    fn to_json(&self, error: Option<&TransportError>) -> String {
        let error_json = match error {
            Some(error) => format!("\"{}\"", error.code),
            None => "null".to_string(),
        };
        format!(
            "{{\"status\":{},\"error_code\":{},\"http_status\":{},\"body_length\":{},\"prototype_body_match\":{},\"requests\":{},\"retries\":{},\"redirects\":{},\"elapsed_ms\":{},\"max_response_bytes\":{},\"max_redirects\":3,\"max_attempts_for_retry\":3,\"connect_retries\":1,\"automatic_redirects\":false,\"asynchronous_winhttp\":true,\"automatic_authentication\":false,\"cookies\":false,\"tls12_or_newer\":true,\"certificate_ignore_flags\":false}}",
            if error.is_some() {
                "\"REJECTED\""
            } else {
                "\"PASS\""
            },
            error_json,
            self.status
                .map_or_else(|| "null".to_string(), |status| status.to_string()),
            self.body_length,
            self.prototype_body_match,
            self.requests,
            self.retries,
            self.redirects,
            self.elapsed_ms,
            MAX_RESPONSE
        )
    }
}

struct Exchange {
    status: u32,
    location: Option<String>,
    retry_after: Option<String>,
    body: Vec<u8>,
}

fn exchange(
    session: Handle,
    url: &ParsedUrl,
    deadline: Instant,
    test_headers: bool,
) -> Result<Exchange, TransportError> {
    let host = wide(&url.host);
    let connection = InternetHandle::new(
        unsafe { WinHttpConnect(session, host.as_ptr(), url.port, 0) },
        "HTTP_CONNECT",
    )?;
    let verb = wide("GET");
    let target = wide(&url.target);
    let raw_request = unsafe {
        WinHttpOpenRequest(
            connection.0,
            verb.as_ptr(),
            target.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        )
    };
    let request = AsyncRequest::new(raw_request)?;
    set_option(request.handle, WINHTTP_OPTION_CONNECT_RETRIES, 1)?;
    set_option(
        request.handle,
        WINHTTP_OPTION_DISABLE_FEATURE,
        WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_AUTHENTICATION,
    )?;
    set_timeouts(request.handle, deadline)?;
    let headers = if test_headers {
        wide(
            "Authorization: Bearer R0T04-NOT-A-SECRET\r\nCookie: prototype=not-a-secret\r\nX-Api-Key: R0T04-NOT-A-SECRET\r\n",
        )
    } else {
        Vec::new()
    };
    let (header_pointer, header_length) = if test_headers {
        (headers.as_ptr(), (headers.len() - 1) as u32)
    } else {
        (null(), 0)
    };
    if unsafe {
        WinHttpSendRequest(
            request.handle,
            header_pointer,
            header_length,
            null_mut(),
            0,
            0,
            request.context,
        )
    } == 0
    {
        return Err(TransportError::from_os("HTTP_SEND"));
    }
    request.state.wait(request.state.sent.0, deadline)?;
    set_timeouts(request.handle, deadline)?;
    if unsafe { WinHttpReceiveResponse(request.handle, null_mut()) } == 0 {
        return Err(TransportError::from_os("HTTP_RECEIVE"));
    }
    request.state.wait(request.state.headers.0, deadline)?;
    let status = status(request.handle)?;
    let location = header(request.handle, WINHTTP_QUERY_LOCATION)?;
    let retry_after = header(request.handle, WINHTTP_QUERY_RETRY_AFTER)?;
    let body = if matches!(status, 301 | 302 | 303 | 307 | 308 | 429 | 502 | 503 | 504) {
        Vec::new()
    } else {
        read_body(&request, deadline)?
    };
    Ok(Exchange {
        status,
        location,
        retry_after,
        body,
    })
}

pub fn get_read_only(
    url: &str,
    deadline_ms: u64,
    test_headers: bool,
) -> (TransportReport, Option<TransportError>) {
    let started = Instant::now();
    let deadline = started
        .checked_add(Duration::from_millis(deadline_ms))
        .unwrap_or_else(|| started + Duration::from_secs(60));
    let mut requests: u32 = 0;
    let mut retries = 0;
    let mut redirects = 0;
    let mut status_code = None;
    let result = (|| {
        let mut url = ParsedUrl::parse(url)?;
        let allowed_host = url.host.trim_end_matches('.').to_string();
        let agent = wide("PartsPrice-R0T04/0.0");
        let session = InternetHandle::new(
            unsafe {
                WinHttpOpen(
                    agent.as_ptr(),
                    WINHTTP_ACCESS_TYPE_NO_PROXY,
                    null(),
                    null(),
                    WINHTTP_FLAG_ASYNC,
                )
            },
            "HTTP_SESSION",
        )?;
        set_timeouts(session.0, deadline)?;
        set_option(session.0, WINHTTP_OPTION_REJECT_USERPWD_IN_URL, 1)?;
        if set_option(
            session.0,
            WINHTTP_OPTION_SECURE_PROTOCOLS,
            WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3,
        )
        .is_err()
        {
            set_option(
                session.0,
                WINHTTP_OPTION_SECURE_PROTOCOLS,
                WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2,
            )?;
        }
        loop {
            remaining(deadline)?;
            requests = requests.saturating_add(1);
            match exchange(session.0, &url, deadline, test_headers) {
                Ok(exchange) => {
                    status_code = Some(exchange.status);
                    if matches!(exchange.status, 301 | 302 | 303 | 307 | 308) {
                        if redirects >= MAX_REDIRECTS {
                            return Err(TransportError::new(
                                "REDIRECT_LIMIT",
                                "More than three redirects were requested",
                            ));
                        }
                        let location = exchange.location.ok_or_else(|| {
                            TransportError::new("REDIRECT_REJECTED", "A redirect lacks Location")
                        })?;
                        let next = url.redirect(&location)?;
                        if next.host.trim_end_matches('.') != allowed_host {
                            return Err(TransportError::new(
                                "REDIRECT_CROSS_HOST",
                                "Cross-host redirect is disabled by default; headers were not forwarded",
                            ));
                        }
                        redirects += 1;
                        url = next;
                        continue;
                    }
                    if retryable_status(exchange.status) {
                        if retries >= MAX_RETRIES {
                            return Err(TransportError::new(
                                "RETRY_EXHAUSTED",
                                "Two read-only retries were exhausted",
                            ));
                        }
                        let delay = match exchange.retry_after.as_deref() {
                            Some(value) => retry_delay(value)?,
                            None => Duration::ZERO,
                        };
                        let left = remaining(deadline)?;
                        if delay >= left {
                            return Err(TransportError::new(
                                "DEADLINE_EXCEEDED",
                                "Retry-After does not fit the remaining deadline",
                            ));
                        }
                        retries += 1;
                        if !delay.is_zero() {
                            thread::sleep(delay);
                        }
                        continue;
                    }
                    if !(200..300).contains(&exchange.status) {
                        return Err(TransportError::new(
                            "HTTP_STATUS",
                            format!("HTTP status {} was rejected", exchange.status),
                        ));
                    }
                    return Ok((exchange.status, exchange.body));
                }
                Err(error)
                    if error.temporary()
                        && retries < MAX_RETRIES
                        && remaining(deadline).is_ok() =>
                {
                    retries += 1;
                }
                Err(error) => return Err(error),
            }
        }
    })();
    let elapsed_ms = started.elapsed().as_millis();
    match result {
        Ok((status, body)) => (
            TransportReport {
                status: Some(status),
                body_length: body.len(),
                prototype_body_match: body == b"{\"status\":\"ok\"}\n",
                requests,
                retries,
                redirects,
                elapsed_ms,
            },
            None,
        ),
        Err(error) => (
            TransportReport {
                status: status_code,
                body_length: 0,
                prototype_body_match: false,
                requests,
                retries,
                redirects,
                elapsed_ms,
            },
            Some(error),
        ),
    }
}

pub fn diagnostic(url: &str, deadline_ms: u64, test_headers: bool) -> (String, bool) {
    let (report, error) = get_read_only(url, deadline_ms, test_headers);
    let success = error.is_none() && report.prototype_body_match;
    (report.to_json(error.as_ref()), success)
}
