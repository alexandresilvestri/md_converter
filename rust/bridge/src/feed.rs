//! RSS 2.0 and Atom feeds rendered as text, matching markitdown's RssConverter
//! layout:
//!
//! ```text
//! # Channel title
//! Channel description
//!
//! ## Item title
//! Published on: <pubDate>
//! <description and content:encoded, HTML converted to Markdown>
//! ```
//!
//! Unlike markitdown, the channel/feed fields are read from direct children
//! only (markitdown searches all descendants, so a channel without a
//! description shows the first item's description instead).

use quick_xml::Reader;
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::Event;

#[derive(Default)]
struct Node {
    name: String,
    text: String,
    children: Vec<Node>,
}

impl Node {
    fn local(&self) -> &str {
        self.name.rsplit(':').next().unwrap_or(&self.name)
    }

    fn child(&self, local: &str) -> Option<&Node> {
        self.children.iter().find(|child| child.local() == local)
    }

    fn child_named(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|child| child.name == name)
    }

    fn children_named<'a>(&'a self, local: &'a str) -> impl Iterator<Item = &'a Node> {
        self.children.iter().filter(move |child| child.local() == local)
    }
}

fn text_of(node: Option<&Node>) -> Option<&str> {
    node.map(|node| node.text.trim()).filter(|text| !text.is_empty())
}

fn parse(data: &[u8]) -> Option<Node> {
    let text = std::str::from_utf8(data).ok()?;
    let mut reader = Reader::from_str(text.trim_start_matches('\u{feff}'));
    let mut stack = vec![Node::default()];
    loop {
        match reader.read_event().ok()? {
            Event::Start(element) => stack.push(Node {
                name: String::from_utf8_lossy(element.name().as_ref()).into_owned(),
                ..Node::default()
            }),
            Event::Empty(element) => stack.last_mut()?.children.push(Node {
                name: String::from_utf8_lossy(element.name().as_ref()).into_owned(),
                ..Node::default()
            }),
            Event::End(_) => {
                let node = stack.pop()?;
                stack.last_mut()?.children.push(node);
            }
            Event::Text(text) => stack.last_mut()?.text.push_str(&text.decode().ok()?),
            Event::CData(data) => stack.last_mut()?.text.push_str(&data.decode().ok()?),
            Event::GeneralRef(reference) => {
                let resolved = match reference.resolve_char_ref().ok()? {
                    Some(character) => character.to_string(),
                    None => {
                        let name = reference.decode().ok()?;
                        resolve_predefined_entity(&name).map_or_else(|| format!("&{name};"), str::to_string)
                    }
                };
                stack.last_mut()?.text.push_str(&resolved);
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if stack.len() != 1 {
        return None;
    }
    stack.pop()?.children.into_iter().next()
}

/// Feed item bodies are usually HTML (escaped or in CDATA).
fn render_content(markdown: &mut String, content: &str) {
    let rendered = anytomd::convert_bytes(content.as_bytes(), "html", &anytomd::ConversionOptions::default())
        .map(|result| result.markdown)
        .unwrap_or_else(|_| content.to_string());
    let rendered = rendered.trim();
    if !rendered.is_empty() {
        markdown.push_str(rendered);
        markdown.push('\n');
    }
}

fn rss(root: &Node) -> Option<String> {
    let channel = root.child("channel")?;
    let mut markdown = String::new();
    if let Some(title) = text_of(channel.child("title")) {
        markdown.push_str(&format!("# {title}\n"));
    }
    if let Some(description) = text_of(channel.child("description")) {
        markdown.push_str(&format!("{description}\n"));
    }
    for item in channel.children_named("item") {
        if let Some(title) = text_of(item.child("title")) {
            markdown.push_str(&format!("\n## {title}\n"));
        }
        if let Some(date) = text_of(item.child("pubDate")) {
            markdown.push_str(&format!("Published on: {date}\n"));
        }
        if let Some(description) = text_of(item.child("description")) {
            render_content(&mut markdown, description);
        }
        if let Some(content) = text_of(item.child_named("content:encoded")) {
            render_content(&mut markdown, content);
        }
    }
    Some(markdown)
}

fn atom(root: &Node) -> Option<String> {
    root.child("entry")?;
    let mut markdown = String::new();
    if let Some(title) = text_of(root.child("title")) {
        markdown.push_str(&format!("# {title}\n"));
    }
    if let Some(subtitle) = text_of(root.child("subtitle")) {
        markdown.push_str(&format!("{subtitle}\n"));
    }
    for entry in root.children_named("entry") {
        if let Some(title) = text_of(entry.child("title")) {
            markdown.push_str(&format!("\n## {title}\n"));
        }
        if let Some(updated) = text_of(entry.child("updated")) {
            markdown.push_str(&format!("Updated on: {updated}\n"));
        }
        if let Some(summary) = text_of(entry.child("summary")) {
            render_content(&mut markdown, summary);
        }
        if let Some(content) = text_of(entry.child("content")) {
            render_content(&mut markdown, content);
        }
    }
    Some(markdown)
}

/// Returns the feed as Markdown, or None when the XML is not an RSS 2.0 or
/// Atom feed (the caller then converts it as generic XML).
pub fn convert(data: &[u8]) -> Option<String> {
    let root = parse(data)?;
    let markdown = match root.local() {
        "rss" => rss(&root)?,
        "feed" => atom(&root)?,
        _ => return None,
    };
    Some(markdown.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::convert;

    #[test]
    fn renders_rss_with_html_content() {
        let feed = r#"<?xml version="1.0"?>
            <rss version="2.0" xmlns:content="http://purl.org/rss/1.0/modules/content/"><channel>
              <title>Blog &amp; notas</title>
              <item><title>Post um</title><pubDate>Mon, 01 Dec 2026 10:00:00 GMT</pubDate>
                <description>&lt;p&gt;Texto &lt;b&gt;forte&lt;/b&gt;&lt;/p&gt;</description>
                <content:encoded><![CDATA[<ul><li>item</li></ul>]]></content:encoded></item>
            </channel></rss>"#;
        let markdown = convert(feed.as_bytes()).unwrap();
        assert!(markdown.starts_with("# Blog & notas\n\n## Post um\nPublished on: Mon, 01 Dec 2026"), "{markdown}");
        assert!(markdown.contains("Texto **forte**"), "{markdown}");
        assert!(markdown.contains("- item"), "{markdown}");
    }

    #[test]
    fn renders_atom() {
        let feed = r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>Notícias</title><subtitle>Diário</subtitle>
            <entry><title>Entrada</title><updated>2026-12-01T10:00:00Z</updated><summary>Resumo</summary></entry></feed>"#;
        assert_eq!(
            convert(feed.as_bytes()).unwrap(),
            "# Notícias\nDiário\n\n## Entrada\nUpdated on: 2026-12-01T10:00:00Z\nResumo"
        );
    }

    #[test]
    fn leaves_other_xml_alone() {
        assert!(convert(b"<notas><nota id=\"1\"/></notas>").is_none());
        assert!(convert(b"<feed><title>no entries</title></feed>").is_none());
        assert!(convert(b"<rss><broken></rss>").is_none());
    }
}
