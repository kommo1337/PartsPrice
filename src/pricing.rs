use std::cmp::Ordering;

use rusqlite::params;

use crate::db::{Storage, StorageError, new_uuid};
use crate::offers::{MAX_KOP, Offer, PriceBasis, PriceOrigin, SourceType};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleLevel {
    Global,
    Source,
    Supplier,
}

impl RuleLevel {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "GLOBAL" => Some(Self::Global),
            "SOURCE" => Some(Self::Source),
            "SUPPLIER" => Some(Self::Supplier),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Global => "GLOBAL",
            Self::Source => "SOURCE",
            Self::Supplier => "SUPPLIER",
        }
    }
}

#[derive(Clone, Debug)]
pub struct PriceRule {
    pub id: [u8; 16],
    pub level: RuleLevel,
    pub source_id: Option<[u8; 16]>,
    pub supplier: Option<String>,
    pub from_kop: i64,
    pub to_kop: Option<i64>,
    pub margin_bp: i64,
    pub minimum_kop: i64,
    pub fixed_kop: i64,
    pub round_step_kop: i64,
}

impl PriceRule {
    pub fn validate(&self) -> Result<(), String> {
        if !(0..=MAX_KOP).contains(&self.from_kop)
            || self
                .to_kop
                .is_some_and(|value| value <= self.from_kop || value > MAX_KOP + 1)
            || !(0..=1_000_000).contains(&self.margin_bp)
            || !(0..=MAX_KOP).contains(&self.minimum_kop)
            || !(0..=MAX_KOP).contains(&self.fixed_kop)
            || !(0..=MAX_KOP).contains(&self.round_step_kop)
        {
            return Err("PRICE_RULE_RANGE".to_string());
        }
        match self.level {
            RuleLevel::Global if self.source_id.is_none() && self.supplier.is_none() => Ok(()),
            RuleLevel::Source if self.source_id.is_some() && self.supplier.is_none() => Ok(()),
            RuleLevel::Supplier if self.source_id.is_none() && self.supplier.is_some() => Ok(()),
            _ => Err("PRICE_RULE_OWNER".to_string()),
        }
    }

    fn contains(&self, purchase: i64) -> bool {
        purchase >= self.from_kop && self.to_kop.is_none_or(|upper| purchase < upper)
    }

    fn matches_owner(&self, offer: &Offer) -> bool {
        match self.level {
            RuleLevel::Global => true,
            RuleLevel::Source => self.source_id == offer.source_id,
            RuleLevel::Supplier => self.supplier.as_deref() == Some(offer.supplier.as_str()),
        }
    }

    pub fn snapshot_json(&self) -> String {
        format!(
            "{{\"id\":\"{}\",\"level\":\"{}\",\"from_kop\":{},\"to_kop\":{},\"margin_bp\":{},\"minimum_kop\":{},\"fixed_kop\":{},\"round_step_kop\":{}}}",
            crate::sha256::hex(&self.id),
            self.level.as_str(),
            self.from_kop,
            self.to_kop
                .map_or_else(|| "null".to_string(), |value| value.to_string()),
            self.margin_bp,
            self.minimum_kop,
            self.fixed_kop,
            self.round_step_kop
        )
    }
}

pub fn parse_money(text: &str) -> Result<i64, String> {
    parse_decimal(text, 100, MAX_KOP, "PRICE")
}

pub fn parse_percent(text: &str) -> Result<i64, String> {
    parse_decimal(text, 100, 1_000_000, "PERCENT")
}

fn parse_boundary(text: &str) -> Result<i64, String> {
    parse_decimal(text, 100, MAX_KOP + 1, "PRICE")
}

fn format_boundary(value: i64) -> Result<String, String> {
    if !(0..=MAX_KOP + 1).contains(&value) {
        return Err("PRICE_RULE_RANGE".to_string());
    }
    Ok(format!("{}.{:02}", value / 100, value % 100))
}

fn parse_decimal(text: &str, scale: i64, maximum: i64, code: &str) -> Result<i64, String> {
    let text = text.trim();
    let mut separators = text
        .char_indices()
        .filter(|(_, value)| matches!(value, '.' | ','));
    let separator = separators.next();
    if separators.next().is_some() {
        return Err(format!("{code}_FORMAT: несколько разделителей"));
    }
    let (whole, fraction) = separator.map_or((text, ""), |(position, _)| {
        (&text[..position], &text[position + 1..])
    });
    if whole.is_empty()
        || !whole.bytes().all(|value| value.is_ascii_digit())
        || fraction.len() > 2
        || !fraction.bytes().all(|value| value.is_ascii_digit())
    {
        return Err(format!("{code}_FORMAT: не более двух дробных знаков"));
    }
    let whole = whole.parse::<i64>().map_err(|_| format!("{code}_RANGE"))?;
    let fraction = if fraction.is_empty() {
        0
    } else {
        fraction
            .parse::<i64>()
            .map_err(|_| format!("{code}_FORMAT"))?
            * if fraction.len() == 1 { 10 } else { 1 }
    };
    whole
        .checked_mul(scale)
        .and_then(|value| value.checked_add(fraction))
        .filter(|value| *value <= maximum)
        .ok_or_else(|| format!("{code}_RANGE"))
}

pub fn format_money(value: i64) -> Result<String, String> {
    if !(0..=MAX_KOP).contains(&value) {
        return Err("PRICE_RANGE".to_string());
    }
    Ok(format!("{}.{:02}", value / 100, value % 100))
}

fn money_to_i64(value: i128) -> Result<i64, String> {
    if !(0..=i128::from(MAX_KOP)).contains(&value) {
        return Err("PRICE_RANGE: результат вне денежного диапазона".to_string());
    }
    i64::try_from(value).map_err(|_| "PRICE_I64_OVERFLOW".to_string())
}

pub fn calculate(purchase_kop: i64, rule: &PriceRule) -> Result<i64, String> {
    rule.validate()?;
    if !(1..=MAX_KOP).contains(&purchase_kop) {
        return Err(
            "PURCHASE_INVALID: автоматическая наценка требует ненулевую закупку".to_string(),
        );
    }
    let purchase = i128::from(purchase_kop);
    let percent = purchase
        .checked_mul(i128::from(rule.margin_bp))
        .and_then(|value| value.checked_add(5_000))
        .ok_or_else(|| "PRICE_I128_OVERFLOW".to_string())?
        / 10_000;
    let addition = percent.max(i128::from(rule.minimum_kop));
    let mut result = purchase
        .checked_add(addition)
        .and_then(|value| value.checked_add(i128::from(rule.fixed_kop)))
        .ok_or_else(|| "PRICE_I128_OVERFLOW".to_string())?;
    if rule.round_step_kop > 0 {
        let step = i128::from(rule.round_step_kop);
        result = result
            .checked_add(step - 1)
            .ok_or_else(|| "PRICE_I128_OVERFLOW".to_string())?
            / step
            * step;
    }
    money_to_i64(result)
}

pub fn resolve_rule<'a>(offer: &Offer, rules: &'a [PriceRule]) -> Result<&'a PriceRule, String> {
    let purchase = offer
        .purchase_kop
        .ok_or_else(|| "PURCHASE_UNKNOWN".to_string())?;
    for level in [RuleLevel::Supplier, RuleLevel::Source, RuleLevel::Global] {
        if let Some(rule) = rules.iter().find(|rule| {
            rule.level == level && rule.matches_owner(offer) && rule.contains(purchase)
        }) {
            return Ok(rule);
        }
    }
    Err("NO_RULE: Нет правила".to_string())
}

pub fn recalculate(
    offer: &mut Offer,
    rules: &[PriceRule],
    force_manual: bool,
) -> Result<(), String> {
    if offer.source_type == SourceType::OwnStock
        || (offer.price_origin == PriceOrigin::Manual && !force_manual)
    {
        return Ok(());
    }
    let result = (|| {
        if offer.currency != "RUB"
            || offer.basis == PriceBasis::Unknown
            || offer.duplicate_conflict
            || !offer.default_step_semantics
            || offer.minimum_order_qty < 0
            || offer.order_step_qty <= 0
        {
            return Err(
                "COMMERCIAL_ROW_INVALID: строка исключена из автоматического расчёта".to_string(),
            );
        }
        let purchase = offer.purchase_kop.unwrap_or(0);
        let rule = resolve_rule(offer, rules)?;
        let sale = calculate(purchase, rule)?;
        Ok((sale, rule.snapshot_json()))
    })();
    match result {
        Ok((sale, snapshot)) => {
            offer.sale_price_kop = Some(sale);
            offer.price_origin = PriceOrigin::Rule;
            offer.rule_snapshot_json = snapshot;
            Ok(())
        }
        Err(error) => {
            offer.sale_price_kop = None;
            offer.price_origin = PriceOrigin::None;
            offer.rule_snapshot_json = "{}".to_string();
            offer.diagnostic = Some(error.clone());
            Err(error)
        }
    }
}

pub fn recalculate_all(rows: &mut [Offer], rules: &[PriceRule], force_manual: bool) -> usize {
    let mut errors = 0;
    for offer in rows {
        if recalculate(offer, rules, force_manual).is_err() {
            errors += 1;
        }
    }
    errors
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuantityPlan {
    pub requested_items: i64,
    pub order_qty: i64,
    pub order_unit: String,
    pub actual_items: i64,
    pub correction_required: bool,
    pub shortage: Option<i64>,
    pub unknown_availability: bool,
}

pub fn quantity_plan(offer: &Offer, requested_items: i64) -> Result<QuantityPlan, String> {
    if !(1..=9_999).contains(&requested_items) {
        return Err("REQUESTED_QTY_RANGE".to_string());
    }
    if offer.basis == PriceBasis::Unknown
        || !offer.default_step_semantics
        || offer.package_item_qty <= 0
        || offer.minimum_order_qty < 0
        || offer.order_step_qty <= 0
    {
        return Err("QUANTITY_RULE_UNKNOWN: автоматическая коррекция запрещена".to_string());
    }
    let base = match offer.basis {
        PriceBasis::PerUnit => i128::from(requested_items),
        PriceBasis::PerPackage => {
            let package = i128::from(offer.package_item_qty);
            (i128::from(requested_items) + package - 1) / package
        }
        PriceBasis::Unknown => return Err("UNKNOWN_BASIS".to_string()),
    };
    let minimum = base.max(i128::from(offer.minimum_order_qty));
    let step = i128::from(offer.order_step_qty);
    let remainder = minimum % step;
    let mut order = if remainder == 0 {
        minimum
    } else {
        minimum
            .checked_add(step - remainder)
            .ok_or_else(|| "QUANTITY_I128_OVERFLOW".to_string())?
    };
    if offer
        .availability
        .exact
        .is_some_and(|available| available < requested_items)
    {
        let available_order =
            i128::from(offer.availability.exact.unwrap_or(0)) / i128::from(offer.package_item_qty);
        order = order.min(available_order);
    }
    if !(1..=9_999).contains(&order) {
        return Err("ORDER_QTY_RANGE: требуемое количество вне 1…9999".to_string());
    }
    if offer
        .maximum_qty
        .is_some_and(|maximum| order > i128::from(maximum))
    {
        return Err("MAXIMUM_QTY_EXCEEDED".to_string());
    }
    let actual = order
        .checked_mul(i128::from(offer.package_item_qty))
        .ok_or_else(|| "QUANTITY_I128_OVERFLOW".to_string())?;
    let actual_items = i64::try_from(actual).map_err(|_| "QUANTITY_I64_OVERFLOW".to_string())?;
    Ok(QuantityPlan {
        requested_items,
        order_qty: order as i64,
        order_unit: offer.basis.order_unit().to_string(),
        actual_items,
        correction_required: order != base,
        shortage: (actual_items < requested_items).then_some(requested_items - actual_items),
        unknown_availability: offer.availability.exact.is_none(),
    })
}

pub fn apply_quantity_plan(
    offer: &mut Offer,
    requested_items: i64,
    confirm_correction: bool,
    confirm_partial: bool,
) -> Result<QuantityPlan, String> {
    let plan = quantity_plan(offer, requested_items)?;
    if plan.correction_required && !confirm_correction {
        return Err("QUANTITY_CONFIRMATION_REQUIRED".to_string());
    }
    if plan.shortage.is_some() && !confirm_partial {
        return Err("PARTIAL_OFFER_CONFIRMATION_REQUIRED".to_string());
    }
    offer.order_qty = plan.order_qty;
    offer.actual_items = plan.actual_items;
    offer.offered_qty = plan.actual_items;
    offer.partial_confirmed = plan.shortage.is_some();
    offer.quantity_confirmed = true;
    Ok(plan)
}

pub fn line_total(offer: &Offer) -> Result<i64, String> {
    let sale = offer
        .sale_price_kop
        .ok_or_else(|| "SALE_PRICE_MISSING".to_string())?;
    let total = i128::from(sale)
        .checked_mul(i128::from(offer.order_qty))
        .ok_or_else(|| "PRICE_I128_OVERFLOW".to_string())?;
    money_to_i64(total)
}

pub fn checked_total<'a>(values: impl Iterator<Item = &'a Offer>) -> Result<(i64, usize), String> {
    let mut total = 0i128;
    let mut selected = 0usize;
    for offer in values {
        if offer.primary {
            selected += 1;
            total = total
                .checked_add(i128::from(line_total(offer)?))
                .ok_or_else(|| "PRICE_I128_OVERFLOW".to_string())?;
            if total > i128::from(MAX_KOP) {
                return Err("TOTAL_RANGE".to_string());
            }
        }
    }
    Ok((money_to_i64(total)?, selected))
}

pub fn margin_label(offer: &Offer) -> String {
    if offer.source_type == SourceType::OwnStock || offer.basis == PriceBasis::Unknown {
        return "Маржа неизвестна".to_string();
    }
    let (Some(purchase), Some(sale)) = (offer.purchase_kop, offer.sale_price_kop) else {
        return "Маржа неизвестна".to_string();
    };
    let margin = i128::from(sale) - i128::from(purchase);
    let absolute = if margin < 0 {
        format!("-{}.{:02} RUB", (-margin) / 100, (-margin) % 100)
    } else {
        format!("{}.{:02} RUB", margin / 100, margin % 100)
    };
    if purchase == 0 {
        return format!("{absolute}; процент неизвестен");
    }
    let hundredths = rounded_div(margin * 10_000, i128::from(purchase));
    let sign = if hundredths < 0 { "-" } else { "" };
    let absolute_percent = hundredths.abs();
    format!(
        "{absolute}; {sign}{}.{:02}%",
        absolute_percent / 100,
        absolute_percent % 100
    )
}

fn rounded_div(numerator: i128, denominator: i128) -> i128 {
    if numerator < 0 {
        -((-numerator + denominator / 2) / denominator)
    } else {
        (numerator + denominator / 2) / denominator
    }
}

pub fn compare_unit_price(
    left_price: i64,
    left_package: i64,
    right_price: i64,
    right_package: i64,
) -> Result<Ordering, String> {
    if left_price < 0 || right_price < 0 || left_package <= 0 || right_package <= 0 {
        return Err("UNIT_PRICE_COMPARE_INVALID".to_string());
    }
    let left = i128::from(left_price)
        .checked_mul(i128::from(right_package))
        .ok_or_else(|| "PRICE_I128_OVERFLOW".to_string())?;
    let right = i128::from(right_price)
        .checked_mul(i128::from(left_package))
        .ok_or_else(|| "PRICE_I128_OVERFLOW".to_string())?;
    Ok(left.cmp(&right))
}

pub fn approximate_unit_price(price: i64, package: i64) -> Result<String, String> {
    if price < 0 || package <= 0 {
        return Err("UNIT_PRICE_APPROX_INVALID".to_string());
    }
    let value = (i128::from(price) + i128::from(package) / 2) / i128::from(package);
    Ok(format!("≈{}.{:02} RUB/шт.", value / 100, value % 100))
}

pub fn load_rules(storage: &Storage) -> Result<Vec<PriceRule>, StorageError> {
    let mut statement = storage.reader().prepare(
        "SELECT id, level, source_id, supplier, from_kop, to_kop, margin_bp, minimum_kop, fixed_kop, round_step_kop FROM price_rules ORDER BY level, supplier, source_id, from_kop",
    ).map_err(|error| StorageError::sqlite("PRICE_RULES_LOAD", error))?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, Vec<u8>>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<Vec<u8>>>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, Option<i64>>(5)?,
                row.get::<_, i64>(6)?,
                row.get::<_, i64>(7)?,
                row.get::<_, i64>(8)?,
                row.get::<_, i64>(9)?,
            ))
        })
        .map_err(|error| StorageError::sqlite("PRICE_RULES_LOAD", error))?;
    let mut result = Vec::new();
    for row in rows {
        let value = row.map_err(|error| StorageError::sqlite("PRICE_RULES_LOAD", error))?;
        let id = value
            .0
            .as_slice()
            .try_into()
            .map_err(|_| StorageError::new("PRICE_RULE_ID", "Invalid rule UUID"))?;
        let source_id = value
            .2
            .as_deref()
            .map(TryInto::try_into)
            .transpose()
            .map_err(|_| StorageError::new("PRICE_RULE_SOURCE", "Invalid source UUID"))?;
        let level = RuleLevel::parse(&value.1)
            .ok_or_else(|| StorageError::new("PRICE_RULE_LEVEL", "Unknown rule level"))?;
        result.push(PriceRule {
            id,
            level,
            source_id,
            supplier: value.3,
            from_kop: value.4,
            to_kop: value.5,
            margin_bp: value.6,
            minimum_kop: value.7,
            fixed_kop: value.8,
            round_step_kop: value.9,
        });
    }
    Ok(result)
}

pub fn replace_rules(
    storage: &Storage,
    level: RuleLevel,
    source_id: Option<[u8; 16]>,
    supplier: Option<String>,
    mut rules: Vec<PriceRule>,
) -> Result<(), StorageError> {
    if rules.is_empty() {
        return Err(StorageError::new(
            "PRICE_RULES_EMPTY",
            "Нужен хотя бы один диапазон",
        ));
    }
    for rule in &rules {
        rule.validate()
            .map_err(|message| StorageError::new("PRICE_RULE_INVALID", message))?;
        if rule.level != level || rule.source_id != source_id || rule.supplier != supplier {
            return Err(StorageError::new(
                "PRICE_RULE_OWNER",
                "Владелец диапазона изменился",
            ));
        }
    }
    rules.sort_by_key(|rule| rule.from_kop);
    for pair in rules.windows(2) {
        if pair[0].to_kop.is_none_or(|upper| upper > pair[1].from_kop) {
            return Err(StorageError::new(
                "PRICE_RULE_OVERLAP",
                "Диапазоны пересекаются",
            ));
        }
    }
    storage.transact(move |transaction| {
        transaction.execute(
            "DELETE FROM price_rules WHERE level=?1 AND source_id IS ?2 AND supplier IS ?3",
            params![level.as_str(), source_id.as_ref().map(|id| id.as_slice()), supplier],
        ).map_err(|error| StorageError::sqlite("PRICE_RULES_REPLACE", error))?;
        for rule in rules {
            transaction.execute(
                "INSERT INTO price_rules(id, level, source_id, supplier, from_kop, to_kop, margin_bp, minimum_kop, fixed_kop, round_step_kop) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![rule.id.as_slice(), rule.level.as_str(), rule.source_id.as_ref().map(|id| id.as_slice()), rule.supplier, rule.from_kop, rule.to_kop, rule.margin_bp, rule.minimum_kop, rule.fixed_kop, rule.round_step_kop],
            ).map_err(|error| StorageError::sqlite("PRICE_RULES_REPLACE", error))?;
        }
        Ok(())
    })
}

pub fn rules_editor_text(
    rules: &[PriceRule],
    level: RuleLevel,
    source_id: Option<[u8; 16]>,
    supplier: Option<&str>,
) -> String {
    rules
        .iter()
        .filter(|rule| {
            rule.level == level
                && rule.source_id == source_id
                && rule.supplier.as_deref() == supplier
        })
        .map(|rule| {
            format!(
                "{};{};{}.{:02};{};{};{}",
                format_money(rule.from_kop).unwrap_or_default(),
                rule.to_kop
                    .map(|value| format_boundary(value).unwrap_or_default())
                    .unwrap_or_default(),
                rule.margin_bp / 100,
                rule.margin_bp % 100,
                format_money(rule.minimum_kop).unwrap_or_default(),
                format_money(rule.fixed_kop).unwrap_or_default(),
                format_money(rule.round_step_kop).unwrap_or_default(),
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn parse_rule_lines(
    text: &str,
    level: RuleLevel,
    source_id: Option<[u8; 16]>,
    supplier: Option<String>,
) -> Result<Vec<PriceRule>, String> {
    let mut result = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let fields: Vec<_> = line.split(';').collect();
        if fields.len() != 6 {
            return Err(format!(
                "PRICE_RULE_FORMAT: строка {} должна содержать from;to;M%;Nmin;F;step",
                index + 1
            ));
        }
        let from_kop = parse_money(fields[0])?;
        let to_kop = if fields[1].trim().is_empty() {
            None
        } else {
            Some(parse_boundary(fields[1])?)
        };
        let rule = PriceRule {
            id: new_uuid().map_err(|error| error.to_string())?,
            level,
            source_id,
            supplier: supplier.clone(),
            from_kop,
            to_kop,
            margin_bp: parse_percent(fields[2])?,
            minimum_kop: parse_money(fields[3])?,
            fixed_kop: parse_money(fields[4])?,
            round_step_kop: parse_money(fields[5])?,
        };
        rule.validate()?;
        result.push(rule);
    }
    if result.is_empty() {
        return Err("PRICE_RULES_EMPTY".to_string());
    }
    result.sort_by_key(|rule| rule.from_kop);
    for pair in result.windows(2) {
        if pair[0].to_kop.is_none_or(|upper| upper > pair[1].from_kop) {
            return Err("PRICE_RULE_OVERLAP".to_string());
        }
    }
    Ok(result)
}
