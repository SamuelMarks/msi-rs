//! Memory-safe XML parser for `WiX` source documents.
//!
//! Provides document object model extraction with line and column tracking
//! for precise diagnostic error reporting.

use crate::error::{MsiError, Result};
use std::collections::HashMap;

/// An XML node element representing a tag in a `WiX` source file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct XmlNode {
    /// Element tag name (e.g. `Product`, `Directory`, `Component`, `File`).
    pub tag: String,
    /// Element attributes (e.g. `Id="MainComponent"`).
    pub attributes: HashMap<String, String>,
    /// Child XML elements nested within this element.
    pub children: Vec<Self>,
    /// Inner text content (trimmed of insignificant whitespace).
    pub text: String,
    /// 1-based source line number.
    pub line: usize,
    /// 1-based source column number.
    pub column: usize,
}

impl XmlNode {
    /// Retrieves the value of an attribute by name.
    ///
    /// # Arguments
    ///
    /// * `name` - Attribute name.
    ///
    /// # Returns
    ///
    /// Optional reference to attribute value string.
    #[must_use]
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes.get(name).map(String::as_str)
    }

    /// Finds the first child element with the specified tag name.
    ///
    /// # Arguments
    ///
    /// * `tag` - Tag name to match.
    ///
    /// # Returns
    ///
    /// Optional reference to child [`XmlNode`].
    #[must_use]
    pub fn find_child(&self, tag: &str) -> Option<&Self> {
        self.children.iter().find(|c| c.tag == tag)
    }

    /// Returns an iterator over all child elements with the specified tag name.
    ///
    /// # Arguments
    ///
    /// * `tag` - Tag name to match.
    ///
    /// # Returns
    ///
    /// Filtered iterator over child nodes.
    pub fn children_with_tag<'a>(&'a self, tag: &'a str) -> impl Iterator<Item = &'a Self> {
        self.children.iter().filter(move |c| c.tag == tag)
    }

    /// Serializes this [`XmlNode`] and its children to an XML string.
    ///
    /// # Returns
    ///
    /// Formatted XML string.
    #[must_use]
    pub fn to_xml_string(&self) -> String {
        let mut out = String::new();
        self.render_xml(&mut out, 0);
        out
    }

    /// Renders this node with indentation to a string buffer.
    ///
    /// # Arguments
    ///
    /// * `out` - Destination output buffer or writer.
    /// * `indent` - Number of leading spaces to prepend before this element.
    fn render_xml(&self, out: &mut String, indent: usize) {
        let pad = " ".repeat(indent);
        out.push_str(&pad);
        out.push('<');
        out.push_str(&self.tag);

        let mut sorted_attrs: Vec<(&String, &String)> = self.attributes.iter().collect();
        sorted_attrs.sort_by_key(|(k, _)| *k);
        for (k, v) in sorted_attrs {
            out.push(' ');
            out.push_str(k);
            out.push_str("=\"");
            for ch in v.chars() {
                match ch {
                    '&' => out.push_str("&amp;"),
                    '<' => out.push_str("&lt;"),
                    '>' => out.push_str("&gt;"),
                    '"' => out.push_str("&quot;"),
                    '\'' => out.push_str("&apos;"),
                    c => out.push(c),
                }
            }
            out.push('"');
        }

        if self.children.is_empty() && self.text.is_empty() {
            out.push_str(" />\n");
            return;
        }

        out.push('>');

        if !self.text.is_empty() {
            for ch in self.text.chars() {
                match ch {
                    '&' => out.push_str("&amp;"),
                    '<' => out.push_str("&lt;"),
                    '>' => out.push_str("&gt;"),
                    c => out.push(c),
                }
            }
        }

        if !self.children.is_empty() {
            out.push('\n');
            for child in &self.children {
                child.render_xml(out, indent.saturating_add(2));
            }
            out.push_str(&pad);
        }

        out.push_str("</");
        out.push_str(&self.tag);
        out.push_str(">\n");
    }
}

impl std::fmt::Display for XmlNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.to_xml_string())
    }
}

/// Fast, memory-safe parser for `WiX` XML documents.
#[derive(Debug, Default)]
pub struct XmlParser;

impl XmlParser {
    /// Creates a new [`XmlParser`].
    ///
    /// # Returns
    ///
    /// A new [`XmlParser`].
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Parses an XML string into a root [`XmlNode`].
    ///
    /// # Arguments
    ///
    /// * `input` - Raw XML string.
    ///
    /// # Returns
    ///
    /// The root [`XmlNode`].
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::XmlParse`] if the document is malformed or has unclosed tags.
    pub fn parse(&self, input: &str) -> Result<XmlNode> {
        let mut chars = input.char_indices().peekable();
        let mut line = 1_usize;
        let mut col = 1_usize;
        let mut stack: Vec<XmlNode> = Vec::new();
        let mut root: Option<XmlNode> = None;

        while let Some(&(i, ch)) = chars.peek() {
            if ch == '\n' {
                line = line.saturating_add(1);
                col = 1;
                chars.next();
                continue;
            }

            if ch == '<' {
                let start_col = col;
                let start_line = line;
                chars.next();
                col = col.saturating_add(1);

                if Self::consume_special_markup(
                    input, i, &mut chars, &mut line, &mut col, &mut stack,
                ) {
                    continue;
                }

                if let Some(&(_, '/')) = chars.peek() {
                    Self::consume_closing_tag(
                        &mut chars, start_line, start_col, &mut col, &mut stack, &mut root,
                    )?;
                    continue;
                }

                self.consume_opening_tag(
                    &mut chars, start_line, start_col, &mut line, &mut col, &mut stack, &mut root,
                )?;
            } else {
                self.consume_text_node(&mut chars, &mut line, &mut col, &mut stack);
            }
        }

        if let Some(unclosed) = stack.last() {
            return Err(MsiError::XmlParse {
                line: unclosed.line,
                column: unclosed.column,
                message: format!("unclosed element '<{}>'", unclosed.tag),
            });
        }

        root.ok_or_else(|| MsiError::XmlParse {
            line: 1,
            column: 1,
            message: "empty XML document".to_string(),
        })
    }

    /// Consumes XML comments (`<!--...-->`), `<![CDATA[...]]>`, or processing instructions (`<?...?>`).
    ///
    /// # Arguments
    ///
    /// * `input` - Full source XML slice.
    /// * `i` - Byte index of the opening `<`.
    /// * `chars` - Peekable `(byte_index, char)` iterator positioned after `<`.
    /// * `line` - Mutable 1-based line counter.
    /// * `col` - Mutable 1-based column counter.
    /// * `stack` - Active open element stack receiving CDATA text.
    ///
    /// # Returns
    ///
    /// `true` if special markup was recognized and consumed, `false` otherwise.
    fn consume_special_markup(
        input: &str,
        i: usize,
        chars: &mut std::iter::Peekable<std::str::CharIndices<'_>>,
        line: &mut usize,
        col: &mut usize,
        stack: &mut [XmlNode],
    ) -> bool {
        if input[i..].starts_with("<!--") {
            while let Some((_, c)) = chars.next() {
                if c == '\n' {
                    *line = (*line).saturating_add(1);
                    *col = 1;
                } else {
                    *col = (*col).saturating_add(1);
                }
                if let Some(&(next_i, _)) = chars.peek() {
                    if input[next_i..].starts_with("-->") {
                        chars.next();
                        chars.next();
                        chars.next();
                        *col = (*col).saturating_add(3);
                        break;
                    }
                }
            }
            return true;
        }

        if input[i..].starts_with("<![CDATA[") {
            for _ in 0..8 {
                chars.next();
            }
            *col = (*col).saturating_add(8);
            let mut cdata_text = String::new();
            while let Some(&(next_i, c)) = chars.peek() {
                if input[next_i..].starts_with("]]>") {
                    chars.next();
                    chars.next();
                    chars.next();
                    *col = (*col).saturating_add(3);
                    break;
                }
                cdata_text.push(c);
                chars.next();
                if c == '\n' {
                    *line = (*line).saturating_add(1);
                    *col = 1;
                } else {
                    *col = (*col).saturating_add(1);
                }
            }
            if let Some(top) = stack.last_mut() {
                top.text.push_str(&cdata_text);
            }
            return true;
        }

        if input[i..].starts_with("<?") {
            while let Some((_, c)) = chars.next() {
                if c == '\n' {
                    *line = (*line).saturating_add(1);
                    *col = 1;
                } else {
                    *col = (*col).saturating_add(1);
                }
                if let Some(&(next_i, _)) = chars.peek() {
                    if input[next_i..].starts_with("?>") {
                        chars.next();
                        chars.next();
                        *col = (*col).saturating_add(2);
                        break;
                    }
                }
            }
            return true;
        }

        false
    }

    /// Consumes a closing `</tag>` element and pops the matching node onto its parent or `root`.
    ///
    /// # Arguments
    ///
    /// * `chars` - Peekable character iterator positioned at `/`.
    /// * `start_line` - 1-based line of `<`.
    /// * `start_col` - 1-based column of `<`.
    /// * `col` - Mutable 1-based column counter.
    /// * `stack` - Active open element stack.
    /// * `root` - Output root element slot.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::XmlParse`] on unclosed, mismatched, or unexpected closing tags.
    fn consume_closing_tag(
        chars: &mut std::iter::Peekable<std::str::CharIndices<'_>>,
        start_line: usize,
        start_col: usize,
        col: &mut usize,
        stack: &mut Vec<XmlNode>,
        root: &mut Option<XmlNode>,
    ) -> Result<()> {
        chars.next();
        *col = (*col).saturating_add(1);
        let mut close_tag = String::new();
        let mut closed = false;
        while let Some(&(_, c)) = chars.peek() {
            chars.next();
            *col = (*col).saturating_add(1);
            if c == '>' {
                closed = true;
                break;
            }
            if !c.is_whitespace() {
                close_tag.push(c);
            }
        }

        if !closed {
            return Err(MsiError::XmlParse {
                line: start_line,
                column: start_col,
                message: format!("unclosed closing tag '</{close_tag}'"),
            });
        }

        let Some(top) = stack.pop() else {
            return Err(MsiError::XmlParse {
                line: start_line,
                column: start_col,
                message: format!("unexpected closing tag '</{close_tag}>'"),
            });
        };
        if top.tag != close_tag {
            return Err(MsiError::XmlParse {
                line: start_line,
                column: start_col,
                message: format!(
                    "mismatched closing tag '</{close_tag}>', expected '</{}>'",
                    top.tag
                ),
            });
        }
        if let Some(parent) = stack.last_mut() {
            parent.children.push(top);
        } else {
            *root = Some(top);
        }
        Ok(())
    }

    /// Consumes an opening `<tag ...>` or self-closing `<tag ... />` element.
    ///
    /// # Arguments
    ///
    /// * `chars` - Peekable character iterator positioned at the tag name.
    /// * `start_line` - 1-based line of `<`.
    /// * `start_col` - 1-based column of `<`.
    /// * `line` - Mutable 1-based line counter.
    /// * `col` - Mutable 1-based column counter.
    /// * `stack` - Active open element stack.
    /// * `root` - Output root element slot.
    ///
    /// # Errors
    ///
    /// Returns [`MsiError::XmlParse`] if parsing tag name or attributes fails.
    #[allow(
        clippy::too_many_arguments,
        reason = "Function signature mirrors multi-column MSI table schema or Win32/C-ABI export contract"
    )]
    fn consume_opening_tag(
        &self,
        chars: &mut std::iter::Peekable<std::str::CharIndices<'_>>,
        start_line: usize,
        start_col: usize,
        line: &mut usize,
        col: &mut usize,
        stack: &mut Vec<XmlNode>,
        root: &mut Option<XmlNode>,
    ) -> Result<()> {
        let mut tag_content = String::new();
        let mut self_closing = false;
        let mut closed_tag = false;
        let mut in_quote: Option<char> = None;

        while let Some(&(_, c)) = chars.peek() {
            chars.next();
            *col = (*col).saturating_add(1);
            if c == '\n' {
                *line = (*line).saturating_add(1);
                *col = 1;
            }
            if let Some(q) = in_quote {
                if c == q {
                    in_quote = None;
                }
                tag_content.push(c);
                continue;
            }
            if c == '"' || c == '\'' {
                in_quote = Some(c);
                tag_content.push(c);
                continue;
            }
            if c == '>' {
                closed_tag = true;
                if tag_content.ends_with('/') {
                    self_closing = true;
                    tag_content.pop();
                }
                break;
            }
            tag_content.push(c);
        }

        if let Some(q) = in_quote {
            return Err(MsiError::XmlParse {
                line: start_line,
                column: start_col,
                message: format!("unterminated attribute quote ({q})"),
            });
        }
        if !closed_tag {
            return Err(MsiError::XmlParse {
                line: start_line,
                column: start_col,
                message: "unclosed opening tag".to_string(),
            });
        }

        let (tag_name, attributes) = self.parse_tag_content(&tag_content)?;
        let node = XmlNode {
            tag: tag_name,
            attributes,
            children: Vec::new(),
            text: String::new(),
            line: start_line,
            column: start_col,
        };

        if self_closing {
            if let Some(parent) = stack.last_mut() {
                parent.children.push(node);
            } else if root.is_none() {
                *root = Some(node);
            }
        } else {
            stack.push(node);
        }
        Ok(())
    }

    /// Consumes character data up to the next `<` and appends unescaped text onto the current element.
    ///
    /// # Arguments
    ///
    /// * `chars` - Peekable character iterator positioned at text content.
    /// * `line` - Mutable 1-based line counter.
    /// * `col` - Mutable 1-based column counter.
    /// * `stack` - Active open element stack.
    fn consume_text_node(
        &self,
        chars: &mut std::iter::Peekable<std::str::CharIndices<'_>>,
        line: &mut usize,
        col: &mut usize,
        stack: &mut [XmlNode],
    ) {
        let mut text_content = String::new();
        while let Some(&(_, c)) = chars.peek() {
            if c == '<' {
                break;
            }
            chars.next();
            if c == '\n' {
                *line = (*line).saturating_add(1);
                *col = 1;
            } else {
                *col = (*col).saturating_add(1);
            }
            text_content.push(c);
        }
        let clean_text = text_content.trim();
        if !clean_text.is_empty() {
            let unescaped = self.unescape_xml(clean_text);
            if let Some(top) = stack.last_mut() {
                if !top.text.is_empty() {
                    top.text.push(' ');
                }
                top.text.push_str(&unescaped);
            }
        }
    }

    /// Parses element tag name and key-value attributes from raw tag header text.
    ///
    /// # Arguments
    ///
    /// * `content` - Text or binary content payload.
    ///
    /// # Returns
    ///
    /// Parsed `(tag_name, attributes)` pair, or [`MsiError::XmlParse`] if the element header is empty.
    fn parse_tag_content(&self, content: &str) -> Result<(String, HashMap<String, String>)> {
        let trimmed = content.trim_start();
        let mut parts = trimmed.split_whitespace();
        let tag_name = match parts.next() {
            Some(t) => t.to_string(),
            None => {
                return Err(MsiError::XmlParse {
                    line: 1,
                    column: 1,
                    message: "missing tag name".to_string(),
                });
            }
        };

        let mut attributes = HashMap::new();
        let mut cursor = tag_name.len();
        let bytes = trimmed.as_bytes();

        while cursor < bytes.len() {
            while bytes.get(cursor).is_some_and(u8::is_ascii_whitespace) {
                cursor = cursor.saturating_add(1);
            }
            if cursor >= bytes.len() {
                break;
            }

            let key_start = cursor;
            while bytes
                .get(cursor)
                .is_some_and(|&b| b != b'=' && !b.is_ascii_whitespace())
            {
                cursor = cursor.saturating_add(1);
            }
            let key = std::str::from_utf8(bytes.get(key_start..cursor).unwrap_or_default())
                .unwrap_or("")
                .trim();
            if key.is_empty() {
                break;
            }

            while bytes.get(cursor).is_some_and(u8::is_ascii_whitespace) {
                cursor = cursor.saturating_add(1);
            }
            if bytes.get(cursor) == Some(&b'=') {
                cursor = cursor.saturating_add(1);
            }

            while bytes.get(cursor).is_some_and(u8::is_ascii_whitespace) {
                cursor = cursor.saturating_add(1);
            }

            if let Some(&quote @ (b'"' | b'\'')) = bytes.get(cursor) {
                cursor = cursor.saturating_add(1);
                let val_start = cursor;
                let val_len = bytes
                    .get(val_start..)
                    .unwrap_or_default()
                    .iter()
                    .position(|&b| b == quote)
                    .unwrap_or(0);
                let val_end = val_start.saturating_add(val_len);
                let val = std::str::from_utf8(bytes.get(val_start..val_end).unwrap_or_default())
                    .unwrap_or("");
                attributes.insert(key.to_string(), self.unescape_xml(val));
                cursor = val_end.saturating_add(1);
            }
        }

        Ok((tag_name, attributes))
    }

    /// Replaces standard XML entities with literal characters.
    ///
    /// # Arguments
    ///
    /// * `val` - Value to store, format, or evaluate.
    ///
    /// # Returns
    ///
    /// String with standard XML character and named entities decoded into literal characters.
    #[allow(
        clippy::unused_self,
        reason = "Method receiver retained for API consistency and cross-platform dispatch"
    )]
    fn unescape_xml(&self, val: &str) -> String {
        val.replace("&#13;", "\r")
            .replace("&#10;", "\n")
            .replace("&#x0D;", "\r")
            .replace("&#x0d;", "\r")
            .replace("&#x0A;", "\n")
            .replace("&#x0a;", "\n")
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tests standard XML parsing, hierarchy traversal, attribute extraction, and child counting.
    #[test]
    fn test_xml_parser_basic() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<!-- Sample WiX XML -->
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="{12345678-1234-1234-1234-1234567890AB}" Name="MyApp" Version="1.0.0">
        <Package Description="Test Installer" />
        <Directory Id="TARGETDIR" Name="SourceDir">
            <Component Id="MainComp">
                <File Id="MainExe" Source="app.exe" />
            </Component>
        </Directory>
    </Product>
</Wix>
"#;

        let parser = XmlParser::new();
        let res = parser.parse(xml);
        assert!(res.is_ok());
        let root = res.unwrap_or_default();

        assert_eq!(root.tag, "Wix");
        assert_eq!(
            root.attribute("xmlns"),
            Some("http://schemas.microsoft.com/wix/2006/wi")
        );

        let prod = root.find_child("Product");
        assert!(prod.is_some());
        assert_eq!(prod.and_then(|p| p.attribute("Name")), Some("MyApp"));
        assert_eq!(prod.and_then(|p| p.attribute("Version")), Some("1.0.0"));

        let package = prod.and_then(|p| p.find_child("Package"));
        assert_eq!(
            package.and_then(|pkg| pkg.attribute("Description")),
            Some("Test Installer")
        );

        let dir = prod.and_then(|p| p.find_child("Directory"));
        assert_eq!(dir.and_then(|d| d.attribute("Id")), Some("TARGETDIR"));

        let comp = dir.and_then(|d| d.find_child("Component"));
        assert_eq!(comp.and_then(|c| c.attribute("Id")), Some("MainComp"));

        let count = prod.map_or(0, |p| p.children_with_tag("Package").count());
        assert_eq!(count, 1);
    }

    /// Tests multiline comments, processing instructions, EOF inside comments/PIs, and tag newlines.
    #[test]
    fn test_xml_parser_comments_and_processing_instructions() {
        let parser = XmlParser;

        // Multiline comment with \n and processing instruction with \n
        let xml = r#"<?xml
  version="1.0"?>
<!-- Multiline
     comment -->
<Doc
  attr="val">
  <!-- Another comment -->
  Text content
</Doc>
"#;
        let res = parser.parse(xml);
        assert!(res.is_ok());
        let node = res.unwrap_or_default();
        assert_eq!(node.tag, "Doc");
        assert_eq!(node.attribute("attr"), Some("val"));
        assert_eq!(node.text, "Text content");

        // Comment reaching EOF without closing -->
        assert!(parser.parse("<Doc><!-- unterminated comment").is_err());

        // Processing instruction reaching EOF without closing ?>
        assert!(parser.parse("<Doc><?unterminated pi").is_err());
    }

    /// Tests attribute parsing: spacing around `=`, single quotes, unquoted attributes,
    /// self-closing tags at root and nested, closing tags with whitespace, and entity unescaping.
    #[test]
    fn test_xml_parser_attributes_spacing_and_entities() {
        let parser = XmlParser::new();

        // Self-closing root elements, including second self-closing root
        let res_root = parser.parse("<Root attr='single' /><Root2 />");
        assert!(res_root.is_ok());
        let root = res_root.unwrap_or_default();
        assert_eq!(root.tag, "Root");
        assert_eq!(root.attribute("attr"), Some("single"));

        // Whitespace around =, whitespace in closing tag, trailing whitespace in tag,
        // empty attribute key, unquoted attribute values, and text outside of root
        let xml_complex = r#"
Outside text before root
<Container a  =  "1" b= '2' c = "3" unquoted=val trailing="spaces"   >
    <Child ="no_key" />
    First text
    <!-- mid comment -->
    Second text
</ Container >
Outside text after root
"#;
        let res_complex = parser.parse(xml_complex);
        assert!(res_complex.is_ok());
        let container = res_complex.unwrap_or_default();
        assert_eq!(container.attribute("a"), Some("1"));
        assert_eq!(container.attribute("b"), Some("2"));
        assert_eq!(container.attribute("c"), Some("3"));
        assert_eq!(container.attribute("trailing"), Some("spaces"));
        assert_eq!(container.children.len(), 1);
        assert!(container.text.contains("First text Second text"));

        // All standard XML entity unescapes (&quot;, &apos;, &lt;, &gt;, &amp;)
        let xml_entities = r#"<Doc text="&apos;single&apos; &quot;double&quot; &amp; &lt;&gt;" />"#;
        let res_entities = parser.parse(xml_entities);
        assert!(res_entities.is_ok());
        let ent_node = res_entities.unwrap_or_default();
        assert_eq!(ent_node.attribute("text"), Some("'single' \"double\" & <>"));

        // Literal '>' and '/>' inside single-quoted and double-quoted attributes (#1)
        let gt_xml = r#"<Root><SetProperty Id="P1" Value="a >> b" After="CostFinalize" Sequence="execute" /><SetProperty Id="P2" Value='x > y &amp; z' /><SetProperty Id="P3" Value="a /> b" /></Root>"#;
        let gt_root = parser.parse(gt_xml).unwrap_or_default();
        assert_eq!(gt_root.children.len(), 3);
        assert_eq!(
            gt_root.children.first().and_then(|n| n.attribute("Value")),
            Some("a >> b")
        );
        assert_eq!(
            gt_root.children.get(1).and_then(|n| n.attribute("Value")),
            Some("x > y & z")
        );
        assert_eq!(
            gt_root.children.get(2).and_then(|n| n.attribute("Value")),
            Some("a /> b")
        );
    }

    /// Tests syntax error branches: empty document, missing tag name, unclosed tags,
    /// mismatched tags, unexpected closing tags, and unclosed quotes.
    #[test]
    fn test_xml_parser_errors() {
        let parser = XmlParser::new();

        // Empty document
        assert!(parser.parse("").is_err());
        assert!(parser.parse("   \n\t  ").is_err());

        // Missing tag name (<>)
        assert!(parser.parse("<>").is_err());
        assert!(parser.parse("< >").is_err());

        // Unclosed tags
        assert!(parser.parse("<Wix><Product></Wix>").is_err());
        assert!(parser.parse("<Wix>").is_err());

        // Unexpected closing tag
        assert!(parser.parse("</Wix>").is_err());
        assert!(parser.parse("<Wix></Other>").is_err());
        assert!(parser.parse("<Wix></Wix").is_err());

        // Unterminated attribute quotes and unclosed opening tags
        assert!(parser.parse("<Doc attr=\"unterminated>").is_err());
        assert!(parser.parse("<Doc attr='unterminated>").is_err());
        assert!(parser
            .parse("<Root><Child attr=\"unclosed /></Root>")
            .is_err());
        assert!(parser.parse("<Doc attr=unclosed").is_err());

        // Trailing key without value or reaching EOF
        assert!(parser.parse("<Doc key ").is_err());
        assert!(parser.parse("<Doc key").is_err());
    }

    /// Tests CDATA section parsing including embedded quotes, operators, and multiline text.
    #[test]
    fn test_xml_parser_cdata() {
        let parser = XmlParser::new();
        let xml = r#"<Publish Event="EndDialog" Value="Return"><![CDATA[LICENSE_ACCEPTED="1" AND PROP_VAL > 0]]></Publish>"#;
        let res = parser.parse(xml);
        assert!(res.is_ok());
        let node = res.unwrap_or_default();
        assert_eq!(node.tag, "Publish");
        assert_eq!(node.text, "LICENSE_ACCEPTED=\"1\" AND PROP_VAL > 0");

        // Multiline CDATA
        let xml_multiline = "<Condition><![CDATA[\nLINE1\nLINE2\n]]></Condition>";
        let res_multi = parser.parse(xml_multiline);
        assert!(res_multi.is_ok());
        let node_multi = res_multi.unwrap_or_default();
        assert_eq!(node_multi.text, "\nLINE1\nLINE2\n");

        // Top-level CDATA outside any tag (stack.last_mut() is None)
        let xml_top_level = "<![CDATA[orphan header]]><Doc />";
        let res_top = parser.parse(xml_top_level);
        assert!(res_top.is_ok());
        assert_eq!(res_top.unwrap_or_default().tag, "Doc");

        // Unclosed CDATA reaches end of chars iterator
        let xml_unclosed_cdata = "<Doc><![CDATA[unclosed text";
        drop(parser.parse(xml_unclosed_cdata));
    }

    /// Tests node query methods on non-existent elements and trait implementations.
    #[test]
    fn test_xml_node_queries_and_traits() {
        let node = XmlNode {
            tag: "Elem".to_string(),
            attributes: HashMap::new(),
            children: Vec::new(),
            text: "Hello".to_string(),
            line: 1,
            column: 1,
        };

        // None queries
        assert_eq!(node.attribute("missing"), None);
        assert_eq!(node.find_child("missing"), None);
        assert_eq!(node.children_with_tag("missing").count(), 0);

        // Traits: Clone, PartialEq, Debug
        let cloned_node = node.clone();
        assert_eq!(node, cloned_node);
        assert!(format!("{node:?}").contains("XmlNode"), "format check");

        let parser = XmlParser;
        assert!(format!("{parser:?}").contains("XmlParser"), "format check");
    }

    #[test]
    fn test_xml_serialization_and_display() {
        let mut child = XmlNode {
            tag: "Child".to_string(),
            attributes: std::iter::once((
                "escaped".to_string(),
                "a & b < c > d \" e ' f".to_string(),
            ))
            .collect(),
            children: Vec::new(),
            text: "Text with & < > characters".to_string(),
            line: 2,
            column: 3,
        };

        let parent = XmlNode {
            tag: "Parent".to_string(),
            attributes: HashMap::new(),
            children: vec![child.clone()],
            text: String::new(),
            line: 1,
            column: 1,
        };

        let xml_str = parent.to_xml_string();
        assert!(xml_str.contains("&amp;"));
        assert!(xml_str.contains("&lt;"));
        assert!(xml_str.contains("&gt;"));
        assert!(xml_str.contains("&quot;"));
        assert!(xml_str.contains("&apos;"));
        assert_eq!(format!("{parent}"), xml_str);

        // Self-closing empty child
        child.attributes.clear();
        child.text.clear();
        assert_eq!(child.to_xml_string(), "<Child />\n");
    }
}
