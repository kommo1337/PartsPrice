#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorClass {
    Local,
    Storage,
    Network,
    TlsRedirect,
    Access,
    ResponseFormat,
    Validation,
    Pdf,
    Backup,
    Order,
}

impl ErrorClass {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Local => "LOCAL",
            Self::Storage => "STORAGE",
            Self::Network => "NETWORK",
            Self::TlsRedirect => "TLS_REDIRECT",
            Self::Access => "ACCESS",
            Self::ResponseFormat => "RESPONSE_FORMAT",
            Self::Validation => "VALIDATION",
            Self::Pdf => "PDF",
            Self::Backup => "BACKUP",
            Self::Order => "ORDER",
        }
    }
}

fn split_code(raw: &str) -> Option<(&str, &str)> {
    let boundary = raw.find(':')?;
    let code = &raw[..boundary];
    if !(3..=64).contains(&code.len())
        || !code.contains('_')
        || !code
            .bytes()
            .all(|value| value.is_ascii_uppercase() || value.is_ascii_digit() || value == b'_')
        || matches!(
            code,
            "LOCAL_STOCK" | "ONLINE_API" | "ONLINE_HTML" | "OWN_STOCK"
        )
    {
        return None;
    }
    Some((code, raw[boundary + 1..].trim()))
}

pub fn classify(code: &str) -> ErrorClass {
    if code.starts_with("ORDER_") || code.starts_with("ATTEMPT_") {
        ErrorClass::Order
    } else if code.starts_with("BACKUP_") || code.starts_with("RESTORE_") {
        ErrorClass::Backup
    } else if code.starts_with("PDF_")
        || code.starts_with("FONT_")
        || code.starts_with("EXPORT_")
        || code.starts_with("CLIENT_")
    {
        ErrorClass::Pdf
    } else if code == "CERTIFICATE_VALIDATION"
        || code == "HTTPS_REQUIRED"
        || code.starts_with("REDIRECT_")
    {
        ErrorClass::TlsRedirect
    } else if code.starts_with("HTTP_")
        || code.starts_with("TRANSPORT_")
        || code.starts_with("ASYNC_")
        || code.starts_with("EVENT_")
        || matches!(
            code,
            "TEMPORARY_NETWORK" | "DEADLINE_EXCEEDED" | "RETRY_EXHAUSTED"
        )
    {
        ErrorClass::Network
    } else if code.starts_with("RESPONSE_")
        || code.starts_with("HEADERS_")
        || code.starts_with("FORMAT_")
        || code == "RETRY_AFTER_INVALID"
    {
        ErrorClass::ResponseFormat
    } else if code.starts_with("SOURCE_")
        || code.starts_with("SECRET_")
        || code.starts_with("DPAPI_")
        || code.starts_with("ACCESS_")
        || matches!(
            code,
            "SECOND_INSTANCE" | "NETWORK_DATABASE_REJECTED" | "URL_SECRET_REJECTED"
        )
    {
        ErrorClass::Access
    } else if code.starts_with("DATABASE_")
        || code.starts_with("SQLITE_")
        || code.starts_with("STORAGE_")
        || code.starts_with("SCHEMA_")
        || code.starts_with("MIGRATION_")
        || code.starts_with("RECOVERY_")
        || code.starts_with("DRAFT_")
        || code.starts_with("RECENT_")
        || code.starts_with("SETTING_")
        || code.starts_with("DEFAULTS_")
        || matches!(code, "READ" | "WRITE" | "BEGIN" | "COMMIT" | "ROLLBACK")
    {
        ErrorClass::Storage
    } else if code.starts_with("INPUT_")
        || code.starts_with("NUMBER_")
        || code.starts_with("FORM_")
        || code.starts_with("PRICE_")
        || code.starts_with("PURCHASE_")
        || code.starts_with("QUANTITY_")
        || code.starts_with("ORDER_QTY_")
        || code.starts_with("MOQ_")
        || code.starts_with("PACKAGE_")
        || code.starts_with("DELIVERY_")
        || code.starts_with("AVAILABILITY_")
        || code.starts_with("MANUAL_")
        || code.starts_with("MATCH_")
        || code.starts_with("PROPOSAL_")
        || code.starts_with("FILTER_")
        || code.starts_with("HISTORY_DATE")
        || code.starts_with("VALIDITY_")
        || code.starts_with("ANALOG_")
        || code.starts_with("UI_SETTINGS")
    {
        ErrorClass::Validation
    } else {
        ErrorClass::Local
    }
}

fn guidance(code: &str) -> Option<(&'static str, &'static str)> {
    let value = match code {
        "DATABASE_CORRUPT" => (
            "Локальная БД повреждена; запись поверх неё остановлена.",
            "Откройте «Настройки → Восстановить проверенную копию» и выберите валидный backup. Исходный sklad.db не изменяется.",
        ),
        "DISK_FULL" | "BACKUP_INSUFFICIENT_SPACE" => (
            "Недостаточно свободного места; прежнее согласованное состояние сохранено.",
            "Освободите место и повторите операцию. Прежние БД и резервные копии не удалялись.",
        ),
        "SQLITE_BUSY" => (
            "База данных временно занята другой операцией.",
            "Дождитесь завершения операции и повторите действие в том же окне.",
        ),
        "SECOND_INSTANCE" => (
            "Эта база уже открыта другим экземпляром PartsPrice.",
            "Работайте в активированном существующем окне; второй writer не создаётся.",
        ),
        "NETWORK_DATABASE_REJECTED" => (
            "Рабочая БД на сетевом пути запрещена.",
            "Выберите каталог на локальном диске.",
        ),
        "SCHEMA_TOO_NEW" => (
            "БД создана более новой версией приложения и открыта только для диагностики.",
            "Не записывайте в неё; используйте совместимую версию PartsPrice или проверенную копию.",
        ),
        "STOCK_UNSTABLE" => (
            "Файл склада изменился во время чтения; новый снимок отклонён.",
            "Повторите импорт. Прежний проверенный снимок сохранён.",
        ),
        "STOCK_OPEN" | "STOCK_PATH" | "STOCK_NOT_CONFIGURED" | "STOCK_REMOTE" | "STOCK_SIDECAR" => {
            (
                "Файл склада недоступен; это не нулевой остаток.",
                "Проверьте локальный путь к sklad.db и повторите чтение. Ручные предложения, PDF и история остаются доступными.",
            )
        }
        "BACKUP_REJECTED" => (
            "Резервная копия не прошла проверку целостности или схемы.",
            "Выберите другую проверенную копию. Рабочая БД и прежние копии сохранены.",
        ),
        "CERTIFICATE_VALIDATION" => (
            "Сертификат HTTPS не прошёл проверку; источник остановлен.",
            "Проверьте доверенный сертификат и адрес источника. Не отключайте проверку TLS.",
        ),
        "HTTPS_REQUIRED" => (
            "Для источника требуется HTTPS.",
            "Укажите подтверждённый HTTPS-адрес; HTTP-запрос не выполняется.",
        ),
        "TEMPORARY_NETWORK" | "DEADLINE_EXCEEDED" => (
            "Сетевой источник недоступен или превысил время ожидания.",
            "Проверьте соединение и повторите только этот источник. Локальные функции остаются доступными.",
        ),
        "URL_SECRET_REJECTED" => (
            "Секрет в URL запрещён.",
            "Уберите ключ, пароль и cookie из адреса и используйте защищённое хранение доступа.",
        ),
        _ if code.starts_with("STOCK_") => (
            "Новый складской снимок отклонён; ошибочный файл не является пустым складом.",
            "Проверьте supported-версию и целостность sklad.db, затем повторите импорт. Прежний снимок сохранён.",
        ),
        _ if code.starts_with("BACKUP_") => (
            "Резервная копия не создана; рабочая БД и прежние копии сохранены.",
            "Проверьте локальный каталог и свободное место, затем повторите backup.",
        ),
        _ if code.starts_with("RESTORE_") => (
            "Восстановление не выполнено; рабочая БД сохранена.",
            "Проверьте копию и отсутствие второго экземпляра, затем повторите восстановление.",
        ),
        _ if code.starts_with("PDF_") || code.starts_with("FONT_") => (
            "PDF не создан или не опубликован; предложение и выданные версии сохранены.",
            "Проверьте путь и свободное место, затем повторите экспорт в новый файл.",
        ),
        _ if code.starts_with("REDIRECT_") => (
            "Перенаправление отклонено правилами безопасности.",
            "Используйте подтверждённый HTTPS-адрес без неразрешённого redirect.",
        ),
        _ if code.starts_with("RESPONSE_") || code.starts_with("HEADERS_") => (
            "Ответ источника имеет неподдерживаемый формат или размер.",
            "Сверьте контракт источника. Случайные цены и номера не используются.",
        ),
        _ if code.starts_with("ORDER_") || code.starts_with("ATTEMPT_") => (
            "Операция заказа остановлена и не считается успешной.",
            "Проверьте состояние durable attempt; при UNKNOWN не повторяйте отправку без сверки.",
        ),
        _ if code.starts_with("LOG_") => (
            "Журнал диагностики не удалось записать.",
            "Проверьте доступ к локальному каталогу и свободное место, затем повторите действие.",
        ),
        _ if code.starts_with("UI_SETTINGS") => (
            "Настройки интерфейса имеют неподдерживаемый формат.",
            "Выполните сброс UI; коммерческие данные и история сохранятся.",
        ),
        _ if classify(code) == ErrorClass::Validation => (
            "Введённые данные не прошли проверку.",
            "Исправьте указанное поле и повторите действие. Неизвестные значения не заменяются нулём.",
        ),
        _ => return None,
    };
    Some(value)
}

pub fn present(raw: &str) -> String {
    let Some((code, detail)) = split_code(raw) else {
        return raw.to_string();
    };
    let class = classify(code);
    let (reason, action) = guidance(code).map_or_else(
        || {
            let detail = crate::security::redact(detail);
            let reason = if detail.trim().is_empty() {
                "Операция не выполнена.".to_string()
            } else {
                detail.trim().to_string()
            };
            (
                reason,
                "Устраните указанную причину и повторите действие; при повторении откройте «Настройки → Диагностика».".to_string(),
            )
        },
        |(reason, action)| (reason.to_string(), action.to_string()),
    );
    format!("{code} [{}]. {reason} Действие: {action}", class.as_str())
}

pub fn self_test() -> Result<usize, String> {
    let cases = [
        ("STOCK_OPEN", ErrorClass::Local),
        ("DATABASE_CORRUPT", ErrorClass::Storage),
        ("TEMPORARY_NETWORK", ErrorClass::Network),
        ("CERTIFICATE_VALIDATION", ErrorClass::TlsRedirect),
        ("SECOND_INSTANCE", ErrorClass::Access),
        ("RESPONSE_LIMIT", ErrorClass::ResponseFormat),
        ("INPUT_LIMIT", ErrorClass::Validation),
        ("PDF_PUBLISH", ErrorClass::Pdf),
        ("BACKUP_INSUFFICIENT_SPACE", ErrorClass::Backup),
        ("ORDER_COMMIT", ErrorClass::Order),
    ];
    for (code, class) in cases {
        let message = present(&format!("{code}: technical details"));
        if classify(code) != class
            || !message.contains(code)
            || !message.contains(class.as_str())
            || !message.contains("Действие:")
        {
            return Err(format!(
                "OPS_ERROR_CATALOG: invalid presentation for {code}"
            ));
        }
    }
    let secret = "PP-SYNTHETIC-SECRET-OPS";
    for raw in [
        format!("CUSTOM_FAILURE: password={secret}"),
        format!("DISK_FULL: token={secret}"),
    ] {
        let message = present(&raw);
        if message.contains(secret) || !message.contains("Действие:") {
            return Err("OPS_ERROR_REDACTION: secret or next action missing".to_string());
        }
    }
    for status in ["PDF: 3 pages", "LOCAL_STOCK: прямое совпадение"] {
        if present(status) != status {
            return Err("OPS_SUCCESS_STATUS: success was converted to an error".to_string());
        }
    }
    if !present("DATABASE_CORRUPT: details").contains("повреждена")
        || !present("BACKUP_INSUFFICIENT_SPACE: details").contains("места")
        || !present("STOCK_UNSTABLE: details").contains("Повторите импорт")
    {
        return Err("OPS_ERROR_GUIDANCE: required reason/action is absent".to_string());
    }
    Ok(cases.len())
}
