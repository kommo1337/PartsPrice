use std::path::{Path, PathBuf};

use crate::db::{DataDirectory, DiagnosticLog, LogEvent, Storage, StorageError};

fn require(condition: bool, code: &'static str, message: &str) -> Result<(), StorageError> {
    if condition {
        Ok(())
    } else {
        Err(StorageError::new(code, message))
    }
}

fn hashes(paths: &[PathBuf]) -> Result<Vec<String>, StorageError> {
    paths
        .iter()
        .map(|path| {
            std::fs::read(path)
                .map(|bytes| crate::sha256::hex(&crate::sha256::digest(&bytes)))
                .map_err(|error| StorageError::new("OPS_BACKUP_HASH", error.to_string()))
        })
        .collect()
}

pub fn run(root: &Path) -> Result<String, StorageError> {
    let network_before = crate::http::network_operations();
    let error_cases = crate::errors::self_test()
        .map_err(|message| StorageError::new("OPS_ERROR_CATALOG", message))?;
    let directory = DataDirectory::create(root)?;
    let storage = Storage::open(directory.clone())?;
    storage.save_setting("organization_details", "durable-before-errors".to_string())?;

    let (staging, _) = storage.stock_begin(
        root.join("missing-sklad.db").to_string_lossy().into_owned(),
        "OPS-STAGING".to_string(),
        1,
        0,
        0,
        [7; 32],
    )?;
    let temporary = directory.exports.join(".partsprice-ops-abandoned.tmp");
    std::fs::write(&temporary, b"incomplete")
        .map_err(|error| StorageError::new("OPS_TEMP_SETUP", error.to_string()))?;
    storage.recover()?;
    let staging_left: i64 = storage
        .reader()
        .query_row(
            "SELECT count(*) FROM stock_snapshots WHERE id=?1 AND staging=1",
            [staging.as_slice()],
            |row| row.get(0),
        )
        .map_err(|error| StorageError::sqlite("OPS_STAGING_CHECK", error))?;
    require(
        staging_left == 0 && !temporary.exists(),
        "OPS_RECOVERY_CLEANUP",
        "Staging or temporary export survived recovery",
    )?;

    let database_before = std::fs::read(&directory.database)
        .map_err(|error| StorageError::new("OPS_DATABASE_READ", error.to_string()))?;
    let pdf_error = match crate::pdf::publish(&crate::pdf::prototype(1), &directory.database) {
        Ok(_) => {
            return Err(StorageError::new(
                "OPS_PDF_ISOLATION",
                "Publishing over the working database unexpectedly succeeded",
            ));
        }
        Err(error) => error,
    };
    require(
        pdf_error.starts_with("PDF_PUBLISH")
            && std::fs::read(&directory.database).ok().as_deref()
                == Some(database_before.as_slice())
            && storage.setting("organization_details")?.as_deref() == Some("durable-before-errors"),
        "OPS_PDF_ISOLATION",
        "PDF failure changed the working database",
    )?;

    storage.backup()?;
    let backups_before = storage.backup_paths()?;
    let hashes_before = hashes(&backups_before)?;
    require(
        storage
            .backup_with_available(Some(0))
            .is_err_and(|error| error.code == "BACKUP_INSUFFICIENT_SPACE"),
        "OPS_DISK_FULL",
        "Injected disk full was accepted",
    )?;
    let backups_after = storage.backup_paths()?;
    require(
        backups_before == backups_after && hashes_before == hashes(&backups_after)?,
        "OPS_BACKUP_ISOLATION",
        "Disk full changed previous backups",
    )?;

    let current = directory.logs.join("errors.log");
    let previous = directory.logs.join("errors.prev.log");
    std::fs::write(&current, vec![b'x'; 1024 * 1024 - 16])
        .map_err(|error| StorageError::new("OPS_LOG_SETUP", error.to_string()))?;
    let mut log = DiagnosticLog::open(&directory)?;
    log.append(LogEvent::RotationCheck)?;
    drop(log);
    let current_text = std::fs::read_to_string(&current)
        .map_err(|error| StorageError::new("OPS_LOG_READ", error.to_string()))?;
    require(
        previous.exists()
            && current_text.contains("ROTATION_CHECK")
            && std::fs::metadata(&current)
                .map_err(|error| StorageError::new("OPS_LOG_METADATA", error.to_string()))?
                .len()
                <= 1024 * 1024
            && std::fs::metadata(&previous)
                .map_err(|error| StorageError::new("OPS_LOG_METADATA", error.to_string()))?
                .len()
                <= 1024 * 1024,
        "OPS_LOG_ROTATION",
        "Log rotation lost the critical event or exceeded 1 MiB",
    )?;

    let diagnostic = crate::security::diagnostic_preview(&storage)?;
    require(
        !diagnostic.contains("durable-before-errors")
            && !diagnostic.contains("sklad.db")
            && !diagnostic.contains("not-retained")
            && diagnostic.contains("[REDACTED]"),
        "OPS_DIAGNOSTIC",
        "Diagnostic preview contains internal values or secrets",
    )?;
    let stock_error = crate::stock::import(&storage, &root.join("missing-sklad.db"), None)
        .expect_err("Missing stock must be rejected");
    let stock_message = crate::errors::present(&stock_error.to_string());
    require(
        stock_message.contains("не нулевой остаток")
            && stock_message.contains("Ручные предложения"),
        "OPS_STOCK_FALLBACK",
        "Missing stock was presented as an empty successful result",
    )?;
    let quick: String = storage
        .reader()
        .query_row("PRAGMA quick_check", [], |row| row.get(0))
        .map_err(|error| StorageError::sqlite("OPS_QUICK_CHECK", error))?;
    require(quick == "ok", "OPS_INTEGRITY", "SQLite quick_check failed")?;
    let network_after = crate::http::network_operations();
    require(
        network_before == 0 && network_after == 0,
        "OPS_NETWORK",
        "Offline error/recovery self-test invoked network transport",
    )?;

    Ok(format!(
        "{{\"status\":\"PASS\",\"schema\":5,\"error_classes\":{error_cases},\"messages_with_action\":{error_cases},\"redaction\":true,\"staging_cleanup\":true,\"temporary_cleanup\":true,\"pdf_failure_preserved\":true,\"backup_disk_full_preserved\":true,\"log_rotation\":true,\"diagnostic_redaction\":true,\"stock_error_not_empty_success\":true,\"quick_check\":\"ok\",\"network_calls\":{network_after},\"external_sources\":\"NOT_APPLICABLE\",\"user_ui\":\"NOT_RUN\",\"benchmark\":\"NOT_RUN\"}}"
    ))
}
