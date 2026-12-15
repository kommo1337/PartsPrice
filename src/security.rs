use std::collections::BTreeMap;
use std::ffi::c_void;
use std::fs;
use std::ptr::{null, null_mut};
use std::sync::atomic::{Ordering, compiler_fence};

use rusqlite::OptionalExtension;

use crate::db::{DiagnosticLog, LogEvent, Storage, StorageError, new_uuid, utc_millis};
use crate::win32::Handle;

#[repr(C)]
struct DataBlob {
    size: u32,
    data: *mut u8,
}

#[link(name = "crypt32")]
unsafe extern "system" {
    fn CryptProtectData(
        input: *const DataBlob,
        description: *const u16,
        entropy: *const DataBlob,
        reserved: *mut c_void,
        prompt: *const c_void,
        flags: u32,
        output: *mut DataBlob,
    ) -> i32;
    fn CryptUnprotectData(
        input: *const DataBlob,
        description: *mut *mut u16,
        entropy: *const DataBlob,
        reserved: *mut c_void,
        prompt: *const c_void,
        flags: u32,
        output: *mut DataBlob,
    ) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LocalFree(memory: Handle) -> Handle;
}

const CRYPTPROTECT_UI_FORBIDDEN: u32 = 1;
const MAX_SECRET: usize = 64 * 1024;

pub struct SecretBuffer(Vec<u8>);

impl SecretBuffer {
    pub fn new(bytes: Vec<u8>) -> Result<Self, StorageError> {
        if bytes.is_empty() || bytes.len() > MAX_SECRET {
            return Err(StorageError::new(
                "SECRET_SIZE",
                "Secret must contain 1..65536 bytes",
            ));
        }
        Ok(Self(bytes))
    }
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl Drop for SecretBuffer {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}

fn wipe(bytes: &mut [u8]) {
    for byte in bytes {
        unsafe { std::ptr::write_volatile(byte, 0) };
    }
    compiler_fence(Ordering::SeqCst);
}

fn protect(mut plaintext: SecretBuffer) -> Result<Vec<u8>, StorageError> {
    let input = DataBlob {
        size: plaintext.0.len() as u32,
        data: plaintext.0.as_mut_ptr(),
    };
    let mut output = DataBlob {
        size: 0,
        data: null_mut(),
    };
    let result = unsafe {
        CryptProtectData(
            &input,
            null(),
            null(),
            null_mut(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    wipe(unsafe { std::slice::from_raw_parts_mut(input.data, input.size as usize) });
    if result == 0 {
        return Err(StorageError::new(
            "DPAPI_PROTECT",
            format!(
                "CryptProtectData failed: {}",
                std::io::Error::last_os_error()
            ),
        ));
    }
    if output.data.is_null() || output.size == 0 || output.size as usize > 1024 * 1024 {
        if !output.data.is_null() {
            unsafe { LocalFree(output.data.cast()) };
        }
        return Err(StorageError::new(
            "DPAPI_PROTECT",
            "DPAPI returned an invalid ciphertext buffer",
        ));
    }
    let ciphertext =
        unsafe { std::slice::from_raw_parts(output.data, output.size as usize) }.to_vec();
    unsafe { LocalFree(output.data.cast()) };
    Ok(ciphertext)
}

fn unprotect(ciphertext: &[u8]) -> Result<SecretBuffer, StorageError> {
    if ciphertext.is_empty() || ciphertext.len() > 1024 * 1024 {
        return Err(StorageError::new(
            "DPAPI_UNPROTECT",
            "Invalid ciphertext size",
        ));
    }
    let input = DataBlob {
        size: ciphertext.len() as u32,
        data: ciphertext.as_ptr().cast_mut(),
    };
    let mut output = DataBlob {
        size: 0,
        data: null_mut(),
    };
    if unsafe {
        CryptUnprotectData(
            &input,
            null_mut(),
            null(),
            null_mut(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    } == 0
    {
        return Err(StorageError::new(
            "DPAPI_REENTRY_REQUIRED",
            "Secret requires re-entry in this user context",
        ));
    }
    if output.data.is_null() || output.size == 0 || output.size as usize > MAX_SECRET {
        if !output.data.is_null() {
            unsafe { LocalFree(output.data.cast()) };
        }
        return Err(StorageError::new(
            "DPAPI_UNPROTECT",
            "DPAPI returned an invalid plaintext buffer",
        ));
    }
    let native = unsafe { std::slice::from_raw_parts_mut(output.data, output.size as usize) };
    let plaintext = SecretBuffer(native.to_vec());
    wipe(native);
    unsafe { LocalFree(output.data.cast()) };
    Ok(plaintext)
}

pub fn save_secret(
    storage: &Storage,
    profile_id: String,
    secret_type: String,
    plaintext: SecretBuffer,
) -> Result<(), StorageError> {
    if profile_id.is_empty()
        || profile_id.len() > 256
        || profile_id.chars().any(char::is_control)
        || !matches!(
            secret_type.as_str(),
            "PASSWORD" | "TOKEN" | "COOKIE" | "API_KEY"
        )
    {
        return Err(StorageError::new(
            "SECRET_PROFILE",
            "Invalid secret type or credentials profile",
        ));
    }
    let ciphertext = protect(plaintext)?;
    let existing = storage
        .reader()
        .query_row(
            "SELECT id FROM protected_secrets WHERE profile_id=?1",
            [&profile_id],
            |row| row.get::<_, Vec<u8>>(0),
        )
        .optional()
        .map_err(|error| StorageError::sqlite("SECRET_READ", error))?;
    let id = match existing {
        Some(value) => <[u8; 16]>::try_from(value.as_slice())
            .map_err(|_| StorageError::new("SECRET_ID", "Invalid secret UUID"))?,
        None => new_uuid()?,
    };
    storage.transact(move |transaction| {
        transaction.execute(
            "INSERT INTO protected_secrets(id, secret_type, profile_id, ciphertext) VALUES(?1, ?2, ?3, ?4) ON CONFLICT(profile_id) DO UPDATE SET secret_type=excluded.secret_type, ciphertext=excluded.ciphertext",
            rusqlite::params![id.as_slice(), secret_type, profile_id, ciphertext],
        ).map_err(|error| StorageError::sqlite("SECRET_SAVE", error))?;
        Ok(())
    })
}

pub fn read_secret(storage: &Storage, profile_id: &str) -> Result<SecretBuffer, StorageError> {
    let ciphertext = storage
        .reader()
        .query_row(
            "SELECT ciphertext FROM protected_secrets WHERE profile_id=?1",
            [profile_id],
            |row| row.get::<_, Vec<u8>>(0),
        )
        .map_err(|error| StorageError::sqlite("SECRET_READ", error))?;
    unprotect(&ciphertext)
}

pub fn secret_requires_reentry(storage: &Storage, profile_id: &str) -> bool {
    read_secret(storage, profile_id).is_err()
}

pub fn mark_unavailable_secrets(storage: &Storage) -> Result<usize, StorageError> {
    let profiles = {
        let mut statement = storage
            .reader()
            .prepare(
                "SELECT credentials_profile FROM sources WHERE credentials_profile IS NOT NULL",
            )
            .map_err(|error| StorageError::sqlite("SECRET_RESTORE_CHECK", error))?;
        let rows = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|error| StorageError::sqlite("SECRET_RESTORE_CHECK", error))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|error| StorageError::sqlite("SECRET_RESTORE_CHECK", error))?
    };
    let unavailable: Vec<_> = profiles
        .into_iter()
        .filter(|profile| secret_requires_reentry(storage, profile))
        .collect();
    let count = unavailable.len();
    if !unavailable.is_empty() {
        storage.transact(move |transaction| {
            for profile in unavailable {
                transaction.execute(
                    "UPDATE sources SET state='Требуется повторный ввод доступа' WHERE credentials_profile=?1",
                    [profile],
                ).map_err(|error| StorageError::sqlite("SECRET_REENTRY_STATE", error))?;
            }
            Ok(())
        })?;
    }
    Ok(count)
}

fn sensitive_key(key: &str) -> bool {
    let key = key
        .trim_matches(|character: char| !character.is_ascii_alphanumeric() && character != '_')
        .to_ascii_lowercase();
    matches!(
        key.as_str(),
        "authorization"
            | "cookie"
            | "set_cookie"
            | "set-cookie"
            | "password"
            | "passwd"
            | "token"
            | "access_token"
            | "refresh_token"
            | "api_key"
            | "apikey"
            | "key"
            | "secret"
            | "email"
            | "phone"
            | "contact"
            | "contact_name"
            | "contact_value"
            | "client_contact"
            | "address"
    )
}

pub fn redact(value: &str) -> String {
    let mut output = String::with_capacity(value.len().min(4096));
    for line in value.lines().take(64) {
        let mut result = String::new();
        let mut rest = line;
        while !rest.is_empty() {
            let boundary = rest.find(['=', ':']).unwrap_or(rest.len());
            if boundary == rest.len() {
                result.push_str(rest);
                break;
            }
            let key_start = rest[..boundary]
                .rfind(|character: char| {
                    character.is_whitespace() || matches!(character, '?' | '&' | '{' | ',' | '\"')
                })
                .map_or(0, |index| index + 1);
            let key = &rest[key_start..boundary];
            let delimiter = rest.as_bytes()[boundary] as char;
            if !sensitive_key(key) {
                result.push_str(&rest[..=boundary]);
                rest = &rest[boundary + 1..];
                continue;
            }
            result.push_str(&rest[..=boundary]);
            result.push_str("[REDACTED]");
            if delimiter == ':'
                && matches!(
                    key.trim().to_ascii_lowercase().as_str(),
                    "authorization" | "cookie" | "set-cookie"
                )
            {
                rest = "";
                continue;
            }
            let value = &rest[boundary + 1..];
            let end = value
                .find(|character: char| {
                    character.is_whitespace() || matches!(character, '&' | ',' | '}')
                })
                .unwrap_or(value.len());
            rest = &value[end..];
            if delimiter == ':' && rest.starts_with(' ') {
                rest = &rest[1..];
            }
        }
        output.push_str(&result);
        output.push('\n');
    }
    output.truncate(4096);
    while !output.is_char_boundary(output.len()) {
        output.pop();
    }
    output
}

pub fn anonymize(storage: &Storage, proposal_id: [u8; 16]) -> Result<(), StorageError> {
    let event = new_uuid()?;
    let now = utc_millis()?;
    storage.transact(move |transaction| {
        let exists: i64 = transaction.query_row("SELECT count(*) FROM proposals WHERE id=?1", [proposal_id.as_slice()], |row| row.get(0))
            .map_err(|error| StorageError::sqlite("ANONYMIZE_PROPOSAL", error))?;
        if exists != 1 {
            return Err(StorageError::new("ANONYMIZE_PROPOSAL", "Proposal does not exist"));
        }
        transaction.execute(
            "UPDATE proposal_versions SET contact_name=NULL, contact_value=NULL WHERE proposal_id=?1",
            [proposal_id.as_slice()],
        ).map_err(|error| StorageError::sqlite("ANONYMIZE_VERSIONS", error))?;
        transaction.execute(
            "UPDATE proposals SET client_name=NULL, client_contact=NULL WHERE id=?1",
            [proposal_id.as_slice()],
        ).map_err(|error| StorageError::sqlite("ANONYMIZE_PROPOSAL", error))?;
        crate::recovery::clear_contacts(transaction, proposal_id)?;
        transaction.execute(
            "INSERT INTO proposal_events(id, proposal_id, event_type, created_utc) VALUES(?1, ?2, 'CONTACT_ANONYMIZED', ?3)",
            rusqlite::params![event.as_slice(), proposal_id.as_slice(), now],
        ).map_err(|error| StorageError::sqlite("ANONYMIZE_EVENT", error))?;
        Ok(())
    })?;
    if let Ok(mut log) = DiagnosticLog::open(&storage.directory) {
        let _ = log.append(LogEvent::ContactAnonymized);
    }
    Ok(())
}

pub fn diagnostic_preview(storage: &Storage) -> Result<String, StorageError> {
    let counts = storage.reader().query_row(
        "SELECT (SELECT count(*) FROM proposals), (SELECT count(*) FROM proposal_versions), (SELECT count(*) FROM proposal_lines), (SELECT count(*) FROM protected_secrets), (SELECT count(*) FROM schema_migrations)",
        [],
        |row| Ok((row.get::<_,i64>(0)?, row.get::<_,i64>(1)?, row.get::<_,i64>(2)?, row.get::<_,i64>(3)?, row.get::<_,i64>(4)?)),
    ).map_err(|error| StorageError::sqlite("DIAGNOSTIC_COUNTS", error))?;
    let mut events = BTreeMap::<String, u64>::new();
    for name in ["errors.log", "errors.prev.log"] {
        let path = storage.directory.logs.join(name);
        let Ok(text) = fs::read_to_string(path) else {
            continue;
        };
        for line in text.lines().take(10_000) {
            let mut fields = line.split_whitespace();
            let timestamp = fields.next().unwrap_or_default();
            let code = fields.next().unwrap_or_default();
            if timestamp.bytes().all(|value| value.is_ascii_digit())
                && !code.is_empty()
                && code.len() <= 64
                && code.bytes().all(|value| {
                    value.is_ascii_uppercase() || value.is_ascii_digit() || value == b'_'
                })
            {
                *events.entry(code.to_string()).or_default() += 1;
            }
        }
    }
    let mut output = format!(
        "PartsPrice diagnostic preview\nformat=1\ntarget=x86_64-pc-windows-msvc\n{}\n{}\nproposals={}\nversions={}\nlines={}\nprotected_secrets={}\nmigrations={}\nbackups={}\nnetwork_telemetry=disabled\nsklad_included=false\ncontacts_included=false\nfull_responses_included=false\n",
        env!("PARTSPRICE_RUSTC"),
        storage.pragma_report()?,
        counts.0,
        counts.1,
        counts.2,
        counts.3,
        counts.4,
        storage.backup_paths()?.len(),
    );
    output.push_str("event_codes:\n");
    for (code, count) in events {
        output.push_str(&format!("{code}={count}\n"));
    }
    output.push_str("redaction_example:\n");
    output.push_str(&redact(
        "https://example.invalid/path?token=not-retained&part=A1\nAuthorization: not-retained\n",
    ));
    Ok(output)
}
