#![windows_subsystem = "windows"]

mod accessibility;
mod analogs;
mod autorus;
mod autorus_selftest;
mod bench;
mod client;
mod coordinator;
mod db;
mod errors;
mod forms;
mod history;
mod http;
mod input;
mod mvp_selftest;
mod numbers;
mod offers;
mod ops_selftest;
mod pdf;
mod pricing;
mod proposals;
mod r2_analogs_selftest;
mod r2_selftest;
mod recovery;
mod response;
mod rossko;
mod rossko_selftest;
mod security;
mod selftest;
mod sha256;
mod sources;
mod stock;
mod ui;
mod win32;

fn run() -> Result<u8, String> {
    let arguments: Vec<_> = std::env::args_os().collect();
    if arguments.get(1).is_some_and(|value| {
        matches!(
            value.to_str(),
            Some(
                "--r0-t07-init"
                    | "--r0-t07-stock"
                    | "--r0-t07-history"
                    | "--r0-t07-cycles"
                    | "--r0-t07-import-cycles"
            )
        )
    }) {
        let command = arguments[1].to_str().unwrap_or_default();
        let expected = if matches!(command, "--r0-t07-stock" | "--r0-t07-import-cycles") {
            4
        } else {
            3
        };
        if arguments.len() != expected {
            return Err("Usage: --r0-t07-init/history/cycles <directory>; --r0-t07-stock <directory> <single|batch>; --r0-t07-import-cycles <sklad.db> <directory>".to_string());
        }
        let root_index = if command == "--r0-t07-import-cycles" {
            3
        } else {
            2
        };
        let directory = db::DataDirectory::create(std::path::Path::new(&arguments[root_index]))
            .map_err(|error| error.to_string())?;
        let storage = db::Storage::open(directory).map_err(|error| error.to_string())?;
        let report = match command {
            "--r0-t07-init" => Ok("{\"status\":\"PASS\",\"schema\":5}".to_string()),
            "--r0-t07-stock" => match arguments[3].to_str() {
                Some("single") => bench::stock(&storage, false),
                Some("batch") => bench::stock(&storage, true),
                _ => return Err("Stock benchmark mode must be single or batch".to_string()),
            },
            "--r0-t07-history" => bench::history(&storage),
            "--r0-t07-cycles" => bench::cycles(&storage),
            "--r0-t07-import-cycles" => {
                for _ in 0..3 {
                    drop(
                        stock::import(&storage, std::path::Path::new(&arguments[2]), None)
                            .map_err(|error| error.to_string())?,
                    );
                }
                storage.stock_summary()
            }
            _ => unreachable!(),
        }
        .map_err(|error| error.to_string())?;
        println!("{report}");
        return Ok(0);
    }
    if arguments
        .get(1)
        .is_some_and(|value| value == "--r2-t02-read")
    {
        if !(3..=5).contains(&arguments.len()) {
            return Err(
                "Usage: PartsPrice.exe --r2-t02-read <https-url> [deadline-ms] [--post-read-only]"
                    .to_string(),
            );
        }
        let url = arguments[2]
            .to_str()
            .ok_or_else(|| "The URL must be Unicode".to_string())?;
        let deadline =
            arguments
                .get(3)
                .and_then(|value| value.to_str())
                .map_or(Ok(5000), |value| {
                    value
                        .parse::<u64>()
                        .map_err(|_| "Deadline must be milliseconds".to_string())
                })?;
        let post = arguments
            .get(4)
            .is_some_and(|value| value == "--post-read-only");
        if arguments.len() == 5 && !post {
            return Err("Unknown read-only option".to_string());
        }
        let (report, success) = http::r2_diagnostic(url, deadline, post);
        println!("{report}");
        return Ok(if success { 0 } else { 2 });
    }
    if arguments
        .get(1)
        .is_some_and(|value| value == "--r2-t06-rossko")
    {
        if arguments.len() != 4 {
            return Err(
                "Usage: PartsPrice.exe --r2-t06-rossko <absolute-test-directory> <number>"
                    .to_string(),
            );
        }
        let directory = db::DataDirectory::create(std::path::Path::new(&arguments[2]))
            .map_err(|error| error.to_string())?;
        let storage = db::Storage::open(directory).map_err(|error| error.to_string())?;
        let number = arguments[3]
            .to_str()
            .ok_or_else(|| "Number must be Unicode".to_string())?;
        println!(
            "{}",
            rossko::verify_read_only(storage, number).map_err(|error| error.to_string())?
        );
        return Ok(0);
    }
    if arguments
        .get(1)
        .is_some_and(|value| value == "--r2-t06-autorus")
    {
        if arguments.len() != 5 {
            return Err(
                "Usage: PartsPrice.exe --r2-t06-autorus <absolute-test-directory> <brand> <number>"
                    .to_string(),
            );
        }
        let directory = db::DataDirectory::create(std::path::Path::new(&arguments[2]))
            .map_err(|error| error.to_string())?;
        let storage = db::Storage::open(directory).map_err(|error| error.to_string())?;
        let brand = arguments[3]
            .to_str()
            .ok_or_else(|| "Brand must be Unicode".to_string())?;
        let number = arguments[4]
            .to_str()
            .ok_or_else(|| "Number must be Unicode".to_string())?;
        println!(
            "{}",
            autorus::verify_read_only(storage, brand, number).map_err(|error| error.to_string())?
        );
        return Ok(0);
    }
    if arguments
        .get(1)
        .is_some_and(|value| value == "--r2-t06-retry")
    {
        if arguments.len() != 3 {
            return Err("Usage: PartsPrice.exe --r2-t06-retry <https-loopback-url>".to_string());
        }
        let url = arguments[2]
            .to_str()
            .ok_or_else(|| "The URL must be Unicode".to_string())?;
        let (report, success) = http::r2_supplier_retry_diagnostic(url, 5000);
        println!("{report}");
        return Ok(if success { 0 } else { 2 });
    }
    if arguments
        .get(1)
        .is_some_and(|value| value == "--r2-t02-cancel")
    {
        if !(3..=4).contains(&arguments.len()) {
            return Err(
                "Usage: PartsPrice.exe --r2-t02-cancel <https-loopback-url> [cancel-after-ms]"
                    .to_string(),
            );
        }
        let url = arguments[2]
            .to_str()
            .ok_or_else(|| "The URL must be Unicode".to_string())?;
        let delay_ms =
            arguments
                .get(3)
                .and_then(|value| value.to_str())
                .map_or(Ok(50), |value| {
                    value
                        .parse::<u64>()
                        .map_err(|_| "Cancel delay must be milliseconds".to_string())
                })?;
        if !(1..=5000).contains(&delay_ms) {
            return Err("Cancel delay must be between 1 and 5000 ms".to_string());
        }
        let (report, cancelled) = http::r2_cancel_diagnostic(url, delay_ms);
        println!("{report}");
        return Ok(if cancelled { 2 } else { 1 });
    }
    if arguments
        .get(1)
        .is_some_and(|value| value == "--r2-t05-ui-prepare")
    {
        if arguments.len() != 3 {
            return Err(
                "Usage: PartsPrice.exe --r2-t05-ui-prepare <absolute-test-directory>".to_string(),
            );
        }
        let directory = db::DataDirectory::create(std::path::Path::new(&arguments[2]))
            .map_err(|error| error.to_string())?;
        let storage = db::Storage::open(directory).map_err(|error| error.to_string())?;
        r2_analogs_selftest::prepare_ui(&storage).map_err(|error| error.to_string())?;
        println!("{{\"status\":\"PASS\",\"fixture\":\"R2-T05\",\"external_supplier_calls\":0}}");
        return Ok(0);
    }
    if arguments.get(1).is_some_and(|value| value == "--r2-t05-ui") {
        if arguments.len() != 3 {
            return Err("Usage: PartsPrice.exe --r2-t05-ui <absolute-test-directory>".to_string());
        }
        let directory = db::DataDirectory::create(std::path::Path::new(&arguments[2]))
            .map_err(|error| error.to_string())?;
        let storage = db::Storage::open(directory).map_err(|error| error.to_string())?;
        r2_analogs_selftest::prepare_ui(&storage).map_err(|error| error.to_string())?;
        ui::run_with_sources(storage, vec![r2_analogs_selftest::ui_source()])
            .map_err(|error| error.to_string())?;
        return Ok(0);
    }
    if arguments.get(1).is_some_and(|value| value == "--r2-t05") {
        if arguments.len() != 3 {
            return Err("Usage: PartsPrice.exe --r2-t05 <absolute-test-directory>".to_string());
        }
        let directory = db::DataDirectory::create(std::path::Path::new(&arguments[2]))
            .map_err(|error| error.to_string())?;
        let storage = db::Storage::open(directory).map_err(|error| error.to_string())?;
        println!(
            "{}",
            r2_analogs_selftest::run(&storage).map_err(|error| error.to_string())?
        );
        return Ok(0);
    }
    if arguments
        .get(1)
        .is_some_and(|value| value == "--r2-t01-t04")
    {
        if arguments.len() != 3 {
            return Err("Usage: PartsPrice.exe --r2-t01-t04 <absolute-test-directory>".to_string());
        }
        println!(
            "{}",
            r2_selftest::run(std::path::Path::new(&arguments[2]))
                .map_err(|error| error.to_string())?
        );
        return Ok(0);
    }
    if arguments
        .get(1)
        .is_some_and(|value| value == "--r2-t02-deadline")
    {
        if arguments.len() != 2 {
            return Err("Usage: PartsPrice.exe --r2-t02-deadline".to_string());
        }
        println!(
            "{}",
            r2_selftest::deadline_report().map_err(|error| error.to_string())?
        );
        return Ok(0);
    }
    if arguments.get(1).is_some_and(|value| value == "--r1-t13") {
        if arguments.len() != 3 {
            return Err("Usage: PartsPrice.exe --r1-t13 <absolute-test-directory>".to_string());
        }
        println!(
            "{}",
            ops_selftest::run(std::path::Path::new(&arguments[2]))
                .map_err(|error| error.to_string())?
        );
        return Ok(0);
    }
    if arguments
        .get(1)
        .is_some_and(|value| value == "--r1-t08-t12")
    {
        if arguments.len() != 4 {
            return Err(
                "Usage: PartsPrice.exe --r1-t08-t12 <sklad.db> <absolute-test-directory>"
                    .to_string(),
            );
        }
        println!(
            "{}",
            mvp_selftest::run(
                std::path::Path::new(&arguments[2]),
                std::path::Path::new(&arguments[3])
            )
            .map_err(|error| error.to_string())?
        );
        return Ok(0);
    }
    if arguments
        .get(1)
        .is_some_and(|value| value == "--r1-t04-t07")
    {
        if arguments.len() != 4 {
            return Err(
                "Usage: PartsPrice.exe --r1-t04-t07 <sklad.db> <absolute-test-directory>"
                    .to_string(),
            );
        }
        println!(
            "{}",
            selftest::run(
                std::path::Path::new(&arguments[2]),
                std::path::Path::new(&arguments[3])
            )
            .map_err(|error| error.to_string())?
        );
        return Ok(0);
    }
    if arguments.get(1).is_some_and(|value| value == "--r1-t01") {
        if arguments.len() != 2 {
            return Err("Usage: PartsPrice.exe --r1-t01".to_string());
        }
        println!("{}", input::self_test()?);
        return Ok(0);
    }
    if arguments
        .get(1)
        .is_some_and(|value| value == "--r1-t03-search")
    {
        if !(arguments.len() == 4 || arguments.len() == 5) {
            return Err("Usage: PartsPrice.exe --r1-t03-search <absolute-test-directory> <number> [AUTO|OEM|ARTICLE|ANALOG|SUPPLIER]".to_string());
        }
        let directory = db::DataDirectory::create(std::path::Path::new(&arguments[2]))
            .map_err(|error| error.to_string())?;
        let storage = db::Storage::open(directory).map_err(|error| error.to_string())?;
        let raw = arguments[3]
            .to_str()
            .ok_or_else(|| "Search number must be Unicode".to_string())?;
        let batch = input::parse(raw)?;
        let number_type = arguments
            .get(4)
            .and_then(|value| value.to_str())
            .unwrap_or("AUTO");
        let number_type = input::NumberType::parse(number_type)
            .ok_or_else(|| "Unknown number type".to_string())?;
        let result = stock::search_with_refresh(&storage, &batch, number_type)
            .map_err(|error| error.to_string())?;
        println!(
            "{{\"status\":\"PASS\",\"rows\":{},\"groups\":{},\"matched_groups\":{},\"fallback\":{}}}",
            result.rows.len(),
            result.valid_groups,
            result.matched_groups,
            result.warning.is_some()
        );
        return Ok(0);
    }
    if arguments.get(1).is_some_and(|value| value == "--r1-t03") {
        if arguments.len() != 4 {
            return Err(
                "Usage: PartsPrice.exe --r1-t03 <sklad.db> <absolute-test-directory>".to_string(),
            );
        }
        println!(
            "{}",
            stock::r1_self_test(
                std::path::Path::new(&arguments[2]),
                std::path::Path::new(&arguments[3])
            )
            .map_err(|error| error.to_string())?
        );
        return Ok(0);
    }
    if arguments.get(1).is_some_and(|value| value == "--r0-t03") {
        let root = arguments.get(2).ok_or_else(|| {
            "Usage: PartsPrice.exe --r0-t03 <absolute-test-directory>".to_string()
        })?;
        let report =
            db::self_test(std::path::Path::new(root)).map_err(|error| error.to_string())?;
        println!("{report}");
        return Ok(0);
    }
    if arguments.get(1).is_some_and(|value| value == "--r0-t04") {
        if arguments.len() < 3 || arguments.len() > 5 {
            return Err(
                "Usage: PartsPrice.exe --r0-t04 <https-url> [deadline-ms] [--test-headers]"
                    .to_string(),
            );
        }
        let url = arguments[2]
            .to_str()
            .ok_or_else(|| "The URL must be valid Unicode".to_string())?;
        let deadline_ms =
            arguments
                .get(3)
                .and_then(|value| value.to_str())
                .map_or(Ok(5000), |value| {
                    value
                        .parse::<u64>()
                        .map_err(|_| "The deadline must be milliseconds".to_string())
                })?;
        if !(50..=60000).contains(&deadline_ms) {
            return Err("The diagnostic deadline must be between 50 and 60000 ms".to_string());
        }
        let test_headers = arguments
            .get(4)
            .is_some_and(|value| value == "--test-headers");
        if arguments.len() == 5 && !test_headers {
            return Err("Unknown transport option".to_string());
        }
        let (report, success) = http::diagnostic(url, deadline_ms, test_headers);
        println!("{report}");
        return Ok(if success { 0 } else { 2 });
    }
    if arguments.get(1).is_some_and(|value| value == "--r0-t05") {
        if !(arguments.len() == 4 || arguments.len() == 5) {
            return Err(
                "Usage: PartsPrice.exe --r0-t05 <absolute-test-directory> <output.pdf> [3|10]"
                    .to_string(),
            );
        }
        let root = std::path::PathBuf::from(&arguments[2]);
        let destination = std::path::PathBuf::from(&arguments[3]);
        let pages = arguments
            .get(4)
            .and_then(|value| value.to_str())
            .unwrap_or("3")
            .parse::<usize>()
            .map_err(|_| "PDF page fixture must be 3 or 10".to_string())?;
        if pages != 3 && pages != 10 {
            return Err("PDF page fixture must be 3 or 10".to_string());
        }
        let directory = db::DataDirectory::create(&root).map_err(|error| error.to_string())?;
        let storage = db::Storage::open(directory).map_err(|error| error.to_string())?;
        let worker = std::thread::Builder::new()
            .name("partsprice-pdf".to_string())
            .spawn(move || pdf::publish(&pdf::prototype(pages), &destination))
            .map_err(|error| error.to_string())?;
        let receipt = worker
            .join()
            .map_err(|_| "PDF_WORKER_PANIC".to_string())??;
        if let Err(error) = storage.register_prototype_pdf(&receipt) {
            let _ = std::fs::remove_file(&receipt.path);
            return Err(error.to_string());
        }
        println!(
            "{{\"status\":\"PASS\",\"path\":\"{}\",\"sha256\":\"{}\",\"size_bytes\":{},\"pages\":{},\"generation_us\":{},\"registered\":true}}",
            receipt.path.to_string_lossy().replace('\\', "\\\\"),
            sha256::hex(&receipt.sha256),
            receipt.size_bytes,
            receipt.pages,
            receipt.generation_us
        );
        return Ok(0);
    }
    if arguments
        .get(1)
        .is_some_and(|value| value == "--r0-t06-report")
    {
        if arguments.len() != 3 {
            return Err(
                "Usage: PartsPrice.exe --r0-t06-report <absolute-test-directory>".to_string(),
            );
        }
        let directory = db::DataDirectory::create(std::path::Path::new(&arguments[2]))
            .map_err(|error| error.to_string())?;
        let storage = db::Storage::open(directory).map_err(|error| error.to_string())?;
        println!(
            "{}",
            storage.stock_summary().map_err(|error| error.to_string())?
        );
        return Ok(0);
    }
    if arguments
        .get(1)
        .is_some_and(|value| value == "--r0-t06-search")
    {
        if !(arguments.len() == 4 || arguments.len() == 5) {
            return Err("Usage: PartsPrice.exe --r0-t06-search <absolute-test-directory> <number> [OEM|ANALOG]".to_string());
        }
        let directory = db::DataDirectory::create(std::path::Path::new(&arguments[2]))
            .map_err(|error| error.to_string())?;
        let storage = db::Storage::open(directory).map_err(|error| error.to_string())?;
        let raw = arguments[3]
            .to_str()
            .ok_or_else(|| "Search number must be Unicode".to_string())?;
        let number_type = arguments.get(4).and_then(|value| value.to_str());
        if number_type.is_some_and(|value| value != "OEM" && value != "ANALOG") {
            return Err("Stock search type must be OEM or ANALOG".to_string());
        }
        let offers = storage
            .stock_lookup(&numbers::normalize(raw)?, number_type)
            .map_err(|error| error.to_string())?;
        println!("status=PASS;count={}", offers.len());
        for mut offer in offers {
            let initial_price = offer.price_label();
            let location_missing = offer.location().is_none();
            let availability = offer.availability_status();
            let supplier_order_eligible = offer.supplier_order_eligible();
            let manual_contract = offer.set_manual_price(12_345).is_ok()
                && offer.price_label() == "123.45 RUB"
                && offer.set_manual_price(-1).is_err()
                && !supplier_order_eligible;
            offer.sale_price_kop = None;
            println!(
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\tname={};brand={};location={};availability={};supplier_order={};initial_price={};manual_contract={}",
                offer.external_id,
                offer.available_qty,
                offer.number_type,
                offer.raw_number,
                offer.price_basis(),
                offer.order_unit(),
                offer.package_item_qty(),
                offer.margin_label(),
                offer.name.chars().count(),
                offer.brand.is_some(),
                location_missing,
                availability,
                supplier_order_eligible,
                initial_price,
                manual_contract
            );
        }
        return Ok(0);
    }
    if arguments.get(1).is_some_and(|value| {
        matches!(
            value.to_str(),
            Some("--r0-t06" | "--r0-t06-replace" | "--r0-t06-crash")
        )
    }) {
        let mode = arguments[1].to_str().unwrap_or_default();
        if arguments.len() != if mode == "--r0-t06-replace" { 5 } else { 4 } {
            return Err("Usage: PartsPrice.exe --r0-t06[-replace|-crash] <sklad.db> <absolute-test-directory> [replacement.db]".to_string());
        }
        let directory = db::DataDirectory::create(std::path::Path::new(&arguments[3]))
            .map_err(|error| error.to_string())?;
        let storage = db::Storage::open(directory).map_err(|error| error.to_string())?;
        let fault = match mode {
            "--r0-t06-crash" => Some(stock::TestFault::Crash),
            "--r0-t06-replace" => Some(stock::TestFault::Replace(std::path::PathBuf::from(
                &arguments[4],
            ))),
            _ => None,
        };
        println!(
            "{}",
            stock::import(&storage, std::path::Path::new(&arguments[2]), fault)
                .map_err(|error| error.to_string())?
        );
        return Ok(0);
    }
    if arguments
        .get(1)
        .is_some_and(|value| value == "--r0-notices")
    {
        if arguments.len() != 2 {
            return Err("Usage: PartsPrice.exe --r0-notices".to_string());
        }
        println!("{}", ui::notices_diagnostic()?);
        return Ok(0);
    }
    if arguments
        .get(1)
        .is_some_and(|value| value == "--r1-ui-smoke")
    {
        if arguments.len() != 3 {
            return Err(
                "Usage: PartsPrice.exe --r1-ui-smoke <absolute-test-directory>".to_string(),
            );
        }
        let directory = db::DataDirectory::create(std::path::Path::new(&arguments[2]))
            .map_err(|error| error.to_string())?;
        let storage = db::Storage::open(directory).map_err(|error| error.to_string())?;
        ui::run(storage, None).map(|()| 0)?;
        return Ok(0);
    }
    let fixture = if arguments.get(1).is_some_and(|value| value == "--r1-ui") {
        if arguments.len() != 3 {
            return Err("Usage: PartsPrice.exe --r1-ui <search|limit>".to_string());
        }
        match arguments[2].to_str() {
            Some("search") => Some(false),
            Some("limit") => Some(true),
            _ => return Err("UI fixture must be search or limit".to_string()),
        }
    } else {
        None
    };
    if arguments.len() != 1 && fixture.is_none() {
        return Err("Unknown diagnostic command".to_string());
    }
    let directory = db::DataDirectory::create(
        &db::DataDirectory::default_path().map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    let storage = match db::Storage::open(directory) {
        Ok(storage) => storage,
        Err(error) if error.code == "SECOND_INSTANCE" => return Ok(0),
        Err(error) => return Err(error.to_string()),
    };
    ui::run(storage, fixture).map(|()| 0)
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(code) => std::process::ExitCode::from(code),
        Err(error) => {
            if std::env::args_os().len() == 1 {
                ui::report_error(&error);
            } else {
                eprintln!("{error}");
            }
            std::process::ExitCode::from(1)
        }
    }
}
