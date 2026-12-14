use std::time::Instant;

use crate::db::{Storage, StorageError};

struct Series {
    warmup_us: Vec<u128>,
    iterations_us: Vec<u128>,
    returned_rows: u64,
}

impl Series {
    fn p95(&self) -> u128 {
        percentile(&self.iterations_us, 95)
    }

    fn max(&self) -> u128 {
        self.iterations_us.iter().copied().max().unwrap_or(0)
    }

    fn json(&self, name: &str) -> String {
        format!(
            "{{\"name\":\"{name}\",\"warmup_us\":{:?},\"iterations_us\":{:?},\"count\":{},\"returned_rows\":{},\"p95_us\":{},\"max_us\":{}}}",
            self.warmup_us,
            self.iterations_us,
            self.iterations_us.len(),
            self.returned_rows,
            self.p95(),
            self.max()
        )
    }
}

fn percentile(values: &[u128], percentile: usize) -> u128 {
    if values.is_empty() {
        return 0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let rank = (sorted.len() * percentile).div_ceil(100);
    sorted[rank.saturating_sub(1).min(sorted.len() - 1)]
}

fn series(
    warmup: usize,
    iterations: usize,
    mut operation: impl FnMut() -> Result<u64, StorageError>,
) -> Result<Series, StorageError> {
    let mut warmup_us = Vec::with_capacity(warmup);
    let mut iterations_us = Vec::with_capacity(iterations);
    let mut returned_rows = 0u64;
    for index in 0..warmup.saturating_add(iterations) {
        let started = Instant::now();
        let rows = operation()?;
        let elapsed = started.elapsed().as_micros();
        if index < warmup {
            warmup_us.push(elapsed);
        } else {
            iterations_us.push(elapsed);
            returned_rows = returned_rows
                .checked_add(rows)
                .ok_or_else(|| StorageError {
                    code: "BENCH_ROWS",
                    message: "Benchmark row counter overflow".to_string(),
                })?;
        }
    }
    Ok(Series {
        warmup_us,
        iterations_us,
        returned_rows,
    })
}

pub fn stock(storage: &Storage, batch: bool) -> Result<String, StorageError> {
    let keys = storage.stock_benchmark_keys()?;
    if keys.len() != 100 {
        return Err(StorageError {
            code: "BENCH_STOCK_KEYS",
            message: format!("Expected 100 fixed stock keys, got {}", keys.len()),
        });
    }
    let mut step = 0usize;
    let result = if batch {
        series(10, 100, || {
            let mut rows = 0u64;
            for key in &keys {
                rows = rows
                    .checked_add(storage.stock_lookup(key, None)?.len() as u64)
                    .ok_or_else(|| StorageError {
                        code: "BENCH_ROWS",
                        message: "Batch row counter overflow".to_string(),
                    })?;
            }
            Ok(rows)
        })?
    } else {
        series(10, 1000, || {
            let key = &keys[step % keys.len()];
            step = step.saturating_add(1);
            Ok(storage.stock_lookup(key, None)?.len() as u64)
        })?
    };
    let limit_pass = if batch {
        result.p95() <= 500_000
    } else {
        result.p95() <= 50_000 && result.max() <= 100_000
    };
    Ok(format!(
        "{{\"status\":\"MEASURED\",\"mode\":\"{}\",\"keys\":100,\"limit_pass\":{limit_pass},\"series\":{}}}",
        if batch { "batch" } else { "single" },
        result.json(if batch { "batch_local" } else { "single_local" })
    ))
}

pub fn history(storage: &Storage) -> Result<String, StorageError> {
    let definitions = [
        ("page", "", 0, 0),
        ("date", "", 1_700_000_000_000, 1_700_050_000_000),
        ("number", "num00042", 0, 0),
        ("client", "Клиент 042", 0, 0),
        ("state", "ISSUED", 0, 0),
        ("supplier", "Поставщик 07", 0, 0),
    ];
    let mut reports = Vec::new();
    let mut all_pass = true;
    for (kind, argument, from, to) in definitions {
        let result = series(10, 100, || {
            if kind == "page" {
                Ok(storage.history_page(100)?.len() as u64)
            } else {
                Ok(storage.history_filter(kind, argument, from, to)? as u64)
            }
        })?;
        all_pass &= result.p95() <= 500_000;
        reports.push(result.json(kind));
    }
    let counts = storage.benchmark_counts()?;
    Ok(format!(
        "{{\"status\":\"MEASURED\",\"limit_pass\":{all_pass},\"counts\":{{\"stock_items\":{},\"stock_numbers\":{},\"proposals\":{},\"groups\":{},\"lines\":{}}},\"series\":[{}]}}",
        counts.0,
        counts.1,
        counts.2,
        counts.3,
        counts.4,
        reports.join(",")
    ))
}

pub fn cycles(storage: &Storage) -> Result<String, StorageError> {
    let mut pdf = Vec::new();
    let mut backups = Vec::new();
    for index in 0..3 {
        let path = storage.directory.exports.join(format!(
            "benchmark-10-page-{}-{index}.pdf",
            std::process::id()
        ));
        let receipt =
            crate::pdf::publish(&crate::pdf::prototype(10), &path).map_err(|message| {
                StorageError {
                    code: "BENCH_PDF",
                    message,
                }
            })?;
        pdf.push(format!(
            "{{\"pages\":{},\"generation_us\":{},\"size_bytes\":{},\"sha256\":\"{}\"}}",
            receipt.pages,
            receipt.generation_us,
            receipt.size_bytes,
            crate::sha256::hex(&receipt.sha256)
        ));
        let started = Instant::now();
        let backup = storage.backup()?;
        backups.push(format!(
            "{{\"elapsed_us\":{},\"size_bytes\":{},\"path\":\"{}\"}}",
            started.elapsed().as_micros(),
            std::fs::metadata(&backup)
                .map_err(|error| StorageError {
                    code: "BENCH_BACKUP_SIZE",
                    message: error.to_string()
                })?
                .len(),
            backup.to_string_lossy().replace('\\', "/")
        ));
    }
    Ok(format!(
        "{{\"status\":\"MEASURED\",\"pdf_cycles\":[{}],\"backup_cycles\":[{}]}}",
        pdf.join(","),
        backups.join(",")
    ))
}
