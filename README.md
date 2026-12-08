# Sistema de Cobrança da Biblioteca IFC

Aplicação desktop em Rust para importar os relatórios Excel 86 (multas) e 76 (devoluções pendentes), consolidar os registros, consultar estatísticas e preparar notificações por e-mail.

## Recursos

- Interface desktop com telas de importação, resultados, templates, e-mails e configurações.
- Leitura de planilhas `.xlsx`, `.xls` e `.xlsm`, com validação opcional da data no nome (`_AAAA-MM-DD-`).
- Consolidação por código de pessoa, tratamento de registros de chaves e exportação para `unificado.xlsx`.
- Agrupamento por endereço de e-mail para evitar notificações duplicadas.
- Templates Markdown editáveis com as tags `{NOME}`, `{EMAIL}`, `{VALOR_MULTA}`, `{LIVROS_MULTA}` e `{LIVROS_PENDENTES}`.
- Envio SMTP seguro pelo Gmail, em lote, com progresso e confirmação extra para envios reais.
- Modo de teste ativado por padrão; o envio de teste sempre exige um destinatário de teste configurado.
- Configurações locais salvas em `config.json`, fora do controle de versão.

## Requisitos

- Rust e Cargo (edição 2021).
- Windows, macOS ou Linux com ambiente gráfico compatível com `eframe`.
- Para envio de e-mails, uma conta Gmail com verificação em duas etapas e senha de app.

## Executar

```bash
cargo run
```

Para criar uma versão otimizada:

```bash
cargo build --release
```

## Fluxo de uso

1. Em **Importação**, selecione o relatório 86 e o relatório 76. A verificação de data pode ser desativada para planilhas antigas.
2. Selecione **Unificar relatórios e salvar XLSX**. O resumo aparece em **Resultados** e a planilha `unificado.xlsx` é criada no diretório de execução.
3. Revise os modelos em **Templates** e configure o remetente, a senha de app e o destinatário de teste em **Configurações**.
4. Em **E-mails**, selecione um filtro e gere a prévia. Teste o envio antes de desativar o modo de teste.
5. O envio real exige desativar o modo de teste e confirmar a ação.

## Configuração e privacidade

O arquivo `config.json` contém credenciais e templates, é criado localmente e está ignorado pelo Git. Não compartilhe esse arquivo. No modo de teste, todas as mensagens são endereçadas exclusivamente ao destinatário de teste configurado; se esse endereço estiver vazio, o envio é bloqueado.

## Desenvolvimento

```bash
cargo fmt --check
cargo test
cargo clippy --all-targets -- -D warnings
```
