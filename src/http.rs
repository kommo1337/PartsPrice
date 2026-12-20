use std::cell::UnsafeCell;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::coordinator::Cancellation;
use crate::win32::{FileTime, Handle, SystemTimeToFileTime, WindowsSystemTime, wide};

static NETWORK_OPERATIONS: AtomicUsize = AtomicUsize::new(0);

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

    fn wait(
        &self,
        event: Handle,
        deadline: Instant,
        cancel: &Cancellation,
    ) -> Result<(), TransportError> {
        loop {
            cancel.check().map_err(|_| {
                TransportError::new("SEARCH_CANCELLED", "The operation was cancelled")
            })?;
            let left = remaining(deadline)?;
            let milliseconds = left.as_millis().saturating_add(1).min(25) as u32;
            let handles = [event, self.error.0];
            let result = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, milliseconds) };
            match result {
                0 => return remaining(deadline).map(|_| ()),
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
                    return Err(TransportError::from_code(operation, failure.error as i32));
                }
                WAIT_TIMEOUT => {}
                WAIT_FAILED => return Err(TransportError::from_os("ASYNC_WAIT")),
                _ => return Err(TransportError::new("ASYNC_WAIT", "Unexpected wait result")),
            }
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
    pub(crate) fn new(code: &'static str, message: impl Into<String>) -> Self {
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

fn wipe_string(value: &mut str) {
    for byte in unsafe { value.as_bytes_mut() } {
        unsafe { std::ptr::write_volatile(byte, 0) };
    }
    std::sync::atomic::compiler_fence(Ordering::SeqCst);
}

#[derive(Clone, Debug)]
struct ParsedUrl {
    host: String,
    port: u16,
    target: String,
}

impl Drop for ParsedUrl {
    fn drop(&mut self) {
        wipe_string(&mut self.target);
    }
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
        let mut absolute = if location.starts_with("//") {
            format!("https:{location}")
        } else if location.contains("://") {
            location.to_string()
        } else {
            let path = self.target.split('?').next().unwrap_or("/");
            let directory = path.rsplit_once('/').map_or("/", |(prefix, _)| prefix);
            format!("https://{}:{}{directory}/{location}", self.host, self.port)
        };
        let result = Self::parse(&absolute)
            .map_err(|error| TransportError::new("REDIRECT_REJECTED", error.message));
        wipe_string(&mut absolute);
        result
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

fn retryable_status(status: u32, temporary_5xx: bool) -> bool {
    status == 429 || (temporary_5xx && matches!(status, 502..=504))
}

fn read_body(
    request: &AsyncRequest,
    deadline: Instant,
    cancel: &Cancellation,
) -> Result<Vec<u8>, TransportError> {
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
        request.state.wait(request.state.read.0, deadline, cancel)?;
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
    content_type: Option<String>,
    body: Vec<u8>,
}

pub struct HttpHeader {
    name: String,
    value: crate::security::SecretBuffer,
}

pub struct HttpRequest {
    method: String,
    url: String,
    headers: Vec<HttpHeader>,
    body: Option<crate::security::SecretBuffer>,
    deadline_ms: u64,
    test_headers: bool,
    expected_content_type: Option<String>,
    retry_temporary_5xx: bool,
    allow_not_found: bool,
}

impl HttpRequest {
    pub fn get(url: &str, deadline_ms: u64) -> Self {
        Self::read_only("GET", url, deadline_ms, None)
    }

    pub fn post_read_only(
        url: &str,
        deadline_ms: u64,
        body: Vec<u8>,
    ) -> Result<Self, TransportError> {
        let body = crate::security::SecretBuffer::new(body)
            .map_err(|error| TransportError::new("REQUEST_BODY_LIMIT", error.message))?;
        Ok(Self::read_only("POST", url, deadline_ms, Some(body)))
    }

    fn read_only(
        method: &str,
        url: &str,
        deadline_ms: u64,
        body: Option<crate::security::SecretBuffer>,
    ) -> Self {
        Self {
            method: method.to_string(),
            url: url.to_string(),
            headers: Vec::new(),
            body,
            deadline_ms,
            test_headers: false,
            expected_content_type: None,
            retry_temporary_5xx: true,
            allow_not_found: false,
        }
    }

    pub fn header(self, name: &str, value: Vec<u8>) -> Result<Self, TransportError> {
        let value = crate::security::SecretBuffer::new(value)
            .map_err(|error| TransportError::new("HEADER_REJECTED", error.message))?;
        self.secret_header(name, value)
    }

    pub fn secret_header(
        mut self,
        name: &str,
        value: crate::security::SecretBuffer,
    ) -> Result<Self, TransportError> {
        if name.is_empty()
            || name.len() > 128
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            || value.as_bytes().is_empty()
            || value.as_bytes().len() > MAX_HEADER as usize
            || value
                .as_bytes()
                .iter()
                .any(|byte| matches!(byte, b'\r' | b'\n' | 0))
        {
            return Err(TransportError::new(
                "HEADER_REJECTED",
                "A request header was rejected",
            ));
        }
        self.headers.push(HttpHeader {
            name: name.to_string(),
            value,
        });
        Ok(self)
    }

    pub fn expect_content_type(mut self, value: &str) -> Self {
        self.expected_content_type = Some(value.to_string());
        self
    }

    pub fn retry_temporary_5xx(mut self, enabled: bool) -> Self {
        self.retry_temporary_5xx = enabled;
        self
    }

    pub fn allow_not_found(mut self) -> Self {
        self.allow_not_found = true;
        self
    }
}

impl Drop for HttpRequest {
    fn drop(&mut self) {
        wipe_string(&mut self.url);
    }
}

struct EncodedHeaders(Vec<u16>);

impl Drop for EncodedHeaders {
    fn drop(&mut self) {
        for value in &mut self.0 {
            unsafe { std::ptr::write_volatile(value, 0) };
        }
        std::sync::atomic::compiler_fence(Ordering::SeqCst);
    }
}

fn encode_headers(request: &HttpRequest) -> Result<EncodedHeaders, TransportError> {
    let mut encoded = Vec::<u16>::new();
    let mut append = |value: &str, terminate: bool| {
        encoded.extend(value.encode_utf16());
        if terminate {
            encoded.extend([13, 10]);
        }
    };
    if request.test_headers {
        append(
            "Authorization: Bearer R0T04-NOT-A-SECRET\r\nCookie: prototype=not-a-secret\r\nX-Api-Key: R0T04-NOT-A-SECRET\r\n",
            false,
        );
    } else {
        for header in &request.headers {
            let value = std::str::from_utf8(header.value.as_bytes())
                .map_err(|_| TransportError::new("HEADER_REJECTED", "Header is not UTF-8"))?;
            append(&header.name, false);
            append(": ", false);
            append(value, true);
        }
        append("Accept-Encoding: identity\r\n", false);
    }
    if encoded.len().saturating_add(1) > MAX_HEADER as usize {
        return Err(TransportError::new(
            "HEADERS_LIMIT",
            "Request headers are too large",
        ));
    }
    encoded.push(0);
    Ok(EncodedHeaders(encoded))
}

fn exchange(
    session: Handle,
    url: &ParsedUrl,
    deadline: Instant,
    request: &HttpRequest,
    cancel: &Cancellation,
) -> Result<Exchange, TransportError> {
    let host = wide(&url.host);
    let connection = InternetHandle::new(
        unsafe { WinHttpConnect(session, host.as_ptr(), url.port, 0) },
        "HTTP_CONNECT",
    )?;
    let verb = wide(&request.method);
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
    let native = AsyncRequest::new(raw_request)?;
    set_option(native.handle, WINHTTP_OPTION_CONNECT_RETRIES, 1)?;
    set_option(
        native.handle,
        WINHTTP_OPTION_DISABLE_FEATURE,
        WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_AUTHENTICATION,
    )?;
    set_timeouts(native.handle, deadline)?;
    let headers = encode_headers(request)?;
    let (body_pointer, body_length) = request.body.as_ref().map_or((null_mut(), 0), |body| {
        (
            body.as_bytes().as_ptr().cast_mut().cast(),
            body.as_bytes().len() as u32,
        )
    });
    if unsafe {
        WinHttpSendRequest(
            native.handle,
            headers.0.as_ptr(),
            (headers.0.len() - 1) as u32,
            body_pointer,
            body_length,
            body_length,
            native.context,
        )
    } == 0
    {
        return Err(TransportError::from_os("HTTP_SEND"));
    }
    native.state.wait(native.state.sent.0, deadline, cancel)?;
    drop(headers);
    set_timeouts(native.handle, deadline)?;
    if unsafe { WinHttpReceiveResponse(native.handle, null_mut()) } == 0 {
        return Err(TransportError::from_os("HTTP_RECEIVE"));
    }
    native
        .state
        .wait(native.state.headers.0, deadline, cancel)?;
    let status = status(native.handle)?;
    let location = header(native.handle, WINHTTP_QUERY_LOCATION)?;
    let retry_after = header(native.handle, WINHTTP_QUERY_RETRY_AFTER)?;
    let content_type = header(native.handle, 1)?;
    let body = if matches!(status, 301 | 302 | 303 | 307 | 308 | 429 | 502 | 503 | 504) {
        Vec::new()
    } else {
        read_body(&native, deadline, cancel)?
    };
    Ok(Exchange {
        status,
        location,
        retry_after,
        content_type,
        body,
    })
}

pub struct HttpResponse {
    pub status: u32,
    pub content_type: Option<String>,
    pub body: Vec<u8>,
    pub report: TransportReport,
}

pub struct TransportFailure {
    pub report: TransportReport,
    pub error: TransportError,
}

pub fn validate_external_url(url: &str, allowed_hosts: &[&str]) -> Result<(), TransportError> {
    let parsed = ParsedUrl::parse(url)?;
    if allowed_hosts.is_empty() || !host_allowed(&parsed.host, allowed_hosts) {
        return Err(TransportError::new(
            "URL_HOST_REJECTED",
            "The URL host is not in the verified allowlist",
        ));
    }
    Ok(())
}

fn host_allowed(host: &str, allowed_hosts: &[&str]) -> bool {
    let host = host.trim_end_matches('.');
    allowed_hosts.iter().any(|allowed| {
        !allowed.is_empty()
            && host
                .eq_ignore_ascii_case(allowed.trim_end_matches('.').to_ascii_lowercase().as_str())
    })
}

pub fn execute(
    request: HttpRequest,
    allowed_hosts: &[&str],
    cancel: &Cancellation,
) -> Result<HttpResponse, TransportFailure> {
    let started = Instant::now();
    let mut requests = 0u32;
    let mut retries = 0u32;
    let mut redirects = 0u32;
    let mut status_code = None;
    let result = (|| {
        if !(50..=60_000).contains(&request.deadline_ms) {
            return Err(TransportError::new(
                "SOURCE_DEADLINE_RANGE",
                "Deadline must be between 50 and 60000 ms",
            ));
        }
        cancel
            .check()
            .map_err(|_| TransportError::new("SEARCH_CANCELLED", "The operation was cancelled"))?;
        let deadline = started
            .checked_add(Duration::from_millis(request.deadline_ms))
            .ok_or_else(|| TransportError::new("SOURCE_DEADLINE_RANGE", "Deadline overflow"))?;
        let mut url = ParsedUrl::parse(&request.url)?;
        if !allowed_hosts.is_empty() && !host_allowed(&url.host, allowed_hosts) {
            return Err(TransportError::new(
                "URL_HOST_REJECTED",
                "The URL host is not in the verified allowlist",
            ));
        }
        let allowed_host = url.host.trim_end_matches('.').to_string();
        NETWORK_OPERATIONS.fetch_add(1, Ordering::Relaxed);
        let agent = wide("PartsPrice-R2/0.0");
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
            cancel.check().map_err(|_| {
                TransportError::new("SEARCH_CANCELLED", "The operation was cancelled")
            })?;
            remaining(deadline)?;
            requests = requests.saturating_add(1);
            match exchange(session.0, &url, deadline, &request, cancel) {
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
                    if retryable_status(exchange.status, request.retry_temporary_5xx) {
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
                            cancel.wait(delay, deadline).map_err(|error| {
                                TransportError::new(
                                    if error.contains("DEADLINE_EXCEEDED") {
                                        "DEADLINE_EXCEEDED"
                                    } else {
                                        "SEARCH_CANCELLED"
                                    },
                                    "Retry wait was interrupted",
                                )
                            })?;
                        }
                        continue;
                    }
                    if matches!(exchange.status, 401 | 403) {
                        return Err(TransportError::new(
                            "ACCESS_DENIED",
                            "The source rejected access; this is not an empty result",
                        ));
                    }
                    if exchange.status == 404 && request.allow_not_found {
                        return Ok(exchange);
                    }
                    if !(200..300).contains(&exchange.status) {
                        return Err(TransportError::new(
                            "HTTP_STATUS",
                            format!("HTTP status {} was rejected", exchange.status),
                        ));
                    }
                    if let Some(expected) = &request.expected_content_type {
                        let matches = exchange.content_type.as_deref().is_some_and(|actual| {
                            actual
                                .split(';')
                                .next()
                                .is_some_and(|actual| actual.trim().eq_ignore_ascii_case(expected))
                        });
                        if !matches {
                            return Err(TransportError::new(
                                "RESPONSE_CONTENT_TYPE",
                                "The response Content-Type differs from the passport",
                            ));
                        }
                    }
                    return Ok(exchange);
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
        Ok(exchange) => {
            let body_length = exchange.body.len();
            let prototype_body_match = exchange.body == b"{\"status\":\"ok\"}\n";
            Ok(HttpResponse {
                status: exchange.status,
                content_type: exchange.content_type,
                body: exchange.body,
                report: TransportReport {
                    status: Some(exchange.status),
                    body_length,
                    prototype_body_match,
                    requests,
                    retries,
                    redirects,
                    elapsed_ms,
                },
            })
        }
        Err(error) => Err(TransportFailure {
            report: TransportReport {
                status: status_code,
                body_length: 0,
                prototype_body_match: false,
                requests,
                retries,
                redirects,
                elapsed_ms,
            },
            error,
        }),
    }
}

pub fn get_read_only(
    url: &str,
    deadline_ms: u64,
    test_headers: bool,
) -> (TransportReport, Option<TransportError>) {
    let mut request = HttpRequest::get(url, deadline_ms);
    request.test_headers = test_headers;
    match execute(request, &[], &Cancellation::new()) {
        Ok(response) => (response.report, None),
        Err(failure) => (failure.report, Some(failure.error)),
    }
}

pub fn network_operations() -> usize {
    NETWORK_OPERATIONS.load(Ordering::Relaxed)
}

pub fn diagnostic(url: &str, deadline_ms: u64, test_headers: bool) -> (String, bool) {
    let (report, error) = get_read_only(url, deadline_ms, test_headers);
    let success = error.is_none() && report.prototype_body_match;
    (report.to_json(error.as_ref()), success)
}

pub fn r2_diagnostic(url: &str, deadline_ms: u64, post: bool) -> (String, bool) {
    let request = if post {
        HttpRequest::post_read_only(
            url,
            deadline_ms,
            b"{\"operation\":\"read-only-contract\"}".to_vec(),
        )
    } else {
        Ok(HttpRequest::get(url, deadline_ms))
    };
    let request = request.and_then(|request| {
        request.header(
            "X-PartsPrice-Contract",
            b"R2-TEST-ONLY-NOT-A-SECRET".to_vec(),
        )
    });
    match request {
        Ok(request) => {
            let request = request.expect_content_type("application/json");
            match execute(request, &["localhost"], &Cancellation::new()) {
                Ok(response) => {
                    let valid = response.status == 200
                        && response.body == b"{\"status\":\"ok\"}\n"
                        && response.report.prototype_body_match
                        && response
                            .content_type
                            .as_deref()
                            .is_some_and(|value| value.starts_with("application/json"));
                    (response.report.to_json(None), valid)
                }
                Err(failure) => (failure.report.to_json(Some(&failure.error)), false),
            }
        }
        Err(error) => (
            TransportReport {
                status: None,
                body_length: 0,
                prototype_body_match: false,
                requests: 0,
                retries: 0,
                redirects: 0,
                elapsed_ms: 0,
            }
            .to_json(Some(&error)),
            false,
        ),
    }
}

pub fn r2_supplier_retry_diagnostic(url: &str, deadline_ms: u64) -> (String, bool) {
    let request = HttpRequest::get(url, deadline_ms).retry_temporary_5xx(false);
    match execute(request, &["localhost"], &Cancellation::new()) {
        Ok(response) => (response.report.to_json(None), false),
        Err(failure) => {
            let valid = failure.error.code == "HTTP_STATUS"
                && failure.report.status == Some(503)
                && failure.report.requests == 1
                && failure.report.retries == 0
                && failure.report.redirects == 0;
            (failure.report.to_json(Some(&failure.error)), valid)
        }
    }
}

pub fn r2_cancel_diagnostic(url: &str, delay_ms: u64) -> (String, bool) {
    let cancel = Cancellation::new();
    let trigger = cancel.clone();
    let thread = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(delay_ms));
        trigger.cancel();
    });
    let result = execute(HttpRequest::get(url, 10_000), &["localhost"], &cancel);
    let _ = thread.join();
    match result {
        Ok(response) => (response.report.to_json(None), false),
        Err(failure) => {
            let cancelled = failure.error.code == "SEARCH_CANCELLED";
            (failure.report.to_json(Some(&failure.error)), cancelled)
        }
    }
}
