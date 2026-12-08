use anyhow::{bail, Context, Result};
use calamine::{open_workbook_auto, Data, Reader};
use chrono::{Local, NaiveDate, NaiveDateTime};
use regex::Regex;
use rust_xlsxwriter::Workbook;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

const OUTPUT_COLUMNS: [&str; 10] = [
    "Código da pessoa",
    "Nome da pessoa",
    "Email",
    "Título",
    "Número chave",
    "Valor multa",
    "Data de empréstimo",
    "Data devolução prevista",
    "Data devolução efetivada",
    "Relatório",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Report {
    Fines,
    Overdue,
}

impl Report {
    fn label(self) -> &'static str {
        match self {
            Self::Fines => "rel86",
            Self::Overdue => "rel76",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Fines => "Multas",
            Self::Overdue => "Pendências",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct LibraryRecord {
    pub code: String,
    pub name: String,
    pub email: String,
    pub title: String,
    pub key_number: String,
    pub fine: f64,
    pub loan_date: String,
    pub due_date: String,
    pub returned_date: String,
    pub report: String,
}

#[derive(Clone, Debug, Default)]
pub struct FineItem {
    pub title: String,
    pub fine: f64,
    pub loan_date: String,
    pub due_date: String,
    pub returned_date: String,
    pub key_item: bool,
}

#[derive(Clone, Debug, Default)]
pub struct User {
    pub email: String,
    pub name: String,
    pub codes: Vec<String>,
    pub fines: Vec<FineItem>,
    pub overdue: Vec<FineItem>,
    pub total_fines: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserFilter {
    All,
    Fines,
    Overdue,
    Both,
    MissingEmail,
}

pub fn read_report(path: &Path, report: Report, verify_date: bool) -> Result<Vec<LibraryRecord>> {
    if verify_date {
        validate_report_date(path)?;
    }

    let mut workbook = open_workbook_auto(path)
        .with_context(|| format!("Não foi possível abrir {}", path.display()))?;
    let range = workbook
        .worksheet_range_at(0)
        .context("O arquivo não possui planilhas")?
        .context("Não foi possível ler a primeira planilha")?;
    let mut rows = range.rows();
    let headers: Vec<String> = rows
        .next()
        .context("A planilha não contém cabeçalho")?
        .iter()
        .map(|cell| cell_to_string(cell).trim().to_owned())
        .collect();
    if headers.is_empty() {
        bail!("A planilha não contém colunas");
    }

    let mut records = Vec::new();
    for row in rows {
        let mut values = HashMap::new();
        for (index, header) in headers.iter().enumerate() {
            let value = row.get(index).map(cell_to_string).unwrap_or_default();
            values.insert(header.as_str(), value);
        }
        let code = field(
            &values,
            &[
                "Código da pessoa",
                "Código pessoa",
                "Codigo da pessoa",
                "Codigo pessoa",
                "ID pessoa",
            ],
        );
        let name = field(&values, &["Nome da pessoa", "Nome pessoa"]);
        let email = field(&values, &["Email", "E-mail", "E-mail da pessoa"]);
        let key_number = field(&values, &["Número chave", "Número da chave"]);
        let mut title = field(&values, &["Título", "Titulo"]);
        let mut fine = parse_money(&field(&values, &["Valor multa", "Valor da multa", "Multa"]));
        if report == Report::Overdue {
            fine = 0.0;
        }
        let loan_date = field(&values, &["Data de empréstimo", "Data empréstimo"]);
        let due_date = field(
            &values,
            &["Data devolução prevista", "Data de devolução prevista"],
        );
        let returned_date = field(
            &values,
            &["Data devolução efetivada", "Data de devolução efetivada"],
        );
        if !key_number.trim().is_empty() {
            let key = integerish(&key_number);
            title = if title.trim().is_empty() {
                format!("Chave: {key}")
            } else if title.contains("Chave:") {
                title
            } else {
                format!("{} - Chave: {key}", title.trim())
            };
        }
        records.push(LibraryRecord {
            code: code.trim().to_owned(),
            name: name.trim().to_owned(),
            email: email.trim().to_owned(),
            title: title.trim().to_owned(),
            key_number: key_number.trim().to_owned(),
            fine,
            loan_date: normalize_date(&loan_date),
            due_date: normalize_date(&due_date),
            returned_date: normalize_date(&returned_date),
            report: report.label().to_owned(),
        });
    }
    Ok(records)
}

fn validate_report_date(path: &Path) -> Result<()> {
    let filename = path.file_name().unwrap_or_default().to_string_lossy();
    let pattern = Regex::new(r"_(\d{4}-\d{2}-\d{2})-").expect("date regex is valid");
    if let Some(captures) = pattern.captures(&filename) {
        let file_date = NaiveDate::parse_from_str(&captures[1], "%Y-%m-%d")
            .context("A data do nome do arquivo não é válida")?;
        let today = Local::now().date_naive();
        if file_date != today {
            bail!("O relatório é de {file_date}, mas a data de hoje é {today}. Desative a verificação de data para continuar.");
        }
    }
    Ok(())
}

fn cell_to_string(cell: &Data) -> String {
    match cell {
        Data::Empty => String::new(),
        Data::Float(value) if value.fract() == 0.0 => format!("{value:.0}"),
        Data::Float(value) => value.to_string(),
        Data::Int(value) => value.to_string(),
        Data::String(value) => value.trim().to_owned(),
        Data::DateTime(value) => value
            .as_datetime()
            .map(|date| date.format("%Y-%m-%d").to_string())
            .unwrap_or_default(),
        Data::DateTimeIso(value) | Data::DurationIso(value) => value.clone(),
        Data::Bool(value) => value.to_string(),
        Data::Error(error) => format!("{error:?}"),
    }
}

fn field(values: &HashMap<&str, String>, aliases: &[&str]) -> String {
    aliases
        .iter()
        .find_map(|name| {
            values
                .get(name)
                .filter(|value| !value.trim().is_empty())
                .cloned()
        })
        .unwrap_or_default()
}

fn parse_money(value: &str) -> f64 {
    let value = value.trim().replace("R$", "").replace(' ', "");
    let normalized = if value.contains(',') {
        value.replace('.', "").replace(',', ".")
    } else {
        value
    };
    normalized.parse::<f64>().unwrap_or(0.0)
}

fn integerish(value: &str) -> String {
    value
        .parse::<f64>()
        .map(|number| format!("{number:.0}"))
        .unwrap_or_else(|_| value.trim().to_owned())
}

fn normalize_date(value: &str) -> String {
    let value = value.trim();
    for format in ["%d/%m/%Y", "%Y-%m-%d", "%d-%m-%Y"] {
        if let Ok(date) = NaiveDate::parse_from_str(value.trim(), format) {
            return date.format("%Y-%m-%d").to_string();
        }
    }
    for format in [
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M:%S%.f",
    ] {
        if let Ok(date_time) = NaiveDateTime::parse_from_str(value, format) {
            return date_time.date().format("%Y-%m-%d").to_string();
        }
    }
    value.to_owned()
}

pub fn merge_reports(fines: &[LibraryRecord], overdue: &[LibraryRecord]) -> Vec<LibraryRecord> {
    fines
        .iter()
        .chain(overdue)
        .map(|record| {
            let mut record = record.clone();
            if !record.key_number.trim().is_empty() {
                if record.title.trim().is_empty() {
                    record.title = format!("Chave: {}", integerish(&record.key_number));
                } else if !record.title.contains("Chave:") {
                    record.title = format!(
                        "{} - Chave: {}",
                        record.title.trim(),
                        integerish(&record.key_number)
                    );
                }
                if !record.due_date.is_empty() {
                    record.loan_date = record.due_date.clone();
                }
            }
            record
        })
        .collect()
}

pub fn group_users(records: &[LibraryRecord]) -> BTreeMap<String, User> {
    let mut users = BTreeMap::<String, User>::new();
    let mut email_to_key = HashMap::<String, String>::new();

    for record in records
        .iter()
        .filter(|record| !record.code.trim().is_empty())
    {
        let email = record.email.trim().to_lowercase();
        let user_key = if email.is_empty() {
            format!("missing:{}", record.code.trim())
        } else {
            email_to_key
                .entry(email.clone())
                .or_insert_with(|| email.clone())
                .clone()
        };
        let user = users.entry(user_key).or_insert_with(|| User {
            email: email.clone(),
            name: record.name.trim().to_owned(),
            ..Default::default()
        });
        if user.name.is_empty() && !record.name.trim().is_empty() {
            user.name = record.name.trim().to_owned();
        }
        if !user.codes.contains(&record.code) {
            user.codes.push(record.code.clone());
        }
        let item = FineItem {
            title: record.title.trim().to_owned(),
            fine: record.fine,
            loan_date: record.loan_date.clone(),
            due_date: record.due_date.clone(),
            returned_date: record.returned_date.clone(),
            key_item: !record.key_number.trim().is_empty() || record.title.contains("Chave:"),
        };
        match record.report.as_str() {
            "rel86" => {
                user.total_fines += record.fine;
                user.fines.push(item);
            }
            "rel76" => user.overdue.push(item),
            _ => {}
        }
    }
    users
}

pub fn filtered_users(users: &BTreeMap<String, User>, filter: UserFilter) -> Vec<User> {
    users
        .values()
        .filter(|user| match filter {
            UserFilter::All => true,
            UserFilter::Fines => !user.fines.is_empty() && user.overdue.is_empty(),
            UserFilter::Overdue => user.fines.is_empty() && !user.overdue.is_empty(),
            UserFilter::Both => !user.fines.is_empty() && !user.overdue.is_empty(),
            UserFilter::MissingEmail => user.email.is_empty(),
        })
        .cloned()
        .collect()
}

pub fn unique_users_for_report(records: &[LibraryRecord], report: &str) -> usize {
    records
        .iter()
        .filter(|record| record.report == report && !record.code.trim().is_empty())
        .map(|record| record.code.clone())
        .collect::<BTreeSet<_>>()
        .len()
}

pub fn write_unified_xlsx(path: &Path, records: &[LibraryRecord]) -> Result<()> {
    let mut workbook = Workbook::new();
    let worksheet = workbook.add_worksheet();
    for (column, title) in OUTPUT_COLUMNS.iter().enumerate() {
        worksheet.write_string(0, column as u16, *title)?;
    }
    for (row_index, record) in records.iter().enumerate() {
        let row = (row_index + 1) as u32;
        let values = [
            record.code.as_str(),
            record.name.as_str(),
            record.email.as_str(),
            record.title.as_str(),
            record.key_number.as_str(),
        ];
        for (column, value) in values.iter().enumerate() {
            worksheet.write_string(row, column as u16, *value)?;
        }
        worksheet.write_number(row, 5, record.fine)?;
        worksheet.write_string(row, 6, &record.loan_date)?;
        worksheet.write_string(row, 7, &record.due_date)?;
        worksheet.write_string(row, 8, &record.returned_date)?;
        worksheet.write_string(row, 9, &record.report)?;
    }
    workbook
        .save(path)
        .with_context(|| format!("Não foi possível salvar {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(code: &str, email: &str, report: &str, fine: f64) -> LibraryRecord {
        LibraryRecord {
            code: code.into(),
            name: format!("Pessoa {code}"),
            email: email.into(),
            title: format!("Livro {code}"),
            fine,
            report: report.into(),
            ..Default::default()
        }
    }

    #[test]
    fn groups_records_by_normalized_email_and_preserves_no_email_users() {
        let records = vec![
            record("1", "USER@example.org", "rel86", 12.5),
            record("2", "user@example.org", "rel76", 0.0),
            record("3", "", "rel86", 4.0),
        ];
        let users = group_users(&records);
        assert_eq!(users.len(), 2);
        let user = users.get("user@example.org").unwrap();
        assert_eq!(user.codes, vec!["1", "2"]);
        assert_eq!(user.total_fines, 12.5);
        assert_eq!(user.overdue.len(), 1);
        assert!(users.values().any(|user| user.email.is_empty()));
    }

    #[test]
    fn merge_adjusts_titles_and_dates_for_key_items() {
        let mut keyed = record("1", "one@example.org", "rel86", 3.0);
        keyed.key_number = "17.0".into();
        keyed.due_date = "2025-01-02".into();
        let merged = merge_reports(&[keyed], &[]);
        assert_eq!(merged[0].title, "Livro 1 - Chave: 17");
        assert_eq!(merged[0].loan_date, "2025-01-02");
    }

    #[test]
    fn brazilian_currency_is_parsed() {
        assert_eq!(parse_money("R$ 1.234,56"), 1234.56);
        assert_eq!(parse_money("12.50"), 12.5);
    }

    #[test]
    fn excel_date_cells_are_converted_to_iso_dates() {
        let value =
            calamine::ExcelDateTime::new(45292.0, calamine::ExcelDateTimeType::DateTime, false);
        assert_eq!(cell_to_string(&Data::DateTime(value)), "2024-01-01");
        assert_eq!(normalize_date("2024-01-01T12:30:00"), "2024-01-01");
    }

    #[test]
    fn unified_workbook_can_be_read_back() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("unificado.xlsx");
        let source = vec![LibraryRecord {
            code: "101".into(),
            name: "Ana Silva".into(),
            email: "ana@example.org".into(),
            title: "Livro A".into(),
            fine: 5.5,
            report: "rel86".into(),
            ..Default::default()
        }];
        write_unified_xlsx(&path, &source).unwrap();
        let read_back = read_report(&path, Report::Fines, false).unwrap();
        assert_eq!(read_back.len(), 1);
        assert_eq!(read_back[0].code, "101");
        assert_eq!(read_back[0].title, "Livro A");
        assert_eq!(read_back[0].fine, 5.5);
    }
}
