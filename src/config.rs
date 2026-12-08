use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub email_remetente: String,
    pub email_senha_app: String,
    pub email_destinatario_padrao: String,
    pub email_assunto_padrao: String,
    pub modo_teste: bool,
    pub template_apenas_multa: String,
    pub template_apenas_pendencia: String,
    pub template_multa_e_pendencia: String,
    pub ultimo_diretorio: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            email_remetente: String::new(),
            email_senha_app: String::new(),
            email_destinatario_padrao: String::new(),
            email_assunto_padrao: "Notificação de pendências da Biblioteca IFC".into(),
            modo_teste: true,
            template_apenas_multa: default_fine_template(),
            template_apenas_pendencia: default_pending_template(),
            template_multa_e_pendencia: default_both_template(),
            ultimo_diretorio: String::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ConfigStore {
    path: PathBuf,
}

impl ConfigStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn in_current_directory() -> Self {
        Self::new("config.json")
    }

    pub fn load(&self) -> Result<AppConfig> {
        if !self.path.exists() {
            return Ok(AppConfig::default());
        }
        let contents = fs::read_to_string(&self.path)
            .with_context(|| format!("Não foi possível ler {}", self.path.display()))?;
        serde_json::from_str(&contents)
            .with_context(|| format!("Configuração JSON inválida em {}", self.path.display()))
    }

    pub fn save(&self, config: &AppConfig) -> Result<()> {
        let json = serde_json::to_string_pretty(config)
            .context("Não foi possível serializar a configuração")?;
        let parent = self
            .path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let temp_path = parent.join(".config.json.tmp");
        fs::write(&temp_path, json)
            .with_context(|| format!("Não foi possível gravar {}", temp_path.display()))?;
        fs::rename(&temp_path, &self.path)
            .with_context(|| format!("Não foi possível atualizar {}", self.path.display()))
    }
}

pub fn default_fine_template() -> String {
    "**Prezado(a) {NOME}**,\n\nConforme estabelecido no [Regulamento Interno das Bibliotecas do Instituto Federal Catarinense](https://biblioteca.ifc.edu.br/wp-content/uploads/sites/53/2023/04/SIBI-Regulamento.pdf), artigo 44, notificamos sobre as pendências em sua conta na biblioteca.\n\nConsta multa acumulada no valor total de **R$ {VALOR_MULTA}**, referente ao(s) seguinte(s) item(ns):\n\n{LIVROS_MULTA}\n\nPara renovar ou realizar novos empréstimos, as multas devem estar abaixo de R$ 10,00. Para emitir a Declaração de Nada Consta, todas as multas e pendências devem ser quitadas.\n\nEm caso de perda, informe a biblioteca para providenciar a reposição do material.\n\nAtenciosamente,".into()
}

pub fn default_pending_template() -> String {
    "**Prezado(a) {NOME}**,\n\nConforme os registros da biblioteca, você possui o(s) seguinte(s) item(ns) em atraso:\n\n{LIVROS_PENDENTES}\n\nConforme o artigo 44, inciso I, do Regulamento Interno, a multa aplicada é de R$ 1,00 por dia útil de atraso para cada material emprestado.\n\nPara renovar ou realizar novos empréstimos, as multas devem estar abaixo de R$ 10,00. Para emitir a Declaração de Nada Consta, todas as multas e pendências devem ser quitadas.\n\nAtenciosamente,".into()
}

pub fn default_both_template() -> String {
    "**Prezado(a) {NOME}**,\n\nConforme os registros da biblioteca, você possui o(s) seguinte(s) item(ns) em atraso:\n\n{LIVROS_PENDENTES}\n\nConsta também multa acumulada no valor total de **R$ {VALOR_MULTA}**, referente ao(s) seguinte(s) item(ns):\n\n{LIVROS_MULTA}\n\nPara renovar ou realizar novos empréstimos, as multas devem estar abaixo de R$ 10,00. Para emitir a Declaração de Nada Consta, todas as multas e pendências devem ser quitadas.\n\nAtenciosamente,".into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_config_loads_defaults_and_saved_config_round_trips() {
        let directory = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(directory.path().join("config.json"));
        let defaults = store.load().unwrap();
        assert!(defaults.modo_teste);
        assert!(defaults.template_apenas_multa.contains("{NOME}"));

        let mut edited = defaults;
        edited.email_remetente = "biblioteca@example.org".into();
        store.save(&edited).unwrap();
        assert_eq!(
            store.load().unwrap().email_remetente,
            "biblioteca@example.org"
        );
    }
}
