use std::any::Any;
use std::collections::hash_map::DefaultHasher;
use std::ffi::c_void;
use std::fs::{self, File, OpenOptions};
use std::hash::{Hash, Hasher};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::thread::{self, JoinHandle};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::win32::{Handle, PostMessageW, SetForegroundWindow, ShowWindow, wide};
use rusqlite::{
    Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior, params,
};

const SCHEMA_VERSION: i64 = 5;
const PAGE_SIZES: [i64; 3] = [50, 100, 200];
const LOG_LIMIT: u64 = 1024 * 1024;
const BACKUP_RESERVE: u64 = 64 * 1024 * 1024;
const BACKUP_KEEP: usize = 5;
const ERROR_ALREADY_EXISTS: i32 = 183;
const DRIVE_REMOTE: u32 = 4;
const BACKUP_WRITE_THROUGH: u32 = 1;
const SW_RESTORE: i32 = 9;
const WM_APP_ACTIVATE: u32 = 0x8001;
static FILE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub const MANDATORY_TABLES: [&str; 26] = [
    "settings",
    "protected_secrets",
    "sources",
    "source_capabilities",
    "stock_snapshots",
    "stock_items",
    "stock_numbers",
    "analog_links",
    "price_rules",
    "searches",
    "search_requests",
    "proposals",
    "proposal_versions",
    "proposal_groups",
    "proposal_lines",
    "supplier_orders",
    "supplier_order_lines",
    "order_attempts",
    "order_events",
    "drafts",
    "recent_requests",
    "export_records",
    "schema_migrations",
    "proposal_events",
    "history_deletions",
    "maintenance_state",
];

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateMutexW(attributes: *mut c_void, initial_owner: i32, name: *const u16) -> Handle;
    fn CloseHandle(handle: Handle) -> i32;
    fn GetDriveTypeW(root_path: *const u16) -> u32;
    fn GetDiskFreeSpaceExW(
        directory: *const u16,
        free_available: *mut u64,
        total: *mut u64,
        total_free: *mut u64,
    ) -> i32;
    fn ReplaceFileW(
        replaced: *const u16,
        replacement: *const u16,
        backup: *const u16,
        flags: u32,
        exclude: *mut c_void,
        reserved: *mut c_void,
    ) -> i32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn GetUserNameW(buffer: *mut u16, size: *mut u32) -> i32;
}

#[link(name = "bcrypt")]
unsafe extern "system" {
    fn BCryptGenRandom(algorithm: Handle, buffer: *mut u8, length: u32, flags: u32) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn FindWindowW(class: *const u16, title: *const u16) -> Handle;
}

#[derive(Debug, Clone)]
pub struct StorageError {
    pub code: &'static str,
    pub message: String,
}

impl StorageError {
    pub(crate) fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub(crate) fn sqlite(operation: &'static str, error: rusqlite::Error) -> Self {
        let code = match error.sqlite_error_code() {
            Some(rusqlite::ErrorCode::DatabaseBusy) | Some(rusqlite::ErrorCode::DatabaseLocked) => {
                "SQLITE_BUSY"
            }
            Some(rusqlite::ErrorCode::DiskFull) => "DISK_FULL",
            Some(rusqlite::ErrorCode::SystemIoFailure) => "STORAGE_IO_ERROR",
            Some(rusqlite::ErrorCode::DatabaseCorrupt)
            | Some(rusqlite::ErrorCode::NotADatabase) => "DATABASE_CORRUPT",
            _ => operation,
        };
        Self::new(code, format!("{operation}: {error}"))
    }

    pub(crate) fn io(operation: &'static str, error: std::io::Error) -> Self {
        Self::new(operation, format!("{operation}: {error}"))
    }
}

impl std::fmt::Display for StorageError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}

#[derive(Clone, Debug)]
pub struct DataDirectory {
    pub database: PathBuf,
    pub backups: PathBuf,
    pub logs: PathBuf,
    pub exports: PathBuf,
}

impl DataDirectory {
    pub fn default_path() -> Result<PathBuf, StorageError> {
        let root = std::env::var_os("LOCALAPPDATA").ok_or_else(|| {
            StorageError::new("LOCALAPPDATA_MISSING", "LOCALAPPDATA is unavailable")
        })?;
        Ok(PathBuf::from(root).join("PartsPrice"))
    }

    pub fn create(root: &Path) -> Result<Self, StorageError> {
        if root.as_os_str().is_empty() || !root.is_absolute() {
            return Err(StorageError::new(
                "LOCAL_PATH_REQUIRED",
                "An absolute local data path is required",
            ));
        }
        let text = root.to_string_lossy();
        if text.starts_with("\\\\") {
            return Err(StorageError::new(
                "NETWORK_DATABASE_REJECTED",
                "WAL on a network path is forbidden",
            ));
        }
        let root_drive = match root.components().next() {
            Some(std::path::Component::Prefix(prefix)) => {
                let mut value = prefix.as_os_str().to_string_lossy().into_owned();
                if !value.ends_with('\\') {
                    value.push('\\');
                }
                value
            }
            _ => {
                return Err(StorageError::new(
                    "LOCAL_PATH_REQUIRED",
                    "A drive-qualified local path is required",
                ));
            }
        };
        let root_drive_wide = wide(&root_drive);
        if unsafe { GetDriveTypeW(root_drive_wide.as_ptr()) } == DRIVE_REMOTE {
            return Err(StorageError::new(
                "NETWORK_DATABASE_REJECTED",
                "WAL on a network drive is forbidden",
            ));
        }
        fs::create_dir_all(root)
            .map_err(|error| StorageError::io("DATA_DIRECTORY_CREATE", error))?;
        let root = root
            .canonicalize()
            .map_err(|error| StorageError::io("DATA_DIRECTORY_CANONICALIZE", error))?;
        let backups = root.join("backups");
        let logs = root.join("logs");
        let exports = root.join("exports");
        for directory in [&backups, &logs, &exports] {
            fs::create_dir_all(directory)
                .map_err(|error| StorageError::io("DATA_DIRECTORY_CREATE", error))?;
        }
        Ok(Self {
            database: root.join("partsprice.db"),
            backups,
            logs,
            exports,
        })
    }
}

pub struct InstanceGuard {
    handle: Handle,
}

unsafe impl Send for InstanceGuard {}

impl InstanceGuard {
    pub fn acquire(directory: &DataDirectory) -> Result<Self, StorageError> {
        let user = current_user()?;
        let mut hash = DefaultHasher::new();
        user.to_lowercase().hash(&mut hash);
        directory
            .database
            .to_string_lossy()
            .to_lowercase()
            .hash(&mut hash);
        let name = wide(&format!("Local\\PartsPrice-{:016x}", hash.finish()));
        let handle = unsafe { CreateMutexW(null_mut(), 0, name.as_ptr()) };
        if handle.is_null() {
            return Err(StorageError::io(
                "INSTANCE_MUTEX",
                std::io::Error::last_os_error(),
            ));
        }
        if std::io::Error::last_os_error().raw_os_error() == Some(ERROR_ALREADY_EXISTS) {
            unsafe {
                CloseHandle(handle);
                let class = wide(crate::ui::WINDOW_CLASS);
                let window = FindWindowW(class.as_ptr(), null());
                if !window.is_null() {
                    PostMessageW(window, WM_APP_ACTIVATE, 0, 0);
                    ShowWindow(window, SW_RESTORE);
                    SetForegroundWindow(window);
                }
            }
            return Err(StorageError::new(
                "SECOND_INSTANCE",
                "The primary instance was activated; no second writer was opened",
            ));
        }
        Ok(Self { handle })
    }
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.handle);
        }
    }
}

fn current_user() -> Result<String, StorageError> {
    let mut size = 0u32;
    unsafe {
        GetUserNameW(null_mut(), &mut size);
    }
    if size == 0 || size > 32768 {
        return Err(StorageError::new(
            "USER_CONTEXT",
            "Cannot determine the Windows user context",
        ));
    }
    let mut buffer = vec![0u16; size as usize];
    if unsafe { GetUserNameW(buffer.as_mut_ptr(), &mut size) } == 0 {
        return Err(StorageError::io(
            "USER_CONTEXT",
            std::io::Error::last_os_error(),
        ));
    }
    let length = buffer
        .iter()
        .position(|value| *value == 0)
        .unwrap_or(buffer.len());
    Ok(String::from_utf16_lossy(&buffer[..length]))
}

pub fn new_uuid() -> Result<[u8; 16], StorageError> {
    let mut id = [0u8; 16];
    let status = unsafe { BCryptGenRandom(null_mut(), id.as_mut_ptr(), id.len() as u32, 2) };
    if status < 0 {
        return Err(StorageError::new(
            "UUID_GENERATION",
            format!("BCryptGenRandom NTSTATUS {status}"),
        ));
    }
    id[6] = (id[6] & 0x0f) | 0x40;
    id[8] = (id[8] & 0x3f) | 0x80;
    Ok(id)
}

pub fn utc_millis() -> Result<i64, StorageError> {
    let milliseconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| StorageError::new("UTC_CLOCK", "The wall clock precedes the Unix epoch"))?
        .as_millis();
    i64::try_from(milliseconds)
        .map_err(|_| StorageError::new("UTC_CLOCK", "UTC milliseconds exceed i64"))
}

type Work = Box<dyn FnOnce(&mut Connection) -> Result<Box<dyn Any + Send>, StorageError> + Send>;
enum WriterRequest {
    Run(Work, SyncSender<Result<Box<dyn Any + Send>, StorageError>>),
    Close,
}

struct Writer {
    sender: SyncSender<WriterRequest>,
    thread: Option<JoinHandle<()>>,
}

impl Writer {
    fn start(directory: DataDirectory, migration_fault: bool) -> Result<(Self, i64), StorageError> {
        let (sender, receiver) = mpsc::sync_channel::<WriterRequest>(8);
        let (ready_sender, ready_receiver) = mpsc::sync_channel(0);
        let thread = thread::Builder::new()
            .name("partsprice-sqlite-writer".to_string())
            .spawn(move || {
                let initialized = (|| {
                    let exists = directory.database.exists();
                    let mut connection = Connection::open_with_flags(
                        &directory.database,
                        OpenFlags::SQLITE_OPEN_READ_WRITE
                            | OpenFlags::SQLITE_OPEN_CREATE
                            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
                    )
                    .map_err(|error| StorageError::sqlite("WRITER_OPEN", error))?;
                    configure(&connection, true)?;
                    if exists {
                        check_integrity(&connection)?;
                    }
                    let version = schema_version(&connection)?;
                    if version > SCHEMA_VERSION {
                        return Err(StorageError::new(
                            "SCHEMA_TOO_NEW",
                            "The database schema is newer than this executable",
                        ));
                    }
                    if version < SCHEMA_VERSION {
                        if version == 0 {
                            let schema_objects: i64 = connection
                                .query_row(
                                    "SELECT count(*) FROM sqlite_master WHERE name NOT LIKE 'sqlite_%'",
                                    [],
                                    |row| row.get(0),
                                )
                                .map_err(|error| StorageError::sqlite("SCHEMA_INSPECT", error))?;
                            if schema_objects > 0 {
                                let path = unique_path(&directory.backups, "pre-migration-v0-", ".db");
                                let pending = PendingFile::new(unique_path(
                                    &directory.backups,
                                    ".partsprice-migration-",
                                    ".tmp",
                                ));
                                vacuum_into(&connection, pending.path())?;
                                validate_backup(pending.path(), 0)?;
                                publish_pending(pending, &path)?;
                            }
                        } else {
                            let pending = PendingFile::new(unique_path(&directory.backups, ".partsprice-migration-", ".tmp"));
                            vacuum_into(&connection, pending.path())?;
                            validate_backup(pending.path(), version)?;
                            publish_pending(pending, &unique_path(&directory.backups, &format!("pre-migration-v{version}-"), ".db"))?;
                        }
                        apply_migration(&mut connection, migration_fault)?;
                    }
                    recover_connection(&mut connection)?;
                    ensure_defaults(&mut connection, !exists)?;
                    check_integrity(&connection)?;
                    Ok((version.max(SCHEMA_VERSION), connection))
                })();
                match initialized {
                    Ok((version, mut connection)) => {
                        if ready_sender.send(Ok(version)).is_err() {
                            return;
                        }
                        while let Ok(request) = receiver.recv() {
                            match request {
                                WriterRequest::Close => break,
                                WriterRequest::Run(work, response) => {
                                    let outcome = std::panic::catch_unwind(
                                        std::panic::AssertUnwindSafe(|| work(&mut connection)),
                                    )
                                    .unwrap_or_else(|_| {
                                        Err(StorageError::new(
                                            "WRITER_PANIC",
                                            "The writer operation was isolated",
                                        ))
                                    });
                                    if response.send(outcome).is_err() {
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    Err(error) => {
                        let _ = ready_sender.send(Err(error));
                    }
                }
            })
            .map_err(|error| StorageError::io("WRITER_THREAD", error))?;
        let writer = Self {
            sender,
            thread: Some(thread),
        };
        match ready_receiver.recv() {
            Ok(Ok(version)) => Ok((writer, version)),
            Ok(Err(error)) => {
                drop(writer);
                Err(error)
            }
            Err(_) => {
                drop(writer);
                Err(StorageError::new(
                    "WRITER_START",
                    "The writer stopped before initialization",
                ))
            }
        }
    }

    fn call<T: Send + 'static>(
        &self,
        operation: impl FnOnce(&mut Connection) -> Result<T, StorageError> + Send + 'static,
    ) -> Result<T, StorageError> {
        let (sender, receiver) = mpsc::sync_channel(0);
        let work = Box::new(move |connection: &mut Connection| {
            operation(connection).map(|value| Box::new(value) as Box<dyn Any + Send>)
        });
        self.sender
            .send(WriterRequest::Run(work, sender))
            .map_err(|_| StorageError::new("WRITER_CLOSED", "The writer is closed"))?;
        let result = receiver.recv().map_err(|_| {
            StorageError::new("WRITER_CLOSED", "The writer did not return a result")
        })?;
        let value = result?.downcast::<T>().map_err(|_| {
            StorageError::new("WRITER_RESPONSE", "The writer response type is invalid")
        })?;
        Ok(*value)
    }

    fn transact(
        &self,
        operation: impl FnOnce(&Transaction) -> Result<(), StorageError> + Send + 'static,
    ) -> Result<(), StorageError> {
        self.call(move |connection| {
            let transaction = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(|error| StorageError::sqlite("TRANSACTION_BEGIN", error))?;
            match operation(&transaction) {
                Ok(()) => transaction
                    .commit()
                    .map_err(|error| StorageError::sqlite("COMMIT_FAILED", error)),
                Err(error) => {
                    transaction
                        .rollback()
                        .map_err(|rollback| StorageError::sqlite("ROLLBACK_FAILED", rollback))?;
                    Err(error)
                }
            }
        })
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        let _ = self.sender.send(WriterRequest::Close);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[derive(Clone)]
pub struct StockSearchRow {
    pub source_line: usize,
    pub group_id: [u8; 16],
    pub requested_qty: i64,
    pub observed_utc: i64,
    pub match_type: String,
    pub analog_provenance: Option<String>,
    pub offer: crate::stock::StockOffer,
}

pub struct StockSearchResult {
    pub rows: Vec<StockSearchRow>,
    pub search_id: [u8; 16],
    pub valid_groups: usize,
    pub matched_groups: usize,
    pub warning: Option<String>,
}

pub struct StockSourceState {
    pub path: Option<String>,
    pub identity: Option<String>,
    pub has_snapshot: bool,
}

pub struct Storage {
    pub directory: DataDirectory,
    writer: Option<Writer>,
    reader: Option<Connection>,
    _instance: Option<InstanceGuard>,
    future_schema: Option<i64>,
}

impl Storage {
    pub fn open(directory: DataDirectory) -> Result<Self, StorageError> {
        Self::open_inner(directory, false)
    }

    fn open_inner(directory: DataDirectory, migration_fault: bool) -> Result<Self, StorageError> {
        let instance = InstanceGuard::acquire(&directory)?;
        remove_abandoned_temp(&directory)?;
        let mut future_schema = None;
        if directory.database.exists() {
            let probe = Connection::open_with_flags(
                &directory.database,
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )
            .map_err(|error| StorageError::sqlite("READER_OPEN", error))?;
            configure(&probe, false)?;
            let version = schema_version(&probe)?;
            if version > SCHEMA_VERSION {
                probe
                    .execute_batch("PRAGMA query_only = ON")
                    .map_err(|error| StorageError::sqlite("READONLY_SCHEMA", error))?;
                future_schema = Some(version);
            }
            drop(probe);
        }
        let writer = if future_schema.is_some() {
            None
        } else {
            Some(Writer::start(directory.clone(), migration_fault)?.0)
        };
        let reader = open_reader(&directory)?;
        Ok(Self {
            directory,
            writer,
            reader: Some(reader),
            _instance: Some(instance),
            future_schema,
        })
    }

    fn writer(&self) -> Result<&Writer, StorageError> {
        if let Some(version) = self.future_schema {
            return Err(StorageError::new(
                "SCHEMA_TOO_NEW",
                format!("Schema {version} is read-only for diagnostics"),
            ));
        }
        self.writer
            .as_ref()
            .ok_or_else(|| StorageError::new("WRITER_CLOSED", "The writer is closed"))
    }

    pub(crate) fn reader(&self) -> &Connection {
        self.reader
            .as_ref()
            .expect("reader exists for Storage lifetime")
    }

    pub fn transact(
        &self,
        operation: impl FnOnce(&Transaction) -> Result<(), StorageError> + Send + 'static,
    ) -> Result<(), StorageError> {
        self.writer()?.transact(move |transaction| {
            operation(transaction)?;
            transaction.execute(
                "INSERT INTO maintenance_state(key, value) VALUES('revision', 1) ON CONFLICT(key) DO UPDATE SET value=maintenance_state.value+1",
                [],
            ).map_err(|error| StorageError::sqlite("DATA_REVISION", error))?;
            Ok(())
        })
    }

    pub fn pragma_report(&self) -> Result<String, StorageError> {
        let reader = self.reader();
        let foreign_keys: i64 = reader
            .query_row("PRAGMA foreign_keys", [], |row| row.get(0))
            .map_err(|error| StorageError::sqlite("PRAGMA_READ", error))?;
        let journal_mode: String = reader
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .map_err(|error| StorageError::sqlite("PRAGMA_READ", error))?;
        let synchronous: i64 = reader
            .query_row("PRAGMA synchronous", [], |row| row.get(0))
            .map_err(|error| StorageError::sqlite("PRAGMA_READ", error))?;
        let cache_size: i64 = reader
            .query_row("PRAGMA cache_size", [], |row| row.get(0))
            .map_err(|error| StorageError::sqlite("PRAGMA_READ", error))?;
        let version = schema_version(reader)?;
        Ok(format!(
            "foreign_keys={foreign_keys};journal_mode={journal_mode};synchronous={synchronous};cache_size={cache_size};schema={version};connections={}",
            if self.writer.is_some() { 2 } else { 1 }
        ))
    }

    pub fn history_page(&self, page_size: i64) -> Result<Vec<(String, String)>, StorageError> {
        if !PAGE_SIZES.contains(&page_size) {
            return Err(StorageError::new(
                "INVALID_HISTORY_PAGE",
                "History pages contain 50, 100 or 200 headers",
            ));
        }
        let mut statement = self.reader().prepare("SELECT proposal_number, state FROM proposals ORDER BY created_utc DESC, id DESC LIMIT ?1")
            .map_err(|error| StorageError::sqlite("HISTORY_PAGE", error))?;
        let rows = statement
            .query_map([page_size], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(|error| StorageError::sqlite("HISTORY_PAGE", error))?;
        let mut result = Vec::new();
        for row in rows {
            result.push(row.map_err(|error| StorageError::sqlite("HISTORY_PAGE", error))?);
        }
        Ok(result)
    }

    pub fn backup(&self) -> Result<PathBuf, StorageError> {
        self.backup_with_available(None)
    }

    pub(crate) fn backup_with_available(
        &self,
        available_override: Option<u64>,
    ) -> Result<PathBuf, StorageError> {
        let directory = self.directory.clone();
        self.writer()?.call(move |connection| {
            let path = create_backup(connection, &directory, available_override)?;
            connection.execute(
                "UPDATE maintenance_state SET value=(SELECT value FROM maintenance_state WHERE key='revision') WHERE key='last_backup_revision'",
                [],
            ).map_err(|error| StorageError::sqlite("BACKUP_REVISION", error))?;
            Ok(path)
        })
    }

    pub fn backup_if_changed(&self) -> Result<Option<PathBuf>, StorageError> {
        let directory = self.directory.clone();
        self.writer()?.call(move |connection| {
            let changed: bool = connection.query_row(
                "SELECT (SELECT value FROM maintenance_state WHERE key='revision') <> (SELECT value FROM maintenance_state WHERE key='last_backup_revision')",
                [],
                |row| row.get(0),
            ).map_err(|error| StorageError::sqlite("BACKUP_REVISION", error))?;
            if !changed {
                return Ok(None);
            }
            let path = create_backup(connection, &directory, None)?;
            connection.execute(
                "UPDATE maintenance_state SET value=(SELECT value FROM maintenance_state WHERE key='revision') WHERE key='last_backup_revision'",
                [],
            ).map_err(|error| StorageError::sqlite("BACKUP_REVISION", error))?;
            Ok(Some(path))
        })
    }

    pub fn backup_paths(&self) -> Result<Vec<PathBuf>, StorageError> {
        backup_paths(&self.directory.backups)
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>, StorageError> {
        if !matches!(
            key,
            "organization_details" | "ui_result_settings" | "ui_history_page_size"
        ) && !key.starts_with("source_timeout_")
            && !key.starts_with("source_rossko_")
        {
            return Err(StorageError::new(
                "SETTING_KEY",
                "Unsupported public setting",
            ));
        }
        self.reader()
            .query_row("SELECT value FROM settings WHERE key=?1", [key], |row| {
                row.get(0)
            })
            .optional()
            .map_err(|error| StorageError::sqlite("SETTING_READ", error))
    }

    pub fn save_setting(&self, key: &str, value: String) -> Result<(), StorageError> {
        if (!matches!(
            key,
            "organization_details" | "ui_result_settings" | "ui_history_page_size"
        ) && !key.starts_with("source_timeout_")
            && !key.starts_with("source_rossko_"))
            || value.len() > 8192
        {
            return Err(StorageError::new(
                "SETTING_LIMIT",
                "Unsupported key or setting exceeds 8192 bytes",
            ));
        }
        let key = key.to_string();
        self.transact(move |transaction| {
            transaction.execute(
                "INSERT INTO settings(key, value) VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value, version=settings.version+1",
                params![key, value],
            ).map_err(|error| StorageError::sqlite("SETTING_WRITE", error))?;
            Ok(())
        })
    }

    pub fn reset_ui_settings(&self) -> Result<(), StorageError> {
        self.transact(|transaction| {
            transaction.execute(
                "DELETE FROM settings WHERE key IN ('ui_result_settings','ui_history_page_size')",
                [],
            ).map_err(|error| StorageError::sqlite("UI_SETTINGS_RESET", error))?;
            Ok(())
        })
    }

    pub fn restore(&mut self, backup: &Path) -> Result<(), StorageError> {
        validate_backup(backup, SCHEMA_VERSION)?;
        self.writer.take();
        self.reader.take();
        restore_database(&self.directory, backup)?;
        self.writer = Some(Writer::start(self.directory.clone(), false)?.0);
        self.reader = Some(open_reader(&self.directory)?);
        self.future_schema = None;
        Ok(())
    }

    pub fn recover(&self) -> Result<u64, StorageError> {
        remove_abandoned_temp(&self.directory)?;
        self.writer()?.call(recover_connection)
    }

    pub fn stock_begin(
        &self,
        path: String,
        identity: String,
        size: u64,
        last_write: i64,
        read_utc: i64,
        sha256: [u8; 32],
    ) -> Result<([u8; 16], i64), StorageError> {
        let generation = self
            .reader()
            .query_row(
                "SELECT COALESCE(MAX(generation), 0) FROM stock_snapshots",
                [],
                |row| row.get::<_, i64>(0),
            )
            .map_err(|error| StorageError::sqlite("STOCK_GENERATION", error))?
            .checked_add(1)
            .ok_or_else(|| StorageError::new("STOCK_GENERATION", "Snapshot generation overflow"))?;
        let id = new_uuid()?;
        self.transact(move |transaction| {
            transaction.execute("INSERT INTO stock_snapshots(id, canonical_path, file_identity, size_bytes, last_write_utc, read_utc, generation, counters_json, warnings_json, sha256, staging, active) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, '{}', '[]', ?8, 1, 0)",
                params![id.as_slice(), path, identity, size as i64, last_write, read_utc, generation, sha256.as_slice()])
                .map_err(|error| StorageError::sqlite("STOCK_STAGING_BEGIN", error))?;
            Ok(())
        })?;
        Ok((id, generation))
    }

    pub fn stock_add_items(
        &self,
        snapshot: [u8; 16],
        items: Vec<crate::stock::NewItem>,
    ) -> Result<Vec<(i64, [u8; 16])>, StorageError> {
        let mut ids = Vec::with_capacity(items.len());
        for item in &items {
            ids.push((item.source_id, new_uuid()?));
        }
        let result_ids = ids.clone();
        self.transact(move |transaction| {
            for (item, (_, id)) in items.into_iter().zip(ids) {
                transaction.execute("INSERT INTO stock_items(id, snapshot_id, external_id, name, location, available_qty, source_item_id, brand, metadata_json) VALUES(?1, ?2, ?3, ?4, NULL, 0, ?5, ?6, ?7)",
                    params![id.as_slice(), snapshot.as_slice(), item.external_id, item.name, item.source_id, item.brand, item.metadata])
                    .map_err(|error| StorageError::sqlite("STOCK_STAGE_ITEM", error))?;
            }
            Ok(())
        })?;
        Ok(result_ids)
    }

    pub fn stock_add_numbers(
        &self,
        numbers: Vec<crate::stock::NewNumber>,
    ) -> Result<(), StorageError> {
        let mut ids = Vec::with_capacity(numbers.len());
        for _ in &numbers {
            ids.push(new_uuid()?);
        }
        self.transact(move |transaction| {
            for (number, id) in numbers.into_iter().zip(ids) {
                transaction.execute("INSERT INTO stock_numbers(id, snapshot_id, stock_item_id, raw, normalized, normalization_version, number_type, source_number_id) VALUES(?1, NULL, ?2, ?3, ?4, 'parts-number-v1', ?5, ?6)",
                    params![id.as_slice(), number.item.as_slice(), number.raw, number.normalized, number.number_type, number.source_id])
                    .map_err(|error| StorageError::sqlite("STOCK_STAGE_NUMBER", error))?;
            }
            Ok(())
        })
    }

    pub fn stock_add_operations(
        &self,
        snapshot: [u8; 16],
        operations: Vec<crate::stock::NewOperation>,
    ) -> Result<(), StorageError> {
        self.transact(move |transaction| {
            for operation in operations {
                let changed = transaction.execute("UPDATE stock_items SET metadata_json=json_insert(metadata_json, '$.journal[#]', json_object('id', ?2, 'type', ?3, 'quantity', ?4, 'created_at_raw', ?5)) WHERE snapshot_id=?1 AND source_item_id=?6",
                    params![snapshot.as_slice(), operation.source_operation_id, operation.operation_type, operation.quantity, operation.created_at_raw, operation.source_item_id])
                    .map_err(|error| StorageError::sqlite("STOCK_STAGE_OPERATION", error))?;
                if changed != 1 {
                    return Err(StorageError::new("STOCK_STAGE_OWNER", "The journal owner is absent"));
                }
            }
            Ok(())
        })
    }

    pub fn stock_finish(
        &self,
        snapshot: [u8; 16],
        quantities: Vec<(i64, i64, i64)>,
        expected: (i64, i64, i64),
        path: String,
        counters: String,
        warnings: String,
    ) -> Result<(), StorageError> {
        self.transact(move |transaction| {
            for (source_id, quantity, operations) in quantities {
                let changed = transaction.execute("UPDATE stock_items SET available_qty = ?2, metadata_json = json_set(metadata_json, '$.operations', ?3) WHERE snapshot_id = ?1 AND source_item_id = ?4",
                    params![snapshot.as_slice(), quantity, operations, source_id])
                    .map_err(|error| StorageError::sqlite("STOCK_STAGE_QUANTITY", error))?;
                if changed != 1 {
                    return Err(StorageError::new("STOCK_STAGE_OWNER", "A staged item owner is missing or ambiguous"));
                }
            }
            let counts: (i64, i64, i64) = transaction.query_row("SELECT (SELECT count(*) FROM stock_items WHERE snapshot_id=?1), (SELECT count(*) FROM stock_numbers WHERE stock_item_id IN (SELECT id FROM stock_items WHERE snapshot_id=?1)), (SELECT COALESCE(sum(json_extract(metadata_json, '$.operations')), 0) FROM stock_items WHERE snapshot_id=?1)", [snapshot.as_slice()], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
                .map_err(|error| StorageError::sqlite("STOCK_STAGE_COUNTS", error))?;
            if counts != expected {
                return Err(StorageError::new("STOCK_STAGE_COUNTS", format!("Staged counts {counts:?} differ from {expected:?}")));
            }
            transaction.execute("UPDATE stock_snapshots SET active = 0 WHERE active = 1", [])
                .map_err(|error| StorageError::sqlite("STOCK_ACTIVATE_PREVIOUS", error))?;
            let changed = transaction.execute("UPDATE stock_snapshots SET staging = 0, active = 1, counters_json = ?2, warnings_json = ?3 WHERE id = ?1 AND staging = 1 AND active = 0", params![snapshot.as_slice(), counters, warnings])
                .map_err(|error| StorageError::sqlite("STOCK_ACTIVATE", error))?;
            if changed != 1 {
                return Err(StorageError::new("STOCK_ACTIVATE", "The staged snapshot was not activated"));
            }
            transaction.execute("INSERT INTO settings(key, value) VALUES('stock_canonical_path', ?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value, version=settings.version+1", [path])
                .map_err(|error| StorageError::sqlite("STOCK_PATH_SAVE", error))?;
            Ok(())
        })
    }

    pub fn stock_abort(&self, snapshot: [u8; 16]) -> Result<(), StorageError> {
        self.transact(move |transaction| {
            delete_staging(transaction, snapshot)?;
            Ok(())
        })
    }

    pub fn stock_summary(&self) -> Result<String, StorageError> {
        let row = self.reader().query_row("SELECT id, size_bytes, generation, counters_json, warnings_json, hex(sha256), last_write_utc, read_utc FROM stock_snapshots WHERE active=1", [], |row| {
            Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, i64>(1)?, row.get::<_, i64>(2)?, row.get::<_, String>(3)?, row.get::<_, String>(4)?, row.get::<_, String>(5)?, row.get::<_, i64>(6)?, row.get::<_, i64>(7)?))
        }).map_err(|error| StorageError::sqlite("STOCK_SUMMARY", error))?;
        let item_count: i64 = self
            .reader()
            .query_row(
                "SELECT count(*) FROM stock_items WHERE snapshot_id=?1",
                [row.0.as_slice()],
                |row| row.get(0),
            )
            .map_err(|error| StorageError::sqlite("STOCK_SUMMARY", error))?;
        let items = self.reader().prepare("SELECT external_id, name, available_qty, json_extract(metadata_json, '$.operations') FROM stock_items WHERE snapshot_id=?1 ORDER BY external_id LIMIT 100")
            .map_err(|error| StorageError::sqlite("STOCK_SUMMARY", error))?;
        let mut statement = items;
        let rows = statement
            .query([row.0.as_slice()])
            .map_err(|error| StorageError::sqlite("STOCK_SUMMARY", error))?;
        let mut rows = rows;
        let mut output = format!(
            "{{\"snapshot_id\":\"{}\",\"size_bytes\":{},\"generation\":{},\"counters\":{},\"warnings\":{},\"sha256\":\"{}\",\"last_write_utc\":{},\"read_utc\":{},\"items_truncated\":{},\"items\":[",
            crate::sha256::hex(&row.0),
            row.1,
            row.2,
            row.3,
            row.4,
            row.5,
            row.6,
            row.7,
            item_count > 100
        );
        let mut first = true;
        while let Some(item) = rows
            .next()
            .map_err(|error| StorageError::sqlite("STOCK_SUMMARY", error))?
        {
            let code: String = item
                .get(0)
                .map_err(|error| StorageError::sqlite("STOCK_SUMMARY", error))?;
            let name: String = item
                .get(1)
                .map_err(|error| StorageError::sqlite("STOCK_SUMMARY", error))?;
            let quantity: i64 = item
                .get(2)
                .map_err(|error| StorageError::sqlite("STOCK_SUMMARY", error))?;
            let operations: i64 = item
                .get(3)
                .map_err(|error| StorageError::sqlite("STOCK_SUMMARY", error))?;
            if !first {
                output.push(',');
            }
            first = false;
            output.push_str(&format!(
                "{{\"code\":\"{}\",\"quantity\":{},\"operations\":{},\"name_length\":{}}}",
                json_escape(&code),
                quantity,
                operations,
                name.chars().count()
            ));
        }
        output.push_str("]}");
        Ok(output)
    }

    pub fn stock_lookup(
        &self,
        normalized: &str,
        number_type: Option<&str>,
    ) -> Result<Vec<crate::stock::StockOffer>, StorageError> {
        let mut statement = self.reader().prepare("SELECT i.external_id, i.name, i.brand, i.available_qty, n.raw, n.number_type FROM stock_numbers n JOIN stock_items i ON i.id=n.stock_item_id JOIN stock_snapshots s ON s.id=i.snapshot_id AND s.active=1 WHERE n.normalization_version='parts-number-v1' AND n.normalized=?1 AND (?2 IS NULL OR n.number_type=?2) ORDER BY i.external_id, n.raw LIMIT 5001")
            .map_err(|error| StorageError::sqlite("STOCK_LOOKUP", error))?;
        let rows = statement
            .query_map(params![normalized, number_type], |row| {
                Ok(crate::stock::StockOffer {
                    external_id: row.get(0)?,
                    name: row.get(1)?,
                    brand: row.get(2)?,
                    available_qty: row.get(3)?,
                    raw_number: row.get(4)?,
                    number_type: row.get(5)?,
                    sale_price_kop: None,
                })
            })
            .map_err(|error| StorageError::sqlite("STOCK_LOOKUP", error))?;
        let mut result = Vec::new();
        for row in rows {
            result.push(row.map_err(|error| StorageError::sqlite("STOCK_LOOKUP", error))?);
            if result.len() > 5000 {
                return Err(StorageError::new(
                    "STOCK_LOOKUP_LIMIT",
                    "The local result exceeds 5000 rows",
                ));
            }
        }
        Ok(result)
    }

    pub fn stock_source_state(&self) -> Result<StockSourceState, StorageError> {
        let path = self
            .reader()
            .query_row(
                "SELECT value FROM settings WHERE key='stock_canonical_path'",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(|error| StorageError::sqlite("STOCK_CONFIG", error))?;
        let identity = self
            .reader()
            .query_row(
                "SELECT file_identity FROM stock_snapshots WHERE active=1",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(|error| StorageError::sqlite("STOCK_CONFIG", error))?;
        Ok(StockSourceState {
            path,
            has_snapshot: identity.is_some(),
            identity,
        })
    }

    pub fn manual_source_id(&self) -> Result<[u8; 16], StorageError> {
        let id: Vec<u8> = self
            .reader()
            .query_row(
                "SELECT id FROM sources WHERE source_type='MANUAL' ORDER BY supplier, id LIMIT 1",
                [],
                |row| row.get(0),
            )
            .map_err(|error| StorageError::sqlite("MANUAL_SOURCE", error))?;
        id.as_slice()
            .try_into()
            .map_err(|_| StorageError::new("MANUAL_SOURCE", "Invalid manual source UUID"))
    }

    pub fn save_stock_path(&self, path: String) -> Result<(), StorageError> {
        self.transact(move |transaction| {
            transaction.execute("INSERT INTO settings(key, value) VALUES('stock_canonical_path', ?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value, version=settings.version+1", [path])
                .map_err(|error| StorageError::sqlite("STOCK_PATH_SAVE", error))?;
            Ok(())
        })
    }

    pub fn stock_search(
        &self,
        batch: &crate::input::Batch,
        number_type: crate::input::NumberType,
    ) -> Result<StockSearchResult, StorageError> {
        self.stock_search_mode(batch, number_type, false)
    }

    pub fn stock_search_mode(
        &self,
        batch: &crate::input::Batch,
        number_type: crate::input::NumberType,
        include_analogs: bool,
    ) -> Result<StockSearchResult, StorageError> {
        if batch.over_limit() || batch.lines.is_empty() || batch.lines.len() > 100 {
            return Err(StorageError::new(
                "STOCK_BATCH",
                "The local search requires 1..100 valid groups",
            ));
        }
        if !self.stock_source_state()?.has_snapshot {
            return Err(StorageError::new(
                "STOCK_NO_DATA",
                "Нет данных склада; выберите sklad.db",
            ));
        }
        let observed_utc: i64 = self
            .reader()
            .query_row(
                "SELECT read_utc FROM stock_snapshots WHERE active=1",
                [],
                |row| row.get(0),
            )
            .map_err(|error| StorageError::sqlite("STOCK_OBSERVED", error))?;
        let search = new_uuid()?;
        let started = utc_millis()?;
        let mut lines = Vec::with_capacity(batch.lines.len());
        for line in &batch.lines {
            lines.push((
                new_uuid()?,
                line.group_id,
                line.raw.clone(),
                line.normalized.clone(),
                line.quantity,
            ));
        }
        let selected = number_type.as_str();
        let valid_groups = lines.len();
        let mode = if include_analogs {
            "LOCAL_DIRECT_ANALOGS"
        } else {
            "LOCAL"
        };
        self.transact(move |transaction| {
            transaction.execute("INSERT INTO searches(id, search_id, started_utc, ended_utc, mode, overall_limit, deadline_ms, status) VALUES(?1, ?1, ?2, ?2, ?4, ?3, 5000, 'COMPLETED')", params![search.as_slice(), started, valid_groups as i64, mode])
                .map_err(|error| StorageError::sqlite("SEARCH_SAVE", error))?;
            for (request_id, group, raw, normalized, quantity) in lines {
                transaction.execute("INSERT INTO search_requests(id, search_id, request_group_id, raw, normalized, normalization_version, selected_type, requested_qty, state) VALUES(?1, ?2, ?3, ?4, ?5, ?8, ?6, ?7, 'COMPLETED')", params![request_id.as_slice(), search.as_slice(), group.as_slice(), raw, normalized, selected, quantity, crate::input::NORMALIZATION_VERSION])
                    .map_err(|error| StorageError::sqlite("SEARCH_REQUEST_SAVE", error))?;
            }
            Ok(())
        })?;
        let mut cache = std::collections::HashMap::<String, Vec<crate::stock::StockOffer>>::new();
        let mut rows = Vec::new();
        let mut matched_groups = 0usize;
        for line in &batch.lines {
            let before = rows.len();
            let offers = match cache.get(&line.normalized) {
                Some(offers) => offers.clone(),
                None => {
                    let offers = self.stock_lookup(&line.normalized, number_type.filter())?;
                    cache.insert(line.normalized.clone(), offers.clone());
                    offers
                }
            };
            let exact_match = if number_type == crate::input::NumberType::Auto {
                "NUMBER_MATCH_UNKNOWN_TYPE"
            } else {
                "EXACT"
            };
            for offer in &offers {
                if rows.len() == 5000 {
                    return Err(StorageError::new(
                        "STOCK_LOOKUP_LIMIT",
                        "The local result exceeds 5000 rows",
                    ));
                }
                let local_pair = offers.iter().any(|other| {
                    other.external_id != offer.external_id && other.number_type == offer.number_type
                });
                rows.push(StockSearchRow {
                    source_line: line.source_line,
                    group_id: line.group_id,
                    requested_qty: line.quantity,
                    observed_utc,
                    match_type: exact_match.to_string(),
                    analog_provenance: local_pair
                        .then(|| "LOCAL_STOCK: прямое совпадение type+normalized".to_string()),
                    offer: offer.clone(),
                });
            }
            if include_analogs {
                let selected_type = number_type.filter();
                let mut statement = self.reader().prepare(
                    "SELECT target_normalized, target_number_type, target_brand, provenance, basis, hex(id) FROM analog_links WHERE normalization_version='parts-number-v1' AND source_normalized=?1 AND (?2 IS NULL OR source_number_type=?2) AND direction='FROM_TO' ORDER BY target_normalized, target_number_type, observed_utc, id",
                ).map_err(|error| StorageError::sqlite("ANALOG_DIRECT_LOOKUP", error))?;
                let targets = statement
                    .query_map(params![line.normalized, selected_type], |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, Option<String>>(2)?,
                            row.get::<_, String>(3)?,
                            row.get::<_, String>(4)?,
                            row.get::<_, String>(5)?,
                        ))
                    })
                    .map_err(|error| StorageError::sqlite("ANALOG_DIRECT_LOOKUP", error))?;
                let mut targets_result = Vec::new();
                for target in targets {
                    targets_result
                        .push(target.map_err(|error| {
                            StorageError::sqlite("ANALOG_DIRECT_LOOKUP", error)
                        })?);
                }
                drop(statement);
                for (normalized, target_type, target_brand, provenance, basis, relation_id) in
                    targets_result
                {
                    for offer in self.stock_lookup(&normalized, Some(&target_type))? {
                        if target_brand.is_some() && target_brand != offer.brand {
                            continue;
                        }
                        if rows.len() == 5000 {
                            return Err(StorageError::new(
                                "STOCK_LOOKUP_LIMIT",
                                "The local result exceeds 5000 rows",
                            ));
                        }
                        rows.push(StockSearchRow {
                            source_line: line.source_line,
                            group_id: line.group_id,
                            requested_qty: line.quantity,
                            observed_utc,
                            match_type: "DIRECT_ANALOG".to_string(),
                            analog_provenance: Some(format!(
                                "{provenance} {relation_id}; основание: {basis}"
                            )),
                            offer,
                        });
                    }
                }
            }
            if rows.len() > before {
                matched_groups += 1;
            }
        }
        Ok(StockSearchResult {
            rows,
            search_id: search,
            valid_groups,
            matched_groups,
            warning: None,
        })
    }

    pub fn stock_benchmark_keys(&self) -> Result<Vec<String>, StorageError> {
        let mut statement = self.reader().prepare("SELECT DISTINCT n.normalized FROM stock_numbers n JOIN stock_items i ON i.id=n.stock_item_id JOIN stock_snapshots s ON s.id=i.snapshot_id AND s.active=1 ORDER BY n.normalized LIMIT 100")
            .map_err(|error| StorageError::sqlite("BENCH_STOCK_KEYS", error))?;
        let rows = statement
            .query_map([], |row| row.get(0))
            .map_err(|error| StorageError::sqlite("BENCH_STOCK_KEYS", error))?;
        let mut result = Vec::new();
        for row in rows {
            result.push(row.map_err(|error| StorageError::sqlite("BENCH_STOCK_KEYS", error))?);
        }
        Ok(result)
    }

    pub fn history_filter(
        &self,
        kind: &str,
        argument: &str,
        from: i64,
        to: i64,
    ) -> Result<u32, StorageError> {
        let sql = match kind {
            "date" => {
                "SELECT proposal_number, state FROM proposals WHERE created_utc>=?2 AND created_utc<?3 ORDER BY created_utc DESC, id DESC LIMIT 100"
            }
            "number" => {
                "SELECT p.proposal_number, p.state FROM proposal_groups g JOIN proposal_versions v ON v.id=g.version_id JOIN proposals p ON p.active_version_id=v.id WHERE g.normalized=?1 ORDER BY p.created_utc DESC LIMIT 100"
            }
            "client" => {
                "SELECT proposal_number, state FROM proposals WHERE client_name=?1 ORDER BY created_utc DESC LIMIT 100"
            }
            "state" => {
                "SELECT proposal_number, state FROM proposals WHERE state=?1 ORDER BY created_utc DESC LIMIT 100"
            }
            "supplier" => {
                "SELECT p.proposal_number, p.state FROM (SELECT DISTINCT group_id FROM proposal_lines WHERE supplier=?1) l JOIN proposal_groups g ON g.id=l.group_id JOIN proposal_versions v ON v.id=g.version_id JOIN proposals p ON p.id=v.proposal_id AND p.active_version_id=v.id ORDER BY p.created_utc DESC LIMIT 100"
            }
            _ => {
                return Err(StorageError::new(
                    "BENCH_HISTORY_FILTER",
                    "Unknown history filter",
                ));
            }
        };
        let mut statement = self
            .reader()
            .prepare(sql)
            .map_err(|error| StorageError::sqlite("BENCH_HISTORY_QUERY", error))?;
        let mut rows = if kind == "date" {
            statement.query(params![argument, from, to])
        } else {
            statement.query(params![argument])
        }
        .map_err(|error| StorageError::sqlite("BENCH_HISTORY_QUERY", error))?;
        let mut count = 0u32;
        while rows
            .next()
            .map_err(|error| StorageError::sqlite("BENCH_HISTORY_QUERY", error))?
            .is_some()
        {
            count = count.checked_add(1).ok_or_else(|| {
                StorageError::new("BENCH_HISTORY_COUNT", "History result count overflow")
            })?;
        }
        Ok(count)
    }

    pub fn benchmark_counts(&self) -> Result<(i64, i64, i64, i64, i64), StorageError> {
        self.reader().query_row("SELECT (SELECT count(*) FROM stock_items), (SELECT count(*) FROM stock_numbers), (SELECT count(*) FROM proposals), (SELECT count(*) FROM proposal_groups), (SELECT count(*) FROM proposal_lines)", [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)))
            .map_err(|error| StorageError::sqlite("BENCH_COUNTS", error))
    }

    pub fn register_prototype_pdf(
        &self,
        receipt: &crate::pdf::PdfReceipt,
    ) -> Result<(), StorageError> {
        let proposal = new_uuid()?;
        let version = new_uuid()?;
        let export = new_uuid()?;
        let created = utc_millis()?;
        let number = format!("R0-T05-{created}-{}", std::process::id());
        let path = receipt.path.to_string_lossy().into_owned();
        let hash = receipt.sha256;
        self.transact(move |transaction| {
            transaction.execute("INSERT INTO proposals(id, proposal_number, active_version_id, state, created_utc, updated_utc, valid_until_utc, comment) VALUES(?1, ?2, NULL, 'ISSUED', ?3, ?3, ?4, 'Technical R0-T05 PDF fixture')", params![proposal.as_slice(), number, created, created + 86_400_000])
                .map_err(|error| StorageError::sqlite("PDF_REGISTER_PROPOSAL", error))?;
            transaction.execute("INSERT INTO proposal_versions(id, proposal_id, version_number, issued_utc, commercial_snapshot_json) VALUES(?1, ?2, 1, ?3, '{\"prototype\":\"R0-T05\"}')", params![version.as_slice(), proposal.as_slice(), created])
                .map_err(|error| StorageError::sqlite("PDF_REGISTER_VERSION", error))?;
            transaction.execute("UPDATE proposals SET active_version_id=?1 WHERE id=?2", params![version.as_slice(), proposal.as_slice()])
                .map_err(|error| StorageError::sqlite("PDF_REGISTER_ACTIVE", error))?;
            transaction.execute("INSERT INTO export_records(id, version_id, path, sha256, created_utc) VALUES(?1, ?2, ?3, ?4, ?5)", params![export.as_slice(), version.as_slice(), path, hash.as_slice(), created])
                .map_err(|error| StorageError::sqlite("PDF_REGISTER_EXPORT", error))?;
            Ok(())
        })
    }
}

fn open_reader(directory: &DataDirectory) -> Result<Connection, StorageError> {
    let reader = Connection::open_with_flags(
        &directory.database,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|error| StorageError::sqlite("READER_OPEN", error))?;
    configure(&reader, false)?;
    reader
        .execute_batch("PRAGMA query_only = ON")
        .map_err(|error| StorageError::sqlite("READER_QUERY_ONLY", error))?;
    check_integrity(&reader)?;
    Ok(reader)
}

fn delete_staging(transaction: &Transaction, snapshot: [u8; 16]) -> Result<(), StorageError> {
    transaction.execute("DELETE FROM stock_numbers WHERE stock_item_id IN (SELECT id FROM stock_items WHERE snapshot_id=?1)", [snapshot.as_slice()])
        .map_err(|error| StorageError::sqlite("STOCK_CLEANUP_NUMBERS", error))?;
    transaction
        .execute(
            "DELETE FROM stock_items WHERE snapshot_id=?1",
            [snapshot.as_slice()],
        )
        .map_err(|error| StorageError::sqlite("STOCK_CLEANUP_ITEMS", error))?;
    transaction
        .execute(
            "DELETE FROM stock_snapshots WHERE id=?1 AND staging=1",
            [snapshot.as_slice()],
        )
        .map_err(|error| StorageError::sqlite("STOCK_CLEANUP_SNAPSHOT", error))?;
    Ok(())
}

fn recover_connection(connection: &mut Connection) -> Result<u64, StorageError> {
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| StorageError::sqlite("RECOVERY_BEGIN", error))?;
    let changed = transaction
        .execute(
            "UPDATE order_attempts SET state='UNKNOWN' WHERE state IN ('CREATED', 'SUBMITTING')",
            [],
        )
        .map_err(|error| StorageError::sqlite("RECOVERY_ATTEMPT", error))? as u64;
    let staging: Vec<Vec<u8>> = {
        let mut statement = transaction
            .prepare("SELECT id FROM stock_snapshots WHERE staging=1")
            .map_err(|error| StorageError::sqlite("RECOVERY_STAGING", error))?;
        let rows = statement
            .query_map([], |row| row.get(0))
            .map_err(|error| StorageError::sqlite("RECOVERY_STAGING", error))?;
        let mut result = Vec::new();
        for row in rows {
            result.push(row.map_err(|error| StorageError::sqlite("RECOVERY_STAGING", error))?);
        }
        result
    };
    for snapshot in staging {
        let id: [u8; 16] = snapshot
            .as_slice()
            .try_into()
            .map_err(|_| StorageError::new("RECOVERY_STAGING", "Invalid staging UUID"))?;
        delete_staging(&transaction, id)?;
    }
    transaction
        .commit()
        .map_err(|error| StorageError::sqlite("RECOVERY_COMMIT", error))?;
    Ok(changed)
}

fn json_escape(value: &str) -> String {
    let mut result = String::new();
    for character in value.chars() {
        match character {
            '\"' => result.push_str("\\\""),
            '\\' => result.push_str("\\\\"),
            value if value.is_control() => result.push_str(&format!("\\u{:04x}", value as u32)),
            value => result.push(value),
        }
    }
    result
}

fn ensure_defaults(connection: &mut Connection, new_install: bool) -> Result<(), StorageError> {
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| StorageError::sqlite("DEFAULTS_BEGIN", error))?;
    let manual_sources: i64 = transaction
        .query_row(
            "SELECT count(*) FROM sources WHERE source_type='MANUAL'",
            [],
            |row| row.get(0),
        )
        .map_err(|error| StorageError::sqlite("MANUAL_SOURCE_DEFAULT", error))?;
    if manual_sources == 0 {
        let id = new_uuid()?;
        transaction.execute(
            "INSERT INTO sources(id, source_type, supplier, state) VALUES(?1, 'MANUAL', 'Ручной ввод', 'Готово')",
            [id.as_slice()],
        ).map_err(|error| StorageError::sqlite("MANUAL_SOURCE_DEFAULT", error))?;
    }
    crate::sources::seed(&transaction)?;
    if new_install {
        let rules: i64 = transaction
            .query_row("SELECT count(*) FROM price_rules", [], |row| row.get(0))
            .map_err(|error| StorageError::sqlite("FACTORY_RULE_DEFAULT", error))?;
        if rules == 0 {
            let id = new_uuid()?;
            transaction.execute(
                "INSERT INTO price_rules(id, level, from_kop, to_kop, margin_bp, minimum_kop, fixed_kop, round_step_kop) VALUES(?1, 'GLOBAL', 0, NULL, 0, 0, 0, 0)",
                [id.as_slice()],
            ).map_err(|error| StorageError::sqlite("FACTORY_RULE_DEFAULT", error))?;
        }
    }
    transaction
        .commit()
        .map_err(|error| StorageError::sqlite("DEFAULTS_COMMIT", error))
}

fn configure(connection: &Connection, writable: bool) -> Result<(), StorageError> {
    connection
        .execute_batch(
            "PRAGMA foreign_keys = ON; PRAGMA cache_size = -2000; PRAGMA busy_timeout = 250;",
        )
        .map_err(|error| StorageError::sqlite("CONNECTION_CONFIGURE", error))?;
    if writable {
        let mode: String = connection
            .query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))
            .map_err(|error| StorageError::sqlite("JOURNAL_MODE", error))?;
        if !mode.eq_ignore_ascii_case("wal") {
            return Err(StorageError::new(
                "WAL_REQUIRED",
                format!("SQLite selected journal mode {mode}"),
            ));
        }
        connection
            .execute_batch("PRAGMA synchronous = FULL")
            .map_err(|error| StorageError::sqlite("SYNCHRONOUS", error))?;
    }
    Ok(())
}

fn schema_version(connection: &Connection) -> Result<i64, StorageError> {
    connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|error| StorageError::sqlite("SCHEMA_VERSION", error))
}

fn check_integrity(connection: &Connection) -> Result<(), StorageError> {
    let result: String = connection
        .query_row("PRAGMA quick_check", [], |row| row.get(0))
        .map_err(|error| StorageError::sqlite("DATABASE_CORRUPT", error))?;
    if result != "ok" {
        return Err(StorageError::new(
            "DATABASE_CORRUPT",
            "SQLite quick_check rejected the database",
        ));
    }
    let mut statement = connection
        .prepare("PRAGMA foreign_key_check")
        .map_err(|error| StorageError::sqlite("FOREIGN_KEY_CHECK", error))?;
    if statement
        .query([])
        .map_err(|error| StorageError::sqlite("FOREIGN_KEY_CHECK", error))?
        .next()
        .map_err(|error| StorageError::sqlite("FOREIGN_KEY_CHECK", error))?
        .is_some()
    {
        return Err(StorageError::new(
            "FOREIGN_KEY_CHECK",
            "SQLite found a foreign-key violation",
        ));
    }
    Ok(())
}

fn apply_migration(connection: &mut Connection, fault: bool) -> Result<(), StorageError> {
    let version = schema_version(connection)?;
    let rebuilds_lines = version > 0 && version <= 3;
    if rebuilds_lines {
        connection
            .execute_batch("PRAGMA foreign_keys=OFF; PRAGMA legacy_alter_table=ON")
            .map_err(|error| StorageError::sqlite("MIGRATION_REBUILD_PREPARE", error))?;
    }
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| StorageError::sqlite("MIGRATION_BEGIN", error))?;
    if version == 0 {
        let existing_settings: i64 = transaction
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='settings'",
                [],
                |row| row.get(0),
            )
            .map_err(|error| StorageError::sqlite("MIGRATION_INSPECT", error))?;
        if existing_settings == 1 {
            transaction
                .execute_batch("ALTER TABLE settings RENAME TO settings_v0")
                .map_err(|error| StorageError::sqlite("MIGRATION_SETTINGS", error))?;
        }
        transaction
            .execute_batch(include_str!("schema.sql"))
            .map_err(|error| StorageError::sqlite("MIGRATION_SCHEMA", error))?;
        if existing_settings == 1 {
            transaction.execute_batch("INSERT INTO settings(key, value) SELECT key, value FROM settings_v0; DROP TABLE settings_v0").map_err(|error| StorageError::sqlite("MIGRATION_SETTINGS", error))?;
        }
    } else {
        if version == 1 {
            transaction.execute_batch("ALTER TABLE stock_items ADD COLUMN source_item_id INTEGER; ALTER TABLE stock_items ADD COLUMN brand TEXT; ALTER TABLE stock_items ADD COLUMN metadata_json TEXT NOT NULL DEFAULT '{}'; ALTER TABLE stock_numbers ADD COLUMN source_number_id INTEGER; CREATE UNIQUE INDEX stock_source_item ON stock_items(snapshot_id, source_item_id); CREATE INDEX proposal_history_supplier ON proposal_lines(supplier, group_id);")
                .map_err(|error| StorageError::sqlite("MIGRATION_V2", error))?;
            transaction
                .execute(
                    "INSERT INTO schema_migrations(version, applied_utc) VALUES (2, ?1)",
                    [utc_millis()?],
                )
                .map_err(|error| StorageError::sqlite("MIGRATION_V2_RECORD", error))?;
        }
        if version <= 2 {
            transaction
                .execute_batch(include_str!("migration-v3.sql"))
                .map_err(|error| StorageError::sqlite("MIGRATION_V3", error))?;
            transaction
                .execute(
                    "INSERT INTO schema_migrations(version, applied_utc) VALUES (3, ?1)",
                    [utc_millis()?],
                )
                .map_err(|error| StorageError::sqlite("MIGRATION_V3_RECORD", error))?;
        }
        if version <= 3 {
            transaction
                .execute_batch(include_str!("migration-v4.sql"))
                .map_err(|error| StorageError::sqlite("MIGRATION_V4", error))?;
            transaction
                .execute(
                    "INSERT INTO schema_migrations(version, applied_utc) VALUES (4, ?1)",
                    [utc_millis()?],
                )
                .map_err(|error| StorageError::sqlite("MIGRATION_V4_RECORD", error))?;
        }
        if version <= 4 {
            transaction
                .execute_batch(include_str!("migration-v5.sql"))
                .map_err(|error| StorageError::sqlite("MIGRATION_V5", error))?;
        }
    }
    if version == 0 {
        transaction
            .execute_batch(include_str!("migration-v5.sql"))
            .map_err(|error| StorageError::sqlite("MIGRATION_V5", error))?;
    }
    transaction
        .execute_batch(include_str!("commercial-triggers.sql"))
        .map_err(|error| StorageError::sqlite("MIGRATION_COMMERCIAL_TRIGGERS", error))?;
    transaction
        .execute(
            "INSERT INTO schema_migrations(version, applied_utc) VALUES (?1, ?2)",
            params![SCHEMA_VERSION, utc_millis()?],
        )
        .map_err(|error| StorageError::sqlite("MIGRATION_RECORD", error))?;
    transaction
        .execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION}"))
        .map_err(|error| StorageError::sqlite("MIGRATION_VERSION", error))?;
    if fault {
        return Err(StorageError::new(
            "INJECTED_MIGRATION_FAILURE",
            "The transaction will be rolled back",
        ));
    }
    transaction
        .commit()
        .map_err(|error| StorageError::sqlite("MIGRATION_COMMIT", error))?;
    if rebuilds_lines {
        connection
            .execute_batch("PRAGMA legacy_alter_table=OFF; PRAGMA foreign_keys=ON")
            .map_err(|error| StorageError::sqlite("MIGRATION_REBUILD_FINISH", error))?;
    }
    Ok(())
}

pub fn validate_backup(path: &Path, expected_version: i64) -> Result<(), StorageError> {
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|error| StorageError::sqlite("BACKUP_OPEN", error))?;
    configure(&connection, false)?;
    connection
        .execute_batch("PRAGMA query_only = ON")
        .map_err(|error| StorageError::sqlite("BACKUP_READONLY", error))?;
    check_integrity(&connection)?;
    if schema_version(&connection)? != expected_version {
        return Err(StorageError::new(
            "BACKUP_SCHEMA",
            "The backup schema version is not supported",
        ));
    }
    if expected_version == 0 {
        let settings: i64 = connection
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='settings'",
                [],
                |row| row.get(0),
            )
            .map_err(|error| StorageError::sqlite("BACKUP_SCHEMA", error))?;
        if settings != 1 {
            return Err(StorageError::new(
                "BACKUP_SCHEMA",
                "The pre-migration backup lacks settings",
            ));
        }
    } else {
        let required = if expected_version >= 5 {
            MANDATORY_TABLES.len()
        } else {
            23
        };
        for table in MANDATORY_TABLES.iter().take(required) {
            let count: i64 = connection
                .query_row(
                    "SELECT count(*) FROM sqlite_master WHERE type='table' AND name=?1",
                    [table],
                    |row| row.get(0),
                )
                .map_err(|error| StorageError::sqlite("BACKUP_SCHEMA", error))?;
            if count != 1 {
                return Err(StorageError::new(
                    "BACKUP_SCHEMA",
                    format!("Backup table {table} is absent"),
                ));
            }
        }
    }
    Ok(())
}

fn vacuum_into(connection: &Connection, path: &Path) -> Result<(), StorageError> {
    let text = path
        .to_str()
        .ok_or_else(|| StorageError::new("BACKUP_PATH", "Backup paths must be valid Unicode"))?;
    connection
        .execute("VACUUM INTO ?1", [text])
        .map_err(|error| StorageError::sqlite("BACKUP_VACUUM", error))?;
    Ok(())
}

fn create_backup(
    connection: &Connection,
    directory: &DataDirectory,
    available_override: Option<u64>,
) -> Result<PathBuf, StorageError> {
    let estimate = file_size(&directory.database)? + file_size(&wal_path(&directory.database))?;
    let available = match available_override {
        Some(value) => value,
        None => free_space(&directory.backups)?,
    };
    if available < estimate.saturating_add(BACKUP_RESERVE) {
        return Err(StorageError::new(
            "BACKUP_INSUFFICIENT_SPACE",
            "Insufficient space; previous backups were retained",
        ));
    }
    let pending = PendingFile::new(unique_path(
        &directory.backups,
        ".partsprice-backup-",
        ".tmp",
    ));
    vacuum_into(connection, pending.path())
        .and_then(|_| validate_backup(pending.path(), SCHEMA_VERSION))?;
    let destination = unique_path(&directory.backups, "partsprice-backup-", ".db");
    publish_pending(pending, &destination)?;
    rotate_backups(&directory.backups)?;
    Ok(destination)
}

fn backup_paths(directory: &Path) -> Result<Vec<PathBuf>, StorageError> {
    let mut backups = Vec::new();
    for entry in
        fs::read_dir(directory).map_err(|error| StorageError::io("BACKUP_ROTATION", error))?
    {
        let entry = entry.map_err(|error| StorageError::io("BACKUP_ROTATION", error))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with("partsprice-backup-") && name.ends_with(".db") {
            backups.push(entry.path());
        }
    }
    backups.sort_by(|left, right| {
        let left_time = left.metadata().and_then(|value| value.modified()).ok();
        let right_time = right.metadata().and_then(|value| value.modified()).ok();
        right_time.cmp(&left_time).then_with(|| right.cmp(left))
    });
    Ok(backups)
}

fn rotate_backups(directory: &Path) -> Result<(), StorageError> {
    for old in backup_paths(directory)?.into_iter().skip(BACKUP_KEEP) {
        fs::remove_file(old).map_err(|error| StorageError::io("BACKUP_ROTATION", error))?;
    }
    Ok(())
}

fn backup_count(directory: &Path) -> Result<usize, StorageError> {
    let entries =
        fs::read_dir(directory).map_err(|error| StorageError::io("BACKUP_ENUM", error))?;
    let mut count = 0;
    for entry in entries {
        let name = entry
            .map_err(|error| StorageError::io("BACKUP_ENUM", error))?
            .file_name();
        let name = name.to_string_lossy();
        if name.starts_with("partsprice-backup-") && name.ends_with(".db") {
            count += 1;
        }
    }
    Ok(count)
}

fn free_space(path: &Path) -> Result<u64, StorageError> {
    let path = wide(&path.to_string_lossy());
    let mut available = 0u64;
    let mut total = 0u64;
    let mut free = 0u64;
    if unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut available, &mut total, &mut free) } == 0 {
        return Err(StorageError::io(
            "FREE_SPACE",
            std::io::Error::last_os_error(),
        ));
    }
    Ok(available)
}

fn file_size(path: &Path) -> Result<u64, StorageError> {
    match fs::metadata(path) {
        Ok(metadata) => Ok(metadata.len()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(0),
        Err(error) => Err(StorageError::io("FILE_SIZE", error)),
    }
}

fn wal_path(database: &Path) -> PathBuf {
    PathBuf::from(format!("{}-wal", database.to_string_lossy()))
}

fn unique_path(directory: &Path, prefix: &str, extension: &str) -> PathBuf {
    let sequence = FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    directory.join(format!(
        "{prefix}{}-{}-{sequence}{extension}",
        utc_millis().unwrap_or(0),
        std::process::id()
    ))
}

struct PendingFile {
    path: PathBuf,
    armed: bool,
}

impl PendingFile {
    fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }
    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for PendingFile {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn publish_pending(mut pending: PendingFile, destination: &Path) -> Result<(), StorageError> {
    if destination.exists() {
        return Err(StorageError::new(
            "BACKUP_COLLISION",
            "The generated backup name already exists",
        ));
    }
    fs::rename(pending.path(), destination)
        .map_err(|error| StorageError::io("BACKUP_PUBLISH", error))?;
    pending.armed = false;
    OpenOptions::new()
        .read(true)
        .write(true)
        .open(destination)
        .map_err(|error| StorageError::io("BACKUP_SYNC", error))?
        .sync_all()
        .map_err(|error| StorageError::io("BACKUP_SYNC", error))
}

fn remove_abandoned_temp(directory: &DataDirectory) -> Result<(), StorageError> {
    for parent in [&directory.backups, &directory.exports] {
        for entry in
            fs::read_dir(parent).map_err(|error| StorageError::io("RECOVERY_SCAN", error))?
        {
            let path = entry
                .map_err(|error| StorageError::io("RECOVERY_SCAN", error))?
                .path();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if name.starts_with(".partsprice-") && name.ends_with(".tmp") {
                fs::remove_file(path)
                    .map_err(|error| StorageError::io("RECOVERY_CLEANUP", error))?;
            }
        }
    }
    Ok(())
}

pub fn restore_database(directory: &DataDirectory, backup: &Path) -> Result<(), StorageError> {
    validate_backup(backup, SCHEMA_VERSION)?;
    if directory.database.exists() && validate_backup(&directory.database, SCHEMA_VERSION).is_ok() {
        let connection = Connection::open_with_flags(
            &directory.database,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|error| StorageError::sqlite("SAFETY_COPY_OPEN", error))?;
        configure(&connection, false)?;
        let pending = PendingFile::new(unique_path(
            &directory.backups,
            ".partsprice-safety-",
            ".tmp",
        ));
        vacuum_into(&connection, pending.path())?;
        validate_backup(pending.path(), SCHEMA_VERSION)?;
        publish_pending(
            pending,
            &unique_path(&directory.backups, "pre-restore-safety-", ".db"),
        )?;
        drop(connection);
    }
    let mut pending = PendingFile::new(unique_path(
        &directory.backups,
        ".partsprice-restore-",
        ".tmp",
    ));
    fs::copy(backup, pending.path()).map_err(|error| StorageError::io("RESTORE_COPY", error))?;
    OpenOptions::new()
        .write(true)
        .open(pending.path())
        .map_err(|error| StorageError::io("RESTORE_SYNC", error))?
        .sync_all()
        .map_err(|error| StorageError::io("RESTORE_SYNC", error))?;
    validate_backup(pending.path(), SCHEMA_VERSION)?;
    for suffix in ["-wal", "-shm"] {
        let path = PathBuf::from(format!("{}{suffix}", directory.database.to_string_lossy()));
        match fs::remove_file(path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(StorageError::io("RESTORE_WAL_REMOVE", error)),
        }
    }
    let replaced = wide(&directory.database.to_string_lossy());
    let replacement = wide(&pending.path().to_string_lossy());
    let previous = unique_path(&directory.backups, "replaced-database-", ".db");
    let previous_wide = wide(&previous.to_string_lossy());
    if directory.database.exists() {
        if unsafe {
            ReplaceFileW(
                replaced.as_ptr(),
                replacement.as_ptr(),
                previous_wide.as_ptr(),
                BACKUP_WRITE_THROUGH,
                null_mut(),
                null_mut(),
            )
        } == 0
        {
            return Err(StorageError::io(
                "RESTORE_REPLACE",
                std::io::Error::last_os_error(),
            ));
        }
    } else {
        fs::rename(pending.path(), &directory.database)
            .map_err(|error| StorageError::io("RESTORE_REPLACE", error))?;
    }
    pending.disarm();
    Ok(())
}

impl PendingFile {
    fn disarm(&mut self) {
        self.armed = false;
    }
}

#[derive(Clone, Copy)]
pub enum LogEvent {
    StorageCheck,
    BackupRejected,
    MigrationFailed,
    Recovery,
    RotationCheck,
    ProposalTransitionRejected,
    ContactAnonymized,
    HistoryDeleted,
    BackupFailed,
    RestoreComplete,
    DraftRecovered,
}

pub struct DiagnosticLog {
    file: File,
    size: u64,
    current: PathBuf,
    previous: PathBuf,
}

impl DiagnosticLog {
    pub fn open(directory: &DataDirectory) -> Result<Self, StorageError> {
        let current = directory.logs.join("errors.log");
        let previous = directory.logs.join("errors.prev.log");
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&current)
            .map_err(|error| StorageError::io("LOG_OPEN", error))?;
        let size = file
            .metadata()
            .map_err(|error| StorageError::io("LOG_METADATA", error))?
            .len();
        Ok(Self {
            file,
            size,
            current,
            previous,
        })
    }

    pub fn append(&mut self, event: LogEvent) -> Result<(), StorageError> {
        let (code, action) = match event {
            LogEvent::StorageCheck => ("STORAGE_CHECK", "Storage prototype check completed"),
            LogEvent::BackupRejected => (
                "BACKUP_REJECTED",
                "Invalid backup rejected; previous copies retained",
            ),
            LogEvent::MigrationFailed => (
                "MIGRATION_FAILED",
                "Migration failed; transaction rolled back",
            ),
            LogEvent::Recovery => ("RECOVERY", "Local recovery finished"),
            LogEvent::RotationCheck => (
                "ROTATION_CHECK",
                "Current critical error retained after rotation",
            ),
            LogEvent::ProposalTransitionRejected => (
                "PROPOSAL_TRANSITION_REJECTED",
                "A forbidden proposal transition was rejected",
            ),
            LogEvent::ContactAnonymized => (
                "CONTACT_ANONYMIZED",
                "Contact fields were cleared without changing commercial snapshots",
            ),
            LogEvent::HistoryDeleted => (
                "HISTORY_DELETED",
                "Explicitly selected local history was deleted",
            ),
            LogEvent::BackupFailed => (
                "BACKUP_FAILED",
                "Backup failed; working database and previous copies retained",
            ),
            LogEvent::RestoreComplete => (
                "RESTORE_COMPLETE",
                "Verified backup restored with a safety copy",
            ),
            LogEvent::DraftRecovered => (
                "DRAFT_RECOVERED",
                "Recovery snapshot restored without search or network activity",
            ),
        };
        let line = format!("{} {code} {action}\n", utc_millis()?);
        if self.size > 0 && self.size.saturating_add(line.len() as u64) > LOG_LIMIT {
            self.file
                .flush()
                .map_err(|error| StorageError::io("LOG_FLUSH", error))?;
            if self.previous.exists() {
                fs::remove_file(&self.previous)
                    .map_err(|error| StorageError::io("LOG_ROTATION", error))?;
            }
            fs::rename(&self.current, &self.previous)
                .map_err(|error| StorageError::io("LOG_ROTATION", error))?;
            self.file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.current)
                .map_err(|error| StorageError::io("LOG_OPEN", error))?;
            self.size = 0;
        }
        self.file
            .write_all(line.as_bytes())
            .map_err(|error| StorageError::io("LOG_WRITE", error))?;
        self.file
            .flush()
            .map_err(|error| StorageError::io("LOG_FLUSH", error))?;
        self.size += line.len() as u64;
        Ok(())
    }
}

fn corrupt_file(path: &Path) -> Result<(), StorageError> {
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(|error| StorageError::io("TEST_CORRUPT", error))?;
    file.seek(SeekFrom::Start(0))
        .map_err(|error| StorageError::io("TEST_CORRUPT", error))?;
    file.write_all(b"R0T03-DETERMINISTIC-CORRUPTION")
        .map_err(|error| StorageError::io("TEST_CORRUPT", error))?;
    file.sync_all()
        .map_err(|error| StorageError::io("TEST_CORRUPT", error))
}

fn require(condition: bool, code: &'static str, message: &str) -> Result<(), StorageError> {
    if condition {
        Ok(())
    } else {
        Err(StorageError::new(code, message))
    }
}

fn schema_constraints(storage: &Storage) -> Result<(), StorageError> {
    for table in MANDATORY_TABLES {
        let present: i64 = storage
            .reader()
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name=?1",
                [table],
                |row| row.get(0),
            )
            .map_err(|error| StorageError::sqlite("SCHEMA_TABLES", error))?;
        require(
            present == 1,
            "SCHEMA_TABLES",
            "A mandatory table is missing",
        )?;
    }
    let mut statement = storage
        .reader()
        .prepare("PRAGMA table_info('proposal_lines')")
        .map_err(|error| StorageError::sqlite("SCHEMA_MONEY", error))?;
    let columns = statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(1)?, row.get::<_, String>(2)?))
        })
        .map_err(|error| StorageError::sqlite("SCHEMA_MONEY", error))?;
    let mut invalid_money = 0;
    for column in columns {
        let (name, kind) = column.map_err(|error| StorageError::sqlite("SCHEMA_MONEY", error))?;
        if matches!(name.as_str(), "price_kop" | "total_kop") && kind != "INTEGER" {
            invalid_money += 1;
        }
    }
    require(
        invalid_money == 0,
        "SCHEMA_MONEY",
        "Money columns must be INTEGER",
    )?;
    let search = new_uuid()?;
    let request = new_uuid()?;
    let group = new_uuid()?;
    let created = utc_millis()?;
    let zero = search;
    let zero_request = request;
    let zero_group = group;
    let rejected = storage.transact(move |transaction| {
        transaction.execute("INSERT INTO searches(id, search_id, started_utc, mode, overall_limit, deadline_ms, status) VALUES(?1, ?1, ?2, 'LOCAL', 100, 5000, 'RUNNING')", params![zero.as_slice(), created])
            .map_err(|error| StorageError::sqlite("SCHEMA_QTY_SETUP", error))?;
        transaction.execute("INSERT INTO search_requests(id, search_id, request_group_id, raw, normalized, normalization_version, selected_type, requested_qty, state) VALUES(?1, ?2, ?3, 'A', 'a', 'parts-number-v1', 'AUTO', 0, 'VALID')", params![zero_request.as_slice(), zero.as_slice(), zero_group.as_slice()])
            .map_err(|error| StorageError::sqlite("SCHEMA_QTY", error))?;
        Ok(())
    });
    require(
        rejected.is_err(),
        "SCHEMA_QTY",
        "Zero requested quantity was accepted",
    )?;
    let persisted: i64 = storage
        .reader()
        .query_row("SELECT count(*) FROM searches", [], |row| row.get(0))
        .map_err(|error| StorageError::sqlite("SCHEMA_QTY_READ", error))?;
    require(
        persisted == 0,
        "SCHEMA_QTY",
        "Rejected request left its parent",
    )?;

    let source = new_uuid()?;
    let capability = storage.transact(move |transaction| {
        transaction.execute("INSERT INTO sources(id, source_type, supplier, state) VALUES(?1, 'ONLINE_API', 'test', 'NOT_CONFIGURED')", [source.as_slice()])
            .map_err(|error| StorageError::sqlite("SCHEMA_CAPABILITY_SETUP", error))?;
        transaction.execute("INSERT INTO source_capabilities(source_id, capability, enabled) VALUES(?1, 'SEARCH_EXACT', 0)", [source.as_slice()])
            .map_err(|error| StorageError::sqlite("SCHEMA_CAPABILITY", error))?;
        Ok(())
    });
    require(
        capability.is_err(),
        "SCHEMA_CAPABILITY",
        "Unknown capability lacked a reason",
    )?;

    let first = new_uuid()?;
    let second = new_uuid()?;
    storage.transact(move |transaction| {
        transaction.execute("DELETE FROM price_rules", [])
            .map_err(|error| StorageError::sqlite("SCHEMA_PRICE_RESET", error))?;
        for (id, from, to) in [(first, 0, 100), (second, 100, 200)] {
            transaction.execute("INSERT INTO price_rules(id, level, from_kop, to_kop, margin_bp, minimum_kop, fixed_kop, round_step_kop) VALUES(?1, 'GLOBAL', ?2, ?3, 0, 0, 0, 1)", params![id.as_slice(), from, to])
                .map_err(|error| StorageError::sqlite("SCHEMA_PRICE_SETUP", error))?;
        }
        let overlap = transaction.execute("UPDATE price_rules SET from_kop=50 WHERE id=?1", [second.as_slice()]);
        require(overlap.is_err(), "SCHEMA_PRICE_OVERLAP", "Overlapping update was accepted")?;
        transaction.execute("UPDATE price_rules SET from_kop=100 WHERE id=?1", [second.as_slice()])
            .map_err(|error| StorageError::sqlite("SCHEMA_PRICE_UPDATE", error))?;
        Ok(())
    })?;
    Ok(())
}

pub fn self_test(root: &Path) -> Result<String, StorageError> {
    let directory = DataDirectory::create(root)?;
    eprintln!("R0T03 phase: directory");
    let storage = Storage::open(directory.clone())?;
    eprintln!("R0T03 phase: opened");
    let pragmas = storage.pragma_report()?;
    require(
        pragmas.contains("foreign_keys=1")
            && pragmas.contains("journal_mode=wal")
            && pragmas.contains("synchronous=2")
            && pragmas.contains("cache_size=-2000"),
        "PRAGMA_TEST",
        "Connection pragmas differ from the contract",
    )?;
    for version in 0..6i64 {
        storage.transact(move |transaction| {
            transaction.execute("INSERT INTO settings(key, value, version) VALUES(?1, ?2, 1) ON CONFLICT(key) DO UPDATE SET value=excluded.value, version=settings.version+1", params![format!("prototype-{version}"), version.to_string()]).map_err(|error| StorageError::sqlite("WRITE", error))?;
            Ok(())
        })?;
    }
    let rollback = storage.transact(|transaction| {
        transaction
            .execute(
                "INSERT INTO settings(key, value) VALUES('rollback-marker', 'must-not-persist')",
                [],
            )
            .map_err(|error| StorageError::sqlite("WRITE", error))?;
        transaction
            .execute(
                "INSERT INTO settings(key, value) VALUES('prototype-0', 'duplicate')",
                [],
            )
            .map_err(|error| StorageError::sqlite("EXPECTED_CONSTRAINT", error))?;
        Ok(())
    });
    require(
        rollback.is_err(),
        "ROLLBACK_TEST",
        "The expected constraint failure did not occur",
    )?;
    let rollback_count: i64 = storage
        .reader()
        .query_row(
            "SELECT count(*) FROM settings WHERE key='rollback-marker'",
            [],
            |row| row.get(0),
        )
        .map_err(|error| StorageError::sqlite("READ", error))?;
    require(
        rollback_count == 0,
        "ROLLBACK_TEST",
        "A failed transaction persisted data",
    )?;
    require(
        storage.history_page(100)?.is_empty() && storage.history_page(1).is_err(),
        "HISTORY_PAGE_TEST",
        "History pagination bounds are not enforced",
    )?;
    schema_constraints(&storage)?;
    require(
        InstanceGuard::acquire(&directory).is_err(),
        "SECOND_INSTANCE_TEST",
        "A second instance acquired the writer mutex",
    )?;

    storage.writer()?.call(|connection| {
        connection
            .execute_batch("PRAGMA defer_foreign_keys = ON")
            .map_err(|error| StorageError::sqlite("COMMIT_TEST_SETUP", error))
    })?;
    let invalid_id = new_uuid()?;
    let commit_failure = storage.transact(move |transaction| {
        transaction.execute("INSERT INTO stock_items(id, snapshot_id, external_id, name, available_qty) VALUES(?1, ?2, 'invalid-fk', 'rollback', 1)", params![invalid_id.as_slice(), invalid_id.as_slice()]).map_err(|error| StorageError::sqlite("COMMIT_TEST_INSERT", error))?;
        Ok(())
    });
    require(
        commit_failure.is_err_and(|error| error.code == "COMMIT_FAILED"),
        "COMMIT_TEST",
        "The deferred FK commit did not fail",
    )?;
    let invalid_count: i64 = storage
        .reader()
        .query_row(
            "SELECT count(*) FROM stock_items WHERE external_id='invalid-fk'",
            [],
            |row| row.get(0),
        )
        .map_err(|error| StorageError::sqlite("READ", error))?;
    require(
        invalid_count == 0,
        "COMMIT_TEST",
        "A failed commit persisted a row",
    )?;

    let mut active_read = storage
        .reader()
        .prepare("SELECT key, value FROM settings ORDER BY key")
        .map_err(|error| StorageError::sqlite("READ", error))?;
    let mut active_rows = active_read
        .query([])
        .map_err(|error| StorageError::sqlite("READ", error))?;
    require(
        active_rows
            .next()
            .map_err(|error| StorageError::sqlite("READ", error))?
            .is_some(),
        "CONCURRENT_BACKUP_TEST",
        "The test reader is empty",
    )?;
    let mut last_backup = storage.backup_with_available(None)?;
    drop(active_rows);
    drop(active_read);
    for version in 6..12i64 {
        storage.transact(move |transaction| {
            transaction.execute("INSERT INTO settings(key, value) VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![format!("prototype-{}", version % 6), version.to_string()]).map_err(|error| StorageError::sqlite("WRITE", error))?;
            Ok(())
        })?;
        last_backup = storage.backup()?;
    }
    require(
        backup_count(&directory.backups)? == BACKUP_KEEP,
        "BACKUP_ROTATION_TEST",
        "Backup rotation did not retain exactly five copies",
    )?;
    validate_backup(&last_backup, SCHEMA_VERSION)?;
    let original =
        fs::read(&last_backup).map_err(|error| StorageError::io("BACKUP_READ", error))?;
    let corrupt_copy = unique_path(&directory.backups, ".partsprice-corrupt-test-", ".tmp");
    fs::copy(&last_backup, &corrupt_copy)
        .map_err(|error| StorageError::io("BACKUP_COPY", error))?;
    corrupt_file(&corrupt_copy)?;
    require(
        validate_backup(&corrupt_copy, SCHEMA_VERSION).is_err(),
        "CORRUPT_BACKUP_TEST",
        "A corrupted temporary copy passed validation",
    )?;
    fs::remove_file(&corrupt_copy).map_err(|error| StorageError::io("TEST_CLEANUP", error))?;
    require(
        fs::read(&last_backup).map_err(|error| StorageError::io("BACKUP_READ", error))? == original,
        "CORRUPT_BACKUP_TEST",
        "A valid backup was replaced",
    )?;
    let before_full = backup_count(&directory.backups)?;
    require(
        storage
            .backup_with_available(Some(0))
            .is_err_and(|error| error.code == "BACKUP_INSUFFICIENT_SPACE"),
        "DISK_SPACE_TEST",
        "The injected space shortage was not rejected",
    )?;
    require(
        backup_count(&directory.backups)? == before_full,
        "DISK_SPACE_TEST",
        "The space shortage removed old copies",
    )?;
    require(
        DataDirectory::create(Path::new("\\\\localhost\\partsprice-test"))
            .is_err_and(|error| error.code == "NETWORK_DATABASE_REJECTED"),
        "NETWORK_PATH_TEST",
        "A network database path was accepted",
    )?;

    let temp = unique_path(&directory.exports, ".partsprice-abandoned-", ".tmp");
    fs::write(&temp, b"incomplete").map_err(|error| StorageError::io("RECOVERY_TEST", error))?;
    storage.recover()?;
    require(
        !temp.exists(),
        "RECOVERY_TEST",
        "An abandoned temporary export survived recovery",
    )?;
    let settings_before =
        fs::read(&last_backup).map_err(|error| StorageError::io("BACKUP_READ", error))?;
    drop(storage);
    eprintln!("R0T03 phase: storage dropped; checkpoint");
    let checkpoint = Connection::open(&directory.database)
        .map_err(|error| StorageError::sqlite("CORRUPTION_SETUP", error))?;
    let checkpoint_result: (i64, i64, i64) = checkpoint
        .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .map_err(|error| StorageError::sqlite("CORRUPTION_SETUP", error))?;
    require(
        checkpoint_result.0 == 0,
        "CORRUPTION_SETUP",
        "The pre-corruption checkpoint was busy",
    )?;
    let journal_mode: String = checkpoint
        .query_row("PRAGMA journal_mode=DELETE", [], |row| row.get(0))
        .map_err(|error| StorageError::sqlite("CORRUPTION_SETUP", error))?;
    require(
        journal_mode == "delete",
        "CORRUPTION_SETUP",
        "The pre-corruption WAL was not disabled",
    )?;
    checkpoint
        .close()
        .map_err(|(_, error)| StorageError::sqlite("CORRUPTION_SETUP", error))?;
    eprintln!("R0T03 phase: checkpoint complete");
    require(
        validate_backup(&last_backup, SCHEMA_VERSION).is_ok(),
        "BACKUP_FINAL_TEST",
        "The final valid copy failed validation",
    )?;
    require(
        settings_before
            == fs::read(&last_backup).map_err(|error| StorageError::io("BACKUP_READ", error))?,
        "BACKUP_FINAL_TEST",
        "The backup changed while idle",
    )?;
    corrupt_file(&directory.database)?;
    require(
        Storage::open(directory.clone()).is_err(),
        "CORRUPTION_TEST",
        "The corrupted working database was opened",
    )?;
    eprintln!("R0T03 phase: corruption rejected");
    restore_database(&directory, &last_backup)?;
    let restored = Storage::open(directory.clone())?;
    let restored_count: i64 = restored
        .reader()
        .query_row("SELECT count(*) FROM settings", [], |row| row.get(0))
        .map_err(|error| StorageError::sqlite("RESTORE_READ", error))?;
    require(
        restored_count == 6,
        "RESTORE_TEST",
        "The restored database differs from the verified backup",
    )?;
    eprintln!("R0T03 phase: restored");
    drop(restored);
    eprintln!("R0T03 phase: restored dropped");

    let migration_dir = DataDirectory::create(&root.join("migration"))?;
    create_v0(&migration_dir.database)?;
    let migrated = Storage::open(migration_dir.clone())?;
    eprintln!("R0T03 phase: migration opened");
    require(
        schema_version(migrated.reader())? == SCHEMA_VERSION,
        "MIGRATION_TEST",
        "Migration did not advance the schema",
    )?;
    let migrated_value: String = migrated
        .reader()
        .query_row(
            "SELECT value FROM settings WHERE key='legacy-marker'",
            [],
            |row| row.get(0),
        )
        .map_err(|error| StorageError::sqlite("MIGRATION_READ", error))?;
    require(
        migrated_value == "preserved",
        "MIGRATION_TEST",
        "Migration lost existing data",
    )?;
    let pre_migration = migrated
        .directory
        .backups
        .read_dir()
        .map_err(|error| StorageError::io("MIGRATION_BACKUP", error))?
        .count();
    require(
        pre_migration == 1,
        "MIGRATION_TEST",
        "The pre-migration copy is absent",
    )?;
    drop(migrated);
    eprintln!("R0T03 phase: migration dropped");

    let failed_dir = DataDirectory::create(&root.join("failed-migration"))?;
    create_v0(&failed_dir.database)?;
    require(
        Storage::open_inner(failed_dir.clone(), true).is_err(),
        "MIGRATION_FAILURE_TEST",
        "The injected migration error was ignored",
    )?;
    eprintln!("R0T03 phase: failed migration returned");
    let failed =
        Connection::open_with_flags(&failed_dir.database, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|error| StorageError::sqlite("MIGRATION_READ", error))?;
    require(
        schema_version(&failed)? == 0,
        "MIGRATION_FAILURE_TEST",
        "A failed migration changed user_version",
    )?;
    let failed_value: String = failed
        .query_row(
            "SELECT value FROM settings WHERE key='legacy-marker'",
            [],
            |row| row.get(0),
        )
        .map_err(|error| StorageError::sqlite("MIGRATION_READ", error))?;
    require(
        failed_value == "preserved",
        "MIGRATION_FAILURE_TEST",
        "A failed migration changed data",
    )?;
    drop(failed);

    let future_dir = DataDirectory::create(&root.join("future-schema"))?;
    create_v0(&future_dir.database)?;
    let future = Connection::open(&future_dir.database)
        .map_err(|error| StorageError::sqlite("FUTURE_SETUP", error))?;
    future
        .execute_batch("PRAGMA user_version = 999")
        .map_err(|error| StorageError::sqlite("FUTURE_SETUP", error))?;
    drop(future);
    let future_bytes =
        fs::read(&future_dir.database).map_err(|error| StorageError::io("FUTURE_READ", error))?;
    let future = Storage::open(future_dir.clone())?;
    eprintln!("R0T03 phase: future schema opened");
    require(
        future
            .transact(|_| Ok(()))
            .is_err_and(|error| error.code == "SCHEMA_TOO_NEW"),
        "FUTURE_SCHEMA_TEST",
        "A future schema was writable",
    )?;
    drop(future);
    require(
        future_bytes
            == fs::read(&future_dir.database)
                .map_err(|error| StorageError::io("FUTURE_READ", error))?,
        "FUTURE_SCHEMA_TEST",
        "Opening a future schema changed the database",
    )?;

    let log = DiagnosticLog::open(&directory)?;
    eprintln!("R0T03 phase: migrations complete; log test");
    fs::write(
        directory.logs.join("errors.log"),
        vec![b'x'; (LOG_LIMIT - 128) as usize],
    )
    .map_err(|error| StorageError::io("LOG_ROTATION_SETUP", error))?;
    drop(log);
    let mut log = DiagnosticLog::open(&directory)?;
    log.append(LogEvent::StorageCheck)?;
    log.append(LogEvent::BackupRejected)?;
    log.append(LogEvent::MigrationFailed)?;
    log.append(LogEvent::Recovery)?;
    log.append(LogEvent::RotationCheck)?;
    drop(log);
    let current_log = directory.logs.join("errors.log");
    let previous_log = directory.logs.join("errors.prev.log");
    require(
        file_size(&current_log)? <= LOG_LIMIT && file_size(&previous_log)? <= LOG_LIMIT,
        "LOG_ROTATION_TEST",
        "The log limit was exceeded",
    )?;
    let mut current_text = String::new();
    File::open(&current_log)
        .map_err(|error| StorageError::io("LOG_READ", error))?
        .read_to_string(&mut current_text)
        .map_err(|error| StorageError::io("LOG_READ", error))?;
    require(
        current_text.contains("ROTATION_CHECK"),
        "LOG_ROTATION_TEST",
        "The critical event was lost during rotation",
    )?;

    Ok(format!(
        "{{\"status\":\"PASS\",\"schema_version\":5,\"tables\":26,\"pragmas\":\"{pragmas}\",\"rollback\":true,\"schema_constraints\":true,\"commit_failure_rolled_back\":true,\"backup_while_reading\":true,\"backup_rotation\":5,\"corrupt_backup_rejected\":true,\"disk_full_rolled_back\":true,\"second_writer_rejected\":true,\"network_path_rejected\":true,\"migration_pass\":true,\"migration_rollback\":true,\"future_schema_read_only\":true,\"corrupt_database_rejected\":true,\"restore_pass\":true,\"temporary_recovery\":true,\"log_rotation\":true}}"
    ))
}

fn create_v0(path: &Path) -> Result<(), StorageError> {
    let connection =
        Connection::open(path).map_err(|error| StorageError::sqlite("MIGRATION_SETUP", error))?;
    connection.execute_batch("CREATE TABLE settings(key TEXT PRIMARY KEY, value TEXT NOT NULL); INSERT INTO settings VALUES('legacy-marker', 'preserved'); PRAGMA user_version = 0;")
        .map_err(|error| StorageError::sqlite("MIGRATION_SETUP", error))?;
    connection
        .close()
        .map_err(|(_, error)| StorageError::sqlite("MIGRATION_SETUP", error))
}
