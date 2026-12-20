use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use crate::analogs::{NetworkAnalogLink, NewNetworkAnalogLink};
use crate::coordinator::{
    AdapterRequest, Completion, Event, NumberQuery, Search, SearchMode, SearchSource, View,
    request_dedup_key,
};
use crate::db::{Storage, StorageError};
use crate::input::NumberType;
use crate::offers::{Group, MatchType, Offer, SourceType};
use crate::r2_selftest::{drain_until, fixture, parse_one, source, test_offer};
use crate::response::{ParseSummary, ResponseContext, WireFormat};

fn require(condition: bool, code: &'static str) -> Result<(), StorageError> {
    if condition {
        Ok(())
    } else {
        Err(StorageError::new(code, "R2 direct analog assertion failed"))
    }
}

fn group(raw: &str, source_line: usize) -> Result<Group, StorageError> {
    let batch = crate::input::parse(raw).map_err(|error| StorageError::new("R2_FIXTURE", error))?;
    let line = &batch.lines[0];
    Ok(Group {
        id: line.group_id,
        source_line,
        raw: line.raw.clone(),
        normalized: line.normalized.clone(),
        selected_type: NumberType::Auto,
        requested_qty: line.quantity,
        stock_issue_state: crate::offers::StockIssueState::None,
    })
}

fn link(
    request: &AdapterRequest,
    group: &Group,
    target: &str,
    relation: &str,
) -> Result<NetworkAnalogLink, String> {
    NetworkAnalogLink::new(NewNetworkAnalogLink {
        request_group_id: group.id,
        source_id: request.source_id,
        source_raw: group.raw.clone(),
        source_type: if group.selected_type == NumberType::Auto {
            "OEM".to_string()
        } else {
            group.selected_type.as_str().to_string()
        },
        source_brand: Some("TEST".to_string()),
        target_raw: target.to_string(),
        target_type: "ARTICLE".to_string(),
        target_brand: Some("TEST".to_string()),
        relation_type: relation.to_string(),
        relation_id: Some(format!("TEST-RELATION-{}", group.source_line)),
        observed_utc: 1_797_196_800_000,
        reversible: false,
        provenance: SourceType::OnlineApi,
        basis: "TEST_ONLY direct relation from the original response".to_string(),
    })
    .map_err(|error| error.to_string())
}

fn transitive_link(
    request: &AdapterRequest,
    group: &Group,
    target: &str,
) -> Result<NetworkAnalogLink, String> {
    let mut input = link(request, group, target, "TRANSITIVE_TEST")?;
    input.source_raw = request.queries[0].raw.clone();
    input.source_normalized = request.queries[0].normalized.clone();
    input.source_type = request.queries[0].selected_type.as_str().to_string();
    Ok(input)
}

fn exact_offer(request: &AdapterRequest, group: &Group) -> Result<Offer, String> {
    let mut offer = test_offer(request, 100).map_err(|error| error.to_string())?;
    offer.group_id = group.id;
    offer.offered_raw = group.raw.clone();
    offer.offered_normalized = group.normalized.clone();
    offer.offered_type = "OEM".to_string();
    offer.match_type = if group.selected_type == NumberType::Auto {
        MatchType::NumberMatchUnknownType
    } else {
        MatchType::Exact
    };
    Ok(offer)
}

fn analog_offer(
    request: &AdapterRequest,
    group: &Group,
    target: &str,
    direct: bool,
) -> Result<Offer, String> {
    let mut offer = exact_offer(request, group)?;
    offer.offered_raw = target.to_string();
    offer.offered_normalized = crate::numbers::normalize(target)?;
    offer.offered_type = "ARTICLE".to_string();
    offer.match_type = if direct {
        MatchType::DirectAnalog
    } else {
        MatchType::Exact
    };
    if direct {
        offer.analog_provenance = Some("pending source relation validation".to_string());
    }
    Ok(offer)
}

fn direct_and_transitive(storage: &Storage) -> Result<(), StorageError> {
    let original = group("A-1", 1)?;
    let calls = Arc::new(AtomicUsize::new(0));
    let targets = Arc::new(Mutex::new(Vec::<String>::new()));
    let deadlines = Arc::new(Mutex::new(Vec::<Instant>::new()));
    let adapter = {
        let targets = Arc::clone(&targets);
        let deadlines = Arc::clone(&deadlines);
        move |request: AdapterRequest, _, emit: &dyn Fn(Vec<Offer>)| {
            targets
                .lock()
                .map_err(|_| "R2_TARGET_LOG".to_string())?
                .push(request.queries[0].raw.clone());
            deadlines
                .lock()
                .map_err(|_| "R2_DEADLINE_LOG".to_string())?
                .push(request.deadline);
            let group = &request.groups[0];
            match request.queries[0].mode {
                SearchMode::Exact => {
                    emit(vec![
                        exact_offer(&request, group)?,
                        analog_offer(&request, group, "B-2", true)?,
                    ]);
                    let mut reversible = link(&request, group, "B-2", "REPLACEMENT")?;
                    reversible.reversible = true;
                    Ok(Completion {
                        analog_links: vec![reversible, link(&request, group, "D-4", "UNKNOWN")?],
                        ..Completion::default()
                    })
                }
                SearchMode::AnalogNumber => {
                    emit(vec![analog_offer(
                        &request,
                        group,
                        &request.queries[0].raw.clone(),
                        false,
                    )?]);
                    Ok(Completion {
                        analog_links: vec![transitive_link(&request, group, "C-3")?],
                        ..Completion::default()
                    })
                }
            }
        }
    };
    let adapter = source(41, calls, adapter);
    storage.transact(|transaction| {
        transaction
            .execute(
                "INSERT INTO sources(id, source_type, supplier, state, passport_version) VALUES(?1, 'ONLINE_API', 'TEST_ONLY_R2_T05', 'Не проверен', 'TEST_ONLY')",
                [[41u8; 16].as_slice()],
            )
            .map(|_| ())
            .map_err(|error| StorageError::sqlite("R2_FIXTURE_SOURCE", error))
    })?;
    let (sender, receiver) = mpsc::channel();
    let mut search = Search::start(vec![original], vec![adapter], 5000, sender)
        .map_err(|error| StorageError::new("R2_DIRECT_START", error))?;
    let mut view = View::default();
    view.begin(search.id);
    drain_until(
        &search,
        &receiver,
        &mut view,
        &[[41; 16]],
        Duration::from_secs(2),
    )?;
    search.shutdown();
    let logged = targets
        .lock()
        .map_err(|_| StorageError::new("R2_TARGET_LOG", "lock"))?;
    require(
        logged.as_slice() == ["A-1", "D-4"],
        "R2_FULL_ANALOG_NO_RECHECK",
    )?;
    require(
        deadlines
            .lock()
            .map_err(|_| StorageError::new("R2_DEADLINE_LOG", "lock"))?
            .windows(2)
            .all(|pair| pair[0] == pair[1]),
        "R2_SECOND_PHASE_DEADLINE",
    )?;
    drop(logged);
    require(
        view.rows.len() == 3
            && view.rows.iter().any(|row| row.offered_raw == "B-2")
            && view.rows.iter().any(|row| row.offered_raw == "D-4")
            && !view.rows.iter().any(|row| row.offered_raw == "C-3")
            && view.links.len() == 2
            && view
                .rows
                .iter()
                .filter(|row| row.match_type == MatchType::DirectAnalog)
                .all(|row| {
                    row.analog_provenance
                        .as_deref()
                        .is_some_and(|value| value.contains("ONLINE_API") && value.contains("→"))
                }),
        "R2_NO_TRANSITIVE",
    )?;
    require(
        !view
            .links
            .iter()
            .any(|link| link.source_raw == "B-2" || link.source_raw == "D-4"),
        "R2_NO_AUTOMATIC_REVERSE",
    )?;
    let saved = crate::analogs::record_online(storage, view.links.clone())?;
    require(saved == 2, "R2_ONLINE_LINK_SAVE")?;
    let mut conflicting = view.links[0].clone();
    conflicting.relation_type = "CONTRADICTED_TYPE".to_string();
    crate::analogs::record_online(storage, vec![conflicting])?;
    let stored = crate::analogs::list(storage)?;
    require(
        stored.len() == 3
            && stored.iter().all(|link| link.provenance == "ONLINE_API")
            && stored.iter().filter(|link| link.conflict).count() == 2,
        "R2_PROVENANCE_CONFLICT",
    )?;
    let reverse: i64 = storage
        .reader()
        .query_row(
            "SELECT count(*) FROM analog_links WHERE source_raw IN ('B-2', 'D-4', 'C-3')",
            [],
            |row| row.get(0),
        )
        .map_err(|error| StorageError::sqlite("R2_REVERSE_READ", error))?;
    require(reverse == 0, "R2_REVERSE_OR_TRANSITIVE_SAVED")?;
    let reversible: i64 = storage
        .reader()
        .query_row(
            "SELECT count(*) FROM analog_links WHERE reversible=1",
            [],
            |row| row.get(0),
        )
        .map_err(|error| StorageError::sqlite("R2_REVERSIBLE_READ", error))?;
    require(reversible == 2, "R2_EXPLICIT_REVERSIBILITY")?;
    let attempt = view.attempts[&[41; 16]];
    let late = Event::AnalogLinks {
        search_id: search.id,
        source_id: [41; 16],
        source_attempt_id: attempt,
        links: view.links.clone(),
    };
    view.begin([99; 16]);
    require(!view.apply(late), "R2_LATE_LINK_REJECTED")?;
    Ok(())
}

fn fanout(groups: Vec<Group>, per_group: usize, expected: usize) -> Result<View, StorageError> {
    let calls = Arc::new(AtomicUsize::new(0));
    let analog_calls = Arc::new(AtomicUsize::new(0));
    let targets = Arc::new(Mutex::new(Vec::<String>::new()));
    let adapter = {
        let analog_calls = Arc::clone(&analog_calls);
        let targets = Arc::clone(&targets);
        move |request: AdapterRequest, _, emit: &dyn Fn(Vec<Offer>)| match request.queries[0].mode {
            SearchMode::Exact => {
                let mut links = Vec::new();
                for group in &request.groups {
                    emit(vec![exact_offer(&request, group)?]);
                    for index in 0..per_group {
                        let target = format!("T{}-{index:02}", group.source_line);
                        let item = link(&request, group, &target, "UNKNOWN")?;
                        links.push(item.clone());
                        links.push(item);
                    }
                }
                Ok(Completion {
                    analog_links: links,
                    ..Completion::default()
                })
            }
            SearchMode::AnalogNumber => {
                analog_calls.fetch_add(1, Ordering::SeqCst);
                targets
                    .lock()
                    .map_err(|_| "R2_TARGET_LOG".to_string())?
                    .push(request.queries[0].raw.clone());
                let group = &request.groups[0];
                emit(vec![analog_offer(
                    &request,
                    group,
                    &request.queries[0].raw.clone(),
                    false,
                )?]);
                Ok(Completion::default())
            }
        }
    };
    let adapter = source(42, calls, adapter);
    let (sender, receiver) = mpsc::channel();
    let mut search = Search::start(groups.clone(), vec![adapter], 5000, sender)
        .map_err(|error| StorageError::new("R2_FANOUT_START", error))?;
    let mut view = View::default();
    view.begin(search.id);
    drain_until(
        &search,
        &receiver,
        &mut view,
        &[[42; 16]],
        Duration::from_secs(5),
    )?;
    require(
        analog_calls.load(Ordering::SeqCst) == expected
            && search.analog_usage().0 == expected
            && view.rows.len() == groups.len() + expected
            && view.incomplete
            && view.states[&[42; 16]]
                .1
                .as_deref()
                .is_some_and(|reason| reason.contains("Достигнут лимит аналогов; уточните запрос")),
        "R2_FANOUT_LIMIT",
    )?;
    require(
        !targets
            .lock()
            .map_err(|_| StorageError::new("R2_TARGET_LOG", "lock"))?
            .iter()
            .any(|target| target.ends_with("-32")),
        "R2_FANOUT_EXTRA_REQUEST",
    )?;
    search.shutdown();
    Ok(view)
}

fn limits() -> Result<(), StorageError> {
    let single = fanout(vec![group("LIMIT-A", 1)?], 33, 32)?;
    require(single.links.len() == 33, "R2_FANOUT_DUPLICATE_LINK")?;
    let groups = (1..=7)
        .map(|line| group(&format!("BATCH-{line}"), line))
        .collect::<Result<Vec<_>, _>>()?;
    let batch = fanout(groups, 33, 200)?;
    require(batch.links.len() == 231, "R2_BATCH_LINK_PROVENANCE")?;
    Ok(())
}

fn dedup_run(batch_search: bool) -> Result<usize, StorageError> {
    let mut typed = group("A-1", 4)?;
    typed.selected_type = NumberType::Oem;
    let groups = vec![group("A-1", 1)?, group("A-1", 2)?, group("A1", 3)?, typed];
    let calls = Arc::new(AtomicUsize::new(0));
    let adapter = {
        move |request: AdapterRequest, _, emit: &dyn Fn(Vec<Offer>)| match request.queries[0].mode {
            SearchMode::Exact => {
                let mut links = Vec::new();
                for query in &request.queries {
                    let group = request
                        .groups
                        .iter()
                        .find(|group| group.id == query.group_ids[0])
                        .ok_or_else(|| "R2_FIXTURE_GROUP".to_string())?;
                    emit(vec![exact_offer(&request, group)?]);
                }
                for group in &request.groups {
                    links.push(link(&request, group, "SHARED-B", "UNKNOWN")?);
                }
                Ok(Completion {
                    analog_links: links,
                    ..Completion::default()
                })
            }
            SearchMode::AnalogNumber => {
                require_query_groups(&request, 4)?;
                let group = &request.groups[0];
                emit(vec![analog_offer(
                    &request,
                    group,
                    &request.queries[0].raw.clone(),
                    false,
                )?]);
                Ok(Completion::default())
            }
        }
    };
    let mut adapter = source(43, calls.clone(), adapter);
    adapter.batch_search = batch_search;
    let (sender, receiver) = mpsc::channel();
    let mut search = Search::start(groups, vec![adapter], 5000, sender)
        .map_err(|error| StorageError::new("R2_DEDUP_START", error))?;
    let mut view = View::default();
    view.begin(search.id);
    drain_until(
        &search,
        &receiver,
        &mut view,
        &[[43; 16]],
        Duration::from_secs(2),
    )?;
    search.shutdown();
    require(view.rows.len() == 8, "R2_DEDUP_GROUP_LINKING")?;
    let first = view
        .rows
        .iter_mut()
        .find(|row| row.match_type == MatchType::DirectAnalog)
        .ok_or_else(|| StorageError::new("R2_DEDUP_GROUP_LINKING", "missing analog"))?;
    first.primary = true;
    require(
        view.rows
            .iter()
            .filter(|row| row.match_type == MatchType::DirectAnalog && !row.primary)
            .count()
            == 3,
        "R2_INDEPENDENT_GROUP_SELECTION",
    )?;
    Ok(calls.load(Ordering::SeqCst))
}

fn require_query_groups(request: &AdapterRequest, expected: usize) -> Result<(), String> {
    if request.queries[0].group_ids.len() == expected {
        Ok(())
    } else {
        Err("R2_SHARED_ANALOG_GROUPS".to_string())
    }
}

fn dedup() -> Result<(), StorageError> {
    require(dedup_run(false)? == 4, "R2_EXACT_RAW_DEDUP")?;
    require(dedup_run(true)? == 2, "R2_BATCH_DEDUP")?;
    let base = request_dedup_key(
        &[43; 16],
        "A-1",
        NumberType::Auto,
        SearchMode::Exact,
        Some("PROFILE-A"),
    );
    require(
        base != request_dedup_key(
            &[43; 16],
            "A1",
            NumberType::Auto,
            SearchMode::Exact,
            Some("PROFILE-A"),
        ) && base
            != request_dedup_key(
                &[43; 16],
                "A-1",
                NumberType::Oem,
                SearchMode::Exact,
                Some("PROFILE-A"),
            )
            && base
                != request_dedup_key(
                    &[43; 16],
                    "A-1",
                    NumberType::Auto,
                    SearchMode::Exact,
                    Some("PROFILE-B"),
                )
            && base
                != request_dedup_key(
                    &[43; 16],
                    "A-1",
                    NumberType::Auto,
                    SearchMode::AnalogNumber,
                    Some("PROFILE-A"),
                ),
        "R2_REQUEST_KEY",
    )?;
    Ok(())
}

fn capabilities() -> Result<(), StorageError> {
    let calls = Arc::new(AtomicUsize::new(0));
    let adapter = source(44, calls.clone(), |request, _, emit| {
        let group = &request.groups[0];
        emit(vec![
            exact_offer(&request, group)?,
            analog_offer(&request, group, "B-2", true)?,
        ]);
        Ok(Completion {
            analog_links: vec![link(&request, group, "B-2", "UNKNOWN")?],
            ..Completion::default()
        })
    });
    let mut disabled = adapter.clone();
    disabled.direct_analogs = false;
    let (sender, receiver) = mpsc::channel();
    let mut search = Search::start(vec![group("A-1", 1)?], vec![disabled], 5000, sender)
        .map_err(|error| StorageError::new("R2_CAPABILITY_START", error))?;
    let mut view = View::default();
    view.begin(search.id);
    drain_until(
        &search,
        &receiver,
        &mut view,
        &[[44; 16]],
        Duration::from_secs(2),
    )?;
    search.shutdown();
    require(
        calls.load(Ordering::SeqCst) == 1
            && view.rows.len() == 1
            && view.rows[0].match_type == MatchType::NumberMatchUnknownType
            && view.links.is_empty(),
        "R2_DIRECT_CAPABILITY_FALLBACK",
    )?;

    let calls = Arc::new(AtomicUsize::new(0));
    let mut adapter = source(45, calls.clone(), |request, _, emit| {
        let group = &request.groups[0];
        match request.queries[0].mode {
            SearchMode::Exact => {
                emit(vec![
                    exact_offer(&request, group)?,
                    analog_offer(&request, group, "B-2", true)?,
                ]);
                Ok(Completion {
                    analog_links: vec![
                        link(&request, group, "B-2", "UNKNOWN")?,
                        link(&request, group, "D-4", "UNKNOWN")?,
                    ],
                    ..Completion::default()
                })
            }
            SearchMode::AnalogNumber => Err("R2_UNEXPECTED_SECOND_PHASE".to_string()),
        }
    });
    adapter.search_analog_number = false;
    let (sender, receiver) = mpsc::channel();
    let mut search = Search::start(vec![group("A-1", 1)?], vec![adapter], 5000, sender)
        .map_err(|error| StorageError::new("R2_CAPABILITY_START", error))?;
    let mut view = View::default();
    view.begin(search.id);
    drain_until(
        &search,
        &receiver,
        &mut view,
        &[[45; 16]],
        Duration::from_secs(2),
    )?;
    search.shutdown();
    require(
        calls.load(Ordering::SeqCst) == 1 && view.rows.len() == 2 && view.links.len() == 2,
        "R2_SECOND_PHASE_CAPABILITY_FALLBACK",
    )?;

    let calls = Arc::new(AtomicUsize::new(0));
    let mut adapter = source(46, calls.clone(), |_, _, _| Ok(Completion::default()));
    adapter.search_exact = false;
    let (sender, _receiver) = mpsc::channel();
    let mut search = Search::start(vec![group("A-1", 1)?], vec![adapter], 5000, sender)
        .map_err(|error| StorageError::new("R2_CAPABILITY_START", error))?;
    search.shutdown();
    require(
        calls.load(Ordering::SeqCst) == 0,
        "R2_SEARCH_EXACT_REQUIRED",
    )?;
    Ok(())
}

fn cancel_second_phase() -> Result<(), StorageError> {
    let calls = Arc::new(AtomicUsize::new(0));
    let adapter = source(47, calls.clone(), |request, cancel, emit| {
        let group = &request.groups[0];
        match request.queries[0].mode {
            SearchMode::Exact => {
                emit(vec![exact_offer(&request, group)?]);
                Ok(Completion {
                    analog_links: vec![
                        link(&request, group, "B-2", "UNKNOWN")?,
                        link(&request, group, "D-4", "UNKNOWN")?,
                    ],
                    ..Completion::default()
                })
            }
            SearchMode::AnalogNumber => {
                cancel.wait(Duration::from_millis(300), request.deadline)?;
                emit(vec![analog_offer(
                    &request,
                    group,
                    &request.queries[0].raw.clone(),
                    false,
                )?]);
                Ok(Completion::default())
            }
        }
    });
    let (sender, receiver) = mpsc::channel();
    let mut search = Search::start(vec![group("A-1", 1)?], vec![adapter], 5000, sender)
        .map_err(|error| StorageError::new("R2_CANCEL_START", error))?;
    let mut view = View::default();
    view.begin(search.id);
    let deadline = Instant::now() + Duration::from_secs(2);
    while calls.load(Ordering::SeqCst) < 2 {
        match receiver.recv_timeout(Duration::from_millis(20)) {
            Ok(event) => {
                view.apply(event);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(error) => return Err(StorageError::new("R2_CANCEL_EVENTS", error.to_string())),
        }
        require(Instant::now() < deadline, "R2_CANCEL_SECOND_PHASE_START")?;
    }
    search.cancel();
    search.shutdown();
    require(
        calls.load(Ordering::SeqCst) == 2
            && view.rows.len() == 1
            && view.rows[0].match_type == MatchType::NumberMatchUnknownType,
        "R2_CANCEL_SECOND_PHASE",
    )?;
    Ok(())
}

pub fn prepare_ui(storage: &Storage) -> Result<(), StorageError> {
    storage.transact(|transaction| {
        transaction
            .execute(
                "INSERT INTO sources(id, source_type, supplier, state, passport_version) VALUES(?1, 'ONLINE_API', 'TEST_ONLY_R2_T05_NOT_A_SUPPLIER', 'Не проверен', 'TEST_ONLY') ON CONFLICT(id) DO NOTHING",
                [[48u8; 16].as_slice()],
            )
            .map(|_| ())
            .map_err(|error| StorageError::sqlite("R2_UI_FIXTURE_SOURCE", error))
    })
}

pub fn ui_source() -> SearchSource {
    let mut source = source(
        48,
        Arc::new(AtomicUsize::new(0)),
        |request, cancel, emit| match request.queries[0].mode {
            SearchMode::Exact => {
                let mut links = Vec::new();
                for group in &request.groups {
                    let full = format!("UI-FULL-{}", group.source_line);
                    emit(vec![
                        exact_offer(&request, group)?,
                        analog_offer(&request, group, &full, true)?,
                    ]);
                    links.push(link(&request, group, &full, "REPLACEMENT")?);
                    for index in 0..33 {
                        links.push(link(
                            &request,
                            group,
                            &format!("UI{}-{index:02}", group.source_line),
                            "UNKNOWN",
                        )?);
                    }
                }
                Ok(Completion {
                    analog_links: links,
                    ..Completion::default()
                })
            }
            SearchMode::AnalogNumber => {
                cancel.wait(Duration::from_millis(40), request.deadline)?;
                let group = &request.groups[0];
                emit(vec![analog_offer(
                    &request,
                    group,
                    &request.queries[0].raw.clone(),
                    false,
                )?]);
                Ok(Completion {
                    analog_links: vec![transitive_link(&request, group, "UI-TRANSITIVE")?],
                    ..Completion::default()
                })
            }
        },
    );
    source.name = "TEST_ONLY_R2_T05_NOT_A_SUPPLIER".to_string();
    source.timeout_ms = 15_000;
    source.credentials_profile = Some("TEST_ONLY_UI_PROFILE".to_string());
    source
}

fn parse_with_query(
    bytes: &[u8],
    format: WireFormat,
    group: &Group,
    query: NumberQuery,
    rules: &[crate::pricing::PriceRule],
) -> Result<(Vec<Offer>, ParseSummary), String> {
    parse_with_queries(
        bytes,
        format,
        std::slice::from_ref(group),
        std::slice::from_ref(&query),
        rules,
    )
}

fn parse_with_queries(
    bytes: &[u8],
    format: WireFormat,
    groups: &[Group],
    queries: &[NumberQuery],
    rules: &[crate::pricing::PriceRule],
) -> Result<(Vec<Offer>, ParseSummary), String> {
    let cancel = crate::coordinator::Cancellation::new();
    let context = ResponseContext {
        search_id: [7; 16],
        source_attempt_id: [9; 16],
        source_id: [8; 16],
        source_name: "TEST_ONLY_ANALOG_ENVELOPE",
        groups,
        queries,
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

fn parser_contract(storage: &Storage) -> Result<(), StorageError> {
    let group = group("A-1", 1)?;
    let search_id = [7; 16];
    let rules = crate::pricing::load_rules(storage)?;
    let valid = fixture(search_id, "12.34", "RUB");
    let link_json = format!(
        "{{\"request_group_id\":\"{}\",\"source_raw\":\"A-1\",\"source_type\":\"OEM\",\"source_brand\":\"TEST\",\"target_raw\":\"B-2\",\"target_type\":\"ARTICLE\",\"target_brand\":\"TEST\",\"relation_type\":\"REPLACEMENT\",\"relation_id\":\"JSON-RELATION\",\"observed_utc\":1797196800000,\"reversible\":false,\"basis\":\"TEST_ONLY JSON direct link\"}}",
        crate::sha256::hex(&group.id)
    );
    let linked = valid.replace(
        "\"offers\":[",
        &format!("\"analog_links\":[{link_json}],\"offers\":["),
    );
    let direct = linked
        .replace("\"offered_raw\":\"A-1\"", "\"offered_raw\":\"B-2\"")
        .replace("\"offered_type\":\"OEM\"", "\"offered_type\":\"ARTICLE\"")
        .replace(
            "\"match_type\":\"NUMBER_MATCH_UNKNOWN_TYPE\"",
            "\"match_type\":\"DIRECT_ANALOG\",\"analog_provenance\":\"pending validation\"",
        );
    let (rows, summary) = parse_one(
        direct.as_bytes(),
        WireFormat::Json,
        &group,
        search_id,
        &rules,
    )
    .map_err(|error| StorageError::new("R2_JSON_ANALOG", error))?;
    require(
        rows.len() == 1
            && rows[0].match_type == MatchType::DirectAnalog
            && summary.analog_links.len() == 1
            && summary.analog_links[0].relation_id.as_deref() == Some("JSON-RELATION")
            && !summary.analog_links[0].reversible,
        "R2_JSON_ANALOG",
    )?;
    let incomplete = parse_one(
        direct
            .replace("\"incomplete\":false", "\"incomplete\":true")
            .as_bytes(),
        WireFormat::Json,
        &group,
        search_id,
        &rules,
    )
    .map_err(|error| StorageError::new("R2_ANALOG_INCOMPLETE", error))?;
    require(incomplete.1.incomplete, "R2_ANALOG_INCOMPLETE")?;

    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><partsprice schema=\"{}\" search_id=\"{}\"><incomplete>false</incomplete><analog_links><analog_link><request_group_id>{}</request_group_id><source_raw>A-1</source_raw><source_type>OEM</source_type><source_brand>TEST</source_brand><target_raw>B-2</target_raw><target_type>ARTICLE</target_type><target_brand>TEST</target_brand><relation_type>REPLACEMENT</relation_type><relation_id>XML-RELATION</relation_id><observed_utc>1797196800000</observed_utc><reversible>false</reversible><basis>TEST_ONLY XML direct link</basis></analog_link></analog_links><offers><offer><brand>TEST</brand><offered_raw>B-2</offered_raw><offered_type>ARTICLE</offered_type><name>Фильтр</name><match_type>DIRECT_ANALOG</match_type><price>12.34</price><currency>RUB</currency><basis>PER_UNIT</basis><package_item_qty>1</package_item_qty><availability>5</availability><delivery_unit>HOURS</delivery_unit><delivery_min>2</delivery_min><delivery_max>4</delivery_max><delivery_raw>2-4 ч.</delivery_raw><moq>1</moq><step>1</step><observed_utc>1797196800000</observed_utc><analog_provenance>pending validation</analog_provenance></offer></offers></partsprice>",
        crate::response::CONTRACT,
        crate::sha256::hex(&search_id),
        crate::sha256::hex(&group.id)
    );
    let (xml_rows, xml_summary) =
        parse_one(xml.as_bytes(), WireFormat::Xml, &group, search_id, &rules)
            .map_err(|error| StorageError::new("R2_XML_ANALOG", error))?;
    require(
        xml_rows.len() == 1
            && xml_summary.analog_links.len() == 1
            && xml_summary.analog_links[0].relation_id.as_deref() == Some("XML-RELATION"),
        "R2_XML_ANALOG",
    )?;

    let request = AdapterRequest {
        search_id,
        source_attempt_id: [9; 16],
        source_id: [8; 16],
        groups: vec![group.clone()],
        queries: Vec::new(),
        deadline: crate::response::deadline_from_now(5000)
            .map_err(|error| StorageError::new("R2_FIXTURE", error))?,
    };
    let direct_link = link(&request, &group, "B-2", "REPLACEMENT")
        .map_err(|error| StorageError::new("R2_FIXTURE", error))?;
    let query = NumberQuery {
        raw: "B-2".to_string(),
        normalized: crate::numbers::normalize("B-2")
            .map_err(|error| StorageError::new("R2_FIXTURE", error))?,
        selected_type: NumberType::Article,
        mode: SearchMode::AnalogNumber,
        group_ids: vec![group.id],
        direct_links: vec![direct_link],
    };
    let second = valid
        .replace("\"brand\":\"Toyota\"", "\"brand\":\"TEST\"")
        .replace("\"offered_raw\":\"A-1\"", "\"offered_raw\":\"B-2\"")
        .replace("\"offered_type\":\"OEM\"", "\"offered_type\":\"ARTICLE\"")
        .replace(
            "\"match_type\":\"NUMBER_MATCH_UNKNOWN_TYPE\"",
            "\"match_type\":\"EXACT\"",
        );
    let (second_rows, _) = parse_with_query(
        second.as_bytes(),
        WireFormat::Json,
        &group,
        query.clone(),
        &rules,
    )
    .map_err(|error| StorageError::new("R2_SECOND_PHASE_PARSE", error))?;
    require(
        second_rows.len() == 1
            && second_rows[0].group_id == group.id
            && second_rows[0].match_type == MatchType::DirectAnalog
            && second_rows[0]
                .analog_provenance
                .as_deref()
                .is_some_and(|value| value.contains("A-1") && value.contains("B-2")),
        "R2_SECOND_PHASE_PARSE",
    )?;
    let transitive = second.replace("\"offered_raw\":\"B-2\"", "\"offered_raw\":\"C-3\"");
    let (_, rejected) = parse_with_query(
        transitive.as_bytes(),
        WireFormat::Json,
        &group,
        query,
        &rules,
    )
    .map_err(|error| StorageError::new("R2_SECOND_PHASE_TRANSITIVE", error))?;
    require(
        rejected.accepted == 0 && rejected.rejected == 1,
        "R2_SECOND_PHASE_TRANSITIVE",
    )?;

    let automatic = self::group("A-1", 5)?;
    let mut typed = self::group("A-1", 6)?;
    typed.selected_type = NumberType::Oem;
    let groups = [automatic, typed];
    let queries = [
        NumberQuery::exact(&groups[0]),
        NumberQuery::exact(&groups[1]),
    ];
    let typed_response = valid
        .replace(
            "\"match_type\":\"NUMBER_MATCH_UNKNOWN_TYPE\"",
            "\"match_type\":\"EXACT\"",
        )
        .replace(
            "\"offer_id\":",
            "\"request_raw\":\"A-1\",\"request_type\":\"OEM\",\"offer_id\":",
        );
    let (typed_rows, _) = parse_with_queries(
        typed_response.as_bytes(),
        WireFormat::Json,
        &groups,
        &queries,
        &rules,
    )
    .map_err(|error| StorageError::new("R2_BATCH_REQUEST_TYPE", error))?;
    require(
        typed_rows.len() == 1 && typed_rows[0].group_id == groups[1].id,
        "R2_BATCH_REQUEST_TYPE",
    )?;
    let ambiguous = typed_response.replace("\"request_type\":\"OEM\",", "");
    let (_, ambiguous) = parse_with_queries(
        ambiguous.as_bytes(),
        WireFormat::Json,
        &groups,
        &queries,
        &rules,
    )
    .map_err(|error| StorageError::new("R2_BATCH_AMBIGUOUS", error))?;
    require(
        ambiguous.accepted == 0 && ambiguous.rejected == 1,
        "R2_BATCH_AMBIGUOUS",
    )?;
    Ok(())
}

pub fn run(storage: &Storage) -> Result<String, StorageError> {
    parser_contract(storage)?;
    direct_and_transitive(storage)?;
    limits()?;
    dedup()?;
    capabilities()?;
    cancel_second_phase()?;
    Ok("{\"json_xml_links\":true,\"direct_without_recheck\":true,\"transitive_blocked\":true,\"reverse_blocked\":true,\"provenance_conflicts\":true,\"per_group_limit\":32,\"batch_limit\":200,\"exact_raw_dedup\":true,\"credentials_profile_key\":true,\"batch_search\":true,\"capability_fallback\":true,\"common_deadline\":true,\"cancel_second_phase\":true}".to_string())
}
