use crate::db::new_uuid;
use crate::numbers;

pub const NORMALIZATION_VERSION: &str = "parts-number-v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NumberType {
    Auto,
    Oem,
    Article,
    Analog,
    Supplier,
}

impl NumberType {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "AUTO" => Some(Self::Auto),
            "OEM" => Some(Self::Oem),
            "ARTICLE" => Some(Self::Article),
            "ANALOG" => Some(Self::Analog),
            "SUPPLIER" => Some(Self::Supplier),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "AUTO",
            Self::Oem => "OEM",
            Self::Article => "ARTICLE",
            Self::Analog => "ANALOG",
            Self::Supplier => "SUPPLIER",
        }
    }

    pub fn filter(self) -> Option<&'static str> {
        match self {
            Self::Auto => None,
            value => Some(value.as_str()),
        }
    }
}

#[derive(Debug)]
pub struct RequestLine {
    pub source_line: usize,
    pub group_id: [u8; 16],
    pub raw: String,
    pub normalized: String,
    pub quantity: i64,
    pub warning: bool,
}

#[derive(Debug)]
pub struct LineError {
    pub source_line: usize,
    pub code: String,
    pub raw: String,
}

#[derive(Debug, Default)]
pub struct Batch {
    pub lines: Vec<RequestLine>,
    pub errors: Vec<LineError>,
    pub empty: usize,
    pub nonempty: usize,
}

impl Batch {
    pub fn over_limit(&self) -> bool {
        self.nonempty > 100
    }

    pub fn status(&self) -> String {
        let suffix = if self.over_limit() {
            "; лимит 100 превышен — разбейте запрос"
        } else if self.errors.is_empty() {
            ""
        } else {
            "; ошибочные строки не отправляются"
        };
        format!(
            "Корректных: {}; ошибочных: {}; пустых: {}{}",
            self.lines.len(),
            self.errors.len(),
            self.empty,
            suffix
        )
    }
}

pub fn parse(input: &str) -> Result<Batch, String> {
    if input.encode_utf16().count() > 52_000 {
        return Err("INPUT_LIMIT: редактор ограничен 52000 UTF-16 code units".to_string());
    }
    let mut batch = Batch::default();
    for (index, source) in input.split('\n').enumerate() {
        let source_line = index + 1;
        let line = source.strip_suffix('\r').unwrap_or(source);
        if line.is_empty() {
            batch.empty += 1;
            continue;
        }
        batch.nonempty += 1;
        let mut separators = line
            .char_indices()
            .filter(|(_, value)| matches!(value, '\t' | ';'));
        let separator = separators.next();
        if separators.next().is_some() {
            batch.errors.push(LineError {
                source_line,
                code: "INPUT_AMBIGUOUS".to_string(),
                raw: line.to_string(),
            });
            continue;
        }
        let (raw, quantity) = match separator {
            Some((position, _)) => {
                let raw = &line[..position];
                let quantity = line[position + 1..].trim();
                if quantity.is_empty()
                    || !quantity.bytes().all(|value| value.is_ascii_digit())
                    || quantity.len() > 4
                {
                    batch.errors.push(LineError {
                        source_line,
                        code: "QUANTITY_FORMAT".to_string(),
                        raw: line.to_string(),
                    });
                    continue;
                }
                let quantity = quantity
                    .parse::<i64>()
                    .map_err(|_| "QUANTITY_FORMAT".to_string())?;
                if !(1..=9_999).contains(&quantity) {
                    batch.errors.push(LineError {
                        source_line,
                        code: "QUANTITY_RANGE".to_string(),
                        raw: line.to_string(),
                    });
                    continue;
                }
                (raw, quantity)
            }
            None => (line, 1),
        };
        match numbers::normalize(raw) {
            Ok(normalized) => batch.lines.push(RequestLine {
                source_line,
                group_id: new_uuid().map_err(|error| error.to_string())?,
                raw: raw.to_string(),
                normalized,
                quantity,
                warning: numbers::needs_warning(raw),
            }),
            Err(message) => batch.errors.push(LineError {
                source_line,
                code: message
                    .split(':')
                    .next()
                    .unwrap_or("NUMBER_INVALID")
                    .to_string(),
                raw: raw.to_string(),
            }),
        }
    }
    Ok(batch)
}

pub fn self_test() -> Result<String, String> {
    let batch = parse("A\nB\t4\nC;2\n\nA;3")?;
    require(batch.lines.len() == 4 && batch.empty == 1 && batch.nonempty == 4)?;
    require(
        batch
            .lines
            .iter()
            .map(|line| line.quantity)
            .collect::<Vec<_>>()
            == [1, 4, 2, 3],
    )?;
    require(batch.lines[0].group_id != batch.lines[3].group_id)?;
    require(batch.lines[0].raw == "A" && batch.lines[3].raw == "A")?;
    let ascii = parse("jdja-8 adff")?;
    require(ascii.lines[0].raw == "jdja-8 adff" && ascii.lines[0].normalized == "jdja8adff")?;
    let unicode = parse("A\u{a0}B‐C\nAБ-1")?;
    require(
        unicode.lines[0].raw == "A\u{a0}B‐C"
            && unicode.lines[0].normalized.contains('\u{a0}')
            && unicode.lines[0].normalized.contains('‐'),
    )?;
    require(unicode.lines[0].warning && unicode.lines[1].warning)?;
    let invalid = parse("A;0\nB;1.5\nC\t-1\nD;2;3\n---\nA\u{7}B")?;
    require(invalid.lines.is_empty() && invalid.errors.len() == 6)?;
    let long = "X".repeat(129);
    require(parse(&long)?.errors[0].code == "NUMBER_LENGTH")?;
    let utf8_long = "Б".repeat(257);
    require(parse(&utf8_long)?.errors[0].code == "NUMBER_LENGTH")?;
    let max = (1..=100)
        .map(|value| format!("N{value}\n"))
        .collect::<String>();
    require(!parse(&max)?.over_limit())?;
    let excess = format!("{max}N101");
    require(parse(&excess)?.over_limit())?;
    require(
        NumberType::parse("AUTO") == Some(NumberType::Auto) && NumberType::parse("bad").is_none(),
    )?;
    Ok("{\"status\":\"PASS\",\"normalization_version\":\"parts-number-v1\",\"ascii_raw_preserved\":true,\"unicode_preserved\":true,\"warnings\":true,\"quantities\":[1,4,2,3],\"duplicate_groups_independent\":true,\"invalid_lines_rejected\":6,\"batch_100_pass\":true,\"batch_101_blocked\":true,\"control_rejected\":true,\"empty_normalized_rejected\":true}".to_string())
}

fn require(condition: bool) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err("R1_T01_SELF_TEST".to_string())
    }
}
