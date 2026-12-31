use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

fn convert(name: &str) -> (Value, PathBuf) {
    let input = format!("tests/fixtures/{name}");
    let output = std::env::temp_dir()
        .join(format!("markitdown-bridge-regression-{}", std::process::id()))
        .join(format!("{name}.md"));
    let request = json!({ "input": input, "output": output }).to_string();
    (markitdown_bridge::run(request.as_bytes()), output)
}

fn check(name: &str) {
    let (response, output) = convert(name);
    assert_eq!(response["ok"], true, "{name}: {response}");
    let actual = fs::read_to_string(output).unwrap();
    let expected = Path::new("tests/expected").join(format!("{name}.md"));
    if std::env::var_os("UPDATE_EXPECTED").is_some() {
        fs::write(&expected, &actual).unwrap();
    }
    assert_eq!(actual, fs::read_to_string(&expected).unwrap(), "{name}");
}

macro_rules! unchanged {
    ($($test:ident: $name:literal,)*) => {
        $(#[test]
        fn $test() {
            check($name);
        })*
    };
}

unchanged! {
    docx: "relatório anual (versão 2).docx",
    pptx: "apresentação de vendas.pptx",
    xlsx: "planilha de orçamento.xlsx",
    xls: "tabela antiga.xls",
    pdf: "documento em pdf.pdf",
    csv: "dados de vendas.csv",
    json: "configuração.json",
    xml: "notas fiscais.xml",
    html: "página inicial.html",
    txt: "leia-me primeiro.txt",
    zip: "arquivos compactados.zip",
}

#[test]
fn corrupted_pdf_fails() {
    let (response, output) = convert("corrompido.pdf");
    assert_eq!(response["code"], "CONVERSION_FAILED", "{response}");
    assert!(!output.exists());
}
