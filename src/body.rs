//! A message's text: `CommonMark` without HTML, with mentions as data.

use std::fmt;

use pulldown_cmark::{CodeBlockKind, Event, LinkType, Options, Parser, Tag};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{Member, ParseError};

/// The text of a message as its author wrote it: [CommonMark](https://spec.commonmark.org/) with strikethrough and
/// mentions, without HTML.
///
/// A mention is written `<@p:12>` for a person, `<@a:3>` for an agent and `<@all>` for everyone in the conversation.
///
/// It is made only by [`parse`](Self::parse), which refuses what can't be shown safely, so a stored message is
/// always one of these. It is stored and sent as the text; [`document`](Self::document) reads it as a tree of blocks
/// and inlines that a page renders as elements, never as HTML: what looks like HTML in it is text. Its debug output
/// shows only its first character, `Body("H…")`: a message is personal, and debug output ends up in logs.
///
/// ```
/// use laravel_rust_chat::{Body, Member};
///
/// let body = Body::parse("**Thanks**, <@p:12>! See https://example.com")?;
///
/// assert_eq!(body.mentions(), [Member::Person(12)]);
/// assert_eq!(Body::parse("[click](javascript:alert(1))").unwrap_err().to_string(), "Links start with http://, https:// or mailto:.");
/// # Ok::<(), laravel_rust_chat::ParseError>(())
/// ```
#[derive(Clone, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatBody", type = "string"))]
pub struct Body(String);

/// The most characters a message has.
pub const MAX_BODY_CHARS: usize = 8_000;

/// The most members one message mentions.
pub const MAX_MENTIONS: usize = 50;

/// How many elements of a message nest within one another.
///
/// A quote, a list, an item of a list, a paragraph, emphasis and a link each count one. Deeper, a message is refused
/// rather than read: the tree of its document would grow as deep as an author wants.
pub const MAX_NESTING: usize = 32;

impl Body {
    /// Reads `text` as a message's text, with its line endings as `\n` and without whitespace at its end.
    ///
    /// # Errors
    ///
    /// - [`ParseError::BodyEmpty`] for text that shows nothing: only whitespace or invisible characters.
    /// - [`ParseError::BodyTooLong`] for more than [`MAX_BODY_CHARS`] characters.
    /// - [`ParseError::BodyControlCharacter`] for a control character other than a line break or a tab.
    /// - [`ParseError::TurnedAround`] for a bidi embedding, override or isolate, which turns the text after it around.
    /// - [`ParseError::LinkScheme`] for a link or an image that doesn't start with `http://`, `https://` or `mailto:`.
    /// - [`ParseError::TooManyMentions`] for more than [`MAX_MENTIONS`] members mentioned.
    /// - [`ParseError::NestedTooDeeply`] for more than [`MAX_NESTING`] elements nested within one another.
    pub fn parse(text: &str) -> Result<Self, ParseError> {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let text = text.trim_start_matches('\n').trim_end();
        if !crate::visible::shows_anything(text) {
            return Err(ParseError::BodyEmpty);
        }
        if text.chars().count() > MAX_BODY_CHARS {
            return Err(ParseError::BodyTooLong);
        }
        if text.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
            return Err(ParseError::BodyControlCharacter);
        }
        if crate::visible::reorders(text) {
            return Err(ParseError::TurnedAround);
        }
        let document = read(text)?;
        if document.mentions().len() > MAX_MENTIONS {
            return Err(ParseError::TooManyMentions);
        }
        Ok(Self(text.to_owned()))
    }

    /// The text as its author wrote it.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The members the text mentions outside code, each once, in the order they first appear.
    ///
    /// A mention is read from the text once escapes and entities are resolved: an escaped `\<@p:2>` and the entities
    /// `&lt;@p:2&gt;` are mentions too. Only inline code and a code block keep `<@p:2>` as it is written.
    #[must_use]
    pub fn mentions(&self) -> Vec<Member> {
        self.document().mentions()
    }

    /// Whether the text mentions everyone in the conversation with `<@all>`, outside code.
    #[must_use]
    pub fn mentions_everyone(&self) -> bool {
        self.document().mentions_everyone()
    }

    /// The text as blocks and inlines, for a page to render as elements.
    #[must_use]
    pub fn document(&self) -> Document {
        read(&self.0).unwrap_or_else(|_| Document {
            blocks: vec![Block::Paragraph {
                content: vec![Inline::Text { text: self.0.clone() }],
            }],
        })
    }
}

impl fmt::Debug for Body {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Body").field(&Redacted(&self.0)).finish()
    }
}

impl fmt::Display for Body {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for Body {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Body {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(serde::de::Error::custom)
    }
}

/// A message's text as a tree, which a page renders element by element. In JSON every block and inline names its
/// `type`, such as `{"type": "paragraph", "content": [{"type": "text", "text": "Hi"}]}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatDocument"))]
pub struct Document {
    /// The blocks, top to bottom.
    pub blocks: Vec<Block>,
}

impl Document {
    /// The members mentioned, each once, in the order they first appear.
    #[must_use]
    pub fn mentions(&self) -> Vec<Member> {
        let mut found = Vec::new();
        self.walk(|part| {
            if let Part::Inline(Inline::Mention { member }) = part
                && !found.contains(member)
            {
                found.push(*member);
            }
        });
        found
    }

    /// Whether it mentions everyone in the conversation, with `<@all>`.
    #[must_use]
    pub fn mentions_everyone(&self) -> bool {
        let mut found = false;
        self.walk(|part| found |= matches!(part, Part::Inline(Inline::Everyone)));
        found
    }

    /// Its words in lowercase, as a search reads them: the text, code and the content of links, without Markdown,
    /// mentions or addresses.
    pub(crate) fn words(&self) -> String {
        let mut words: Vec<&str> = Vec::new();
        self.walk(|part| match part {
            Part::Inline(Inline::Text { text } | Inline::Code { text }) | Part::Block(Block::Code { text, .. }) => {
                words.push(text);
            }
            _ => {}
        });
        words.join(" ").to_lowercase()
    }

    /// Visits every block and every inline, top to bottom and left to right.
    fn walk<'a>(&'a self, mut visit: impl FnMut(Part<'a>)) {
        let mut blocks: Vec<&Block> = self.blocks.iter().rev().collect();
        let mut inlines: Vec<&Inline> = Vec::new();
        while let Some(block) = blocks.pop() {
            visit(Part::Block(block));
            match block {
                Block::Paragraph { content } => inlines.extend(content.iter().rev()),
                Block::Quote { blocks: inner } => blocks.extend(inner.iter().rev()),
                Block::List { items, .. } => {
                    for item in items.iter().rev() {
                        blocks.extend(item.iter().rev());
                    }
                }
                Block::Code { .. } | Block::Rule => {}
            }
            while let Some(inline) = inlines.pop() {
                visit(Part::Inline(inline));
                if let Inline::Emphasis { content }
                | Inline::Strong { content }
                | Inline::Strikethrough { content }
                | Inline::Link { content, .. } = inline
                {
                    inlines.extend(content.iter().rev());
                }
            }
        }
    }
}

/// A block or an inline, as [`Document::walk`] visits it.
enum Part<'a> {
    Block(&'a Block),
    Inline(&'a Inline),
}

/// A block of a message's text. Its debug output shows only the first character of a text, as [`Body`]'s does.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatBlock"))]
pub enum Block {
    /// A paragraph; a heading is one in strong type, a chat having no headings.
    Paragraph {
        /// What it says.
        content: Vec<Inline>,
    },
    /// A quote of other blocks.
    Quote {
        /// What it quotes.
        blocks: Vec<Block>,
    },
    /// Code, shown as written. HTML that stands as a block of its own is shown this way too.
    Code {
        /// The language its fence names, such as `rust`.
        language: Option<String>,
        /// The code.
        text: String,
    },
    /// A list, numbered from `start` or with bullets.
    List {
        /// The first number of a numbered list.
        #[cfg_attr(feature = "typescript", ts(type = "number | null"))]
        start: Option<u64>,
        /// The items, each its blocks.
        items: Vec<Vec<Block>>,
    },
    /// A line between parts.
    Rule,
}

/// A part of a paragraph. Its debug output shows only the first character of a text or a link, as [`Body`]'s does.
#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[non_exhaustive]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS), ts(rename = "ChatInline"))]
pub enum Inline {
    /// Text, shown as written, what looks like HTML included.
    Text {
        /// The text.
        text: String,
    },
    /// Code within a line.
    Code {
        /// The code.
        text: String,
    },
    /// Emphasized content.
    Emphasis {
        /// What is emphasized.
        content: Vec<Inline>,
    },
    /// Strong content.
    Strong {
        /// What is strong.
        content: Vec<Inline>,
    },
    /// Struck-through content.
    Strikethrough {
        /// What is struck through.
        content: Vec<Inline>,
    },
    /// A link to `href`, which starts with `http://`, `https://` or `mailto:`. An image is a link to it: a message
    /// loads nothing from elsewhere.
    Link {
        /// Where it leads.
        href: String,
        /// What it shows.
        content: Vec<Inline>,
    },
    /// A member mentioned.
    Mention {
        /// The member.
        member: Member,
    },
    /// Everyone in the conversation, mentioned with `<@all>`.
    Everyone,
    /// A line break within a paragraph.
    LineBreak,
}

impl fmt::Debug for Block {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Paragraph { content } => f.debug_struct("Paragraph").field("content", content).finish(),
            Self::Quote { blocks } => f.debug_struct("Quote").field("blocks", blocks).finish(),
            Self::Code { language, text } => f
                .debug_struct("Code")
                .field("language", language)
                .field("text", &Redacted(text))
                .finish(),
            Self::List { start, items } => f
                .debug_struct("List")
                .field("start", start)
                .field("items", items)
                .finish(),
            Self::Rule => f.write_str("Rule"),
        }
    }
}

impl fmt::Debug for Inline {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text { text } => f.debug_struct("Text").field("text", &Redacted(text)).finish(),
            Self::Code { text } => f.debug_struct("Code").field("text", &Redacted(text)).finish(),
            Self::Emphasis { content } => f.debug_struct("Emphasis").field("content", content).finish(),
            Self::Strong { content } => f.debug_struct("Strong").field("content", content).finish(),
            Self::Strikethrough { content } => f.debug_struct("Strikethrough").field("content", content).finish(),
            Self::Link { href, content } => f
                .debug_struct("Link")
                .field("href", &Redacted(href))
                .field("content", content)
                .finish(),
            Self::Mention { member } => f.debug_struct("Mention").field("member", member).finish(),
            Self::Everyone => f.write_str("Everyone"),
            Self::LineBreak => f.write_str("LineBreak"),
        }
    }
}

/// A text in debug output: only its first character.
pub(crate) struct Redacted<'a>(pub(crate) &'a str);

impl fmt::Debug for Redacted<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0.chars().next() {
            Some(first) => write!(f, "\"{first}…\""),
            None => f.write_str("\"\""),
        }
    }
}

/// What a start tag opened, until its end.
enum Frame {
    Root,
    Paragraph,
    Heading,
    Quote,
    Code {
        language: Option<String>,
        text: String,
    },
    List {
        start: Option<u64>,
        items: Vec<Vec<Block>>,
    },
    Item,
    Emphasis,
    Strong,
    Strikethrough,
    Link {
        href: String,
    },
    /// A tag of an extension that isn't switched on: its content belongs to the frame around it.
    Transparent,
}

/// A frame with what it collected.
struct Open {
    frame: Frame,
    blocks: Vec<Block>,
    inlines: Vec<Inline>,
}

impl Open {
    const fn new(frame: Frame) -> Self {
        Self {
            frame,
            blocks: Vec::new(),
            inlines: Vec::new(),
        }
    }

    fn push_text(&mut self, text: &str) {
        if let Some(Inline::Text { text: last }) = self.inlines.last_mut() {
            last.push_str(text);
        } else {
            self.inlines.push(Inline::Text { text: text.to_owned() });
        }
    }

    /// Inlines outside a paragraph, as a tight list's item has them, become one.
    fn close_paragraph(&mut self) {
        if !self.inlines.is_empty() {
            let content = with_mentions(std::mem::take(&mut self.inlines));
            self.blocks.push(Block::Paragraph { content });
        }
    }
}

fn read(text: &str) -> Result<Document, ParseError> {
    let mut stack = vec![Open::new(Frame::Root)];
    for event in Parser::new_ext(text, Options::ENABLE_STRIKETHROUGH) {
        match event {
            Event::Start(tag) => {
                let frame = frame_for(tag)?;
                if stack.len() > MAX_NESTING {
                    return Err(ParseError::NestedTooDeeply);
                }
                stack.push(Open::new(frame));
            }
            Event::End(_) => {
                let closed = stack.pop().ok_or(ParseError::NestedTooDeeply)?;
                let parent = stack.last_mut().ok_or(ParseError::NestedTooDeeply)?;
                close(closed, parent);
            }
            Event::Text(text) | Event::Html(text) | Event::InlineHtml(text) => {
                let top = stack.last_mut().ok_or(ParseError::NestedTooDeeply)?;
                match &mut top.frame {
                    Frame::Code { text: code, .. } => code.push_str(&text),
                    _ => top.push_text(&text),
                }
            }
            Event::Code(code) => {
                let top = stack.last_mut().ok_or(ParseError::NestedTooDeeply)?;
                top.inlines.push(Inline::Code {
                    text: code.into_string(),
                });
            }
            Event::SoftBreak => stack.last_mut().ok_or(ParseError::NestedTooDeeply)?.push_text("\n"),
            Event::HardBreak => stack
                .last_mut()
                .ok_or(ParseError::NestedTooDeeply)?
                .inlines
                .push(Inline::LineBreak),
            Event::Rule => {
                let top = stack.last_mut().ok_or(ParseError::NestedTooDeeply)?;
                top.close_paragraph();
                top.blocks.push(Block::Rule);
            }
            Event::InlineMath(text) | Event::DisplayMath(text) | Event::FootnoteReference(text) => {
                stack.last_mut().ok_or(ParseError::NestedTooDeeply)?.push_text(&text);
            }
            Event::TaskListMarker(_) => {}
        }
    }
    let mut root = stack.pop().ok_or(ParseError::NestedTooDeeply)?;
    root.close_paragraph();
    Ok(Document { blocks: root.blocks })
}

fn frame_for(tag: Tag<'_>) -> Result<Frame, ParseError> {
    Ok(match tag {
        Tag::Paragraph => Frame::Paragraph,
        Tag::Heading { .. } => Frame::Heading,
        Tag::BlockQuote(_) => Frame::Quote,
        Tag::CodeBlock(kind) => Frame::Code {
            language: match kind {
                CodeBlockKind::Fenced(info) => language(&info),
                CodeBlockKind::Indented => None,
            },
            text: String::new(),
        },
        Tag::HtmlBlock => Frame::Code {
            language: None,
            text: String::new(),
        },
        Tag::List(start) => Frame::List {
            start,
            items: Vec::new(),
        },
        Tag::Item => Frame::Item,
        Tag::Emphasis => Frame::Emphasis,
        Tag::Strong => Frame::Strong,
        Tag::Strikethrough => Frame::Strikethrough,
        Tag::Link {
            link_type, dest_url, ..
        }
        | Tag::Image {
            link_type, dest_url, ..
        } => Frame::Link {
            href: href(link_type, &dest_url)?,
        },
        _ => Frame::Transparent,
    })
}

/// Puts what `closed` collected into its parent.
fn close(mut closed: Open, parent: &mut Open) {
    match closed.frame {
        Frame::Root => {}
        Frame::Paragraph => {
            parent.close_paragraph();
            let content = with_mentions(closed.inlines);
            parent.blocks.push(Block::Paragraph { content });
        }
        Frame::Heading => {
            parent.close_paragraph();
            let content = vec![Inline::Strong {
                content: with_mentions(closed.inlines),
            }];
            parent.blocks.push(Block::Paragraph { content });
        }
        Frame::Quote => {
            closed.close_paragraph();
            parent.close_paragraph();
            parent.blocks.push(Block::Quote { blocks: closed.blocks });
        }
        Frame::Code { language, text } => {
            parent.close_paragraph();
            parent.blocks.push(Block::Code { language, text });
        }
        Frame::List { start, items } => {
            parent.close_paragraph();
            parent.blocks.push(Block::List { start, items });
        }
        Frame::Item => {
            closed.close_paragraph();
            if let Frame::List { items, .. } = &mut parent.frame {
                items.push(closed.blocks);
            }
        }
        Frame::Emphasis => parent.inlines.push(Inline::Emphasis {
            content: closed.inlines,
        }),
        Frame::Strong => parent.inlines.push(Inline::Strong {
            content: closed.inlines,
        }),
        Frame::Strikethrough => parent.inlines.push(Inline::Strikethrough {
            content: closed.inlines,
        }),
        Frame::Link { href } => parent.inlines.push(Inline::Link {
            href,
            content: closed.inlines,
        }),
        Frame::Transparent => {
            parent.close_paragraph();
            parent.blocks.append(&mut closed.blocks);
            for inline in closed.inlines {
                match inline {
                    Inline::Text { text } => parent.push_text(&text),
                    other => parent.inlines.push(other),
                }
            }
        }
    }
}

/// The language of a fenced code block: the first word of its info string, when it looks like a language's name.
fn language(info: &str) -> Option<String> {
    let word = info.split_whitespace().next()?;
    let named = word.len() <= 32
        && word
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'+' | b'-' | b'.' | b'#'));
    named.then(|| word.to_owned())
}

/// Where a link leads, refused unless it is a web or a mail address: `javascript:`, `data:` and relative links lead
/// elsewhere than a reader expects.
fn href(link_type: LinkType, destination: &str) -> Result<String, ParseError> {
    if link_type == LinkType::Email {
        return Ok(format!("mailto:{destination}"));
    }
    let lower = destination.to_ascii_lowercase();
    let is_web = ["http://", "https://"]
        .iter()
        .any(|scheme| lower.starts_with(scheme) && lower.len() > scheme.len());
    if is_web || (lower.starts_with("mailto:") && lower.len() > "mailto:".len()) {
        Ok(destination.to_owned())
    } else {
        Err(ParseError::LinkScheme)
    }
}

/// Splits the text of `inlines` at mentions, `<@p:12>`, `<@a:3>` or `<@all>`.
fn with_mentions(inlines: Vec<Inline>) -> Vec<Inline> {
    let mut split = Vec::with_capacity(inlines.len());
    for inline in inlines {
        let Inline::Text { text } = inline else {
            split.push(match inline {
                Inline::Emphasis { content } => Inline::Emphasis {
                    content: with_mentions(content),
                },
                Inline::Strong { content } => Inline::Strong {
                    content: with_mentions(content),
                },
                Inline::Strikethrough { content } => Inline::Strikethrough {
                    content: with_mentions(content),
                },
                Inline::Link { href, content } => Inline::Link {
                    href,
                    content: with_mentions(content),
                },
                other => other,
            });
            continue;
        };
        let mut rest = text.as_str();
        while let Some(start) = rest.find("<@") {
            let mention = rest[start + 2..].split_once('>').and_then(|(token, _)| {
                let inline = match token {
                    EVERYONE => Inline::Everyone,
                    member => Inline::Mention {
                        member: member.parse::<Member>().ok()?,
                    },
                };
                Some((token.len(), inline))
            });
            let Some((length, inline)) = mention else {
                push_text(&mut split, &rest[..start + 2]);
                rest = &rest[start + 2..];
                continue;
            };
            push_text(&mut split, &rest[..start]);
            split.push(inline);
            rest = &rest[start + 2 + length + 1..];
        }
        push_text(&mut split, rest);
    }
    split
}

/// The token of `<@all>`.
const EVERYONE: &str = "all";

fn push_text(inlines: &mut Vec<Inline>, text: &str) {
    if text.is_empty() {
        return;
    }
    if let Some(Inline::Text { text: last }) = inlines.last_mut() {
        last.push_str(text);
    } else {
        inlines.push(Inline::Text { text: text.to_owned() });
    }
}
