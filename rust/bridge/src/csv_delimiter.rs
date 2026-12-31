use csv::{ByteRecord, ReaderBuilder, WriterBuilder};

const SAMPLE_RECORDS: usize = 20;

fn records(data: &[u8], delimiter: u8) -> csv::ByteRecordsIntoIter<&[u8]> {
    ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(delimiter)
        .from_reader(data)
        .into_byte_records()
}

fn column_count(data: &[u8], delimiter: u8) -> Option<usize> {
    let mut counts = records(data, delimiter)
        .take(SAMPLE_RECORDS)
        .map(|record| record.ok().map(|fields| fields.len()));
    let first = counts.next()??;
    counts.all(|count| count == Some(first)).then_some(first)
}

fn is_semicolon_delimited(data: &[u8]) -> bool {
    let semicolon = column_count(data, b';').unwrap_or(1);
    let comma = column_count(data, b',').unwrap_or(1);
    semicolon > 1 && semicolon > comma
}

pub fn semicolon_to_comma(data: &[u8]) -> Option<Vec<u8>> {
    let utf16 = data.starts_with(&[0xFF, 0xFE]) || data.starts_with(&[0xFE, 0xFF]);
    if utf16 || !is_semicolon_delimited(data) {
        return None;
    }
    let rows: Vec<ByteRecord> = records(data, b';').collect::<Result<_, _>>().ok()?;
    let mut writer = WriterBuilder::new().flexible(true).from_writer(Vec::new());
    for row in &rows {
        writer.write_byte_record(row).ok()?;
    }
    writer.into_inner().ok()
}

#[cfg(test)]
mod tests {
    use super::semicolon_to_comma;

    fn markdown(data: &[u8]) -> String {
        crate::convert("tabela.csv", "csv", data.to_vec()).ok().unwrap()
    }

    fn assert_untouched(data: &[u8]) {
        assert_eq!(semicolon_to_comma(data), None, "{}", String::from_utf8_lossy(data));
    }

    #[test]
    fn decimal_commas_stay_in_their_column() {
        let table = markdown("Produto;Preço\nCadeira;199,90\nMesa;349,00\n".as_bytes());
        assert!(table.contains("| Produto | Preço |"), "{table}");
        assert!(table.contains("| Cadeira | 199,90 |"), "{table}");
    }

    #[test]
    fn more_columns_win_when_both_separators_fit() {
        let table = markdown(b"1,5;a;x\n3,5;b;y\n");
        assert!(table.contains("| 1,5 | a | x |"), "{table}");
        assert_untouched(b"1,a;b\n2,c;d\n");
    }

    #[test]
    fn quoted_separators_are_text() {
        let table = markdown(b"nome;nota\n\"Silva; Ana\";\"boa, muito\"\n");
        assert!(table.contains("| Silva; Ana | boa, muito |"), "{table}");
    }

    #[test]
    fn windows_1252_and_bom_still_decode() {
        let table = markdown(b"Nome;Cidade\nJo\xE3o;S\xE3o Paulo\n");
        assert!(table.contains("| João | São Paulo |"), "{table}");
        let table = markdown("\u{FEFF}Nome;Cidade\nJoão;Brasília\n".as_bytes());
        assert!(table.starts_with("| Nome | Cidade |"), "{table}");
        assert!(table.contains("| João | Brasília |"), "{table}");
    }

    #[test]
    fn works_inside_a_zip() {
        use std::io::Write;
        let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        archive.start_file("a.csv", zip::write::SimpleFileOptions::default()).unwrap();
        archive.write_all(b"a;b\n1;2,5\n").unwrap();
        let data = archive.finish().unwrap().into_inner();
        let content = crate::convert("x.zip", "zip", data).ok().unwrap();
        assert!(content.contains("| 1 | 2,5 |"), "{content}");
    }

    #[test]
    fn other_files_are_untouched() {
        assert_untouched(b"a,b\n1,2\n");
        assert_untouched(b"a,b\nx;y,2\n");
        assert_untouched(b"a;b,c;d\n1;2,3;4\n1,2\n");
        assert_untouched(b"Nome\nAna\n");
        assert_untouched(b"");
        assert_untouched(b"\xFF\xFEa\0;\0b\0");
    }
}
