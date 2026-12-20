use std::collections::BTreeMap;
use std::ffi::c_void;
use std::ptr::null;
use std::sync::{Arc, Mutex, mpsc::Sender};

use rusqlite::{OptionalExtension, Transaction, params};

use crate::coordinator::{Event, SearchSource, SourceState};
use crate::db::{Storage, StorageError, new_uuid, utc_millis};
use crate::security::{SecretBuffer, save_secret, secret_requires_reentry};

pub const CAPABILITIES: [&str; 10] = [
    "SEARCH_EXACT",
    "DIRECT_ANALOGS",
    "SEARCH_ANALOG_NUMBER",
    "RECHECK",
    "ORDER_CREATE",
    "ORDER_STATUS",
    "ORDER_CANCEL",
    "IDEMPOTENCY_KEY",
    "BATCH_SEARCH",
    "PAGINATION",
];

const KNOWN: [(&str, &str, &str); 3] = [
    ("Rossko", "0.3-read-only-verified", "Не настроен"),
    ("АвтоРусь", "0.3-read-only-verified", "Не настроен"),
    ("Armtek", "0.1-obstacle", "Не настроен"),
];

#[derive(Clone)]
pub struct Passport {
    pub verified: bool,
    pub allowed_https_hosts: &'static [&'static str],
    pub connection_path: &'static str,
    pub capability_evidence: &'static [(&'static str, &'static str, &'static str)],
    pub obstacle: &'static str,
}

pub fn passport(supplier: &str) -> Passport {
    if supplier == "Rossko" {
        return Passport {
            verified: true,
            allowed_https_hosts: &[crate::rossko::HOST],
            connection_path: "/service/v2.1/GetCheckoutDetails",
            capability_evidence: &[
                (
                    "SEARCH_EXACT",
                    "Rossko API 2.1 GetSearch WSDL; checks/evidence/R2-T06-ROSSKO/search.json; SUFIX FB-3119 и семь складов",
                    "checks/AT-R2-T06-ROSSKO.md",
                ),
                (
                    "DIRECT_ANALOGS",
                    "Rossko API 2.1 GetSearch PartsList/Part/crosses/Part; checks/evidence/R2-T06-ROSSKO/search.json; 56 прямых связей со stocks",
                    "checks/AT-R2-T06-ROSSKO.md",
                ),
            ],
            obstacle: "Выполните checkout, сохраните delivery/address и включите только SEARCH_EXACT/DIRECT_ANALOGS; вторая фаза и заказ не подтверждены",
        };
    }
    if supplier == "АвтоРусь" {
        return Passport {
            verified: true,
            allowed_https_hosts: &[crate::autorus::HOST],
            connection_path: "/papi/v1/profile/me",
            capability_evidence: &[(
                "SEARCH_EXACT",
                "https://public.api.autorus.ru/papi/v1/openapi; checks/evidence/R2-T06-AUTORUS/offers-luk-620316600.json; пользователь подтвердил RUB/PER_UNIT, НДС включён и только multiplicity=1",
                "checks/AT-R2-T06-AUTORUS.md",
            )],
            obstacle: "Выполните read-only проверку соединения и включите только SEARCH_EXACT; brand selection обязателен при нескольких кандидатах",
        };
    }
    let obstacle = match supplier {
        "Armtek" => "Нужны официальный API-контракт, доступ и HTTPS endpoint",
        _ => "Поставщик отсутствует в проверенном реестре",
    };
    Passport {
        verified: false,
        allowed_https_hosts: &[],
        connection_path: "",
        capability_evidence: &[],
        obstacle,
    }
}

#[derive(Clone, Debug)]
pub struct Capability {
    pub enabled: bool,
    pub reason: String,
    pub evidence: Option<String>,
    pub verified_utc: Option<i64>,
    pub protocol: Option<String>,
}

#[derive(Clone, Debug)]
pub struct RosskoSettings {
    pub key2_profile: String,
    pub delivery_id: Option<String>,
    pub address_id: Option<String>,
}

#[derive(Clone, Debug)]
pub struct SourceConfig {
    pub id: [u8; 16],
    pub supplier: String,
    pub source_type: String,
    pub state: String,
    pub passport_version: String,
    pub credentials_profile: Option<String>,
    pub rossko: Option<RosskoSettings>,
    pub last_success_utc: Option<i64>,
    pub timeout_seconds: u64,
    pub capabilities: BTreeMap<String, Capability>,
}

impl SourceConfig {
    pub fn secret_available(&self, storage: &Storage) -> bool {
        let primary = self
            .credentials_profile
            .as_ref()
            .is_some_and(|profile| !secret_requires_reentry(storage, profile));
        if self.supplier == "Rossko" {
            primary
                && self.rossko.as_ref().is_some_and(|settings| {
                    !secret_requires_reentry(storage, &settings.key2_profile)
                })
        } else {
            primary
        }
    }

    pub fn state_label(&self, storage: &Storage) -> String {
        if self.state == SourceState::Disabled.as_str() {
            return SourceState::Disabled.as_str().to_string();
        }
        if self.state == SourceState::UserActionRequired.as_str() {
            return self.state.clone();
        }
        match &self.credentials_profile {
            None => SourceState::NotConfigured.as_str().to_string(),
            Some(_) if !self.secret_available(storage) => {
                "Требуется повторный ввод доступа".to_string()
            }
            Some(_) if !passport(&self.supplier).verified => {
                SourceState::NotChecked.as_str().to_string()
            }
            Some(_) => self.state.clone(),
        }
    }
}

pub struct Registry {
    sources: Vec<SourceConfig>,
}

#[derive(Clone, Debug)]
pub struct CheckResult {
    pub state: SourceState,
    pub reason: String,
    pub network_calls: usize,
    pub connection_verified: bool,
}

pub(crate) fn seed(transaction: &Transaction<'_>) -> Result<(), StorageError> {
    for (supplier, version, state) in KNOWN {
        let existing: Option<Vec<u8>> = transaction
            .query_row(
                "SELECT id FROM sources WHERE supplier=?1 AND source_type='ONLINE_API'",
                [supplier],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| StorageError::sqlite("SOURCE_REGISTRY_READ", error))?;
        let id = match existing {
            Some(id) => id,
            None => {
                let id = new_uuid()?;
                transaction.execute(
                    "INSERT INTO sources(id, source_type, supplier, state, passport_version) VALUES(?1, 'ONLINE_API', ?2, ?3, ?4)",
                    params![id.as_slice(), supplier, state, version],
                ).map_err(|error| StorageError::sqlite("SOURCE_REGISTRY_SEED", error))?;
                id.to_vec()
            }
        };
        for capability in CAPABILITIES {
            transaction.execute(
                "INSERT INTO source_capabilities(source_id, capability, enabled, reason) VALUES(?1, ?2, 0, ?3) ON CONFLICT(source_id, capability) DO NOTHING",
                params![id, capability, "Внешняя возможность не подтверждена официальным паспортом и фактическим доступом"],
            ).map_err(|error| StorageError::sqlite("SOURCE_CAPABILITY_SEED", error))?;
        }
    }
    transaction.execute(
        "UPDATE sources SET passport_version='0.3-read-only-verified' WHERE supplier='АвтоРусь' AND source_type='ONLINE_API' AND (passport_version IS NULL OR passport_version IN ('0.1-obstacle', '0.2-access-verified'))",
        [],
    ).map_err(|error| StorageError::sqlite("SOURCE_PASSPORT_UPGRADE", error))?;
    transaction.execute(
        "UPDATE sources SET passport_version='0.3-read-only-verified' WHERE supplier='Rossko' AND source_type='ONLINE_API' AND (passport_version IS NULL OR passport_version IN ('0.1-obstacle', '0.2-documentation'))",
        [],
    ).map_err(|error| StorageError::sqlite("SOURCE_PASSPORT_UPGRADE", error))?;
    Ok(())
}

impl Registry {
    pub fn load(storage: &Storage) -> Result<Self, StorageError> {
        let mut statement = storage.reader().prepare(
            "SELECT id, supplier, source_type, state, passport_version, credentials_profile, last_success_utc FROM sources WHERE source_type LIKE 'ONLINE_%' ORDER BY supplier",
        ).map_err(|error| StorageError::sqlite("SOURCE_REGISTRY_READ", error))?;
        let rows = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, Vec<u8>>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, Option<String>>(5)?,
                    row.get::<_, Option<i64>>(6)?,
                ))
            })
            .map_err(|error| StorageError::sqlite("SOURCE_REGISTRY_READ", error))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| StorageError::sqlite("SOURCE_REGISTRY_READ", error))?;
        let mut sources = Vec::with_capacity(rows.len());
        for (id, supplier, source_type, state, version, profile, last_success) in rows {
            let id: [u8; 16] = id
                .as_slice()
                .try_into()
                .map_err(|_| StorageError::new("SOURCE_ID", "Invalid source UUID"))?;
            let key = timeout_key(&id);
            let timeout_seconds = storage
                .reader()
                .query_row("SELECT value FROM settings WHERE key=?1", [key], |row| {
                    row.get::<_, String>(0)
                })
                .optional()
                .map_err(|error| StorageError::sqlite("SOURCE_TIMEOUT_READ", error))?
                .map(|value| {
                    value
                        .parse::<u64>()
                        .ok()
                        .filter(|value| (5..=60).contains(value))
                        .ok_or_else(|| {
                            StorageError::new(
                                "SOURCE_DEADLINE_RANGE",
                                "Сохранённый timeout вне 5…60 секунд",
                            )
                        })
                })
                .transpose()?
                .unwrap_or(crate::coordinator::DEFAULT_DEADLINE_MS / 1000);
            let mut capabilities = BTreeMap::new();
            let mut statement = storage.reader().prepare(
                "SELECT capability, enabled, reason, evidence_source, verified_utc, protocol FROM source_capabilities WHERE source_id=?1",
            ).map_err(|error| StorageError::sqlite("SOURCE_CAPABILITY_READ", error))?;
            let rows = statement
                .query_map([id.as_slice()], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, bool>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, Option<String>>(3)?,
                        row.get::<_, Option<i64>>(4)?,
                        row.get::<_, Option<String>>(5)?,
                    ))
                })
                .map_err(|error| StorageError::sqlite("SOURCE_CAPABILITY_READ", error))?;
            for row in rows {
                let (name, enabled, reason, evidence, verified_utc, protocol) =
                    row.map_err(|error| StorageError::sqlite("SOURCE_CAPABILITY_READ", error))?;
                if !CAPABILITIES.contains(&name.as_str())
                    || (enabled
                        && (evidence.is_none() || verified_utc.is_none() || protocol.is_none()))
                {
                    return Err(StorageError::new(
                        "SOURCE_CAPABILITY_UNKNOWN",
                        "Неизвестная или недоказанная capability запрещена",
                    ));
                }
                capabilities.insert(
                    name,
                    Capability {
                        enabled,
                        reason: reason.unwrap_or_else(|| "Причина не указана".to_string()),
                        evidence,
                        verified_utc,
                        protocol,
                    },
                );
            }
            for name in CAPABILITIES {
                capabilities
                    .entry(name.to_string())
                    .or_insert_with(|| Capability {
                        enabled: false,
                        reason: "Отсутствует подтверждение".to_string(),
                        evidence: None,
                        verified_utc: None,
                        protocol: None,
                    });
            }
            let rossko = if supplier == "Rossko" {
                let key2_profile = storage
                    .setting(&crate::rossko::key2_profile_setting(&id))?
                    .unwrap_or_else(|| "ROSSKO_KEY2".to_string());
                let delivery_id = storage.setting(&crate::rossko::delivery_setting(&id))?;
                let address_id = storage.setting(&crate::rossko::address_setting(&id))?;
                Some(RosskoSettings {
                    key2_profile,
                    delivery_id,
                    address_id,
                })
            } else {
                None
            };
            sources.push(SourceConfig {
                id,
                supplier,
                source_type,
                state,
                passport_version: version.unwrap_or_else(|| "UNVERIFIED".to_string()),
                credentials_profile: profile,
                rossko,
                last_success_utc: last_success,
                timeout_seconds,
                capabilities,
            });
        }
        Ok(Self { sources })
    }

    pub fn sources(&self) -> &[SourceConfig] {
        &self.sources
    }

    pub fn get(&self, id: &[u8; 16]) -> Result<&SourceConfig, StorageError> {
        self.sources
            .iter()
            .find(|source| &source.id == id)
            .ok_or_else(|| StorageError::new("SOURCE_NOT_FOUND", "Источник не найден"))
    }

    pub fn save_access(
        &self,
        storage: &Storage,
        id: [u8; 16],
        profile: String,
        secret_type: String,
        secret: SecretBuffer,
    ) -> Result<(), StorageError> {
        if profile.is_empty() || profile.len() > 256 || profile.chars().any(char::is_control) {
            return Err(StorageError::new(
                "SECRET_PROFILE",
                "Некорректный credentials profile",
            ));
        }
        self.get(&id)?;
        save_secret(storage, profile.clone(), secret_type, secret)?;
        storage.transact(move |transaction| {
            transaction.execute(
                "UPDATE sources SET credentials_profile=?1, state=CASE WHEN state='Отключён' THEN state ELSE 'Не проверен' END WHERE id=?2 AND source_type LIKE 'ONLINE_%'",
                params![profile, id.as_slice()],
            ).map(|_| ()).map_err(|error| StorageError::sqlite("SOURCE_ACCESS_SAVE", error))
        })?;
        Ok(())
    }

    pub fn save_rossko_access(
        &self,
        storage: &Storage,
        id: [u8; 16],
        profile1: String,
        secret1: Option<SecretBuffer>,
        profile2: String,
        secret2: Option<SecretBuffer>,
    ) -> Result<(), StorageError> {
        let source = self.get(&id)?;
        if source.supplier != "Rossko"
            || profile1.is_empty()
            || profile2.is_empty()
            || profile1 == profile2
            || profile1.len() > 256
            || profile2.len() > 256
            || profile1.chars().any(char::is_control)
            || profile2.chars().any(char::is_control)
        {
            return Err(StorageError::new(
                "SECRET_PROFILE",
                "Для Rossko нужны два разных credentials profile",
            ));
        }
        if secret1.is_none() {
            drop(crate::security::read_secret(storage, &profile1)?);
        }
        if secret2.is_none() {
            drop(crate::security::read_secret(storage, &profile2)?);
        }
        if let Some(secret) = secret1 {
            save_secret(storage, profile1.clone(), "API_KEY".to_string(), secret)?;
        }
        if let Some(secret) = secret2 {
            save_secret(storage, profile2.clone(), "API_KEY".to_string(), secret)?;
        }
        storage.save_setting(&crate::rossko::key2_profile_setting(&id), profile2)?;
        storage.transact(move |transaction| {
            transaction.execute(
                "UPDATE sources SET credentials_profile=?1, state=CASE WHEN state='Отключён' THEN state ELSE 'Не проверен' END WHERE id=?2 AND supplier='Rossko'",
                params![profile1, id.as_slice()],
            ).map(|_| ()).map_err(|error| StorageError::sqlite("ROSSKO_ACCESS_SAVE", error))
        })?;
        Ok(())
    }

    pub fn save_timeout(
        &self,
        storage: &Storage,
        id: [u8; 16],
        seconds: u64,
    ) -> Result<(), StorageError> {
        self.get(&id)?;
        if !(5..=60).contains(&seconds) {
            return Err(StorageError::new(
                "SOURCE_DEADLINE_RANGE",
                "Timeout источника должен быть 5…60 секунд",
            ));
        }
        let key = timeout_key(&id);
        storage.save_setting(&key, seconds.to_string())
    }

    pub fn disable(&self, storage: &Storage, id: [u8; 16]) -> Result<(), StorageError> {
        self.get(&id)?;
        storage.transact(move |transaction| {
            transaction.execute("UPDATE sources SET state='Отключён' WHERE id=?1 AND source_type LIKE 'ONLINE_%'", [id.as_slice()])
                .map(|_| ()).map_err(|error| StorageError::sqlite("SOURCE_DISABLE", error))
        })?;
        Ok(())
    }

    pub fn check_connection(
        &self,
        storage: &Storage,
        id: [u8; 16],
    ) -> Result<CheckResult, StorageError> {
        let source = self.get(&id)?;
        if source.state == SourceState::Disabled.as_str() {
            return Err(StorageError::new(
                "SOURCE_DISABLED",
                "Сначала включите источник после подтверждения паспорта",
            ));
        }
        let before = crate::http::network_operations();
        let result = assess_connection(storage, source)?;
        let calls = crate::http::network_operations().saturating_sub(before);
        if !result.connection_verified {
            let next = if source.state == SourceState::UserActionRequired.as_str()
                || source.credentials_profile.as_ref().is_some_and(|profile| {
                    crate::security::secret_requires_reentry(storage, profile)
                }) {
                "Требуется повторный ввод доступа".to_string()
            } else if source.credentials_profile.is_none() {
                SourceState::NotConfigured.as_str().to_string()
            } else {
                SourceState::NotChecked.as_str().to_string()
            };
            storage.transact(move |transaction| {
                transaction
                    .execute(
                        "UPDATE sources SET state=?1 WHERE id=?2",
                        params![next, id.as_slice()],
                    )
                    .map(|_| ())
                    .map_err(|error| StorageError::sqlite("SOURCE_CHECK_STATE", error))
            })?;
        }
        Ok(CheckResult {
            state: if source.credentials_profile.is_none() {
                SourceState::NotConfigured
            } else {
                result.state
            },
            reason: result.reason,
            network_calls: calls,
            connection_verified: false,
        })
    }

    pub fn check_connection_live(
        &self,
        storage: &Arc<Mutex<Storage>>,
        id: [u8; 16],
        cancel: &crate::coordinator::Cancellation,
    ) -> Result<CheckResult, StorageError> {
        let source = self.get(&id)?.clone();
        if !matches!(source.supplier.as_str(), "АвтоРусь" | "Rossko") {
            let storage = storage
                .lock()
                .map_err(|_| StorageError::new("STORAGE_UNAVAILABLE", "Хранилище недоступно"))?;
            return self.check_connection(&storage, id);
        }
        let profile = source
            .credentials_profile
            .clone()
            .ok_or_else(|| StorageError::new("SOURCE_ACCESS_REQUIRED", "Сохраните API key"))?;
        let before = crate::http::network_operations();
        let result: Result<(), String> = match source.supplier.as_str() {
            "АвтоРусь" => crate::autorus::check_connection(
                storage,
                source.id,
                &profile,
                source.timeout_seconds,
                cancel,
            )
            .map(|_| ()),
            "Rossko" => {
                let settings = source.rossko.clone().ok_or_else(|| {
                    StorageError::new("ROSSKO_SETTINGS_MISSING", "Настройки Rossko недоступны")
                })?;
                crate::rossko::check_connection(
                    storage,
                    source.id,
                    &profile,
                    &settings.key2_profile,
                    source.timeout_seconds,
                    cancel,
                )
                .and_then(|connection| {
                    crate::rossko::save_checkout_settings(
                        storage,
                        &source.id,
                        &connection.selection,
                    )
                })
            }
            _ => unreachable!(),
        };
        let network_calls = crate::http::network_operations().saturating_sub(before);
        match result {
            Ok(_) => {
                let observed = utc_millis()?;
                let state = if source.state == SourceState::Ready.as_str() {
                    SourceState::Ready
                } else if source.state == SourceState::Disabled.as_str() {
                    SourceState::Disabled
                } else {
                    SourceState::NotChecked
                };
                {
                    let storage = storage.lock().map_err(|_| {
                        StorageError::new("STORAGE_UNAVAILABLE", "Хранилище недоступно")
                    })?;
                    storage.transact(move |transaction| {
                        transaction.execute(
                            "UPDATE sources SET state=?1, passport_version='0.3-read-only-verified', last_success_utc=?2 WHERE id=?3",
                            params![state.as_str(), observed, id.as_slice()],
                        ).map(|_| ()).map_err(|error| StorageError::sqlite("SOURCE_CHECK_SUCCESS", error))
                    })?;
                }
                Ok(CheckResult {
                    state,
                    reason: if source.supplier == "Rossko" {
                        "SOURCE_CONNECTION_VERIFIED: checkout успешен; delivery/address сохранены"
                            .to_string()
                    } else {
                        "SOURCE_CONNECTION_VERIFIED: Bearer auth и profile schema подтверждены"
                            .to_string()
                    },
                    network_calls,
                    connection_verified: true,
                })
            }
            Err(error) => {
                let state = if error.contains("DEADLINE_EXCEEDED") {
                    SourceState::Timeout
                } else if error.contains("SEARCH_CANCELLED") {
                    SourceState::Cancelled
                } else if error.contains("ACCESS_DENIED")
                    || error.contains("DPAPI")
                    || error.contains("SECRET_")
                {
                    SourceState::UserActionRequired
                } else if error.contains("TEMPORARY_NETWORK") {
                    SourceState::Unavailable
                } else {
                    SourceState::Error
                };
                {
                    let storage = storage.lock().map_err(|_| {
                        StorageError::new("STORAGE_UNAVAILABLE", "Хранилище недоступно")
                    })?;
                    storage.transact(move |transaction| {
                        transaction.execute(
                            "UPDATE sources SET state=?1, passport_version='0.3-read-only-verified' WHERE id=?2",
                            params![state.as_str(), id.as_slice()],
                        ).map(|_| ()).map_err(|error| StorageError::sqlite("SOURCE_CHECK_FAILURE", error))
                    })?;
                }
                Ok(CheckResult {
                    state,
                    reason: error,
                    network_calls,
                    connection_verified: false,
                })
            }
        }
    }

    pub fn enable(&self, storage: &Storage, id: [u8; 16]) -> Result<(), StorageError> {
        let source = self.get(&id)?;
        let assessment = assess_connection(storage, source)?;
        if !assessment.connection_verified
            || !source
                .capabilities
                .get("SEARCH_EXACT")
                .is_some_and(|capability| capability.enabled)
        {
            return Err(StorageError::new(
                "SOURCE_ENABLE_REJECTED",
                assessment.reason,
            ));
        }
        storage.transact(move |transaction| {
            transaction
                .execute(
                    "UPDATE sources SET state='Готово' WHERE id=?1",
                    [id.as_slice()],
                )
                .map(|_| ())
                .map_err(|error| StorageError::sqlite("SOURCE_ENABLE", error))
        })?;
        Ok(())
    }

    pub fn searchable_sources(
        &self,
        storage: &Arc<Mutex<Storage>>,
        events: Sender<Event>,
    ) -> Vec<SearchSource> {
        let Ok(storage_guard) = storage.lock() else {
            return Vec::new();
        };
        self.sources
            .iter()
            .filter(|source| {
                matches!(source.supplier.as_str(), "АвтоРусь" | "Rossko")
                    && source.state == SourceState::Ready.as_str()
                    && passport(&source.supplier).verified
                    && source.secret_available(&storage_guard)
                    && source
                        .capabilities
                        .get("SEARCH_EXACT")
                        .is_some_and(|capability| capability.enabled)
            })
            .filter_map(|source| {
                let profile = source.credentials_profile.clone().unwrap_or_default();
                let adapter: Arc<dyn crate::coordinator::SearchAdapter> =
                    match source.supplier.as_str() {
                        "АвтоРусь" => Arc::new(crate::autorus::Autorus::new(
                            Arc::clone(storage),
                            profile.clone(),
                            Some(events.clone()),
                        )),
                        "Rossko" => {
                            let settings = source.rossko.clone()?;
                            Arc::new(crate::rossko::Rossko::new(
                                Arc::clone(storage),
                                profile.clone(),
                                settings.key2_profile,
                            ))
                        }
                        _ => return None,
                    };
                Some(SearchSource {
                    id: source.id,
                    name: source.supplier.clone(),
                    adapter,
                    batch_search: false,
                    timeout_ms: source.timeout_seconds.saturating_mul(1000),
                    search_exact: true,
                    direct_analogs: source
                        .capabilities
                        .get("DIRECT_ANALOGS")
                        .is_some_and(|capability| capability.enabled),
                    search_analog_number: source
                        .capabilities
                        .get("SEARCH_ANALOG_NUMBER")
                        .is_some_and(|capability| capability.enabled),
                    credentials_profile: Some(profile),
                })
            })
            .collect()
    }

    pub fn set_capability(
        &self,
        storage: &Storage,
        id: [u8; 16],
        name: &str,
        enabled: bool,
    ) -> Result<(), StorageError> {
        let source = self.get(&id)?;
        if !CAPABILITIES.contains(&name) {
            return Err(StorageError::new(
                "SOURCE_CAPABILITY_UNKNOWN",
                "Неизвестная capability остаётся false",
            ));
        }
        let passport = passport(&source.supplier);
        let evidence = passport
            .capability_evidence
            .iter()
            .find(|(capability, _, _)| *capability == name);
        if enabled && (!passport.verified || evidence.is_none()) {
            return Err(StorageError::new(
                "SOURCE_CAPABILITY_UNVERIFIED",
                passport.obstacle,
            ));
        }
        let evidence =
            evidence.map(|(_, source, protocol)| (source.to_string(), protocol.to_string()));
        let verified = if enabled { Some(utc_millis()?) } else { None };
        let reason = if enabled {
            None
        } else {
            Some("Отключено пользователем либо не подтверждено".to_string())
        };
        let name = name.to_string();
        storage.transact(move |transaction| {
            transaction.execute(
                "UPDATE source_capabilities SET enabled=?1, evidence_source=?2, verified_utc=?3, protocol=?4, reason=?5 WHERE source_id=?6 AND capability=?7",
                params![enabled, evidence.as_ref().map(|value| &value.0), verified, evidence.as_ref().map(|value| &value.1), reason, id.as_slice(), name],
            ).map(|_| ()).map_err(|error| StorageError::sqlite("SOURCE_CAPABILITY_WRITE", error))
        })?;
        Ok(())
    }

    pub fn report(&self, storage: &Storage) -> String {
        let mut states = Vec::new();
        let mut capabilities = 0;
        for source in &self.sources {
            states.push(format!(
                "{}={}",
                source.supplier,
                source.state_label(storage)
            ));
            capabilities += source
                .capabilities
                .values()
                .filter(|capability| capability.enabled)
                .count();
        }
        let network_enabled = self
            .sources
            .iter()
            .filter(|source| {
                source.state == SourceState::Ready.as_str()
                    && passport(&source.supplier).verified
                    && source.secret_available(storage)
                    && source
                        .capabilities
                        .get("SEARCH_EXACT")
                        .is_some_and(|capability| capability.enabled)
            })
            .count();
        format!(
            "sources={};enabled_capabilities={capabilities};network_enabled={network_enabled}",
            states.join(";")
        )
    }
}

fn assess_connection(
    storage: &Storage,
    source: &SourceConfig,
) -> Result<CheckResult, StorageError> {
    let passport = passport(&source.supplier);
    let secret_ok = source.credentials_profile.is_some() && source.secret_available(storage);
    let connection_verified = passport.verified
        && secret_ok
        && !passport.allowed_https_hosts.is_empty()
        && !passport.connection_path.is_empty()
        && source.last_success_utc.is_some();
    let reason = if !passport.verified {
        passport.obstacle.to_string()
    } else if !secret_ok {
        "SOURCE_ACCESS_REQUIRED: сохраните доступ через DPAPI CurrentUser повторно".to_string()
    } else if source.last_success_utc.is_none() {
        "SOURCE_CONNECTION_CHECK_REQUIRED: выполните явную read-only проверку соединения"
            .to_string()
    } else {
        "SOURCE_CONNECTION_VERIFIED".to_string()
    };
    Ok(CheckResult {
        state: if secret_ok {
            SourceState::NotChecked
        } else {
            SourceState::UserActionRequired
        },
        reason,
        network_calls: 0,
        connection_verified,
    })
}

pub fn manual_fallback_url(supplier: &str) -> Result<&'static str, StorageError> {
    match supplier {
        "Rossko" => Ok("https://pvl.rossko.ru/api_guide/"),
        "АвтоРусь" => Ok("https://b2b.autorus.ru/"),
        "Armtek" => Ok("https://armtek.ru/"),
        _ => Err(StorageError::new(
            "SOURCE_MANUAL_FALLBACK",
            "Проверенный ручной HTTPS сайт не задан",
        )),
    }
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn ShellExecuteW(
        window: crate::win32::Handle,
        operation: *const u16,
        file: *const u16,
        parameters: *const u16,
        directory: *const u16,
        show: i32,
    ) -> *mut c_void;
}

pub fn open_manual_fallback(
    window: crate::win32::Handle,
    supplier: &str,
) -> Result<(), StorageError> {
    let url = manual_fallback_url(supplier)?;
    crate::http::validate_external_url(
        url,
        match supplier {
            "Rossko" => &["pvl.rossko.ru"],
            "АвтоРусь" => &["b2b.autorus.ru"],
            _ => &["armtek.ru"],
        },
    )
    .map_err(|error| StorageError::new(error.code, error.message))?;
    let operation = crate::win32::wide("open");
    let url = crate::win32::wide(url);
    let result =
        unsafe { ShellExecuteW(window, operation.as_ptr(), url.as_ptr(), null(), null(), 1) }
            as isize;
    if result <= 32 {
        return Err(StorageError::new(
            "SOURCE_MANUAL_FALLBACK",
            "Не удалось открыть разрешённый HTTPS сайт; скопируйте адрес вручную",
        ));
    }
    Ok(())
}

fn timeout_key(id: &[u8; 16]) -> String {
    format!("source_timeout_{}", crate::sha256::hex(id))
}
