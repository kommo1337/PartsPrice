use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::analogs::NetworkAnalogLink;
use crate::db::new_uuid;
use crate::input::NumberType;
use crate::offers::{Group, MatchType, Offer};

pub const MAX_WORKERS: usize = 4;
pub const DEFAULT_DEADLINE_MS: u64 = 15_000;
pub const MAX_ANALOGS_PER_GROUP: usize = 32;
pub const MAX_ANALOGS_PER_SEARCH: usize = 200;
pub const ANALOG_LIMIT_MESSAGE: &str = "Достигнут лимит аналогов; уточните запрос";

#[derive(Clone)]
pub struct Cancellation(Arc<(Mutex<bool>, Condvar)>);

impl Cancellation {
    pub fn new() -> Self {
        Self(Arc::new((Mutex::new(false), Condvar::new())))
    }

    pub fn cancel(&self) {
        if let Ok(mut cancelled) = self.0.0.lock() {
            *cancelled = true;
            self.0.1.notify_all();
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.0.lock().map(|value| *value).unwrap_or(true)
    }

    pub fn check(&self) -> Result<(), String> {
        if self.is_cancelled() {
            Err("SEARCH_CANCELLED: операция отменена; полученные строки сохранены".to_string())
        } else {
            Ok(())
        }
    }

    pub fn wait(&self, duration: Duration, deadline: Instant) -> Result<(), String> {
        self.check()?;
        let left = deadline
            .checked_duration_since(Instant::now())
            .filter(|left| !left.is_zero())
            .ok_or_else(|| "DEADLINE_EXCEEDED: общий срок истёк".to_string())?;
        let cancelled = self
            .0
            .0
            .lock()
            .map_err(|_| "SEARCH_CANCELLED".to_string())?;
        let (cancelled, _) = self
            .0
            .1
            .wait_timeout(cancelled, duration.min(left))
            .map_err(|_| "SEARCH_CANCELLED".to_string())?;
        if *cancelled {
            return Err("SEARCH_CANCELLED: операция отменена".to_string());
        }
        drop(cancelled);
        if Instant::now() >= deadline {
            return Err("DEADLINE_EXCEEDED: общий срок истёк".to_string());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectionOption {
    pub id: String,
    pub label: String,
}

#[derive(Clone)]
pub struct SelectionResponse(Arc<(Mutex<Option<Option<String>>>, Condvar)>);

impl SelectionResponse {
    pub fn new() -> Self {
        Self(Arc::new((Mutex::new(None), Condvar::new())))
    }

    pub fn respond(&self, choice: Option<String>) {
        if let Ok(mut response) = self.0.0.lock()
            && response.is_none()
        {
            *response = Some(choice);
            self.0.1.notify_all();
        }
    }

    pub fn wait(&self, cancel: &Cancellation, deadline: Instant) -> Result<String, String> {
        let mut response = self.0.0.lock().map_err(|_| "SEARCH_CANCELLED")?;
        loop {
            if let Some(choice) = response.take() {
                return choice.ok_or_else(|| {
                    "SEARCH_CANCELLED: выбор бренда отменён; offers не вызывался".to_string()
                });
            }
            cancel.check()?;
            let left = deadline
                .checked_duration_since(Instant::now())
                .filter(|left| !left.is_zero())
                .ok_or_else(|| "DEADLINE_EXCEEDED: выбор бренда превысил общий срок".to_string())?;
            let (next, _) = self
                .0
                .1
                .wait_timeout(response, left.min(Duration::from_millis(25)))
                .map_err(|_| "SEARCH_CANCELLED")?;
            response = next;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceState {
    Disabled,
    NotConfigured,
    NotChecked,
    Queued,
    Searching,
    Ready,
    NoResults,
    Timeout,
    Error,
    UserActionRequired,
    Cancelled,
    Unavailable,
}

impl SourceState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Disabled => "Отключён",
            Self::NotConfigured => "Не настроен",
            Self::NotChecked => "Не проверен",
            Self::Queued => "Ожидание",
            Self::Searching => "Поиск",
            Self::Ready => "Готово",
            Self::NoResults => "Нет результатов",
            Self::Timeout => "Тайм-аут",
            Self::Error => "Ошибка",
            Self::UserActionRequired => "Требуется действие пользователя",
            Self::Cancelled => "Отменено",
            Self::Unavailable => "Недоступен",
        }
    }

    pub fn terminal(self) -> bool {
        !matches!(self, Self::Queued | Self::Searching)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SearchMode {
    Exact,
    AnalogNumber,
}

#[derive(Clone, Debug)]
pub struct NumberQuery {
    pub raw: String,
    pub normalized: String,
    pub selected_type: NumberType,
    pub mode: SearchMode,
    pub group_ids: Vec<[u8; 16]>,
    pub direct_links: Vec<NetworkAnalogLink>,
}

impl NumberQuery {
    pub fn exact(group: &Group) -> Self {
        Self {
            raw: group.raw.clone(),
            normalized: group.normalized.clone(),
            selected_type: group.selected_type,
            mode: SearchMode::Exact,
            group_ids: vec![group.id],
            direct_links: Vec::new(),
        }
    }
}

#[derive(Clone)]
pub struct AdapterRequest {
    pub search_id: [u8; 16],
    pub source_attempt_id: [u8; 16],
    pub source_id: [u8; 16],
    pub groups: Vec<Group>,
    pub queries: Vec<NumberQuery>,
    pub deadline: Instant,
}

#[derive(Clone, Debug, Default)]
pub struct Completion {
    pub incomplete: bool,
    pub reason: Option<String>,
    pub analog_links: Vec<NetworkAnalogLink>,
}

pub trait SearchAdapter: Send + Sync {
    fn search(
        &self,
        request: AdapterRequest,
        cancel: Cancellation,
        emit: &dyn Fn(Vec<Offer>),
    ) -> Result<Completion, String>;
}

impl<F> SearchAdapter for F
where
    F: Fn(AdapterRequest, Cancellation, &dyn Fn(Vec<Offer>)) -> Result<Completion, String>
        + Send
        + Sync,
{
    fn search(
        &self,
        request: AdapterRequest,
        cancel: Cancellation,
        emit: &dyn Fn(Vec<Offer>),
    ) -> Result<Completion, String> {
        self(request, cancel, emit)
    }
}

#[derive(Clone)]
pub struct SearchSource {
    pub id: [u8; 16],
    pub name: String,
    pub adapter: Arc<dyn SearchAdapter>,
    pub batch_search: bool,
    pub timeout_ms: u64,
    pub search_exact: bool,
    pub direct_analogs: bool,
    pub search_analog_number: bool,
    pub credentials_profile: Option<String>,
}

#[derive(Clone)]
pub enum Event {
    State {
        search_id: [u8; 16],
        source_id: [u8; 16],
        source_attempt_id: [u8; 16],
        source_name: String,
        state: SourceState,
        reason: Option<String>,
    },
    Rows {
        search_id: [u8; 16],
        source_id: [u8; 16],
        source_attempt_id: [u8; 16],
        rows: Vec<Offer>,
    },
    AnalogLinks {
        search_id: [u8; 16],
        source_id: [u8; 16],
        source_attempt_id: [u8; 16],
        links: Vec<NetworkAnalogLink>,
    },
    BrandSelection {
        search_id: [u8; 16],
        source_id: [u8; 16],
        source_attempt_id: [u8; 16],
        group_id: [u8; 16],
        number: String,
        options: Vec<SelectionOption>,
        response: SelectionResponse,
    },
    Complete {
        search_id: [u8; 16],
        source_id: [u8; 16],
        source_attempt_id: [u8; 16],
        source_name: String,
        state: SourceState,
        row_count: usize,
        incomplete: bool,
        reason: Option<String>,
    },
}

#[derive(Clone)]
struct Work {
    source: SearchSource,
    request: AdapterRequest,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct RequestKey {
    attempt: [u8; 16],
    fingerprint: String,
}

pub fn request_dedup_key(
    source_id: &[u8; 16],
    raw: &str,
    selected_type: NumberType,
    mode: SearchMode,
    credentials_profile: Option<&str>,
) -> String {
    let mut key = String::new();
    for value in [
        crate::sha256::hex(source_id),
        raw.to_string(),
        selected_type.as_str().to_string(),
        match mode {
            SearchMode::Exact => "EXACT",
            SearchMode::AnalogNumber => "ANALOG_NUMBER",
        }
        .to_string(),
        credentials_profile
            .map(str::to_string)
            .unwrap_or_else(|| "\0NO_PROFILE".to_string()),
    ] {
        key.push_str(&value.len().to_string());
        key.push(':');
        key.push_str(&value);
        key.push('|');
    }
    key
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct FanoutKey {
    group_id: [u8; 16],
    target_raw: String,
    target_type: String,
    target_brand: Option<String>,
}

impl FanoutKey {
    fn new(link: &NetworkAnalogLink) -> Self {
        Self {
            group_id: link.request_group_id,
            target_raw: link.target_raw.clone(),
            target_type: link.target_type.clone(),
            target_brand: link.target_brand.clone(),
        }
    }
}

struct Queue {
    pending: VecDeque<Work>,
    attempts: HashSet<([u8; 16], [u8; 16])>,
    active_sources: HashSet<[u8; 16]>,
    active_counts: HashMap<[u8; 16], usize>,
    active: usize,
    max_active: usize,
    max_per_source: usize,
    remaining: HashMap<[u8; 16], usize>,
    phase_one_remaining: HashMap<[u8; 16], usize>,
    rows: HashMap<[u8; 16], usize>,
    incomplete: HashSet<[u8; 16]>,
    failed: HashSet<[u8; 16]>,
    failure_states: HashMap<[u8; 16], SourceState>,
    notices: HashMap<[u8; 16], String>,
    sources: HashMap<[u8; 16], SearchSource>,
    deadlines: HashMap<[u8; 16], Instant>,
    groups: Vec<Group>,
    collected_links: HashMap<([u8; 16], [u8; 16]), Vec<NetworkAnalogLink>>,
    full_analogs: HashSet<([u8; 16], [u8; 16], FanoutKey)>,
    scheduled_analogs: HashMap<FanoutKey, HashSet<[u8; 16]>>,
}

struct Shared {
    queue: Mutex<Queue>,
    wake: Condvar,
    cancelled: Cancellation,
    sender: Sender<Event>,
}

impl Shared {
    fn publish(&self, work: &Work, event: Event) -> bool {
        let accepted = self.queue.lock().is_ok_and(|queue| {
            !self.cancelled.is_cancelled()
                && queue
                    .attempts
                    .contains(&(work.request.search_id, work.request.source_attempt_id))
        });
        if accepted {
            let _ = self.sender.send(event);
        }
        accepted
    }
}

pub struct Search {
    pub id: [u8; 16],
    pub deadline: Instant,
    shared: Arc<Shared>,
    groups: Vec<Group>,
    workers: Mutex<Vec<JoinHandle<()>>>,
}

impl Search {
    pub fn start(
        groups: Vec<Group>,
        sources: Vec<SearchSource>,
        deadline_ms: u64,
        sender: Sender<Event>,
    ) -> Result<Self, String> {
        if !(5_000..=60_000).contains(&deadline_ms) {
            return Err("SOURCE_DEADLINE_RANGE: допустимо 5…60 секунд".to_string());
        }
        if groups.is_empty() || groups.len() > 100 {
            return Err("SEARCH_BATCH_RANGE: требуется 1…100 строк".to_string());
        }
        let id = new_uuid().map_err(|error| error.to_string())?;
        let started = Instant::now();
        let deadline = started
            .checked_add(Duration::from_millis(deadline_ms))
            .ok_or_else(|| "SOURCE_DEADLINE_RANGE".to_string())?;
        let cancelled = Cancellation::new();
        let mut queue = Queue {
            pending: VecDeque::new(),
            attempts: HashSet::new(),
            active_sources: HashSet::new(),
            active_counts: HashMap::new(),
            active: 0,
            max_active: 0,
            max_per_source: 0,
            remaining: HashMap::new(),
            phase_one_remaining: HashMap::new(),
            rows: HashMap::new(),
            incomplete: HashSet::new(),
            failed: HashSet::new(),
            failure_states: HashMap::new(),
            notices: HashMap::new(),
            sources: HashMap::new(),
            deadlines: HashMap::new(),
            groups: groups.clone(),
            collected_links: HashMap::new(),
            full_analogs: HashSet::new(),
            scheduled_analogs: HashMap::new(),
        };
        for source in sources {
            if !(5_000..=60_000).contains(&source.timeout_ms) {
                return Err("SOURCE_DEADLINE_RANGE: допустимо 5…60 секунд".to_string());
            }
            if source.name.trim().is_empty() || queue.sources.contains_key(&source.id) {
                return Err(
                    "SOURCE_DUPLICATE: источник должен иметь уникальный ID и имя".to_string(),
                );
            }
            if !source.search_exact {
                continue;
            }
            let attempt = new_uuid().map_err(|error| error.to_string())?;
            let source_deadline = deadline.min(
                started
                    .checked_add(Duration::from_millis(source.timeout_ms))
                    .ok_or_else(|| "SOURCE_DEADLINE_RANGE".to_string())?,
            );
            let requests = exact_requests(id, attempt, &source, &groups, source_deadline)?;
            queue.attempts.insert((id, attempt));
            queue.remaining.insert(source.id, requests.len());
            queue.phase_one_remaining.insert(source.id, requests.len());
            queue.rows.insert(source.id, 0);
            queue.deadlines.insert(source.id, source_deadline);
            if let Some(first) = requests.first() {
                shared_publish_initial(&sender, first);
            }
            queue.pending.extend(requests);
            queue.sources.insert(source.id, source);
        }
        let shared = Arc::new(Shared {
            queue: Mutex::new(queue),
            wake: Condvar::new(),
            cancelled,
            sender,
        });
        let search = Self {
            id,
            deadline,
            shared,
            groups,
            workers: Mutex::new(Vec::new()),
        };
        search.ensure_workers()?;
        Ok(search)
    }

    fn ensure_workers(&self) -> Result<(), String> {
        let mut workers = self.workers.lock().map_err(|_| "WORKER_FAILED")?;
        workers.retain(|worker| !worker.is_finished());
        while workers.len() < MAX_WORKERS {
            let shared = Arc::clone(&self.shared);
            workers.push(
                thread::Builder::new()
                    .name("partsprice-search".to_string())
                    .spawn(move || worker_loop(shared))
                    .map_err(|_| "WORKER_CREATE: не удалось создать поисковый worker")?,
            );
        }
        Ok(())
    }

    pub fn cancel(&self) {
        self.shared.cancelled.cancel();
        self.shared.wake.notify_all();
    }

    pub fn retry(
        &self,
        source: SearchSource,
        failed_attempt: [u8; 16],
    ) -> Result<[u8; 16], String> {
        self.shared.cancelled.check()?;
        if !(5_000..=60_000).contains(&source.timeout_ms) {
            return Err("SOURCE_DEADLINE_RANGE: допустимо 5…60 секунд".to_string());
        }
        if !source.search_exact {
            return Err("SOURCE_RETRY_STATE: SEARCH_EXACT не подтверждена".to_string());
        }
        let attempt = new_uuid().map_err(|error| error.to_string())?;
        let deadline = Instant::now()
            .checked_add(Duration::from_millis(source.timeout_ms))
            .ok_or_else(|| "SOURCE_DEADLINE_RANGE".to_string())?;
        {
            let mut queue = self.shared.queue.lock().map_err(|_| "WORKER_FAILED")?;
            if !queue.failed.contains(&source.id) {
                return Err("SOURCE_RETRY_STATE: повтор доступен только failed/timeout".to_string());
            }
            if queue.active_sources.contains(&source.id)
                || queue.pending.iter().any(|pending| {
                    pending.source.id == source.id
                        && pending.request.source_attempt_id == failed_attempt
                })
            {
                return Err("SOURCE_RETRY_ACTIVE: прежняя попытка ещё выполняется".to_string());
            }
            let requests = exact_requests(self.id, attempt, &source, &self.groups, deadline)?;
            queue.attempts.insert((self.id, attempt));
            queue.remaining.insert(source.id, requests.len());
            queue.phase_one_remaining.insert(source.id, requests.len());
            queue.rows.insert(source.id, 0);
            queue.failed.remove(&source.id);
            queue.failure_states.remove(&source.id);
            queue.incomplete.remove(&source.id);
            queue.notices.remove(&source.id);
            queue.deadlines.insert(source.id, deadline);
            queue.collected_links.remove(&(source.id, failed_attempt));
            queue
                .full_analogs
                .retain(|(id, attempt, _)| (*id, *attempt) != (source.id, failed_attempt));
            for attempts in queue.scheduled_analogs.values_mut() {
                attempts.remove(&failed_attempt);
            }
            queue
                .scheduled_analogs
                .retain(|_, attempts| !attempts.is_empty());
            if let Some(first) = requests.first() {
                shared_publish_initial(&self.shared.sender, first);
            }
            queue.pending.extend(requests);
            queue.sources.insert(source.id, source);
        }
        self.ensure_workers()?;
        self.shared.wake.notify_all();
        Ok(attempt)
    }

    pub fn progress(&self) -> (usize, usize, usize) {
        self.shared.queue.lock().map_or((0, 0, 0), |queue| {
            (queue.pending.len(), queue.active, queue.max_active)
        })
    }

    pub fn remaining_ms(&self) -> u128 {
        self.deadline
            .saturating_duration_since(Instant::now())
            .as_millis()
    }

    pub fn max_per_source(&self) -> usize {
        self.shared
            .queue
            .lock()
            .map_or(0, |queue| queue.max_per_source)
    }

    pub fn analog_usage(&self) -> (usize, usize) {
        self.shared.queue.lock().map_or((0, 0), |queue| {
            (
                queue.scheduled_analogs.len(),
                queue
                    .pending
                    .iter()
                    .flat_map(|work| work.request.queries.iter())
                    .filter(|query| query.mode == SearchMode::AnalogNumber)
                    .count(),
            )
        })
    }

    pub fn shutdown(&mut self) {
        self.cancel();
        if let Ok(mut workers) = self.workers.lock() {
            for worker in workers.drain(..) {
                let _ = worker.join();
            }
        }
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn exact_requests(
    search_id: [u8; 16],
    attempt: [u8; 16],
    source: &SearchSource,
    groups: &[Group],
    deadline: Instant,
) -> Result<Vec<Work>, String> {
    let mut queries = Vec::<NumberQuery>::new();
    let mut indices = HashMap::<RequestKey, usize>::new();
    for group in groups {
        let key = RequestKey {
            attempt,
            fingerprint: request_dedup_key(
                &source.id,
                &group.raw,
                group.selected_type,
                SearchMode::Exact,
                source.credentials_profile.as_deref(),
            ),
        };
        if let Some(index) = indices.get(&key).copied() {
            queries[index].group_ids.push(group.id);
        } else {
            indices.insert(key, queries.len());
            queries.push(NumberQuery::exact(group));
        }
    }
    let requests = if source.batch_search {
        vec![AdapterRequest {
            search_id,
            source_attempt_id: attempt,
            source_id: source.id,
            groups: groups.to_vec(),
            queries,
            deadline,
        }]
    } else {
        queries
            .into_iter()
            .map(|query| {
                let groups = groups
                    .iter()
                    .filter(|group| query.group_ids.contains(&group.id))
                    .cloned()
                    .collect();
                AdapterRequest {
                    search_id,
                    source_attempt_id: attempt,
                    source_id: source.id,
                    groups,
                    queries: vec![query],
                    deadline,
                }
            })
            .collect()
    };
    Ok(requests
        .into_iter()
        .map(|request| Work {
            source: source.clone(),
            request,
        })
        .collect())
}

fn shared_publish_initial(sender: &Sender<Event>, work: &Work) {
    let _ = sender.send(Event::State {
        search_id: work.request.search_id,
        source_id: work.source.id,
        source_attempt_id: work.request.source_attempt_id,
        source_name: work.source.name.clone(),
        state: SourceState::Queued,
        reason: None,
    });
}

fn failure_state(error: &str) -> SourceState {
    if error.contains("DEADLINE_EXCEEDED") {
        SourceState::Timeout
    } else if error.contains("SEARCH_CANCELLED") {
        SourceState::Cancelled
    } else if error.contains("ACCESS_DENIED") || error.contains("USER_ACTION") {
        SourceState::UserActionRequired
    } else if error.contains("TEMPORARY_NETWORK") {
        SourceState::Unavailable
    } else {
        SourceState::Error
    }
}

fn publish_rows(shared: &Shared, work: &Work, rows: Vec<Offer>) {
    if rows.is_empty() {
        return;
    }
    let count = rows.len();
    let accepted = shared.publish(
        work,
        Event::Rows {
            search_id: work.request.search_id,
            source_id: work.source.id,
            source_attempt_id: work.request.source_attempt_id,
            rows,
        },
    );
    if accepted && let Ok(mut queue) = shared.queue.lock() {
        *queue.rows.entry(work.source.id).or_default() += count;
    }
}

fn clone_for_group(offer: &Offer, group_id: [u8; 16], first: bool) -> Result<Offer, String> {
    let mut cloned = offer.clone();
    cloned.group_id = group_id;
    if !first {
        cloned.id = new_uuid().map_err(|error| error.to_string())?;
    }
    Ok(cloned)
}

fn normalize_rows(work: &Work, rows: Vec<Offer>) -> Result<Vec<Offer>, String> {
    let mut output = Vec::new();
    for row in rows {
        let query = work
            .request
            .queries
            .iter()
            .find(|query| query.group_ids.contains(&row.group_id))
            .ok_or_else(|| "RESPONSE_REQUEST_GROUP: группа отсутствует в запросе".to_string())?;
        match query.mode {
            SearchMode::Exact => {
                for (index, group_id) in query.group_ids.iter().enumerate() {
                    output.push(clone_for_group(&row, *group_id, index == 0)?);
                }
            }
            SearchMode::AnalogNumber => {
                if row.offered_normalized != query.normalized
                    || row.offered_type != query.selected_type.as_str()
                {
                    return Err(
                        "ANALOG_TRANSITIVE_REJECTED: ответ второй фазы содержит другой номер"
                            .to_string(),
                    );
                }
                for (index, group_id) in query.group_ids.iter().enumerate() {
                    let link = query
                        .direct_links
                        .iter()
                        .find(|link| {
                            link.request_group_id == *group_id
                                && link.target_normalized == row.offered_normalized
                                && link.target_type == row.offered_type
                                && link
                                    .target_brand
                                    .as_ref()
                                    .is_none_or(|brand| row.brand.as_ref() == Some(brand))
                        })
                        .ok_or_else(|| {
                            "ANALOG_PROVENANCE_REJECTED: связь второй фазы не подтверждена"
                                .to_string()
                        })?;
                    let mut cloned = clone_for_group(&row, *group_id, index == 0)?;
                    cloned.match_type = MatchType::DirectAnalog;
                    cloned.analog_provenance = Some(link.provenance_label(&work.source.name));
                    output.push(cloned);
                }
            }
        }
    }
    Ok(output)
}

fn valid_link(work: &Work, link: &NetworkAnalogLink) -> bool {
    if link.validate_stored().is_err() || link.source_id != work.source.id {
        return false;
    }
    let Some(group) = work
        .request
        .groups
        .iter()
        .find(|group| group.id == link.request_group_id)
    else {
        return false;
    };
    work.request
        .queries
        .iter()
        .any(|query| query.mode == SearchMode::Exact && query.group_ids.contains(&group.id))
        && group.raw == link.source_raw
        && group.normalized == link.source_normalized
        && (group.selected_type == NumberType::Auto
            || group.selected_type.as_str() == link.source_type)
}

fn prepare_direct(
    work: &Work,
    pending: Vec<Offer>,
    completion: &Completion,
) -> (Vec<NetworkAnalogLink>, Vec<Offer>, Vec<FanoutKey>, bool) {
    if !work.source.direct_analogs {
        return (Vec::new(), Vec::new(), Vec::new(), !pending.is_empty());
    }
    let links: Vec<_> = completion
        .analog_links
        .iter()
        .filter(|link| valid_link(work, link))
        .cloned()
        .collect();
    let invalid_links = links.len() != completion.analog_links.len();
    let mut rows = Vec::new();
    let mut full = Vec::new();
    let mut rejected = invalid_links;
    for mut row in pending {
        let Some(link) = links.iter().find(|link| {
            link.request_group_id == row.group_id
                && link.target_normalized == row.offered_normalized
                && link.target_type == row.offered_type
                && link
                    .target_brand
                    .as_ref()
                    .is_none_or(|brand| row.brand.as_ref() == Some(brand))
        }) else {
            rejected = true;
            continue;
        };
        row.analog_provenance = Some(link.provenance_label(&work.source.name));
        full.push(FanoutKey::new(link));
        rows.push(row);
    }
    (links, rows, full, rejected)
}

fn add_notice(queue: &mut Queue, source_id: [u8; 16], notice: &str) {
    queue
        .notices
        .entry(source_id)
        .and_modify(|current| {
            if !current.contains(notice) {
                current.push_str("; ");
                current.push_str(notice);
            }
        })
        .or_insert_with(|| notice.to_string());
}

fn schedule_second_phase(
    queue: &mut Queue,
    source_id: [u8; 16],
    attempt: [u8; 16],
    search_id: [u8; 16],
) {
    let Some(links) = queue.collected_links.remove(&(source_id, attempt)) else {
        return;
    };
    let Some(source) = queue.sources.get(&source_id).cloned() else {
        return;
    };
    if !source.search_analog_number || links.is_empty() {
        return;
    }
    let mut queries = Vec::<NumberQuery>::new();
    let mut indices = HashMap::<RequestKey, usize>::new();
    let mut limited = false;
    for link in links {
        let fanout = FanoutKey::new(&link);
        if queue
            .full_analogs
            .contains(&(source_id, attempt, fanout.clone()))
        {
            continue;
        }
        let already_scheduled = queue
            .scheduled_analogs
            .get(&fanout)
            .is_some_and(|attempts| attempts.contains(&attempt));
        if !already_scheduled {
            let per_group = queue
                .scheduled_analogs
                .keys()
                .filter(|key| key.group_id == link.request_group_id)
                .count();
            if per_group >= MAX_ANALOGS_PER_GROUP
                || queue.scheduled_analogs.len() >= MAX_ANALOGS_PER_SEARCH
            {
                limited = true;
                continue;
            }
            queue
                .scheduled_analogs
                .entry(fanout)
                .or_default()
                .insert(attempt);
        }
        let Ok(selected_type) = NumberType::parse(&link.target_type)
            .filter(|kind| *kind != NumberType::Auto)
            .ok_or_else(|| "ANALOG_NUMBER_TYPE".to_string())
        else {
            limited = true;
            continue;
        };
        let key = RequestKey {
            attempt,
            fingerprint: request_dedup_key(
                &source_id,
                &link.target_raw,
                selected_type,
                SearchMode::AnalogNumber,
                source.credentials_profile.as_deref(),
            ),
        };
        let index = indices.get(&key).copied().unwrap_or_else(|| {
            let index = queries.len();
            indices.insert(key, index);
            queries.push(NumberQuery {
                raw: link.target_raw.clone(),
                normalized: link.target_normalized.clone(),
                selected_type,
                mode: SearchMode::AnalogNumber,
                group_ids: Vec::new(),
                direct_links: Vec::new(),
            });
            index
        });
        if !queries[index].group_ids.contains(&link.request_group_id) {
            queries[index].group_ids.push(link.request_group_id);
        }
        if !queries[index]
            .direct_links
            .iter()
            .any(|existing| existing.same_observation(&link))
        {
            queries[index].direct_links.push(link);
        }
    }
    if limited {
        queue.incomplete.insert(source_id);
        add_notice(
            queue,
            source_id,
            &format!("ANALOG_FANOUT_LIMIT: {ANALOG_LIMIT_MESSAGE}"),
        );
    }
    if queries.is_empty() {
        return;
    }
    let deadline = queue.deadlines.get(&source_id).copied().unwrap_or_else(|| {
        Instant::now()
            .checked_add(Duration::from_millis(DEFAULT_DEADLINE_MS))
            .unwrap_or_else(Instant::now)
    });
    let requests = if source.batch_search {
        vec![AdapterRequest {
            search_id,
            source_attempt_id: attempt,
            source_id,
            groups: queue.groups.clone(),
            queries,
            deadline,
        }]
    } else {
        queries
            .into_iter()
            .map(|query| {
                let groups = queue
                    .groups
                    .iter()
                    .filter(|group| query.group_ids.contains(&group.id))
                    .cloned()
                    .collect();
                AdapterRequest {
                    search_id,
                    source_attempt_id: attempt,
                    source_id,
                    groups,
                    queries: vec![query],
                    deadline,
                }
            })
            .collect()
    };
    queue.remaining.insert(source_id, requests.len());
    queue
        .pending
        .extend(requests.into_iter().map(|request| Work {
            source: source.clone(),
            request,
        }));
}

fn worker_loop(shared: Arc<Shared>) {
    loop {
        let work = {
            let Ok(mut queue) = shared.queue.lock() else {
                return;
            };
            if shared.cancelled.is_cancelled() {
                queue.pending.clear();
                return;
            }
            let index = queue
                .pending
                .iter()
                .position(|work| !queue.active_sources.contains(&work.source.id));
            let Some(index) = index else {
                if queue.pending.is_empty() {
                    return;
                }
                drop(queue);
                thread::yield_now();
                continue;
            };
            let Some(work) = queue.pending.remove(index) else {
                return;
            };
            queue.active += 1;
            queue.max_active = queue.max_active.max(queue.active);
            queue.active_sources.insert(work.source.id);
            let active = {
                let active = queue.active_counts.entry(work.source.id).or_default();
                *active += 1;
                *active
            };
            queue.max_per_source = queue.max_per_source.max(active);
            work
        };
        shared.publish(
            &work,
            Event::State {
                search_id: work.request.search_id,
                source_id: work.source.id,
                source_attempt_id: work.request.source_attempt_id,
                source_name: work.source.name.clone(),
                state: SourceState::Searching,
                reason: None,
            },
        );
        let pending_direct = Arc::new(Mutex::new(Vec::<Offer>::new()));
        let callback_error = Arc::new(Mutex::new(None::<String>));
        let callback_shared = Arc::clone(&shared);
        let callback_work = work.clone();
        let callback_pending = Arc::clone(&pending_direct);
        let callback_failure = Arc::clone(&callback_error);
        let emit = |rows: Vec<Offer>| {
            if callback_failure
                .lock()
                .map(|failure| failure.is_some())
                .unwrap_or(true)
            {
                return;
            }
            match normalize_rows(&callback_work, rows) {
                Ok(rows) => {
                    let mut immediate = Vec::new();
                    let exact_phase = callback_work
                        .request
                        .queries
                        .iter()
                        .all(|query| query.mode == SearchMode::Exact);
                    for row in rows {
                        if exact_phase && row.match_type == MatchType::DirectAnalog {
                            if callback_work.source.direct_analogs
                                && let Ok(mut pending) = callback_pending.lock()
                            {
                                pending.push(row);
                            }
                        } else {
                            immediate.push(row);
                        }
                    }
                    publish_rows(&callback_shared, &callback_work, immediate);
                }
                Err(error) => {
                    if let Ok(mut failure) = callback_failure.lock() {
                        *failure = Some(error);
                    }
                }
            }
        };
        let adapter_result = catch_unwind(AssertUnwindSafe(|| {
            work.source
                .adapter
                .search(work.request.clone(), shared.cancelled.clone(), &emit)
        }))
        .unwrap_or_else(|_| Err("WORKER_FAILED: ошибка изолирована в источнике".to_string()));
        let result = callback_error
            .lock()
            .ok()
            .and_then(|mut failure| failure.take())
            .map_or(adapter_result, Err);
        let pending = pending_direct
            .lock()
            .map(|mut pending| std::mem::take(&mut *pending))
            .unwrap_or_default();
        let exact_phase = work
            .request
            .queries
            .iter()
            .all(|query| query.mode == SearchMode::Exact);
        let (links, direct_rows, full, rejected) = match &result {
            Ok(completion) if exact_phase => prepare_direct(&work, pending, completion),
            _ => (Vec::new(), Vec::new(), Vec::new(), false),
        };
        publish_rows(&shared, &work, direct_rows);
        let link_event = if links.is_empty() {
            None
        } else {
            Some(Event::AnalogLinks {
                search_id: work.request.search_id,
                source_id: work.source.id,
                source_attempt_id: work.request.source_attempt_id,
                links,
            })
        };
        let mut completed = None;
        let mut failed_event = None;
        let mut final_reason = None;
        if let Ok(mut queue) = shared.queue.lock() {
            queue.active = queue.active.saturating_sub(1);
            queue.active_sources.remove(&work.source.id);
            if let Some(active) = queue.active_counts.get_mut(&work.source.id) {
                *active = active.saturating_sub(1);
            }
            let remaining = queue.remaining.entry(work.source.id).or_default();
            *remaining = remaining.saturating_sub(1);
            if exact_phase {
                let initial = queue.phase_one_remaining.entry(work.source.id).or_default();
                *initial = initial.saturating_sub(1);
            }
            match &result {
                Ok(completion) => {
                    if completion.incomplete {
                        queue.incomplete.insert(work.source.id);
                    }
                    if let Some(reason) = &completion.reason {
                        add_notice(&mut queue, work.source.id, reason);
                    }
                    if let Some(event) = &link_event
                        && let Event::AnalogLinks { links, .. } = event
                    {
                        queue
                            .collected_links
                            .entry((work.source.id, work.request.source_attempt_id))
                            .or_default()
                            .extend(links.clone());
                    }
                    for key in full {
                        queue.full_analogs.insert((
                            work.source.id,
                            work.request.source_attempt_id,
                            key,
                        ));
                    }
                }
                Err(error) => {
                    let state = failure_state(error);
                    queue.failed.insert(work.source.id);
                    queue.failure_states.insert(work.source.id, state);
                    add_notice(&mut queue, work.source.id, error);
                    failed_event = Some(Event::State {
                        search_id: work.request.search_id,
                        source_id: work.source.id,
                        source_attempt_id: work.request.source_attempt_id,
                        source_name: work.source.name.clone(),
                        state,
                        reason: Some(error.clone()),
                    });
                }
            }
            if rejected {
                queue.incomplete.insert(work.source.id);
                add_notice(
                    &mut queue,
                    work.source.id,
                    "ANALOG_PROVENANCE_REJECTED: неподтверждённые связи или строки аналогов отклонены",
                );
            }
            if exact_phase && queue.phase_one_remaining.get(&work.source.id) == Some(&0) {
                schedule_second_phase(
                    &mut queue,
                    work.source.id,
                    work.request.source_attempt_id,
                    work.request.search_id,
                );
            }
            if queue.remaining.get(&work.source.id) == Some(&0) {
                let count = queue.rows.get(&work.source.id).copied().unwrap_or(0);
                let state = if shared.cancelled.is_cancelled() {
                    SourceState::Cancelled
                } else if let Some(state) = queue.failure_states.get(&work.source.id) {
                    *state
                } else if count == 0 {
                    SourceState::NoResults
                } else {
                    SourceState::Ready
                };
                final_reason = queue.notices.get(&work.source.id).cloned();
                completed = Some((state, count, queue.incomplete.contains(&work.source.id)));
            }
        }
        if let Some(event) = link_event {
            shared.publish(&work, event);
        }
        if let Some(event) = failed_event {
            shared.publish(&work, event);
        }
        if let Some((state, row_count, incomplete)) = completed {
            shared.publish(
                &work,
                Event::Complete {
                    search_id: work.request.search_id,
                    source_id: work.source.id,
                    source_attempt_id: work.request.source_attempt_id,
                    source_name: work.source.name.clone(),
                    state,
                    row_count,
                    incomplete,
                    reason: final_reason,
                },
            );
        }
        shared.wake.notify_all();
    }
}

#[derive(Default)]
pub struct View {
    pub search_id: Option<[u8; 16]>,
    pub attempts: HashMap<[u8; 16], [u8; 16]>,
    pub states: BTreeMap<[u8; 16], (SourceState, Option<String>)>,
    pub names: BTreeMap<[u8; 16], String>,
    pub counts: BTreeMap<[u8; 16], usize>,
    pub rows: Vec<Offer>,
    pub previous: Vec<Offer>,
    pub links: Vec<NetworkAnalogLink>,
    pub previous_links: Vec<NetworkAnalogLink>,
    pub rejected_events: usize,
    pub incomplete: bool,
}

impl View {
    pub fn begin(&mut self, search_id: [u8; 16]) {
        self.search_id = Some(search_id);
        self.attempts.clear();
        self.states.clear();
        self.names.clear();
        self.counts.clear();
        self.rows.clear();
        self.previous.clear();
        self.links.clear();
        self.previous_links.clear();
        self.rejected_events = 0;
        self.incomplete = false;
    }

    fn accepts(&self, search_id: &[u8; 16], attempt: &[u8; 16]) -> bool {
        self.search_id.as_ref() == Some(search_id)
            && self.attempts.values().any(|current| current == attempt)
    }

    pub fn apply(&mut self, event: Event) -> bool {
        let (search_id, source_id, attempt) = match &event {
            Event::State {
                search_id,
                source_id,
                source_attempt_id,
                ..
            }
            | Event::Rows {
                search_id,
                source_id,
                source_attempt_id,
                ..
            }
            | Event::AnalogLinks {
                search_id,
                source_id,
                source_attempt_id,
                ..
            }
            | Event::BrandSelection {
                search_id,
                source_id,
                source_attempt_id,
                ..
            }
            | Event::Complete {
                search_id,
                source_id,
                source_attempt_id,
                ..
            } => (*search_id, *source_id, *source_attempt_id),
        };
        if self.search_id != Some(search_id) {
            self.rejected_events += 1;
            return false;
        }
        if matches!(
            event,
            Event::State {
                state: SourceState::Queued,
                ..
            }
        ) {
            self.attempts.insert(source_id, attempt);
        }
        if !self.accepts(&search_id, &attempt) {
            self.rejected_events += 1;
            return false;
        }
        match event {
            Event::State {
                source_name,
                state,
                reason,
                ..
            } => {
                self.names.insert(source_id, source_name);
                self.states.insert(source_id, (state, reason));
            }
            Event::Rows { mut rows, .. } => {
                if rows.iter().any(|row| {
                    row.search_id != Some(search_id)
                        || row.source_attempt_id != attempt
                        || row.source_id != Some(source_id)
                }) {
                    self.rejected_events += 1;
                    return false;
                }
                let mut combined = std::mem::take(&mut self.rows);
                combined.append(&mut rows);
                if crate::offers::dedup(&mut combined).is_err() {
                    self.rejected_events += 1;
                    return false;
                }
                self.rows = combined;
            }
            Event::AnalogLinks { links, .. } => {
                if links.iter().any(|link| link.source_id != source_id) {
                    self.rejected_events += 1;
                    return false;
                }
                for link in links {
                    if !self
                        .links
                        .iter()
                        .any(|existing| existing.same_observation(&link))
                    {
                        self.links.push(link);
                    }
                }
            }
            Event::BrandSelection { .. } => {}
            Event::Complete {
                source_name,
                state,
                row_count,
                incomplete,
                reason,
                ..
            } => {
                self.names.insert(source_id, source_name);
                self.counts.insert(source_id, row_count);
                self.incomplete |= incomplete;
                let reason = reason.or_else(|| {
                    self.states
                        .get(&source_id)
                        .and_then(|(_, reason)| reason.clone())
                });
                self.states.insert(source_id, (state, reason));
            }
        }
        true
    }

    pub fn retry(&mut self, source_id: [u8; 16], attempt: [u8; 16]) -> Result<(), String> {
        if self.attempts.get(&source_id) != Some(&attempt)
            || !self.states.get(&source_id).is_some_and(|(state, _)| {
                matches!(
                    state,
                    SourceState::Error | SourceState::Timeout | SourceState::Unavailable
                )
            })
        {
            return Err("SOURCE_RETRY_STATE".to_string());
        }
        let mut previous = Vec::new();
        self.rows.retain_mut(|row| {
            if row.source_id == Some(source_id) && row.source_attempt_id == attempt {
                row.diagnostic = Some(match row.diagnostic.take() {
                    Some(value) => format!("Прежняя попытка; {value}"),
                    None => "Прежняя попытка".to_string(),
                });
                previous.push(row.clone());
                false
            } else {
                true
            }
        });
        self.previous.append(&mut previous);
        let (previous_links, current_links): (Vec<_>, Vec<_>) = self
            .links
            .drain(..)
            .partition(|link| link.source_id == source_id);
        self.previous_links.extend(previous_links);
        self.links = current_links;
        self.attempts.remove(&source_id);
        self.states.remove(&source_id);
        Ok(())
    }

    pub fn all_rows(&self) -> Vec<Offer> {
        let mut rows = self.previous.clone();
        rows.extend(self.rows.clone());
        rows
    }

    pub fn progress(&self) -> (usize, usize, usize) {
        let complete = self
            .states
            .values()
            .filter(|(state, _)| state.terminal())
            .count();
        let active = self
            .states
            .values()
            .filter(|(state, _)| !state.terminal())
            .count();
        (complete, self.attempts.len(), active)
    }
}
