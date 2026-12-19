use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresentationBlock {
    pub kind: String,
    pub text: String,
    pub svg: Option<String>,
}

fn flush_block(kind: &mut String, text: &mut String, blocks: &mut Vec<PresentationBlock>) {
    let value = if kind == "code" {
        text.trim_end_matches('\n').to_owned()
    } else {
        text.trim().to_owned()
    };
    if !value.is_empty() {
        blocks.push(PresentationBlock {
            kind: if kind.is_empty() {
                "paragraph".to_owned()
            } else {
                kind.clone()
            },
            text: value,
            svg: None,
        });
    }
    kind.clear();
    text.clear();
}

fn extract_svgs(markdown: &str) -> (String, Vec<String>) {
    let mut output = String::with_capacity(markdown.len());
    let mut svgs = Vec::new();
    let mut cursor = 0;

    while let Some(relative_start) = markdown[cursor..].to_ascii_lowercase().find("<svg") {
        let start = cursor + relative_start;
        let Some(relative_end) = markdown[start..].to_ascii_lowercase().find("</svg>") else {
            break;
        };
        let end = start + relative_end + "</svg>".len();
        output.push_str(&markdown[cursor..start]);
        let index = svgs.len();
        svgs.push(markdown[start..end].to_owned());
        output.push_str(&format!("\nFLOWORK_PRESENT_SVG_{index}\n"));
        cursor = end;
    }

    output.push_str(&markdown[cursor..]);
    (output, svgs)
}

fn push_inline_html(text: &mut String, html: &str) {
    let mut in_tag = false;
    for character in html.chars() {
        match character {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => text.push(character),
            _ => {}
        }
    }
}

pub fn parse_presentation(markdown: &str) -> Vec<PresentationBlock> {
    let (markdown, svgs) = extract_svgs(markdown);
    let parser = Parser::new_ext(&markdown, Options::all());
    let mut blocks = Vec::new();
    let mut kind = String::new();
    let mut text = String::new();
    let mut ordered_list_index = 1usize;
    let mut list_depth = 0usize;
    let mut ordered_list = false;
    let mut blockquote_depth = 0usize;

    for event in parser {
        match event {
            Event::Start(tag) => match tag {
                Tag::Heading { level, .. } => {
                    kind = format!("heading-{}", level as u8);
                }
                Tag::Paragraph => {
                    kind = if list_depth > 0 {
                        "list"
                    } else if blockquote_depth > 0 {
                        "quote"
                    } else {
                        "paragraph"
                    }
                    .to_owned();
                }
                Tag::BlockQuote(_) => {
                    blockquote_depth += 1;
                    kind = "quote".to_owned();
                }
                Tag::CodeBlock(_) => kind = "code".to_owned(),
                Tag::List(start) => {
                    list_depth += 1;
                    ordered_list = start.is_some();
                    kind = "list".to_owned();
                    ordered_list_index = start.unwrap_or(1) as usize;
                }
                Tag::Item => {
                    if kind.is_empty() {
                        kind = "list".to_owned();
                    }
                    if kind == "list" {
                        if ordered_list {
                            text.push_str(&format!("{ordered_list_index}. "));
                        } else {
                            text.push_str("• ");
                        }
                    }
                }
                Tag::Table(_) => kind = "table".to_owned(),
                Tag::TableCell => {
                    if !text.is_empty() && !text.ends_with('\n') {
                        text.push_str("  |  ");
                    }
                }
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Heading(_) | TagEnd::Paragraph => {
                    flush_block(&mut kind, &mut text, &mut blocks);
                }
                TagEnd::BlockQuote(_) => {
                    blockquote_depth = blockquote_depth.saturating_sub(1);
                    flush_block(&mut kind, &mut text, &mut blocks);
                }
                TagEnd::CodeBlock => flush_block(&mut kind, &mut text, &mut blocks),
                TagEnd::Item => {
                    flush_block(&mut kind, &mut text, &mut blocks);
                    if ordered_list {
                        ordered_list_index += 1;
                    }
                }
                TagEnd::List(_) => {
                    list_depth = list_depth.saturating_sub(1);
                    kind.clear();
                    ordered_list_index = 1;
                    ordered_list = false;
                }
                TagEnd::TableCell => {}
                TagEnd::TableHead => text.push('\n'),
                TagEnd::TableRow => text.push('\n'),
                TagEnd::Table => flush_block(&mut kind, &mut text, &mut blocks),
                _ => {}
            },
            Event::Text(value) | Event::Code(value) => {
                let value = value.as_ref();
                if let Some(index) = value
                    .strip_prefix("FLOWORK_PRESENT_SVG_")
                    .and_then(|index| index.parse::<usize>().ok())
                    .filter(|_| value.starts_with("FLOWORK_PRESENT_SVG_"))
                {
                    flush_block(&mut kind, &mut text, &mut blocks);
                    if let Some(svg) = svgs.get(index) {
                        blocks.push(PresentationBlock {
                            kind: "svg".to_owned(),
                            text: String::new(),
                            svg: Some(svg.clone()),
                        });
                    }
                } else {
                    text.push_str(value);
                }
            }
            Event::Html(value) | Event::InlineHtml(value) => {
                push_inline_html(&mut text, value.as_ref());
            }
            Event::SoftBreak => {
                if kind == "code" {
                    text.push('\n');
                } else {
                    text.push(' ');
                }
            }
            Event::HardBreak => text.push('\n'),
            Event::Rule => {
                flush_block(&mut kind, &mut text, &mut blocks);
                blocks.push(PresentationBlock {
                    kind: "rule".to_owned(),
                    text: String::new(),
                    svg: None,
                });
            }
            Event::TaskListMarker(checked) => {
                text.push_str(if checked { "[x] " } else { "[ ] " });
            }
            _ => {}
        }
    }

    flush_block(&mut kind, &mut text, &mut blocks);
    blocks
}

#[cfg(test)]
mod tests {
    use super::{parse_presentation, PresentationBlock};

    #[test]
    fn renders_markdown_blocks_and_tables() {
        let blocks = parse_presentation(
            "# Title\n\nA **paragraph** with `code`.\n\n> A quote\n\n- one\n- two\n\n| A | B |\n|---|---|\n| 1 | 2 |",
        );

        assert_eq!(blocks[0].kind, "heading-1");
        assert_eq!(blocks[0].text, "Title");
        assert_eq!(blocks[1].text, "A paragraph with code.");
        assert_eq!(blocks[2].kind, "quote");
        assert_eq!(blocks[3].text, "• one");
        assert_eq!(blocks[4].text, "• two");
        assert_eq!(blocks[5].kind, "table");
        assert!(blocks[5].text.contains("A  |  B"));
        assert!(blocks[5].text.contains("1  |  2"));
    }

    #[test]
    fn preserves_svg_as_a_separate_presentation_block() {
        let blocks = parse_presentation(
            "Before the diagram.\n\n<svg xmlns=\"http://www.w3.org/2000/svg\"><circle r=\"4\"/></svg>\n\nAfter the diagram.",
        );

        assert_eq!(blocks[0].text, "Before the diagram.");
        assert_eq!(blocks[1].kind, "svg");
        assert!(blocks[1]
            .svg
            .as_deref()
            .is_some_and(|svg| svg.contains("<circle")));
        assert_eq!(blocks[2].text, "After the diagram.");
    }

    #[test]
    fn emits_code_blocks_without_losing_line_breaks() {
        let blocks = parse_presentation("```rust\nfn main() {\n    println!(\"hi\");\n}\n```");
        assert_eq!(
            blocks,
            vec![PresentationBlock {
                kind: "code".to_owned(),
                text: "fn main() {\n    println!(\"hi\");\n}".to_owned(),
                svg: None,
            }]
        );
    }
}
