use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use crate::coordinator::{
    AdapterRequest, Cancellation, Completion, Event, Search, SearchSource, SourceState, View,
};
use crate::db::{DataDirectory, Storage, StorageError, utc_millis};
use crate::offers::{Group, Offer, SourceType};
use crate::response::{CONTRACT, ParseSummary, ResponseContext, WireFormat};
use crate::security::SecretBuffer;
use crate::sources::{CAPABILITIES, Registry};

fn require(condition: bool, code: &'static str) -> Result<(), StorageError> {
    if condition {
        Ok(())
    } else {
        Err(StorageError::new(code, "R2 self-test assertion failed"))
    }
}

pub(crate) fn group() -> Result<Group, StorageError> {
    let batch =
        crate::input::parse("A-1;1").map_err(|error| StorageError::new("R2_FIXTURE", error))?;
    let line = &batch.lines[0];
    Ok(Group {
        id: line.group_id,
        source_line: line.source_line,
        raw: line.raw.clone(),
        normalized: line.normalized.clone(),
        selected_type: crate::input::NumberType::Auto,
        requested_qty: 1,
        stock_issue_state: crate::offers::StockIssueState::None,
    })
}

pub(crate) fn test_offer(request: &AdapterRequest, price: i64) -> Result<Offer, StorageError> {
    let group = request
        .groups
        .first()
        .ok_or_else(|| StorageError::new("R2_FIXTURE", "Missing test group"))?;
    let mut offer = Offer::manual(
        group,
        request.source_id,
        "TEST_ONLY_NOT_A_SUPPLIER".to_string(),
        Some("TEST".to_string()),
        group.raw.clone(),
        if group.selected_type == crate::input::NumberType::Auto {
            "OEM".to_string()
        } else {
            group.selected_type.as_str().to_string()
        },
        "Test only row".to_string(),
        if group.selected_type == crate::input::NumberType::Auto {
            crate::offers::MatchType::NumberMatchUnknownType
        } else {
            crate::offers::MatchType::Exact
        },
        price,
        crate::offers::PriceBasis::PerUnit,
        1,
        crate::offers::Availability::stock(5),
        crate::offers::Delivery::unknown(),
        1,
        1,
        None,
        utc_millis()?,
        None,
        None,
        None,
    )
    .map_err(|error| StorageError::new("R2_FIXTURE", error))?;
    offer.search_id = Some(request.search_id);
    offer.source_attempt_id = request.source_attempt_id;
    offer.source_type = SourceType::OnlineApi;
    offer.in_proposal = false;
    Ok(offer)
}

pub(crate) fn source(
    id: u8,
    counter: Arc<AtomicUsize>,
    adapter: impl Fn(AdapterRequest, Cancellation, &dyn Fn(Vec<Offer>)) -> Result<Completion, String>
    + Send
    + Sync
    + 'static,
) -> SearchSource {
    SearchSource {
        id: [id; 16],
        name: format!("TEST_ONLY_{id}"),
        adapter: Arc::new(
            move |request: AdapterRequest, cancel: Cancellation, emit: &dyn Fn(Vec<Offer>)| {
                counter.fetch_add(1, Ordering::SeqCst);
                adapter(request, cancel, emit)
            },
        ),
        batch_search: false,
        timeout_ms: 5000,
        search_exact: true,
        direct_analogs: true,
        search_analog_number: true,
        credentials_profile: Some(format!("TEST_PROFILE_{id}")),
    }
}

pub(crate) fn drain_until(
    _search: &Search,
    receiver: &mpsc::Receiver<Event>,
    view: &mut View,
    source_ids: &[[u8; 16]],
    timeout: Duration,
) -> Result<(), StorageError> {
    let deadline = Instant::now() + timeout;
    loop {
        if source_ids.iter().all(|id| {
            view.attempts.contains_key(id)
                && view
                    .states
                    .get(id)
                    .is_some_and(|(state, _)| state.terminal())
        }) {
            return Ok(());
        }
        match receiver.recv_timeout(Duration::from_millis(25)) {
            Ok(event) => {
                view.apply(event);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(StorageError::new(
                    "R2_COORDINATOR_DISCONNECTED",
                    format!("{:?}", view.states),
                ));
            }
        }
        require(Instant::now() < deadline, "R2_COORDINATOR_TIMEOUT")?;
    }
}

fn coordinator(storage: &Storage) -> Result<String, StorageError> {
    let groups = vec![group()?, group()?];
    let fast_calls = Arc::new(AtomicUsize::new(0));
    let slow_calls = Arc::new(AtomicUsize::new(0));
    let fast = source(1, fast_calls, |request, _, emit| {
        emit(vec![
            test_offer(&request, 100).map_err(|error| error.to_string())?,
        ]);
        Ok(Completion::default())
    });
    let slow = source(2, slow_calls, |request, cancel, emit| {
        cancel.wait(Duration::from_millis(200), request.deadline)?;
        emit(vec![
            test_offer(&request, 200).map_err(|error| error.to_string())?,
        ]);
        Ok(Completion::default())
    });
    let (sender, receiver) = mpsc::channel();
    let mut search = Search::start(groups, vec![fast, slow], 5000, sender)
        .map_err(|error| StorageError::new("R2_COORDINATOR", error))?;
    let mut view = View::default();
    view.begin(search.id);
    let mut completion_order = Vec::new();
    while completion_order.len() < 2 {
        let event = receiver.recv_timeout(Duration::from_secs(2)).map_err(|_| {
            StorageError::new("R2_PROGRESSIVE_TIMEOUT", "Missing progressive completion")
        })?;
        if let Event::Complete { source_id, .. } = &event {
            completion_order.push(*source_id);
        }
        view.apply(event);
    }
    require(
        completion_order == vec![[1; 16], [2; 16]],
        "R2_PROGRESSIVE_ORDER",
    )?;
    let fast_complete = view.states.get(&[1; 16]).map(|state| state.0);
    require(
        fast_complete == Some(SourceState::Ready),
        "R2_PROGRESSIVE_FAST",
    )?;
    require(
        view.states.get(&[2; 16]).map(|state| state.0) == Some(SourceState::Ready),
        "R2_PROGRESSIVE_SLOW",
    )?;
    require(
        view.rows.len() == 4 && search.max_per_source() == 1 && search.progress().2 <= 4,
        "R2_QUEUE_LIMIT",
    )?;
    require(
        view.attempts[&[1; 16]] != view.attempts[&[2; 16]],
        "R2_ATTEMPT_ID",
    )?;
    search.shutdown();

    let many = source(6, Arc::new(AtomicUsize::new(0)), |request, cancel, emit| {
        let mut rows = Vec::with_capacity(5000);
        for index in 0..5000usize {
            let mut offer =
                test_offer(&request, 100 + index as i64).map_err(|error| error.to_string())?;
            offer.supplier_offer_id = Some(format!("TEST-OFFER-{index}"));
            rows.push(offer);
            if index == 99 {
                emit(std::mem::take(&mut rows));
                cancel.wait(Duration::from_millis(100), request.deadline)?;
                rows = Vec::with_capacity(4900);
            }
        }
        emit(rows);
        Ok(Completion::default())
    });
    let (sender, receiver) = mpsc::channel();
    let mut large = Search::start(vec![group()?], vec![many], 5000, sender)
        .map_err(|error| StorageError::new("R2_PROGRESSIVE_5000", error))?;
    let mut large_view = View::default();
    large_view.begin(large.id);
    loop {
        let event = receiver
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| StorageError::new("R2_PROGRESSIVE_5000", "Missing first batch"))?;
        let first_batch = matches!(&event, Event::Rows { .. });
        large_view.apply(event);
        if first_batch {
            large_view.rows[0].primary = true;
            break;
        }
    }
    drain_until(
        &large,
        &receiver,
        &mut large_view,
        &[[6; 16]],
        Duration::from_secs(4),
    )?;
    large.shutdown();
    require(
        large_view.rows.len() == 5000
            && large_view.rows[0].primary
            && large_view.counts[&[6; 16]] == 5000,
        "R2_PROGRESSIVE_5000",
    )?;
    eprintln!("R2 coordinator: progressive PASS");

    let sources: Vec<_> = (10u8..16)
        .map(|id| {
            source(id, Arc::new(AtomicUsize::new(0)), |request, cancel, _| {
                cancel.wait(Duration::from_millis(100), request.deadline)?;
                Ok(Completion::default())
            })
        })
        .collect();
    let duplicate = sources[0].clone();
    let mut invalid_timeout = sources[0].clone();
    invalid_timeout.timeout_ms = 0;
    let (sender, receiver) = mpsc::channel();
    let mut limited = Search::start(vec![group()?], sources, 5000, sender)
        .map_err(|error| StorageError::new("R2_QUEUE_LIMIT", error))?;
    let mut limited_view = View::default();
    limited_view.begin(limited.id);
    drain_until(
        &limited,
        &receiver,
        &mut limited_view,
        &[[10; 16], [11; 16], [12; 16], [13; 16], [14; 16], [15; 16]],
        Duration::from_secs(3),
    )?;
    require(
        limited.progress().2 <= 4 && limited.max_per_source() == 1,
        "R2_QUEUE_LIMIT",
    )?;
    limited.shutdown();
    let (sender, _) = mpsc::channel();
    require(
        Search::start(
            vec![group()?],
            vec![duplicate.clone(), duplicate],
            5000,
            sender,
        )
        .is_err(),
        "R2_DUPLICATE_SOURCE",
    )?;
    let (sender, _) = mpsc::channel();
    require(
        Search::start(vec![group()?], vec![invalid_timeout], 5000, sender).is_err(),
        "R2_SOURCE_TIMEOUT_RANGE",
    )?;

    let calls = Arc::new(AtomicUsize::new(0));
    let adapter = source(3, calls, |request, cancel, emit| {
        emit(vec![
            test_offer(&request, 300).map_err(|error| error.to_string())?,
        ]);
        cancel.wait(Duration::from_millis(200), request.deadline)?;
        emit(vec![
            test_offer(&request, 301).map_err(|error| error.to_string())?,
        ]);
        Ok(Completion::default())
    });
    let (sender, receiver) = mpsc::channel();
    let mut old = Search::start(vec![group()?], vec![adapter.clone()], 5000, sender)
        .map_err(|error| StorageError::new("R2_COORDINATOR", error))?;
    let mut old_view = View::default();
    old_view.begin(old.id);
    let mut cancelled = false;
    let deadline = Instant::now() + Duration::from_secs(2);
    while !cancelled {
        let event = receiver
            .recv_timeout(Duration::from_millis(100))
            .map_err(|_| StorageError::new("R2_CANCEL_TIMEOUT", "No rows before cancel"))?;
        old_view.apply(event);
        if !old_view.rows.is_empty() {
            old.cancel();
            cancelled = true;
        }
        require(Instant::now() < deadline, "R2_CANCEL_TIMEOUT")?;
    }
    old.shutdown();
    require(old_view.rows.len() == 1, "R2_CANCEL_LATE_ROW")?;
    let stale = Event::Rows {
        search_id: old.id,
        source_id: [3; 16],
        source_attempt_id: old_view.attempts[&[3; 16]],
        rows: old_view.rows.clone(),
    };
    let (sender, _receiver) = mpsc::channel();
    let mut current = Search::start(vec![group()?], vec![adapter], 5000, sender)
        .map_err(|error| StorageError::new("R2_COORDINATOR", error))?;
    let mut current_view = View::default();
    current_view.begin(current.id);
    require(
        !current_view.apply(stale) && current_view.rows.is_empty(),
        "R2_STALE_SEARCH",
    )?;
    let before_drafts: i64 = storage
        .reader()
        .query_row("SELECT count(*) FROM drafts", [], |row| row.get(0))
        .map_err(|error| StorageError::sqlite("R2_DRAFT_READ", error))?;
    current.cancel();
    current.shutdown();
    let after_drafts: i64 = storage
        .reader()
        .query_row("SELECT count(*) FROM drafts", [], |row| row.get(0))
        .map_err(|error| StorageError::sqlite("R2_DRAFT_READ", error))?;
    require(before_drafts == after_drafts, "R2_DRAFT_ISOLATION")?;
    eprintln!("R2 coordinator: cancel/late callback PASS");

    let first_calls = Arc::new(AtomicUsize::new(0));
    let second_calls = Arc::new(AtomicUsize::new(0));
    let retry_source = source(4, first_calls.clone(), |request, _, emit| {
        emit(vec![
            test_offer(&request, 400).map_err(|error| error.to_string())?,
        ]);
        Err("TEMPORARY_NETWORK: test only failure".to_string())
    });
    let other = source(5, second_calls.clone(), |_, _, _| Ok(Completion::default()));
    let (sender, receiver) = mpsc::channel();
    let mut search = Search::start(
        vec![group()?],
        vec![retry_source.clone(), other],
        5000,
        sender,
    )
    .map_err(|error| StorageError::new("R2_COORDINATOR", error))?;
    let mut view = View::default();
    view.begin(search.id);
    drain_until(
        &search,
        &receiver,
        &mut view,
        &[[4; 16], [5; 16]],
        Duration::from_secs(2),
    )?;
    let failed = view.attempts[&[4; 16]];
    view.rows[0].primary = true;
    view.rows[0].in_proposal = true;
    view.retry([4; 16], failed)
        .map_err(|error| StorageError::new("R2_RETRY", error))?;
    let next = search
        .retry(retry_source, failed)
        .map_err(|error| StorageError::new("R2_RETRY", error))?;
    drain_until(
        &search,
        &receiver,
        &mut view,
        &[[4; 16]],
        Duration::from_secs(2),
    )?;
    search.shutdown();
    require(
        next != failed
            && view.previous.len() == 1
            && view.previous[0].primary
            && view.previous[0]
                .diagnostic
                .as_deref()
                .is_some_and(|value| value.starts_with("Прежняя попытка")),
        "R2_RETRY_PREVIOUS",
    )?;
    require(
        view.states[&[4; 16]].0 == SourceState::Unavailable
            && view.rows.len() == 1
            && view.rows[0].source_attempt_id == next
            && view.previous[0].source_attempt_id == failed,
        "R2_RETRY_ISOLATED",
    )?;
    let stale_retry = Event::Rows {
        search_id: search.id,
        source_id: [4; 16],
        source_attempt_id: failed,
        rows: view.previous.clone(),
    };
    require(!view.apply(stale_retry), "R2_RETRY_LATE_CALLBACK")?;
    let after = search.progress();
    require(after.2 <= 4, "R2_WORKER_LIMIT")?;
    require(
        first_calls.load(Ordering::SeqCst) == 2 && second_calls.load(Ordering::SeqCst) == 1,
        "R2_RETRY_CALL_COUNT",
    )?;
    Ok("{\"progressive\":true,\"five_thousand_rows\":true,\"max_workers\":4,\"one_per_source\":true,\"late_callback_rejected\":true,\"draft_unchanged\":true,\"retry_attempt_new\":true,\"selection_preserved\":true}".to_string())
}

fn deadline_tests() -> Result<String, StorageError> {
    let mut elapsed = Vec::new();
    for _stage in ["DNS", "CONNECT", "SEND", "RECEIVE", "PARSE"] {
        let started = Instant::now();
        let deadline = started + Duration::from_millis(60);
        let error = Cancellation::new().wait(Duration::from_millis(90), deadline);
        require(
            error.is_err_and(|error| error.contains("DEADLINE_EXCEEDED")),
            "R2_STAGE_DEADLINE",
        )?;
        let duration = started.elapsed().as_millis();
        require((50..1000).contains(&duration), "R2_STAGE_ELAPSED")?;
        elapsed.push(duration);
    }
    let started = Instant::now();
    let deadline = started + Duration::from_millis(120);
    let cancel = Cancellation::new();
    cancel
        .wait(Duration::from_millis(40), deadline)
        .map_err(|error| StorageError::new("R2_COMBINED_DEADLINE", error))?;
    cancel
        .wait(Duration::from_millis(40), deadline)
        .map_err(|error| StorageError::new("R2_COMBINED_DEADLINE", error))?;
    require(
        cancel
            .wait(Duration::from_millis(40), deadline)
            .is_err_and(|error| error.contains("DEADLINE_EXCEEDED")),
        "R2_COMBINED_DEADLINE",
    )?;
    let combined = started.elapsed().as_millis();
    require((100..1000).contains(&combined), "R2_COMBINED_ELAPSED")?;
    let cancel = Cancellation::new();
    cancel.cancel();
    require(
        cancel
            .wait(
                Duration::from_secs(5),
                Instant::now() + Duration::from_secs(5),
            )
            .is_err(),
        "R2_CANCEL_SLEEP",
    )?;
    Ok(format!(
        "{{\"stage_elapsed_ms\":{:?},\"combined_elapsed_ms\":{combined},\"monotonic\":true,\"cancel_wait\":true}}",
        elapsed
    ))
}

pub(crate) fn fixture(search_id: [u8; 16], price: &str, currency: &str) -> String {
    format!(
        "{{\"schema\":\"{CONTRACT}\",\"search_id\":\"{}\",\"incomplete\":false,\"offers\":[{{\"brand\":\"Toyota\",\"offered_raw\":\"A-1\",\"offered_type\":\"OEM\",\"name\":\"Фильтр\",\"match_type\":\"NUMBER_MATCH_UNKNOWN_TYPE\",\"price\":\"{price}\",\"currency\":\"{currency}\",\"basis\":\"PER_UNIT\",\"package_item_qty\":1,\"availability\":\">10\",\"delivery_unit\":\"CALENDAR_DAYS\",\"delivery_min\":1,\"delivery_max\":3,\"delivery_raw\":\"1-3 дня\",\"moq\":1,\"step\":1,\"observed_utc\":1797196800000,\"offer_id\":\"TEST-ID\",\"warehouse\":null,\"external_url\":null,\"observed_raw\":\"test\",\"expires_utc\":null,\"maximum_qty\":null}}]}}",
        crate::sha256::hex(&search_id)
    )
}

pub(crate) fn parse_one(
    bytes: &[u8],
    format: WireFormat,
    group: &Group,
    search_id: [u8; 16],
    rules: &[crate::pricing::PriceRule],
) -> Result<(Vec<Offer>, ParseSummary), String> {
    let cancel = Cancellation::new();
    let queries = [crate::coordinator::NumberQuery::exact(group)];
    let context = ResponseContext {
        search_id,
        source_attempt_id: [9; 16],
        source_id: [8; 16],
        source_name: "TEST_ONLY_ENVELOPE",
        groups: std::slice::from_ref(group),
        queries: &queries,
        rules,
        allowed_url_hosts: &["localhost"],
        deadline: crate::response::deadline_from_now(5000)?,
        cancel: &cancel,
    };
    let mut rows = Vec::new();
    let summary = crate::response::parse(bytes, format, &context, &mut |mut batch| {
        rows.append(&mut batch);
        Ok(())
    })?;
    Ok((rows, summary))
}

fn parsers(storage: &Storage) -> Result<String, StorageError> {
    let group = group()?;
    let search_id = [7; 16];
    let rules = crate::pricing::load_rules(storage)?;
    let valid = fixture(search_id, "12.34", "RUB");
    let (rows, summary) = parse_one(
        valid.as_bytes(),
        WireFormat::Json,
        &group,
        search_id,
        &rules,
    )
    .map_err(|error| StorageError::new("R2_JSON_VALID", error))?;
    require(
        rows.len() == 1 && summary.accepted == 1 && !summary.incomplete,
        "R2_JSON_VALID",
    )?;
    let row = &rows[0];
    require(
        row.purchase_kop == Some(1234) && row.sale_price_kop == Some(1234) && row.name == "Фильтр",
        "R2_MONEY_LEXICAL",
    )?;
    require(
        row.availability.exact.is_none()
            && row.availability.lower_bound == Some(11)
            && row.delivery.min == Some(1)
            && row.delivery.max == Some(3),
        "R2_COMMERCIAL_FIELDS",
    )?;
    require(
        row.search_id == Some(search_id) && row.source_attempt_id == [9; 16],
        "R2_RESPONSE_IDENTITY",
    )?;

    let (zero, _) = parse_one(
        fixture(search_id, "0.00", "RUB").as_bytes(),
        WireFormat::Json,
        &group,
        search_id,
        &rules,
    )
    .map_err(|error| StorageError::new("R2_ZERO_PURCHASE", error))?;
    require(
        zero.len() == 1
            && zero[0].sale_price_kop.is_none()
            && !zero[0].api_order_eligible()
            && zero[0]
                .diagnostic
                .as_deref()
                .is_some_and(|value| value.contains("ZERO_PURCHASE")),
        "R2_ZERO_PURCHASE",
    )?;
    let unknown_basis = valid.replace("\"basis\":\"PER_UNIT\"", "\"basis\":\"UNKNOWN\"");
    let (unknown, _) = parse_one(
        unknown_basis.as_bytes(),
        WireFormat::Json,
        &group,
        search_id,
        &rules,
    )
    .map_err(|error| StorageError::new("R2_UNKNOWN_BASIS", error))?;
    require(
        unknown.len() == 1
            && !unknown[0].api_order_eligible()
            && unknown[0]
                .diagnostic
                .as_deref()
                .is_some_and(|value| value.contains("UNKNOWN_BASIS")),
        "R2_UNKNOWN_BASIS",
    )?;
    let redacted = valid.replace("\"observed_raw\":\"test\",", "\"observed_raw\":\"test\",\"diagnostic\":\"email=person@example.invalid; token=R2-TEST-SECRET\",");
    let (redacted, _) = parse_one(
        redacted.as_bytes(),
        WireFormat::Json,
        &group,
        search_id,
        &rules,
    )
    .map_err(|error| StorageError::new("R2_REDACTED_ROW", error))?;
    require(
        redacted[0].diagnostic.as_ref().is_some_and(|value| {
            !value.contains("person@example.invalid")
                && !value.contains("R2-TEST-SECRET")
                && value.len() <= 4096
        }),
        "R2_REDACTED_ROW",
    )?;

    for (token, code) in [
        ("1e2", "R2_MONEY_EXPONENT"),
        ("-1", "R2_MONEY_NEGATIVE"),
        ("999999999999999999999999999999", "R2_MONEY_OVERFLOW"),
        ("1000000000.00", "R2_MONEY_RANGE"),
    ] {
        let (rows, summary) = parse_one(
            fixture(search_id, token, "RUB").as_bytes(),
            WireFormat::Json,
            &group,
            search_id,
            &rules,
        )
        .map_err(|error| StorageError::new(code, error))?;
        require(
            rows.is_empty() && summary.rejected == 1 && summary.diagnostic.is_some(),
            code,
        )?;
    }
    let (rows, summary) = parse_one(
        fixture(search_id, "1.00", "USD").as_bytes(),
        WireFormat::Json,
        &group,
        search_id,
        &rules,
    )
    .map_err(|error| StorageError::new("R2_CURRENCY", error))?;
    require(rows.is_empty() && summary.rejected == 1, "R2_CURRENCY")?;
    let wrong = valid.replace(
        &crate::sha256::hex(&search_id),
        &crate::sha256::hex(&[6; 16]),
    );
    require(
        parse_one(
            wrong.as_bytes(),
            WireFormat::Json,
            &group,
            search_id,
            &rules,
        )
        .is_err_and(|error| error.contains("RESPONSE_SEARCH_MISMATCH")),
        "R2_WRONG_SEARCH",
    )?;
    let changed = valid.replace(CONTRACT, "changed-v2");
    require(
        parse_one(
            changed.as_bytes(),
            WireFormat::Json,
            &group,
            search_id,
            &rules,
        )
        .is_err_and(|error| error.contains("RESPONSE_SCHEMA")),
        "R2_CHANGED_SCHEMA",
    )?;
    let missing = valid.replace("\"name\":\"Фильтр\",", "");
    let (_, summary) = parse_one(
        missing.as_bytes(),
        WireFormat::Json,
        &group,
        search_id,
        &rules,
    )
    .map_err(|error| StorageError::new("R2_REQUIRED", error))?;
    require(summary.rejected == 1 && summary.incomplete, "R2_REQUIRED")?;

    let mut offers = Vec::new();
    for availability in ["0", "5", "мало", ">10", ""] {
        let item = fixture(search_id, "0.01", "RUB");
        let item = item.replace("\">10\"", &format!("\"{availability}\""));
        let (rows, _) = parse_one(item.as_bytes(), WireFormat::Json, &group, search_id, &rules)
            .map_err(|error| StorageError::new("R2_AVAILABILITY", error))?;
        offers.push(
            rows.into_iter().next().ok_or_else(|| {
                StorageError::new("R2_AVAILABILITY", "Missing availability fixture")
            })?,
        );
    }
    require(
        offers[0].availability.status == crate::offers::AvailabilityStatus::OutOfStock
            && offers[1].availability.exact == Some(5)
            && offers[2].availability.status == crate::offers::AvailabilityStatus::InStock
            && offers[3].availability.exact.is_none()
            && offers[4].availability.status == crate::offers::AvailabilityStatus::Unknown,
        "R2_AVAILABILITY",
    )?;

    let deep = format!(
        "{{\"schema\":\"{CONTRACT}\",\"search_id\":\"{}\",\"incomplete\":false,\"offers\":[{}]}}",
        crate::sha256::hex(&search_id),
        "[".repeat(65) + "1" + &"]".repeat(65)
    );
    require(
        parse_one(deep.as_bytes(), WireFormat::Json, &group, search_id, &rules)
            .is_err_and(|error| error.contains("RESPONSE_DEPTH_LIMIT")),
        "R2_JSON_DEPTH",
    )?;
    let long = valid.replace("Фильтр", &"x".repeat(16 * 1024 + 1));
    require(
        parse_one(long.as_bytes(), WireFormat::Json, &group, search_id, &rules)
            .is_err_and(|error| error.contains("RESPONSE_TEXT_LIMIT")),
        "R2_TEXT_LIMIT",
    )?;
    require(
        parse_one(
            &vec![b'x'; 16 * 1024 * 1024 + 1],
            WireFormat::Json,
            &group,
            search_id,
            &rules,
        )
        .is_err_and(|error| error.contains("RESPONSE_LIMIT")),
        "R2_RESPONSE_LIMIT",
    )?;

    let first = valid
        .strip_suffix("]}")
        .ok_or_else(|| StorageError::new("R2_FIXTURE", "JSON suffix"))?
        .to_string();
    let second = valid
        .split("\"offers\":[")
        .nth(1)
        .and_then(|value| value.strip_suffix("]}"))
        .ok_or_else(|| StorageError::new("R2_FIXTURE", "JSON row"))?
        .to_string();
    let volume = format!("{first},{second}]}}");
    let (mut duplicate, _) = parse_one(
        volume.as_bytes(),
        WireFormat::Json,
        &group,
        search_id,
        &rules,
    )
    .map_err(|error| StorageError::new("R2_DEDUP_PARSE", error))?;
    require(duplicate.len() == 2, "R2_DEDUP_PARSE")?;
    crate::offers::dedup(&mut duplicate).map_err(|error| StorageError::new("R2_DEDUP", error))?;
    require(
        duplicate.len() == 1 && duplicate[0].duplicate_count == 2,
        "R2_DEDUP",
    )?;

    let conflict = second.replace("\"price\":\"12.34\"", "\"price\":\"13.00\"");
    let distinct = second.replace("TEST-ID", "TEST-ID-2");
    let conflicts = format!("{first},{conflict},{distinct}]}}");
    let (mut conflicts, _) = parse_one(
        conflicts.as_bytes(),
        WireFormat::Json,
        &group,
        search_id,
        &rules,
    )
    .map_err(|error| StorageError::new("R2_DEDUP_CONFLICT_PARSE", error))?;
    crate::offers::dedup(&mut conflicts)
        .map_err(|error| StorageError::new("R2_DEDUP_CONFLICT", error))?;
    require(
        conflicts.len() == 3
            && conflicts
                .iter()
                .filter(|offer| offer.duplicate_conflict)
                .count()
                == 2
            && conflicts
                .iter()
                .any(|offer| offer.supplier_offer_id.as_deref() == Some("TEST-ID-2")),
        "R2_DEDUP_CONFLICT",
    )?;

    let row = valid
        .split("\"offers\":[")
        .nth(1)
        .and_then(|value| value.strip_suffix("]}"))
        .ok_or_else(|| StorageError::new("R2_FIXTURE", "JSON row"))?;
    let body = format!(
        "{{\"schema\":\"{CONTRACT}\",\"search_id\":\"{}\",\"incomplete\":false,\"offers\":[{}]}}",
        crate::sha256::hex(&search_id),
        vec![row; 5001].join(",")
    );
    let (_, summary) = parse_one(body.as_bytes(), WireFormat::Json, &group, search_id, &rules)
        .map_err(|error| StorageError::new("R2_OFFER_LIMIT", error))?;
    require(
        summary.accepted == 5000
            && summary.incomplete
            && summary
                .diagnostic
                .is_some_and(|value| value.contains("5000")),
        "R2_OFFER_LIMIT",
    )?;

    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><partsprice schema=\"{CONTRACT}\" search_id=\"{}\"><incomplete>false</incomplete><offers><offer><brand>Toyota &amp; Test</brand><offered_raw>A-1</offered_raw><offered_type>OEM</offered_type><name>Фильтр</name><match_type>NUMBER_MATCH_UNKNOWN_TYPE</match_type><price>12.34</price><currency>RUB</currency><basis>PER_UNIT</basis><package_item_qty>1</package_item_qty><availability>5</availability><delivery_unit>HOURS</delivery_unit><delivery_min>2</delivery_min><delivery_max>4</delivery_max><delivery_raw>2-4 ч.</delivery_raw><moq>1</moq><step>1</step><observed_utc>1797196800000</observed_utc></offer></offers></partsprice>",
        crate::sha256::hex(&search_id)
    );
    let (xml_rows, _) = parse_one(xml.as_bytes(), WireFormat::Xml, &group, search_id, &rules)
        .map_err(|error| StorageError::new("R2_XML_VALID", error))?;
    require(
        xml_rows.len() == 1
            && xml_rows[0].purchase_kop == Some(1234)
            && xml_rows[0].brand.as_deref() == Some("Toyota & Test"),
        "R2_XML_VALID",
    )?;
    let xml_exponent = xml.replace("<price>12.34</price>", "<price>1e2</price>");
    let (_, summary) = parse_one(
        xml_exponent.as_bytes(),
        WireFormat::Xml,
        &group,
        search_id,
        &rules,
    )
    .map_err(|error| StorageError::new("R2_XML_MONEY", error))?;
    require(summary.rejected == 1, "R2_XML_MONEY")?;
    let xml_missing = xml.replace("<name>Фильтр</name>", "");
    let (_, summary) = parse_one(
        xml_missing.as_bytes(),
        WireFormat::Xml,
        &group,
        search_id,
        &rules,
    )
    .map_err(|error| StorageError::new("R2_XML_REQUIRED", error))?;
    require(summary.rejected == 1, "R2_XML_REQUIRED")?;
    let deep_xml = format!(
        "<partsprice schema=\"{CONTRACT}\" search_id=\"{}\"><offers><offer><name>{}{}</name></offer></offers></partsprice>",
        crate::sha256::hex(&search_id),
        "<x>".repeat(65),
        "</x>".repeat(65)
    );
    require(
        parse_one(
            deep_xml.as_bytes(),
            WireFormat::Xml,
            &group,
            search_id,
            &rules,
        )
        .is_err_and(|error| error.contains("RESPONSE_DEPTH_LIMIT")),
        "R2_XML_DEPTH",
    )?;
    let before = crate::http::network_operations();
    let dtd = format!(
        "<!DOCTYPE partsprice [<!ENTITY external SYSTEM \"https://localhost/secret\">]>{xml}"
    );
    require(
        parse_one(dtd.as_bytes(), WireFormat::Xml, &group, search_id, &rules)
            .is_err_and(|error| error.contains("RESPONSE_XML_EXTERNAL_FORBIDDEN")),
        "R2_XML_DTD",
    )?;
    require(
        crate::http::network_operations() == before,
        "R2_XML_NETWORK",
    )?;
    let diagnostic = crate::security::redact(
        "https://localhost/?token=R2-TEST-SECRET&part=A1\nAuthorization: Bearer R2-TEST-SECRET\nCookie: R2-TEST-SECRET\nemail=person@example.invalid",
    );
    require(
        !diagnostic.contains("R2-TEST-SECRET")
            && !diagnostic.contains("person@example.invalid")
            && diagnostic.len() <= 4096,
        "R2_REDACTION",
    )?;
    Ok("{\"json_xml\":true,\"money_lexical\":true,\"depth_65_rejected\":true,\"text_limit\":true,\"response_limit\":true,\"offer_limit\":5000,\"dtd_external_rejected\":true,\"dedup\":true,\"availability_delivery\":true}".to_string())
}

fn source_settings(storage: &Storage) -> Result<String, StorageError> {
    let registry = Registry::load(storage)?;
    require(
        registry.sources().len() == 3
            && CAPABILITIES.len() == 10
            && registry
                .sources()
                .iter()
                .flat_map(|source| source.capabilities.values())
                .count()
                == 30,
        "R2_SOURCE_REGISTRY",
    )?;
    require(
        registry
            .sources()
            .iter()
            .flat_map(|source| source.capabilities.values())
            .all(|capability| !capability.enabled),
        "R2_UNKNOWN_CAPABILITY",
    )?;
    let unverified = registry
        .sources()
        .iter()
        .find(|source| source.supplier == "Armtek")
        .ok_or_else(|| StorageError::new("R2_SOURCE_REGISTRY", "Armtek missing"))?;
    let id = unverified.id;
    let before = crate::http::network_operations();
    require(
        registry.check_connection(storage, id)?.network_calls == 0
            && registry.enable(storage, id).is_err(),
        "R2_SOURCE_ENABLE",
    )?;
    registry.save_timeout(storage, id, 15)?;
    require(
        registry.save_timeout(storage, id, 61).is_err(),
        "R2_TIMEOUT_RANGE",
    )?;
    registry.save_access(
        storage,
        id,
        "UI-TEST-ROSSKO".to_string(),
        "API_KEY".to_string(),
        SecretBuffer::new(b"R2-TEST-SECRET-DO-NOT-USE".to_vec())?,
    )?;
    require(
        registry.enable(storage, id).is_err()
            && registry
                .set_capability(storage, id, "SEARCH_EXACT", true)
                .is_err(),
        "R2_ENABLE_EVIDENCE",
    )?;
    require(
        registry.check_connection(storage, id)?.network_calls == 0
            && crate::http::network_operations() == before,
        "R2_CHECK_OFFLINE",
    )?;
    let backup = storage.backup()?;
    for path in [
        storage.directory.database.clone(),
        std::path::PathBuf::from(format!("{}-wal", storage.directory.database.display())),
        backup,
    ] {
        if !path.exists() {
            continue;
        }
        let raw =
            std::fs::read(&path).map_err(|error| StorageError::io("R2_SECRET_SCAN", error))?;
        require(
            !raw.windows(25)
                .any(|window| window == b"R2-TEST-SECRET-DO-NOT-USE"),
            "R2_SECRET_DATABASE",
        )?;
    }
    registry.disable(storage, id)?;
    let loaded = Registry::load(storage)?;
    let saved = loaded.get(&id)?;
    require(
        saved.state == "Отключён"
            && saved.timeout_seconds == 15
            && saved.credentials_profile.as_deref() == Some("UI-TEST-ROSSKO")
            && saved.last_success_utc.is_none(),
        "R2_SETTINGS_PERSIST",
    )?;
    require(
        crate::sources::manual_fallback_url("Rossko").is_ok()
            && crate::http::validate_external_url(
                "http://pvl.rossko.ru/api_guide/",
                &["pvl.rossko.ru"],
            )
            .is_err(),
        "R2_MANUAL_HTTPS",
    )?;
    require(
        crate::http::validate_external_url("https://evil.invalid/", &["pvl.rossko.ru"]).is_err(),
        "R2_MANUAL_HOST",
    )?;
    storage.transact(|transaction| {
        transaction
            .execute(
                "UPDATE protected_secrets SET ciphertext=x'00' WHERE profile_id='UI-TEST-ROSSKO'",
                [],
            )
            .map(|_| ())
            .map_err(|error| StorageError::sqlite("R2_REENTRY_SETUP", error))
    })?;
    require(
        crate::security::mark_unavailable_secrets(storage)? == 1,
        "R2_REENTRY_MARK",
    )?;
    let reentry = Registry::load(storage)?;
    require(
        reentry.get(&id)?.state == "Требуется повторный ввод доступа",
        "R2_REENTRY_STATE",
    )?;
    require(
        reentry.check_connection(storage, id)?.state == SourceState::UserActionRequired
            && crate::http::network_operations() == before,
        "R2_REENTRY_OFFLINE",
    )?;
    let history: i64 = storage
        .reader()
        .query_row("SELECT count(*) FROM proposals", [], |row| row.get(0))
        .map_err(|error| StorageError::sqlite("R2_HISTORY_READ", error))?;
    require(history == 0, "R2_HISTORY_READ")?;
    Ok(format!(
        "{{\"suppliers\":3,\"capabilities\":30,\"enabled_capabilities\":0,\"dpapi\":true,\"timeout_persisted\":15,\"network_calls\":{}}}",
        crate::http::network_operations() - before
    ))
}

pub fn run(root: &Path) -> Result<String, StorageError> {
    let directory = DataDirectory::create(root)?;
    let storage = Storage::open(directory)?;
    eprintln!("R2 phase: coordinator");
    let coordinator = coordinator(&storage)?;
    eprintln!("R2 phase: deadlines");
    let deadlines = deadline_tests()?;
    eprintln!("R2 phase: parsers");
    let parsers = parsers(&storage)?;
    eprintln!("R2 phase: sources");
    let sources = source_settings(&storage)?;
    eprintln!("R2 phase: Autorus");
    let autorus = crate::autorus_selftest::run(root)?;
    eprintln!("R2 phase: Rossko");
    let rossko = crate::rossko_selftest::run(root)?;
    eprintln!("R2 phase: direct analogs");
    let analogs = crate::r2_analogs_selftest::run(&storage)?;
    Ok(format!(
        "{{\"status\":\"PASS\",\"schema\":5,\"coordinator\":{coordinator},\"deadlines\":{deadlines},\"parsers\":{parsers},\"sources\":{sources},\"autorus\":{autorus},\"rossko\":{rossko},\"analogs\":{analogs},\"external_supplier_calls\":0}}"
    ))
}

pub fn deadline_report() -> Result<String, StorageError> {
    deadline_tests()
}
