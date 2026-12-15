use std::collections::BTreeMap;
use std::ffi::c_void;
use std::ptr::null;

use rusqlite::{OptionalExtension, Transaction, params};

use crate::coordinator::{SearchSource, SourceState};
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
    ("Rossko", "0.1-obstacle", "Не настроен"),
    (
        "АвтоРусь",
        "0.1-obstacle",
        "Требуется действие пользователя",
    ),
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
    let obstacle = match supplier {
        "Rossko" => {
            "Нужны VERIFIED региональный HTTPS/WSDL паспорт, KEY1/KEY2 и разрешённый read-only контур"
        }
        "АвтоРусь" => {
            "Нужны official MCP endpoint, Bearer key, integration guide и разрешение автоматизации; Security Check не обходится"
        }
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
pub struct SourceConfig {
    pub id: [u8; 16],
    pub supplier: String,
    pub source_type: String,
    pub state: String,
    pub passport_version: String,
    pub credentials_profile: Option<String>,
    pub last_success_utc: Option<i64>,
    pub timeout_seconds: u64,
    pub capabilities: BTreeMap<String, Capability>,
}

impl SourceConfig {
    pub fn secret_available(&self, storage: &Storage) -> bool {
        self.credentials_profile
            .as_ref()
            .is_some_and(|profile| !secret_requires_reentry(storage, profile))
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
            Some(profile) if secret_requires_reentry(storage, profile) => {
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
            sources.push(SourceConfig {
                id,
                supplier,
                source_type,
                state,
                passport_version: version.unwrap_or_else(|| "UNVERIFIED".to_string()),
                credentials_profile: profile,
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

    pub fn searchable_sources(&self, _storage: &Storage) -> Vec<SearchSource> {
        Vec::new()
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
        format!(
            "sources={};enabled_capabilities={capabilities};network_enabled=0",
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
