//! Collect package images and replace standalone remote images with
//! user-activated links. Keep GPUI's Markdown renderer for the rest.
use crate::registry::details::https_link;
use html5ever::tokenizer::{BufferQueue, StartTag, Token, TokenSink, TokenSinkResult, Tokenizer};
use markdown::{ParseOptions, mdast::Node};
use std::collections::HashMap;

#[derive(Default)]
struct HtmlImages {
    images: Vec<(String, String)>,
    other_content: bool,
}

impl TokenSink for HtmlImages {
    type Handle = ();

    fn process_token(&mut self, token: Token, _: u64) -> TokenSinkResult<()> {
        match token {
            Token::TagToken(tag) if tag.kind == StartTag && tag.name.as_ref() == "img" => {
                let attr = |name: &str| {
                    tag.attrs
                        .iter()
                        .find(|a| a.name.local.as_ref() == name)
                        .map(|a| a.value.to_string())
                        .unwrap_or_default()
                };
                self.images.push((attr("src"), attr("alt")));
            }
            Token::CharacterTokens(s) if s.trim().is_empty() => {}
            Token::EOFToken => {}
            _ => self.other_content = true,
        }
        TokenSinkResult::Continue
    }
}

fn html_images(fragment: &str) -> HtmlImages {
    let mut parser = Tokenizer::new(HtmlImages::default(), Default::default());
    let mut input = BufferQueue::default();
    input.push_back(fragment.into());
    let _ = parser.feed(&mut input);
    parser.end();
    parser.sink
}

// The alt text is untrusted, even after decoding HTML entities. It must
// never be able to close the generated link or introduce new markup.
fn image_link(url: &str, alt: &str) -> Option<String> {
    if url.len() > 4096 {
        return None;
    }
    let url = https_link(url)?;
    let mut label = String::new();
    for c in alt.trim().chars().take(240) {
        if c.is_ascii_punctuation() {
            label.push('\\');
        }
        label.push(if c.is_control() { ' ' } else { c });
    }
    if label.is_empty() {
        label.push_str("View image");
    }
    Some(format!("[{label} ↗](<{}>)", url.replace('&', "&amp;")))
}

pub(in crate::workbench) fn prepare(source: &mut String) -> Vec<String> {
    let mut paths = Vec::new();
    if !source.contains("![")
        && !source
            .as_bytes()
            .windows(4)
            .any(|s| s.eq_ignore_ascii_case(b"<img"))
    {
        return paths;
    }
    let Ok(Ok(root)) =
        std::panic::catch_unwind(|| markdown::to_mdast(source, &ParseOptions::gfm()))
    else {
        return paths;
    };
    // Discover reference definitions even when they follow the images. Walk
    // only syntax nodes, leaving code examples and escaped markup intact.
    let mut definitions = HashMap::new();
    let mut nodes = Vec::new();
    let mut pending = vec![(&root, false)];
    while let Some((node, linked)) = pending.pop() {
        match node {
            Node::Definition(d) => {
                definitions.entry(&d.identifier).or_insert(d.url.as_str());
            }
            Node::Image(_) | Node::ImageReference(_) | Node::Html(_) => nodes.push((node, linked)),
            _ => {}
        }
        if let Some(children) = node.children() {
            let linked = linked || matches!(node, Node::Link(_) | Node::LinkReference(_));
            pending.extend(children.iter().rev().map(|child| (child, linked)));
        }
    }
    let mut output = String::new();
    let mut cursor = 0;
    // Repeated references must not amplify a long definition without bound.
    let mut budget: usize = 64 * 1024;
    for (node, linked) in nodes {
        let mut collect = |url: &str, alt: &str, standalone: bool| {
            if url.len() <= 1024
                && url.to_ascii_lowercase().ends_with(".png")
                && !url.contains(':')
                && !paths.iter().any(|s| s == url)
                && paths.len() < crate::installed::details::README_IMAGE_SOURCES
            {
                paths.push(url.to_owned());
            }
            if linked || !standalone || budget == 0 {
                return;
            }
            if let Some(pos) = node.position()
                && let Some(prefix) = source.get(cursor..pos.start.offset)
                && let Some(link) = image_link(url, alt)
                && let Some(left) = budget.checked_sub(link.len())
            {
                budget = left;
                output.push_str(prefix);
                output.push_str(&link);
                cursor = pos.end.offset;
            }
        };
        match node {
            Node::Image(i) => collect(&i.url, &i.alt, true),
            Node::ImageReference(i) => {
                if let Some(url) = definitions.get(&i.identifier) {
                    collect(url, &i.alt, true);
                }
            }
            Node::Html(html) => {
                let block = html_images(&html.value);
                let single = !block.other_content && block.images.len() == 1;
                for (url, alt) in block.images {
                    collect(&url, &alt, single);
                }
            }
            _ => {}
        }
    }
    if cursor != 0 {
        output.push_str(&source[cursor..]);
        *source = output;
    }
    paths
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_package_images_without_scanning_code_or_unused_definitions() {
        let mut source = r#"![Logo](./images/a.png) ![Logo](./images/a.png) ![other][art]

<p align="center"><IMG alt="x > y" SRC="icons/b&amp;c.PNG"></p>

\![escaped](ignored.png) `![literal](fake.png)`

~~~html
<img src="example.png">
~~~

[art]: media/two.png
[unused]: other.png
"#
        .to_string();
        let original = source.clone();
        assert_eq!(
            prepare(&mut source),
            ["./images/a.png", "media/two.png", "icons/b&c.PNG"]
        );
        assert_eq!(source, original);
    }

    #[test]
    fn converts_standalone_https_images_without_breaking_links_or_literal_html() {
        let mut source = r#"🚀

<img src="https://code.example.org/art.gif?a=1&amp;b=2" width="880" alt="A &amp; B">

![demo][id]

[![badge](https://img.example.org/logo.svg)](https://example.org/)

![local](http://localhost:5678/hello.png)

<img src="file:///private/foo.png" alt="bad">

[id]: https://code.example.org/demo.png
"#
        .to_owned();
        assert!(prepare(&mut source).is_empty());
        assert!(
            source.starts_with("🚀\n\n[A \\& B ↗](<https://code.example.org/art.gif?a=1&amp;b=2>)")
        );
        assert!(source.contains("[demo ↗](<https://code.example.org/demo.png>)"));
        assert!(
            source.contains("[![badge](https://img.example.org/logo.svg)](https://example.org/)")
        );
        assert!(source.contains("![local](http://localhost:5678/hello.png)"));
        assert!(source.contains("<img src=\"file:///private/foo.png\""));
    }

    #[test]
    fn untrusted_alt_text_cannot_add_commands_or_links() {
        let url = "https://example.org/img(x).gif?q=1&hello=2";
        let link = image_link(
            url,
            r#"click](command:evil) [here](https://example.org/bad) <script>"#,
        )
        .unwrap();
        let root = markdown::to_mdast(&link, &ParseOptions::gfm()).unwrap();
        let parts = root.children().unwrap()[0].children().unwrap();
        assert!(
            matches!(&parts[..], [Node::Link(l)] if l.url == url && matches!(l.children.as_slice(), [Node::Text(_)]))
        );
        assert!(image_link("javascript:alert(1)", "bad").is_none());
        assert!(image_link("https://127.0.0.1/x", "bad").is_none());
        assert!(image_link(url, "").unwrap().starts_with("[View image ↗]"));
    }
}
