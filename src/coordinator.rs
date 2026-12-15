use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::db::new_uuid;
use crate::offers::{Group, Offer};

pub const MAX_WORKERS: usize = 4;
pub const DEFAULT_DEADLINE_MS: u64 = 15_000;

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

#[derive(Clone)]
pub struct AdapterRequest {
    pub search_id: [u8; 16],
    pub source_attempt_id: [u8; 16],
    pub source_id: [u8; 16],
    pub groups: Vec<Group>,
    pub deadline: Instant,
}

#[derive(Clone, Debug, Default)]
pub struct Completion {
    pub incomplete: bool,
    pub reason: Option<String>,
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
    Complete {
        search_id: [u8; 16],
        source_id: [u8; 16],
        source_attempt_id: [u8; 16],
        source_name: String,
        state: SourceState,
        row_count: usize,
        incomplete: bool,
    },
}

#[derive(Clone)]
struct Work {
    source: SearchSource,
    request: AdapterRequest,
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
    rows: HashMap<[u8; 16], usize>,
    incomplete: HashSet<[u8; 16]>,
    failed: HashSet<[u8; 16]>,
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
            rows: HashMap::new(),
            incomplete: HashSet::new(),
            failed: HashSet::new(),
        };
        for source in sources {
            if !(5_000..=60_000).contains(&source.timeout_ms) {
                return Err("SOURCE_DEADLINE_RANGE: допустимо 5…60 секунд".to_string());
            }
            if source.name.trim().is_empty()
                || !queue.remaining.is_empty() && queue.rows.contains_key(&source.id)
            {
                return Err(
                    "SOURCE_DUPLICATE: источник должен иметь уникальный ID и имя".to_string(),
                );
            }
            let attempt = new_uuid().map_err(|error| error.to_string())?;
            queue.attempts.insert((id, attempt));
            let requests = if source.batch_search {
                vec![groups.clone()]
            } else {
                groups.iter().map(|group| vec![group.clone()]).collect()
            };
            queue.remaining.insert(source.id, requests.len());
            queue.rows.insert(source.id, 0);
            let work_count = requests.len();
            for (index, request_groups) in requests.into_iter().enumerate() {
                let work = Work {
                    source: source.clone(),
                    request: AdapterRequest {
                        search_id: id,
                        source_attempt_id: attempt,
                        source_id: source.id,
                        groups: request_groups,
                        deadline: deadline.min(started + Duration::from_millis(source.timeout_ms)),
                    },
                };
                if index == 0 {
                    shared_publish_initial(&sender, &work);
                }
                queue.pending.push_back(work);
            }
            debug_assert!(work_count > 0);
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
            let requests = if source.batch_search {
                vec![self.groups.clone()]
            } else {
                self.groups
                    .iter()
                    .map(|group| vec![group.clone()])
                    .collect()
            };
            queue.attempts.insert((self.id, attempt));
            queue.remaining.insert(source.id, requests.len());
            queue.failed.remove(&source.id);
            for (index, groups) in requests.into_iter().enumerate() {
                let work = Work {
                    request: AdapterRequest {
                        search_id: self.id,
                        source_attempt_id: attempt,
                        source_id: source.id,
                        groups,
                        deadline,
                    },
                    source: source.clone(),
                };
                if index == 0 {
                    shared_publish_initial(&self.shared.sender, &work);
                }
                queue.pending.push_back(work);
            }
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
        let callback_shared = Arc::clone(&shared);
        let callback_work = work.clone();
        let emit = |rows: Vec<Offer>| {
            let count = rows.len();
            let accepted = callback_shared.publish(
                &callback_work,
                Event::Rows {
                    search_id: callback_work.request.search_id,
                    source_id: callback_work.source.id,
                    source_attempt_id: callback_work.request.source_attempt_id,
                    rows,
                },
            );
            if accepted && let Ok(mut queue) = callback_shared.queue.lock() {
                *queue.rows.entry(callback_work.source.id).or_default() += count;
            }
        };
        let result = catch_unwind(AssertUnwindSafe(|| {
            work.source
                .adapter
                .search(work.request.clone(), shared.cancelled.clone(), &emit)
        }))
        .unwrap_or_else(|_| Err("WORKER_FAILED: ошибка изолирована в источнике".to_string()));
        let mut completed = None;
        let mut failed_event = None;
        let mut completion_notice = None;
        if let Ok(mut queue) = shared.queue.lock() {
            queue.active = queue.active.saturating_sub(1);
            queue.active_sources.remove(&work.source.id);
            if let Some(active) = queue.active_counts.get_mut(&work.source.id) {
                *active = active.saturating_sub(1);
            }
            let remaining = queue.remaining.entry(work.source.id).or_default();
            *remaining = remaining.saturating_sub(1);
            match &result {
                Ok(completion) => {
                    if completion.incomplete {
                        queue.incomplete.insert(work.source.id);
                    }
                    completion_notice = completion.reason.clone();
                }
                Err(error) => {
                    queue.failed.insert(work.source.id);
                    failed_event = Some(Event::State {
                        search_id: work.request.search_id,
                        source_id: work.source.id,
                        source_attempt_id: work.request.source_attempt_id,
                        source_name: work.source.name.clone(),
                        state: failure_state(error),
                        reason: Some(error.clone()),
                    });
                }
            }
            if queue.remaining.get(&work.source.id) == Some(&0) {
                let count = queue.rows.get(&work.source.id).copied().unwrap_or(0);
                let state = if shared.cancelled.is_cancelled() {
                    SourceState::Cancelled
                } else if let Err(error) = &result {
                    failure_state(error)
                } else if count == 0 {
                    SourceState::NoResults
                } else {
                    SourceState::Ready
                };
                completed = Some((state, count, queue.incomplete.contains(&work.source.id)));
            }
        }
        if let Some(reason) = completion_notice {
            shared.publish(
                &work,
                Event::State {
                    search_id: work.request.search_id,
                    source_id: work.source.id,
                    source_attempt_id: work.request.source_attempt_id,
                    source_name: work.source.name.clone(),
                    state: SourceState::Searching,
                    reason: Some(reason),
                },
            );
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
            Event::Complete {
                source_name,
                state,
                row_count,
                incomplete,
                ..
            } => {
                self.names.insert(source_id, source_name);
                self.counts.insert(source_id, row_count);
                self.incomplete |= incomplete;
                let reason = self
                    .states
                    .get(&source_id)
                    .and_then(|(_, reason)| reason.clone());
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
