use crate::config::{AppConfig, ConfigStore};
use crate::data::{
    filtered_users, group_users, merge_reports, read_report, unique_users_for_report,
    write_unified_xlsx, LibraryRecord, Report, User, UserFilter,
};
use crate::mailer::{create_smtp_transport, email_html, email_markdown, send_email_with_transport};
use eframe::egui;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

enum SendEvent {
    Progress {
        complete: usize,
        total: usize,
        recipient: String,
        result: Result<(), String>,
    },
    Finished {
        sent: usize,
        failed: usize,
    },
}

pub struct LibraryApp {
    config_store: ConfigStore,
    config: AppConfig,
    current_tab: usize,
    template_tab: usize,
    verify_date: bool,
    fines_path: Option<PathBuf>,
    overdue_path: Option<PathBuf>,
    fines: Vec<LibraryRecord>,
    overdue: Vec<LibraryRecord>,
    records: Vec<LibraryRecord>,
    users: std::collections::BTreeMap<String, User>,
    filter: UserFilter,
    preview_users: Vec<User>,
    preview_index: usize,
    preview: String,
    status: String,
    status_is_error: bool,
    confirm_live_send: bool,
    send_receiver: Option<Receiver<SendEvent>>,
    send_progress: Option<(usize, usize)>,
}

impl Default for LibraryApp {
    fn default() -> Self {
        Self::new()
    }
}

impl LibraryApp {
    pub fn new() -> Self {
        let config_store = ConfigStore::in_current_directory();
        let (config, status, status_is_error) = match config_store.load() {
            Ok(config) => (config, String::new(), false),
            Err(error) => (
                AppConfig::default(),
                format!("Erro ao carregar configuração: {error}"),
                true,
            ),
        };
        Self {
            config_store,
            config,
            current_tab: 0,
            template_tab: 0,
            verify_date: true,
            fines_path: None,
            overdue_path: None,
            fines: Vec::new(),
            overdue: Vec::new(),
            records: Vec::new(),
            users: Default::default(),
            filter: UserFilter::All,
            preview_users: Vec::new(),
            preview_index: 0,
            preview: String::new(),
            status,
            status_is_error,
            confirm_live_send: false,
            send_receiver: None,
            send_progress: None,
        }
    }

    fn set_status(&mut self, message: impl Into<String>, is_error: bool) {
        self.status = message.into();
        self.status_is_error = is_error;
    }

    fn pick_report(&mut self, report: Report) {
        let title = match report {
            Report::Fines => "Selecione o relatório 86 (multas)",
            Report::Overdue => "Selecione o relatório 76 (pendências)",
        };
        let Some(path) = rfd::FileDialog::new()
            .set_title(title)
            .add_filter("Planilhas Excel", &["xlsx", "xls", "xlsm"])
            .pick_file()
        else {
            return;
        };
        match read_report(&path, report, self.verify_date) {
            Ok(rows) => {
                match report {
                    Report::Fines => {
                        self.fines = rows;
                        self.fines_path = Some(path.clone());
                    }
                    Report::Overdue => {
                        self.overdue = rows;
                        self.overdue_path = Some(path.clone());
                    }
                }
                self.config.ultimo_diretorio =
                    path.parent().unwrap_or(Path::new("")).display().to_string();
                self.set_status(
                    format!(
                        "Relatório {} carregado: {} registros ({})",
                        report.title(),
                        match report {
                            Report::Fines => self.fines.len(),
                            Report::Overdue => self.overdue.len(),
                        },
                        path.display()
                    ),
                    false,
                );
            }
            Err(error) => {
                self.set_status(format!("Falha ao carregar o relatório: {error:#}"), true)
            }
        }
    }

    fn unify_reports(&mut self) {
        if self.fines_path.is_none() || self.overdue_path.is_none() {
            self.set_status("Carregue os relatórios 86 e 76 antes de unificá-los.", true);
            return;
        }
        self.records = merge_reports(&self.fines, &self.overdue);
        self.users = group_users(&self.records);
        match write_unified_xlsx(Path::new("unificado.xlsx"), &self.records) {
            Ok(()) => {
                self.preview_users.clear();
                self.preview.clear();
                self.set_status(
                    format!("Relatórios unificados: {} registros. Arquivo salvo em unificado.xlsx.", self.records.len()),
                    false,
                );
                self.current_tab = 1;
            }
            Err(error) => self.set_status(format!("Os dados foram processados, mas não foi possível salvar unificado.xlsx: {error:#}"), true),
        }
    }

    fn show_import(&mut self, ui: &mut egui::Ui) {
        page_title(
            ui,
            "Importação de Relatórios",
            "Carregue os dois relatórios Excel do Pergamum e consolide os dados.",
        );
        ui.group(|ui| {
            ui.label("• Relatório 86: multas");
            ui.label("• Relatório 76: devoluções pendentes");
            ui.label("Os arquivos precisam conter uma linha de cabeçalho com os dados da pessoa, título e datas.");
        });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if ui.button("Selecionar relatório 86 (Multas)").clicked() {
                self.pick_report(Report::Fines);
            }
            if ui.button("Selecionar relatório 76 (Pendências)").clicked() {
                self.pick_report(Report::Overdue);
            }
        });
        ui.add_space(5.0);
        ui.label(format!(
            "Relatório 86: {}",
            self.fines_path
                .as_deref()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| "não selecionado".into())
        ));
        if self.fines_path.is_some() {
            ui.label(format!("{} linhas carregadas", self.fines.len()));
        }
        ui.label(format!(
            "Relatório 76: {}",
            self.overdue_path
                .as_deref()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| "não selecionado".into())
        ));
        if self.overdue_path.is_some() {
            ui.label(format!("{} linhas carregadas", self.overdue.len()));
        }
        ui.add_space(12.0);
        ui.checkbox(
            &mut self.verify_date,
            "Validar a data no nome do arquivo (formato _AAAA-MM-DD-)",
        );
        ui.add_space(8.0);
        let can_unify = self.fines_path.is_some() && self.overdue_path.is_some();
        if ui
            .add_enabled(
                can_unify,
                egui::Button::new("Unificar relatórios e salvar XLSX"),
            )
            .clicked()
        {
            self.unify_reports();
        }
    }

    fn show_results(&mut self, ui: &mut egui::Ui) {
        page_title(
            ui,
            "Resultados da Unificação",
            "Resumo dos relatórios, usuários e chaves identificados.",
        );
        if self.records.is_empty() {
            ui.label("Importe os dois relatórios e clique em “Unificar relatórios” para ver as estatísticas.");
            return;
        }
        let fine_records: Vec<_> = self
            .records
            .iter()
            .filter(|row| row.report == "rel86")
            .collect();
        let overdue_records: Vec<_> = self
            .records
            .iter()
            .filter(|row| row.report == "rel76")
            .collect();
        let no_email: BTreeSet<_> = self
            .records
            .iter()
            .filter(|row| !row.code.is_empty() && row.email.trim().is_empty())
            .map(|row| row.code.clone())
            .collect();
        let fine_amount: f64 = fine_records.iter().map(|row| row.fine).sum();
        let key_rows: Vec<_> = self
            .records
            .iter()
            .filter(|row| !row.key_number.trim().is_empty())
            .collect();
        let key_users: BTreeSet<_> = key_rows.iter().map(|row| row.code.as_str()).collect();
        egui::Grid::new("summary_cards")
            .num_columns(2)
            .spacing([16.0, 16.0])
            .show(ui, |ui| {
                stat_card(
                    ui,
                    "Relatório 86 · Multas",
                    &[
                        ("Linhas", fine_records.len().to_string()),
                        (
                            "Pessoas únicas",
                            unique_users_for_report(&self.records, "rel86").to_string(),
                        ),
                        (
                            "Pessoas sem e-mail",
                            self.records
                                .iter()
                                .filter(|row| row.report == "rel86" && row.email.trim().is_empty())
                                .map(|row| row.code.as_str())
                                .collect::<BTreeSet<_>>()
                                .len()
                                .to_string(),
                        ),
                        ("Valor total", format!("R$ {fine_amount:.2}")),
                    ],
                );
                stat_card(
                    ui,
                    "Relatório 76 · Pendências",
                    &[
                        ("Linhas", overdue_records.len().to_string()),
                        (
                            "Pessoas únicas",
                            unique_users_for_report(&self.records, "rel76").to_string(),
                        ),
                        (
                            "Pessoas sem e-mail",
                            self.records
                                .iter()
                                .filter(|row| row.report == "rel76" && row.email.trim().is_empty())
                                .map(|row| row.code.as_str())
                                .collect::<BTreeSet<_>>()
                                .len()
                                .to_string(),
                        ),
                    ],
                );
                ui.end_row();
                stat_card(
                    ui,
                    "Pessoas sem e-mail",
                    &[("Pessoas únicas", no_email.len().to_string())],
                );
                stat_card(
                    ui,
                    "Chaves emprestadas",
                    &[
                        ("Total de registros", key_rows.len().to_string()),
                        ("Pessoas únicas", key_users.len().to_string()),
                    ],
                );
                ui.end_row();
            });
        ui.add_space(12.0);
        ui.label(format!(
            "Planilha consolidada: unificado.xlsx · {} linhas",
            self.records.len()
        ));
    }

    fn show_templates(&mut self, ui: &mut egui::Ui) {
        page_title(
            ui,
            "Templates de E-mail",
            "Edite os modelos usados para gerar as notificações.",
        );
        ui.label(
            "Tags disponíveis: {NOME}, {EMAIL}, {VALOR_MULTA}, {LIVROS_MULTA}, {LIVROS_PENDENTES}",
        );
        ui.horizontal(|ui| {
            for (index, label) in ["Apenas multa", "Apenas pendência", "Multa e pendência"]
                .iter()
                .enumerate()
            {
                if ui
                    .selectable_label(self.template_tab == index, *label)
                    .clicked()
                {
                    self.template_tab = index;
                }
            }
        });
        let template = match self.template_tab {
            0 => &mut self.config.template_apenas_multa,
            1 => &mut self.config.template_apenas_pendencia,
            _ => &mut self.config.template_multa_e_pendencia,
        };
        ui.add(
            egui::TextEdit::multiline(template)
                .desired_rows(18)
                .desired_width(f32::INFINITY),
        );
        ui.horizontal(|ui| {
            if ui.button("Salvar templates").clicked() {
                self.save_config();
            }
            if ui.button("Restaurar padrão desta categoria").clicked() {
                let defaults = AppConfig::default();
                match self.template_tab {
                    0 => self.config.template_apenas_multa = defaults.template_apenas_multa,
                    1 => self.config.template_apenas_pendencia = defaults.template_apenas_pendencia,
                    _ => {
                        self.config.template_multa_e_pendencia = defaults.template_multa_e_pendencia
                    }
                }
                self.set_status(
                    "Modelo padrão restaurado. Salve para persistir a alteração.",
                    false,
                );
            }
        });
    }

    fn show_email(&mut self, ui: &mut egui::Ui) {
        page_title(
            ui,
            "Envio de E-mails",
            "Gere uma prévia, teste o envio e envie notificações personalizadas.",
        );
        if self.records.is_empty() {
            ui.label("Importe e unifique os relatórios antes de gerar prévias de e-mail.");
            return;
        }
        ui.horizontal(|ui| {
            egui::ComboBox::from_label("Filtrar usuários")
                .selected_text(filter_label(self.filter))
                .show_ui(ui, |ui| {
                    for (filter, label) in [
                        (UserFilter::All, "Todos"),
                        (UserFilter::Fines, "Apenas multas"),
                        (UserFilter::Overdue, "Apenas pendências"),
                        (UserFilter::Both, "Multas e pendências"),
                        (UserFilter::MissingEmail, "Sem e-mail"),
                    ] {
                        ui.selectable_value(&mut self.filter, filter, label);
                    }
                });
            if ui.button("Gerar prévia").clicked() {
                self.generate_preview();
            }
        });
        ui.separator();
        if let Some(user) = self.preview_users.get(self.preview_index).cloned() {
            ui.label(format!(
                "Destinatário {} de {} · {} · {}",
                self.preview_index + 1,
                self.preview_users.len(),
                user.name,
                if user.email.is_empty() {
                    "sem e-mail cadastrado"
                } else {
                    &user.email
                }
            ));
            egui::ScrollArea::vertical()
                .max_height(280.0)
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut self.preview)
                            .desired_rows(14)
                            .desired_width(f32::INFINITY)
                            .interactive(false),
                    );
                });
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(self.preview_index > 0, egui::Button::new("← Anterior"))
                    .clicked()
                {
                    self.preview_index -= 1;
                    self.refresh_preview();
                }
                if ui
                    .add_enabled(
                        self.preview_index + 1 < self.preview_users.len(),
                        egui::Button::new("Próximo →"),
                    )
                    .clicked()
                {
                    self.preview_index += 1;
                    self.refresh_preview();
                }
                ui.separator();
                if ui
                    .add_enabled(
                        self.send_receiver.is_none() && !user.email.is_empty(),
                        egui::Button::new("Testar envio"),
                    )
                    .clicked()
                {
                    self.start_email_send(true);
                }
                if ui
                    .add_enabled(
                        self.send_receiver.is_none(),
                        egui::Button::new("Enviar e-mails"),
                    )
                    .clicked()
                {
                    if self.config.modo_teste {
                        self.start_email_send(false);
                    } else {
                        self.confirm_live_send = true;
                    }
                }
            });
            if self.config.modo_teste {
                ui.label("Modo de teste ativo: as mensagens serão encaminhadas ao destinatário de teste configurado.");
            } else {
                ui.colored_label(egui::Color32::DARK_RED, "Modo de teste desativado: o envio em lote enviará e-mails aos destinatários reais.");
            }
        } else {
            ui.label(
                "Clique em “Gerar prévia” para carregar os destinatários do filtro selecionado.",
            );
        }
        if let Some((complete, total)) = self.send_progress {
            ui.add(
                egui::ProgressBar::new(complete as f32 / total.max(1) as f32)
                    .text(format!("{complete}/{total}")),
            );
        }
    }

    fn generate_preview(&mut self) {
        self.preview_users = filtered_users(&self.users, self.filter);
        self.preview_index = 0;
        if self.preview_users.is_empty() {
            self.preview.clear();
            self.set_status("Não há usuários para o filtro selecionado.", false);
        } else {
            self.refresh_preview();
            self.set_status(
                format!("Prévia gerada para {} usuários.", self.preview_users.len()),
                false,
            );
        }
    }

    fn refresh_preview(&mut self) {
        self.preview = self
            .preview_users
            .get(self.preview_index)
            .map(|user| {
                if user.email.is_empty() {
                    "Este usuário não possui e-mail cadastrado; o envio está desabilitado.\n\n"
                        .to_owned()
                        + &email_markdown(user, &self.config).unwrap_or_default()
                } else {
                    email_markdown(user, &self.config)
                        .unwrap_or_else(|| "Não há template para este usuário.".into())
                }
            })
            .unwrap_or_default();
    }

    fn start_email_send(&mut self, test_only: bool) {
        if self.config.email_remetente.trim().is_empty() || self.config.email_senha_app.is_empty() {
            self.set_status(
                "Configure o e-mail do remetente e a senha de app antes de enviar.",
                true,
            );
            return;
        }
        let redirect_to_test = test_only || self.config.modo_teste;
        if redirect_to_test && self.config.email_destinatario_padrao.trim().is_empty() {
            self.set_status(
                "O envio de teste exige um destinatário de teste configurado.",
                true,
            );
            return;
        }
        let recipients: Vec<User> = if test_only {
            self.preview_users
                .get(self.preview_index)
                .cloned()
                .into_iter()
                .collect()
        } else {
            filtered_users(&self.users, self.filter)
        }
        .into_iter()
        .filter(|user| !user.email.trim().is_empty())
        .collect();
        if recipients.is_empty() {
            self.set_status("Não há destinatários com e-mail válido para envio.", true);
            return;
        }

        let mut jobs = Vec::new();
        for user in recipients {
            let Some(body) = email_html(&user, &self.config) else {
                continue;
            };
            let recipient = if redirect_to_test {
                self.config.email_destinatario_padrao.trim().to_owned()
            } else {
                user.email.clone()
            };
            let subject = if redirect_to_test {
                format!(
                    "[TESTE] {} (original: {})",
                    self.config.email_assunto_padrao, user.email
                )
            } else {
                self.config.email_assunto_padrao.clone()
            };
            jobs.push((recipient, subject, body));
        }
        if jobs.is_empty() {
            self.set_status(
                "Nenhuma mensagem pôde ser preparada com os templates atuais.",
                true,
            );
            return;
        }

        let total = jobs.len();
        let sender = self.config.email_remetente.clone();
        let password = self.config.email_senha_app.clone();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let mut sent = 0;
            let mut failed = 0;
            let transport =
                create_smtp_transport(&sender, &password).map_err(|error| format!("{error:#}"));
            for (index, (recipient, subject, body)) in jobs.into_iter().enumerate() {
                let result = match &transport {
                    Ok(transport) => {
                        send_email_with_transport(transport, &sender, &recipient, &subject, &body)
                            .map_err(|error| format!("{error:#}"))
                    }
                    Err(error) => Err(error.clone()),
                };
                if result.is_ok() {
                    sent += 1;
                } else {
                    failed += 1;
                }
                if tx
                    .send(SendEvent::Progress {
                        complete: index + 1,
                        total,
                        recipient,
                        result,
                    })
                    .is_err()
                {
                    return;
                }
            }
            let _ = tx.send(SendEvent::Finished { sent, failed });
        });
        self.send_receiver = Some(rx);
        self.send_progress = Some((0, total));
        self.set_status(format!("Envio iniciado: {total} mensagens."), false);
    }

    fn show_config(&mut self, ui: &mut egui::Ui) {
        page_title(
            ui,
            "Configurações",
            "Configure as credenciais SMTP, assunto e proteção de teste.",
        );
        ui.horizontal(|ui| {
            ui.label("E-mail do remetente:");
            ui.text_edit_singleline(&mut self.config.email_remetente);
        });
        ui.horizontal(|ui| {
            ui.label("Senha de app:");
            ui.add(egui::TextEdit::singleline(&mut self.config.email_senha_app).password(true));
        });
        ui.horizontal(|ui| {
            ui.label("Destinatário de teste:");
            ui.text_edit_singleline(&mut self.config.email_destinatario_padrao);
        });
        ui.horizontal(|ui| {
            ui.label("Assunto padrão:");
            ui.text_edit_singleline(&mut self.config.email_assunto_padrao);
        });
        ui.add_space(8.0);
        ui.checkbox(
            &mut self.config.modo_teste,
            "Modo de teste (redireciona todos os e-mails ao destinatário de teste)",
        );
        if !self.config.modo_teste {
            ui.colored_label(
                egui::Color32::DARK_RED,
                "Atenção: o modo de teste está desativado.",
            );
        }
        if ui.button("Salvar configurações").clicked() {
            self.save_config();
        }
        ui.add_space(12.0);
        ui.label(
            "As credenciais e os templates ficam no arquivo local config.json, ignorado pelo Git.",
        );
    }

    fn save_config(&mut self) {
        match self.config_store.save(&self.config) {
            Ok(()) => self.set_status("Configurações salvas em config.json.", false),
            Err(error) => self.set_status(
                format!("Não foi possível salvar as configurações: {error:#}"),
                true,
            ),
        }
    }

    fn poll_sending(&mut self, context: &egui::Context) {
        let Some(receiver) = self.send_receiver.take() else {
            return;
        };
        let mut finished = false;
        loop {
            match receiver.try_recv() {
                Ok(SendEvent::Progress {
                    complete,
                    total,
                    recipient,
                    result,
                }) => {
                    self.send_progress = Some((complete, total));
                    match result {
                        Ok(()) => self
                            .set_status(format!("Enviado {complete}/{total}: {recipient}"), false),
                        Err(error) => {
                            self.set_status(format!("Falha em {recipient}: {error}"), true)
                        }
                    }
                }
                Ok(SendEvent::Finished { sent, failed }) => {
                    self.set_status(
                        format!("Envio concluído: {sent} enviados, {failed} falhas."),
                        failed > 0,
                    );
                    self.send_progress = None;
                    finished = true;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.set_status("O processo de envio foi encerrado inesperadamente.", true);
                    finished = true;
                    break;
                }
            }
        }
        if finished {
            self.send_receiver = None;
        } else {
            self.send_receiver = Some(receiver);
            context.request_repaint_after(std::time::Duration::from_millis(150));
        }
    }

    fn show_live_send_confirmation(&mut self, context: &egui::Context) {
        if !self.confirm_live_send {
            return;
        }
        egui::Window::new("Confirmar envio real")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(context, |ui| {
                ui.colored_label(egui::Color32::DARK_RED, "O modo de teste está desativado.");
                ui.label("Os e-mails serão enviados aos endereços reais dos usuários filtrados.");
                ui.horizontal(|ui| {
                    if ui.button("Cancelar").clicked() {
                        self.confirm_live_send = false;
                    }
                    if ui.button("Confirmar envio real").clicked() {
                        self.confirm_live_send = false;
                        self.start_email_send(false);
                    }
                });
            });
    }
}

impl eframe::App for LibraryApp {
    fn update(&mut self, context: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_sending(context);
        egui::TopBottomPanel::top("header").show(context, |ui| {
            ui.horizontal(|ui| {
                ui.heading("📚 Biblioteca IFC");
                ui.separator();
                ui.label("Sistema de Gestão de Multas e Pendências");
            });
            ui.horizontal(|ui| {
                for (index, label) in [
                    "Importação",
                    "Resultados",
                    "Templates",
                    "E-mails",
                    "Configurações",
                ]
                .iter()
                .enumerate()
                {
                    if ui
                        .selectable_label(self.current_tab == index, *label)
                        .clicked()
                    {
                        self.current_tab = index;
                    }
                }
            });
        });
        egui::CentralPanel::default().show(context, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| match self.current_tab {
                0 => self.show_import(ui),
                1 => self.show_results(ui),
                2 => self.show_templates(ui),
                3 => self.show_email(ui),
                _ => self.show_config(ui),
            });
        });
        egui::TopBottomPanel::bottom("status").show(context, |ui| {
            ui.horizontal(|ui| {
                if self.status_is_error {
                    ui.colored_label(egui::Color32::DARK_RED, &self.status);
                } else {
                    ui.label(&self.status);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label("Rust · Biblioteca IFC");
                });
            });
        });
        self.show_live_send_confirmation(context);
    }
}

fn page_title(ui: &mut egui::Ui, title: &str, description: &str) {
    ui.heading(title);
    ui.label(description);
    ui.add_space(12.0);
}

fn stat_card(ui: &mut egui::Ui, title: &str, stats: &[(&str, String)]) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_min_width(360.0);
        ui.strong(title);
        ui.separator();
        for (label, value) in stats {
            ui.horizontal(|ui| {
                ui.label(*label);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.strong(value);
                });
            });
        }
    });
}

fn filter_label(filter: UserFilter) -> &'static str {
    match filter {
        UserFilter::All => "Todos",
        UserFilter::Fines => "Apenas multas",
        UserFilter::Overdue => "Apenas pendências",
        UserFilter::Both => "Multas e pendências",
        UserFilter::MissingEmail => "Sem e-mail",
    }
}
