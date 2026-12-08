use crate::config::AppConfig;
use crate::data::{FineItem, User};
use anyhow::{Context, Result};
use chrono::{Local, NaiveDate, NaiveDateTime};
use lettre::message::header::ContentType;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{Message, SmtpTransport, Transport};
use pulldown_cmark::{html, Options, Parser};

pub fn email_html(user: &User, config: &AppConfig) -> Option<String> {
    let content = email_markdown(user, config)?;
    let mut rendered = String::new();
    html::push_html(
        &mut rendered,
        Parser::new_ext(&content, Options::ENABLE_STRIKETHROUGH),
    );
    Some(format!(
        "<html><head><meta charset=\"utf-8\"><style>body{{font-family:Arial,sans-serif;line-height:1.45;padding:10px}}p{{margin:0 0 8px}}ul{{padding-left:22px}}a{{color:#06c}}</style></head><body>{rendered}</body></html>"
    ))
}

pub fn email_markdown(user: &User, config: &AppConfig) -> Option<String> {
    let template = match (user.fines.is_empty(), user.overdue.is_empty()) {
        (false, false) => &config.template_multa_e_pendencia,
        (false, true) => &config.template_apenas_multa,
        (true, false) => &config.template_apenas_pendencia,
        (true, true) => return None,
    };

    let fines = format_items(&user.fines, true);
    let overdue = format_items(&user.overdue, false);
    let content = template
        .replace("{NOME}", &escape_html(&user.name.to_uppercase()))
        .replace("{EMAIL}", &escape_html(&user.email))
        .replace(
            "{VALOR_MULTA}",
            &format!("{:.2}", user.total_fines).replace('.', ","),
        )
        .replace("{LIVROS_MULTA}", &fines)
        .replace("{LIVROS_PENDENTES}", &overdue);
    Some(content)
}

fn format_items(items: &[FineItem], is_fine: bool) -> String {
    if items.is_empty() {
        return "Nenhum item encontrado".into();
    }

    items
        .iter()
        .map(|item| {
            let title = escape_html(if item.title.is_empty() {
                "Item sem título"
            } else {
                &item.title
            });
            let loan = display_date(&item.loan_date);
            let due = display_date(&item.due_date);
            let returned = display_date(&item.returned_date);
            if is_fine {
                let days = if item.key_item {
                    item.fine.max(0.0) as i64
                } else {
                    day_difference(&item.due_date, &item.returned_date)
                        .unwrap_or_else(|| item.fine.max(0.0) as i64)
                };
                format!(
                    "- **{title}**\n  - Data de Empréstimo: {loan}\n  - Data de Devolução Prevista: {due}\n  - Data de Devolução Efetiva: {returned}\n  - Dias de Atraso: {days}"
                )
            } else {
                let days = day_difference(&item.due_date, "")
                    .unwrap_or(0)
                    .max(0);
                format!(
                    "- **{title}**\n  - Data de Empréstimo: {loan}\n  - Data de Devolução Prevista: {due}\n  - Dias de Atraso: {days}"
                )
            }
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn display_date(value: &str) -> String {
    parse_date(value)
        .map(|date| date.format("%d/%m/%Y").to_string())
        .unwrap_or_else(|| {
            if value.trim().is_empty() {
                "Data não disponível".into()
            } else {
                escape_html(value)
            }
        })
}

fn day_difference(start: &str, end: &str) -> Option<i64> {
    let start = parse_date(start)?;
    let end = if end.trim().is_empty() {
        Local::now().date_naive()
    } else {
        parse_date(end)?
    };
    Some((end - start).num_days())
}

fn parse_date(value: &str) -> Option<NaiveDate> {
    let value = value.trim();
    ["%Y-%m-%d", "%d/%m/%Y", "%d-%m-%Y"]
        .iter()
        .find_map(|format| NaiveDate::parse_from_str(value, format).ok())
        .or_else(|| {
            [
                "%Y-%m-%d %H:%M:%S",
                "%Y-%m-%dT%H:%M:%S",
                "%Y-%m-%dT%H:%M:%S%.f",
            ]
            .iter()
            .find_map(|format| {
                NaiveDateTime::parse_from_str(value, format)
                    .ok()
                    .map(|date_time| date_time.date())
            })
        })
}

fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

pub fn send_email(
    sender: &str,
    password: &str,
    recipient: &str,
    subject: &str,
    html_body: &str,
) -> Result<()> {
    let transport = create_smtp_transport(sender, password)?;
    send_email_with_transport(&transport, sender, recipient, subject, html_body)
}

pub fn create_smtp_transport(sender: &str, password: &str) -> Result<SmtpTransport> {
    let credentials = Credentials::new(sender.to_owned(), password.to_owned());
    Ok(SmtpTransport::starttls_relay("smtp.gmail.com")
        .context("Não foi possível configurar a conexão SMTP segura com o Gmail")?
        .credentials(credentials)
        .build())
}

pub fn send_email_with_transport(
    transport: &SmtpTransport,
    sender: &str,
    recipient: &str,
    subject: &str,
    html_body: &str,
) -> Result<()> {
    let message = Message::builder()
        .from(sender.parse().context("E-mail do remetente inválido")?)
        .to(recipient
            .parse()
            .context("E-mail do destinatário inválido")?)
        .subject(subject)
        .header(ContentType::TEXT_HTML)
        .body(html_body.to_owned())
        .context("Não foi possível montar o e-mail")?;

    transport
        .send(&message)
        .context("Falha no envio via SMTP")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_selected_template_and_escapes_spreadsheet_content() {
        let config = AppConfig {
            template_apenas_multa: "Olá {NOME}, {EMAIL}: {VALOR_MULTA}\n{LIVROS_MULTA}".into(),
            ..Default::default()
        };
        let user = User {
            name: "<Ana>".into(),
            email: "ana@example.org".into(),
            total_fines: 12.5,
            fines: vec![FineItem {
                title: "<Livro>".into(),
                fine: 12.5,
                key_item: true,
                ..Default::default()
            }],
            ..Default::default()
        };
        let html = email_html(&user, &config).unwrap();
        assert!(html.contains("&lt;ANA&gt;"));
        assert!(html.contains("&lt;Livro&gt;"));
        assert!(html.contains("12,50"));
        assert!(!html.contains("<Livro>"));
    }
}
