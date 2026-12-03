//! Style-based list numbering for DOCX.
//!
//! anytomd only recognizes list items whose `<w:numPr>` sits directly in the
//! paragraph. Word's built-in "List Bullet" / "List Number" styles (and any
//! custom list style) put it in `word/styles.xml` instead, so those items lose
//! their markers. Before handing the file to anytomd, this module resolves each
//! paragraph style's numbering (following `w:basedOn`) and copies it into the
//! paragraphs that use the style, right after their `<w:pStyle>`. A paragraph's
//! own `<w:numPr>` comes later in the schema order, so it still overrides the
//! style, as in Word.

use std::collections::HashMap;
use std::io::{Cursor, Read, Write};

use quick_xml::escape::escape;
use quick_xml::{Reader, XmlVersion};
use quick_xml::events::{BytesStart, Event};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

const DOCUMENT_PART: &str = "word/document.xml";
const STYLES_PART: &str = "word/styles.xml";
const MAX_BASED_ON_DEPTH: usize = 16;

#[derive(Default)]
struct Style {
    based_on: Option<String>,
    num_id: Option<String>,
    ilvl: Option<String>,
}

fn attribute(element: &BytesStart, local: &[u8]) -> Option<String> {
    element
        .attributes()
        .flatten()
        .find(|attribute| attribute.key.local_name().as_ref() == local)
        .and_then(|attribute| attribute.normalized_value(XmlVersion::Implicit1_0).ok().map(|value| value.into_owned()))
}

fn parse_styles(xml: &str) -> HashMap<String, Style> {
    let mut styles = HashMap::new();
    let mut reader = Reader::from_str(xml);
    let mut stack: Vec<Vec<u8>> = Vec::new();
    let mut current: Option<(String, Style)> = None;

    loop {
        let (element, is_empty) = match reader.read_event() {
            Ok(Event::Start(element)) => (element, false),
            Ok(Event::Empty(element)) => (element, true),
            Ok(Event::End(_)) => {
                if stack.pop().as_deref() == Some(b"style".as_slice()) {
                    if let Some((id, style)) = current.take() {
                        styles.insert(id, style);
                    }
                }
                continue;
            }
            Ok(Event::Eof) | Err(_) => break,
            Ok(_) => continue,
        };
        let local = element.local_name().as_ref().to_vec();
        let parent = stack.last().map(Vec::as_slice);
        match local.as_slice() {
            b"style" if !is_empty => {
                current = (attribute(&element, b"type").as_deref() == Some("paragraph"))
                    .then(|| attribute(&element, b"styleId"))
                    .flatten()
                    .map(|id| (id, Style::default()));
            }
            b"basedOn" if parent == Some(b"style") => {
                if let Some((_, style)) = current.as_mut() {
                    style.based_on = attribute(&element, b"val");
                }
            }
            b"numId" | b"ilvl" if parent == Some(b"numPr") && stack.iter().rev().nth(1).map(Vec::as_slice) == Some(b"pPr") => {
                if let Some((_, style)) = current.as_mut() {
                    let value = attribute(&element, b"val");
                    if local == b"numId" { style.num_id = value } else { style.ilvl = value }
                }
            }
            _ => {}
        }
        if !is_empty {
            stack.push(local);
        }
    }
    styles
}

/// Returns `(numId, ilvl)` for a paragraph style, or None when it is not a list style.
fn resolve(styles: &HashMap<String, Style>, style_id: &str) -> Option<(String, String)> {
    let (mut num_id, mut ilvl) = (None, None);
    let mut next = Some(style_id);
    for _ in 0..MAX_BASED_ON_DEPTH {
        let Some(style) = next.and_then(|id| styles.get(id)) else { break };
        num_id = num_id.or_else(|| style.num_id.clone());
        ilvl = ilvl.or_else(|| style.ilvl.clone());
        next = style.based_on.as_deref();
    }
    let num_id = num_id.filter(|id| id != "0")?;
    Some((num_id, ilvl.unwrap_or_else(|| "0".to_string())))
}

/// Inserts `<w:numPr>` after each list-styled paragraph's `<w:pStyle>`.
/// Returns None when nothing needed changing.
fn inject(document: &str, styles: &HashMap<String, Style>) -> Option<String> {
    let mut insertions: Vec<(usize, String)> = Vec::new();
    let mut reader = Reader::from_str(document);
    let mut stack: Vec<Vec<u8>> = Vec::new();
    let mut pending: Option<String> = None;

    loop {
        match reader.read_event() {
            Ok(Event::Start(element)) => {
                let local = element.local_name().as_ref().to_vec();
                if local == b"pStyle" {
                    pending = numbering_markup(&element, &stack, styles);
                }
                stack.push(local);
            }
            Ok(Event::Empty(element)) => {
                if element.local_name().as_ref() == b"pStyle" {
                    if let Some(markup) = numbering_markup(&element, &stack, styles) {
                        insertions.push((reader.buffer_position() as usize, markup));
                    }
                }
            }
            Ok(Event::End(_)) => {
                if stack.pop().as_deref() == Some(b"pStyle".as_slice()) {
                    if let Some(markup) = pending.take() {
                        insertions.push((reader.buffer_position() as usize, markup));
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => return None,
            Ok(_) => {}
        }
    }
    if insertions.is_empty() {
        return None;
    }

    let mut patched = String::with_capacity(document.len() + insertions.len() * 96);
    let mut copied = 0;
    for (position, markup) in insertions {
        patched.push_str(&document[copied..position]);
        patched.push_str(&markup);
        copied = position;
    }
    patched.push_str(&document[copied..]);
    Some(patched)
}

fn numbering_markup(element: &BytesStart, stack: &[Vec<u8>], styles: &HashMap<String, Style>) -> Option<String> {
    let in_paragraph_properties = stack.len() >= 2
        && stack[stack.len() - 1] == b"pPr"
        && stack[stack.len() - 2] == b"p";
    if !in_paragraph_properties {
        return None;
    }
    let (num_id, ilvl) = resolve(styles, &attribute(element, b"val")?)?;
    let prefix = element
        .name()
        .prefix()
        .and_then(|prefix| std::str::from_utf8(prefix.as_ref()).ok().map(|p| format!("{p}:")))
        .unwrap_or_default();
    Some(format!(
        r#"<{prefix}numPr><{prefix}ilvl {prefix}val="{}"/><{prefix}numId {prefix}val="{}"/></{prefix}numPr>"#,
        escape(ilvl.as_str()),
        escape(num_id.as_str()),
    ))
}

fn read_part(archive: &mut ZipArchive<Cursor<&[u8]>>, name: &str) -> Option<String> {
    let mut text = String::new();
    archive.by_name(name).ok()?.read_to_string(&mut text).ok()?;
    Some(text)
}

/// Returns a copy of the DOCX with style-based numbering made explicit, or
/// None when the document has no list styles in use (or anything goes wrong,
/// in which case the caller converts the original bytes).
pub fn apply_style_numbering(data: &[u8]) -> Option<Vec<u8>> {
    let mut archive = ZipArchive::new(Cursor::new(data)).ok()?;
    let styles = parse_styles(&read_part(&mut archive, STYLES_PART)?);
    if styles.values().all(|style| style.num_id.is_none()) {
        return None;
    }
    let document = inject(&read_part(&mut archive, DOCUMENT_PART)?, &styles)?;

    let mut writer = ZipWriter::new(Cursor::new(Vec::with_capacity(data.len() + document.len())));
    for index in 0..archive.len() {
        let entry = archive.by_index_raw(index).ok()?;
        if entry.name().is_ok_and(|name| name == DOCUMENT_PART) {
            drop(entry);
            let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
            writer.start_file(DOCUMENT_PART, options).ok()?;
            writer.write_all(document.as_bytes()).ok()?;
        } else {
            writer.raw_copy_file(entry).ok()?;
        }
    }
    Some(writer.finish().ok()?.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;

    fn styles() -> HashMap<String, Style> {
        parse_styles(&format!(
            r#"<w:styles {W}>
              <w:style w:type="paragraph" w:styleId="ListBullet"><w:basedOn w:val="Normal"/><w:pPr><w:numPr><w:numId w:val="3"/></w:numPr></w:pPr></w:style>
              <w:style w:type="paragraph" w:styleId="MyBullet"><w:basedOn w:val="ListBullet"/></w:style>
              <w:style w:type="paragraph" w:styleId="ListBullet2"><w:pPr><w:numPr><w:ilvl w:val="1"/><w:numId w:val="3"/></w:numPr></w:pPr></w:style>
              <w:style w:type="paragraph" w:styleId="NoList"><w:basedOn w:val="ListBullet"/><w:pPr><w:numPr><w:numId w:val="0"/></w:numPr></w:pPr></w:style>
              <w:style w:type="paragraph" w:styleId="Normal"/>
            </w:styles>"#
        ))
    }

    #[test]
    fn resolves_numbering_through_based_on() {
        let styles = styles();
        assert_eq!(resolve(&styles, "ListBullet"), Some(("3".into(), "0".into())));
        assert_eq!(resolve(&styles, "MyBullet"), Some(("3".into(), "0".into())));
        assert_eq!(resolve(&styles, "ListBullet2"), Some(("3".into(), "1".into())));
        assert_eq!(resolve(&styles, "NoList"), None);
        assert_eq!(resolve(&styles, "Normal"), None);
        assert_eq!(resolve(&styles, "Missing"), None);
    }

    #[test]
    fn injects_after_paragraph_style_only() {
        let document = format!(
            r#"<w:document {W}><w:body><w:p><w:pPr><w:pStyle w:val="ListBullet"/></w:pPr><w:r><w:t>A</w:t></w:r></w:p><w:p><w:pPr><w:pStyle w:val="Normal"/></w:pPr></w:p></w:body></w:document>"#
        );
        let patched = inject(&document, &styles()).unwrap();
        assert!(patched.contains(
            r#"<w:pStyle w:val="ListBullet"/><w:numPr><w:ilvl w:val="0"/><w:numId w:val="3"/></w:numPr></w:pPr>"#
        ));
        assert_eq!(patched.matches("<w:numPr>").count(), 1);
        assert!(inject(&document.replace("ListBullet", "Normal"), &styles()).is_none());
    }
}
