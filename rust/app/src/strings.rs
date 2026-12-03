//! User-facing text, pt-BR only (the app has no locale switch). Merges the
//! Electron main-process strings (`src/i18n.js`) and the renderer's `L`
//! dictionary (`src/renderer.js`). Messages coming from the converter itself
//! stay in English: they are technical diagnostics, not UI copy.

// Dialogs (used from Phase 3 on).
pub const DIALOG_SELECT_FILES: &str = "Selecione os documentos para converter";
pub const DIALOG_SELECT_OUTPUT: &str = "Selecione a pasta de saída";
pub const FILTER_DOCUMENTS: &str = "Documentos";
pub const FILTER_ALL: &str = "Todos os arquivos";

// Job and platform errors.
pub const ERR_NOT_FOLDER: &str = "Não é uma pasta";
pub const ERR_INVALID_PATH: &str = "Caminho de arquivo inválido";
pub const ERR_NOT_FOUND: &str = "Arquivo não encontrado";
pub const ERR_NOT_FILE: &str = "Não é um arquivo (pastas não são suportadas)";
pub const ERR_BATCH_RUNNING: &str = "Uma conversão em lote já está em andamento";
pub const ERR_NO_FILES: &str = "Nenhum arquivo para converter";
pub const ERR_TIMEOUT: &str = "A conversão excedeu o tempo limite de 5 minutos";
pub const CANCELED: &str = "Cancelada";

pub fn err_unsupported(extension: &str) -> String {
    format!("Tipo de arquivo não suportado: .{extension}")
}

pub fn err_spawn(command: &str, message: &str) -> String {
    format!(
        "Não foi possível iniciar o conversor ({command}): {message}. \
         Se um antivírus o colocou em quarentena, restaure o arquivo."
    )
}

pub fn err_crash(code: impl std::fmt::Display, command: &str, tail: &str) -> String {
    let tail = if tail.is_empty() { "Sem diagnóstico disponível." } else { tail };
    format!("O conversor falhou (código {code}, {command}). {tail}")
}

pub fn err_unreadable(command: &str, tail: &str) -> String {
    format!("O conversor retornou uma resposta ilegível ({command}). {tail}").trim().to_string()
}

// Main window (used from Phase 3 on).
pub const CONVERT_ALL: &str = "Converter tudo";
pub const CONVERTING: &str = "Convertendo…";
pub const OUTPUT_SAME: &str = "Saída: mesma pasta de cada arquivo";
pub const OUTPUT_PREFIX: &str = "Saída: ";
pub const REVEAL_FILE: &str = "Mostrar no Explorer: ";
pub const ROW_CANCEL: &str = "Cancelar";
pub const ROW_REMOVE: &str = "Remover da lista";
pub const THEME_TO_DARK: &str = "Mudar para o tema escuro";
pub const THEME_TO_LIGHT: &str = "Mudar para o tema claro";
pub const UNEXPECTED: &str = "Erro inesperado: ";

pub fn open_outdir_many(count: usize) -> String {
    format!("Os arquivos convertidos estão em {count} pastas — clique no nome de um deles para abri-lo")
}

pub const STATUS_PENDING: &str = "pendente";
pub const STATUS_CONVERTING: &str = "convertendo";
pub const STATUS_DONE: &str = "concluído";
pub const STATUS_ERROR: &str = "erro";
pub const STATUS_CANCELED: &str = "cancelada";
