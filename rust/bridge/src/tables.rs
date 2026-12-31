fn is_delimiter_row(line: &str) -> bool {
    line.starts_with("|-") && line.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '))
}

pub fn separate_from_text(markdown: &str) -> String {
    let lines: Vec<&str> = markdown.split('\n').collect();
    let mut separated = Vec::with_capacity(lines.len());
    let mut in_code = false;
    for (index, line) in lines.iter().enumerate() {
        in_code ^= line.trim_start().starts_with("```");
        let starts_table =
            !in_code && line.starts_with('|') && lines.get(index + 1).is_some_and(|next| is_delimiter_row(next));
        if starts_table && separated.last().is_some_and(|previous: &&str| !previous.trim().is_empty()) {
            separated.push("");
        }
        separated.push(line);
    }
    separated.join("\n")
}

#[cfg(test)]
mod tests {
    use super::separate_from_text;

    #[test]
    fn a_table_after_a_list_gets_a_blank_line() {
        assert_eq!(
            separate_from_text("1. Um\n2. Dois\n| A | B |\n|---|---|\n| 1 | 2 |\n"),
            "1. Um\n2. Dois\n\n| A | B |\n|---|---|\n| 1 | 2 |\n"
        );
    }

    #[test]
    fn everything_else_stays_the_same() {
        for text in [
            "",
            "texto",
            "Texto\n\n| A |\n|---|\n| 1 |\n\nFim\n",
            "| A |\n|---|\n| 1 |",
            "a\n| solto |\nb\n",
            "```\nx\n| A |\n|---|\n```\n",
        ] {
            assert_eq!(separate_from_text(text), text);
        }
    }
}
