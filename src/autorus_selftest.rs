use std::cell::RefCell;
use std::path::Path;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use crate::autorus::BrandCandidate;
use crate::coordinator::{AdapterRequest, Cancellation, Event, NumberQuery};
use crate::db::{DataDirectory, Storage, StorageError};
use crate::input::NumberType;
use crate::offers::{
    AvailabilityStatus, DeliveryUnit, Group, MatchType, Offer, PriceBasis, SourceType,
};
use crate::response::ResponseContext;

fn require(condition: bool, code: &'static str) -> Result<(), StorageError> {
    if condition {
        Ok(())
    } else {
        Err(StorageError::new(
            code,
            "Autorus self-test assertion failed",
        ))
    }
}

fn group(raw: &str, selected_type: NumberType) -> Result<Group, StorageError> {
    let batch = crate::input::parse(&format!("{raw};1"))
        .map_err(|error| StorageError::new("AUTORUS_FIXTURE", error))?;
    let line = &batch.lines[0];
    Ok(Group {
        id: line.group_id,
        source_line: line.source_line,
        raw: line.raw.clone(),
        normalized: line.normalized.clone(),
        selected_type,
        requested_qty: line.quantity,
        stock_issue_state: crate::offers::StockIssueState::None,
    })
}

fn candidate() -> BrandCandidate {
    BrandCandidate {
        brand: "LUK".to_string(),
        part_number: "620316600".to_string(),
        title: Some("Сцепление в сборе".to_string()),
    }
}

fn offer(price: &str, quantity: &str, hours: &str, multiplicity: &str, unit: &str) -> String {
    format!(
        "{{\"price\":{price},\"quantity\":{quantity},\"availableInHours\":{hours},\"multiplicity\":{multiplicity},\"returnable\":true,\"unit\":\"{unit}\",\"priceListUuid\":\"682\",\"warehouse\":\"АВТОРУСЬ Центральный склад\"}}"
    )
}

fn product(offers: &str) -> String {
    format!(
        "{{\"brand\":\"LUK\",\"partNumber\":\"620316600\",\"title\":\"Сцепление в сборе\",\"tax\":22,\"offers\":[{offers}]}}"
    )
}

fn body(offers: &str) -> String {
    format!("{{\"data\":[{}]}}", product(offers))
}

fn parse_offers(
    storage: &Arc<Mutex<Storage>>,
    selected_type: NumberType,
    body: &str,
) -> Result<(Vec<Offer>, crate::coordinator::Completion), String> {
    let group = group("620316600", selected_type).map_err(|error| error.to_string())?;
    let groups = vec![group];
    let queries = vec![NumberQuery::exact(&groups[0])];
    let rules = {
        let storage = storage.lock().map_err(|_| "STORAGE_UNAVAILABLE")?;
        crate::pricing::load_rules(&storage).map_err(|error| error.to_string())?
    };
    let cancel = Cancellation::new();
    let context = ResponseContext {
        search_id: [7; 16],
        source_attempt_id: [9; 16],
        source_id: [8; 16],
        source_name: "АвтоРусь",
        groups: &groups,
        queries: &queries,
        rules: &rules,
        allowed_url_hosts: &[],
        deadline: Instant::now() + Duration::from_secs(5),
        cancel: &cancel,
    };
    let rows = RefCell::new(Vec::new());
    let emit = |batch: Vec<Offer>| rows.borrow_mut().extend(batch);
    let completion =
        crate::autorus::parse_offers(body.as_bytes(), &context, &queries[0], &candidate(), &emit)?;
    Ok((rows.into_inner(), completion))
}

fn brands(_storage: &Arc<Mutex<Storage>>) -> Result<Vec<BrandCandidate>, StorageError> {
    let group = group("620316600", NumberType::Auto)?;
    let groups = vec![group];
    let queries = vec![NumberQuery::exact(&groups[0])];
    let cancel = Cancellation::new();
    let context = ResponseContext {
        search_id: [7; 16],
        source_attempt_id: [9; 16],
        source_id: [8; 16],
        source_name: "АвтоРусь",
        groups: &groups,
        queries: &queries,
        rules: &[],
        allowed_url_hosts: &[],
        deadline: Instant::now() + Duration::from_secs(5),
        cancel: &cancel,
    };
    let body = br#"{"data":[{"brand":"LUK","partNumber":"620316600","partNumberOriginal":"620316600","title":"Clutch"},{"brand":"INA","partNumber":"620316600","partNumberOriginal":"620316600","title":null},{"brand":"OTHER","partNumber":"DIFFERENT","title":"Ignore"},{"brand":"LUK","partNumber":"620316600","title":"Duplicate"}]}"#;
    crate::autorus::parse_brands(body, &context, &queries[0])
        .map_err(|error| StorageError::new("AUTORUS_BRANDS_PARSE", error))
}

fn selection(storage: &Arc<Mutex<Storage>>, request: &AdapterRequest) -> Result<(), StorageError> {
    let adapter = crate::autorus::Autorus::new(Arc::clone(storage), "TEST_ONLY".to_string(), None);
    let cancel = Cancellation::new();
    require(
        adapter
            .choose_brand(request, Vec::new(), &cancel)
            .map_err(|error| StorageError::new("AUTORUS_SELECTION_EMPTY", error))?
            .is_none()
            && adapter
                .choose_brand(request, vec![candidate()], &cancel)
                .map_err(|error| StorageError::new("AUTORUS_SELECTION_UNIQUE", error))?
                == Some(candidate()),
        "AUTORUS_SELECTION_UNIQUE",
    )?;
    let (sender, receiver) = mpsc::channel();
    let adapter =
        crate::autorus::Autorus::new(Arc::clone(storage), "TEST_ONLY".to_string(), Some(sender));
    let request_clone = request.clone();
    let cancel_clone = cancel.clone();
    let handle = thread::spawn(move || {
        adapter.choose_brand(
            &request_clone,
            vec![
                candidate(),
                BrandCandidate {
                    brand: "INA".to_string(),
                    part_number: "620316600".to_string(),
                    title: None,
                },
            ],
            &cancel_clone,
        )
    });
    let event = receiver
        .recv_timeout(Duration::from_secs(1))
        .map_err(|error| StorageError::new("AUTORUS_SELECTION_EVENT", error.to_string()))?;
    match event {
        Event::BrandSelection {
            search_id,
            source_attempt_id,
            options,
            response,
            ..
        } => {
            require(
                search_id == request.search_id
                    && source_attempt_id == request.source_attempt_id
                    && options.len() == 2
                    && options[0].label.contains("LUK")
                    && options[1].label.contains("INA"),
                "AUTORUS_SELECTION_OPTIONS",
            )?;
            response.respond(Some(options[0].id.clone()));
        }
        _ => {
            return Err(StorageError::new(
                "AUTORUS_SELECTION_EVENT",
                "Unexpected event",
            ));
        }
    }
    let selected = handle
        .join()
        .map_err(|_| StorageError::new("AUTORUS_SELECTION_THREAD", "Worker panicked"))?
        .map_err(|error| StorageError::new("AUTORUS_SELECTION_RESULT", error))?;
    require(selected == Some(candidate()), "AUTORUS_SELECTION_RESULT")?;

    let (sender, receiver) = mpsc::channel();
    let adapter =
        crate::autorus::Autorus::new(Arc::clone(storage), "TEST_ONLY".to_string(), Some(sender));
    let request_clone = request.clone();
    let handle = thread::spawn(move || {
        adapter.choose_brand(
            &request_clone,
            vec![
                candidate(),
                BrandCandidate {
                    brand: "INA".to_string(),
                    part_number: "620316600".to_string(),
                    title: None,
                },
            ],
            &Cancellation::new(),
        )
    });
    let event = receiver
        .recv_timeout(Duration::from_secs(1))
        .map_err(|error| StorageError::new("AUTORUS_SELECTION_CANCEL_EVENT", error.to_string()))?;
    if let Event::BrandSelection { response, .. } = event {
        response.respond(None);
    }
    let error = handle
        .join()
        .map_err(|_| StorageError::new("AUTORUS_SELECTION_CANCEL_THREAD", "Worker panicked"))?
        .err()
        .unwrap_or_default();
    require(
        error.contains("SEARCH_CANCELLED"),
        "AUTORUS_SELECTION_CANCEL",
    )
}

pub fn run(root: &Path) -> Result<String, StorageError> {
    let before = crate::http::network_operations();
    let directory = DataDirectory::create(&root.join("autorus-contract"))?;
    let storage = Arc::new(Mutex::new(Storage::open(directory)?));
    let candidates = brands(&storage)?;
    require(
        candidates.len() == 2 && candidates[0].brand == "LUK" && candidates[1].brand == "INA",
        "AUTORUS_BRANDS_FILTER",
    )?;
    let encoded = crate::autorus::brands_body("A\"B\n")
        .map_err(|error| StorageError::new("AUTORUS_JSON_ESCAPE", error))?;
    require(
        encoded == br#"{"partNumber":"A\"B\n"}"#,
        "AUTORUS_JSON_ESCAPE",
    )?;
    let offers_request = crate::autorus::offers_body(&candidate())
        .map_err(|error| StorageError::new("AUTORUS_OFFERS_BODY", error))?;
    require(
        std::str::from_utf8(&offers_request)
            .ok()
            .is_some_and(|body| {
                body.contains("\"brand\":\"LUK\"") && body.contains("\"partNumber\":\"620316600\"")
            }),
        "AUTORUS_OFFERS_BODY",
    )?;

    let valid = body(&format!(
        "{},{}",
        offer("7706.93", "50", "96", "1", "шт."),
        offer("9759", "1", "0", "1", "шт.").replace("682", "10")
    ));
    let (rows, completion) = parse_offers(&storage, NumberType::Auto, &valid)
        .map_err(|error| StorageError::new("AUTORUS_VALID_MAPPING", error))?;
    require(
        rows.len() == 2
            && !completion.incomplete
            && completion.analog_links.is_empty()
            && rows[0].purchase_kop == Some(770_693)
            && rows[1].purchase_kop == Some(975_900)
            && rows[0].currency == "RUB"
            && rows[0].basis == PriceBasis::PerUnit
            && rows[0].availability.status == AvailabilityStatus::InStock
            && rows[0].availability.exact == Some(50)
            && rows[0].delivery.unit == DeliveryUnit::Hours
            && rows[0].delivery.min == Some(96)
            && rows[0].delivery.max == Some(96)
            && rows[0].warehouse_id.as_deref() == Some("682")
            && rows[1].warehouse_id.as_deref() == Some("10")
            && rows[0].supplier_offer_id.is_none()
            && rows[0].match_type == MatchType::NumberMatchUnknownType
            && rows[0].source_type == SourceType::OnlineApi,
        "AUTORUS_VALID_MAPPING",
    )?;
    let (typed, _) = parse_offers(&storage, NumberType::Oem, &valid)
        .map_err(|error| StorageError::new("AUTORUS_TYPED_MAPPING", error))?;
    require(
        typed[0].match_type == MatchType::Exact && typed[0].offered_type == "OEM",
        "AUTORUS_TYPED_MAPPING",
    )?;

    let invalid = [
        body(&offer("1e2", "1", "0", "1", "шт.")),
        body(&offer("10.00", "1.5", "0", "1", "шт.")),
        body(&offer("10.00", "1", "0", "2", "шт.")),
        body(&offer("10.00", "1", "0", "1", "компл.")),
        body(&offer("10.00", "1", "-1", "1", "шт.")),
        body(&offer("10.00", "1", "0", "1", "шт."))
            .replace(",\"warehouse\":\"АВТОРУСЬ Центральный склад\"", ""),
    ];
    for body in &invalid {
        require(
            parse_offers(&storage, NumberType::Auto, body).is_err(),
            "AUTORUS_INVALID_ACCEPTED",
        )?;
    }
    require(
        parse_offers(
            &storage,
            NumberType::Auto,
            &valid.replace("\"tax\":22", "\"tax\":1e2"),
        )
        .is_err()
            && parse_offers(
                &storage,
                NumberType::Auto,
                &valid.replace("{\"data\":", "{\"unexpected\":0,\"data\":"),
            )
            .is_err(),
        "AUTORUS_CHANGED_SCHEMA",
    )?;

    let other = product("")
        .replace("LUK", "INA")
        .replace("Сцепление в сборе", "Other");
    let extra = format!(
        "{{\"data\":[{},{}]}}",
        product(&offer("7706.93", "50", "96", "1", "шт.")),
        other
    );
    let (rows, completion) = parse_offers(&storage, NumberType::Auto, &extra)
        .map_err(|error| StorageError::new("AUTORUS_EXTRA_PRODUCT", error))?;
    require(
        rows.len() == 1
            && rows[0].brand.as_deref() == Some("LUK")
            && completion.incomplete
            && completion
                .reason
                .as_deref()
                .is_some_and(|reason| reason.contains("EXTRA_PRODUCTS")),
        "AUTORUS_EXTRA_PRODUCT",
    )?;
    let (rows, completion) = parse_offers(&storage, NumberType::Auto, "{\"data\":[]}")
        .map_err(|error| StorageError::new("AUTORUS_EMPTY", error))?;
    require(rows.is_empty() && !completion.incomplete, "AUTORUS_EMPTY")?;

    let limited = format!(
        "{{\"data\":[{}]}}",
        vec![product(&offer("7706.93", "50", "96", "1", "шт.")); 100].join(",")
    );
    let (rows, completion) = parse_offers(&storage, NumberType::Auto, &limited)
        .map_err(|error| StorageError::new("AUTORUS_PRODUCT_LIMIT", error))?;
    require(
        rows.len() == 100
            && completion.incomplete
            && completion
                .reason
                .as_deref()
                .is_some_and(|reason| reason.contains("PRODUCT_LIMIT")),
        "AUTORUS_PRODUCT_LIMIT",
    )?;

    let group = group("620316600", NumberType::Auto)?;
    let request = AdapterRequest {
        search_id: [7; 16],
        source_attempt_id: [9; 16],
        source_id: [8; 16],
        queries: vec![NumberQuery::exact(&group)],
        groups: vec![group],
        deadline: Instant::now() + Duration::from_secs(5),
    };
    selection(&storage, &request)?;
    require(
        crate::http::network_operations() == before,
        "AUTORUS_OFFLINE_NETWORK",
    )?;
    Ok(format!(
        "{{\"brands\":true,\"selection\":true,\"mapping\":true,\"invalid_cases\":{},\"product_limit\":100,\"network_calls\":0}}",
        invalid.len()
    ))
}
