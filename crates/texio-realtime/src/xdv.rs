//! Splits XDV, XeTeX's extended DVI, into documents of one page each.
//!
//! A page in a DVI file is not self-contained: its fonts may be defined on an earlier page,
//! the colour stack of `color push`/`color pop` specials goes on across pages, and so do
//! PDF objects that packages like TikZ define once (`pdf:obj @name`) and use everywhere.
//! [`Xdv`] follows a growing file, remembers that context for every page, and
//! [`Xdv::page`] writes a page with just the context it needs.
//!
//! The result is canonical: fonts are renumbered in the order they are used and links to
//! other pages are left out. Pages that look the same give the same bytes, so a hash of them
//! tells whether a page has to be rendered again.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

mod op {
    pub const SET1: u8 = 128;
    pub const SET_RULE: u8 = 132;
    pub const PUT1: u8 = 133;
    pub const PUT_RULE: u8 = 137;
    pub const NOP: u8 = 138;
    pub const BOP: u8 = 139;
    pub const EOP: u8 = 140;
    pub const PUSH: u8 = 141;
    pub const POP: u8 = 142;
    pub const RIGHT1: u8 = 143;
    pub const FNT_NUM_0: u8 = 171;
    pub const FNT1: u8 = 235;
    pub const XXX1: u8 = 239;
    pub const XXX4: u8 = 242;
    pub const FNT_DEF1: u8 = 243;
    pub const PRE: u8 = 247;
    pub const POST: u8 = 248;
    pub const POST_POST: u8 = 249;
    pub const PADDING: u8 = 223;
    /// XeTeX: start and end of mirrored text.
    pub const BEGIN_REFLECT: u8 = 250;
    pub const END_REFLECT: u8 = 251;
    /// XeTeX: definition of a font that is loaded as a file, not through a TFM.
    pub const NATIVE_FONT_DEF: u8 = 252;
    pub const GLYPHS: u8 = 253;
    pub const TEXT_AND_GLYPHS: u8 = 254;
}

const BOP_LEN: usize = 45;
/// Deepest `push` nesting xdvipdfmx accepts.
const MAX_STACK: u16 = 256;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("unexpected opcode {op} at offset {offset} of the XDV file")]
    Opcode { op: u8, offset: usize },
    #[error("not an XDV file")]
    Preamble,
}

fn be(data: &[u8]) -> usize {
    data.iter().fold(0, |n, &b| n << 8 | usize::from(b))
}

/// Length of the operation at the start of `data`; `None` if it is not complete yet.
fn op_len(data: &[u8]) -> Result<Option<usize>, Error> {
    let Some(&code) = data.first() else {
        return Ok(None);
    };
    // reads a big-endian number, if it is there
    let num = |at: usize, n: usize| data.get(at..at + n).map(be);
    let glyphs = |at: usize| num(at + 4, 2).map(|count| at + 6 + count * 10);
    let n = |first: u8| usize::from(code - first) + 1;
    let len = match code {
        0..op::SET1 => Some(1),
        op::SET1..op::SET_RULE => Some(1 + n(op::SET1)),
        op::PUT1..op::PUT_RULE => Some(1 + n(op::PUT1)),
        op::SET_RULE | op::PUT_RULE => Some(9),
        op::NOP | op::EOP | op::PUSH | op::POP | op::BEGIN_REFLECT | op::END_REFLECT => Some(1),
        op::BOP => Some(BOP_LEN),
        // right, w, x, down, y, z: each with one to four bytes; w0, x0, y0 and z0 have none
        op::RIGHT1..=146 => Some(1 + n(op::RIGHT1)),
        147..=156 => Some(1 + usize::from((code - 147) % 5)),
        157..=160 => Some(1 + n(157)),
        161..=170 => Some(1 + usize::from((code - 161) % 5)),
        op::FNT_NUM_0..op::FNT1 => Some(1),
        op::FNT1..op::XXX1 => Some(1 + n(op::FNT1)),
        op::XXX1..=op::XXX4 => {
            let k = n(op::XXX1);
            num(1, k).map(|len| 1 + k + len)
        }
        op::FNT_DEF1..op::PRE => {
            let k = 1 + n(op::FNT_DEF1);
            num(k + 12, 1)
                .zip(num(k + 13, 1))
                .map(|(area, name)| k + 14 + area + name)
        }
        op::PRE => num(14, 1).map(|k| 15 + k),
        op::POST => Some(29),
        op::POST_POST => Some(6),
        op::NATIVE_FONT_DEF => num(9, 2).zip(num(11, 1)).map(|(flags, name)| {
            // colour, extend, slant and embolden: four bytes each
            let extra = [0x0200, 0x1000, 0x2000, 0x4000]
                .iter()
                .filter(|&&f| flags & f != 0)
                .count();
            12 + name + 4 + 4 * extra
        }),
        op::GLYPHS => glyphs(1),
        op::TEXT_AND_GLYPHS => num(1, 2).and_then(|chars| glyphs(3 + 2 * chars)),
        255 => {
            return Err(Error::Opcode {
                op: code,
                offset: 0,
            });
        }
    };
    Ok(len.filter(|&len| len <= data.len()))
}

/// The text of a special operation.
fn special(op: &[u8]) -> Option<&[u8]> {
    let code = *op.first()?;
    (op::XXX1..=op::XXX4)
        .contains(&code)
        .then(|| &op[2 + usize::from(code - op::XXX1)..])
}

/// The number and the rest of a font definition (from the checksum or size on).
fn font_def(op: &[u8]) -> Option<(u32, FontDef<'_>)> {
    match *op.first()? {
        code @ op::FNT_DEF1..op::PRE => {
            let n = usize::from(code - op::FNT_DEF1) + 1;
            Some((be(&op[1..1 + n]) as u32, (false, &op[1 + n..])))
        }
        op::NATIVE_FONT_DEF => Some((be(&op[1..5]) as u32, (true, &op[5..]))),
        _ => None,
    }
}

type FontDef<'a> = (bool, &'a [u8]);

fn font_use(op: &[u8]) -> Option<u32> {
    match *op.first()? {
        code @ op::FNT_NUM_0..op::FNT1 => Some(u32::from(code - op::FNT_NUM_0)),
        op::FNT1..op::XXX1 => Some(be(&op[1..]) as u32),
        _ => None,
    }
}

/// What a special means for other pages.
#[derive(Debug, PartialEq, Eq)]
enum Scope<'a> {
    /// Only for the page it is on.
    Page,
    /// Meaningless in a document of one page: bookmarks, metadata, start page.
    Document,
    ColorPush,
    ColorPop,
    /// Changes the topmost colour.
    ColorSet,
    /// `color rgb …`: replaces the whole stack.
    ColorReset,
    Background,
    LinkStart,
    LinkEnd,
    PaperSize,
    /// Defines something for all later pages.
    Global,
    /// Defines or extends the PDF object of this name.
    Object(&'a [u8]),
}

fn word(s: &[u8]) -> (&[u8], &[u8]) {
    let end = s
        .iter()
        .position(|b| !b.is_ascii_alphanumeric())
        .unwrap_or(s.len());
    (&s[..end], s[end..].trim_ascii_start())
}

/// The end of an object name after `@`.
fn name_len(s: &[u8]) -> usize {
    s.iter()
        .position(|b| b.is_ascii_whitespace() || b"()<>[]{}/%@".contains(b))
        .unwrap_or(s.len())
}

fn scope(text: &[u8]) -> Scope<'_> {
    let text = text.trim_ascii_start();
    if text.first() == Some(&b'!') {
        return Scope::Global;
    }
    let (first, rest) = word(text);
    match first {
        b"color" => {
            return match word(rest).0 {
                b"push" => Scope::ColorPush,
                b"pop" => Scope::ColorPop,
                _ => Scope::ColorReset,
            };
        }
        b"background" => return Scope::Background,
        b"header" => return Scope::Global,
        b"papersize" => return Scope::PaperSize,
        b"pdf" if rest.first() == Some(&b':') => {}
        _ => return Scope::Page,
    }
    let (command, args) = word(rest[1..].trim_ascii_start());
    match command {
        b"bcolor" | b"bc" | b"begincolor" | b"bgray" | b"bg" | b"begingray" => Scope::ColorPush,
        b"ecolor" | b"ec" | b"endcolor" | b"egray" | b"eg" | b"endgray" => Scope::ColorPop,
        b"scolor" | b"sc" | b"setcolor" => Scope::ColorSet,
        b"bgcolor" | b"bgc" | b"bbc" | b"bbg" => Scope::Background,
        b"bann" | b"bannot" | b"beginann" => Scope::LinkStart,
        b"eann" | b"eannot" | b"endann" => Scope::LinkEnd,
        b"out" | b"outline" | b"docinfo" | b"docview" | b"names" | b"trailerid" | b"encrypt"
        | b"article" | b"art" | b"bead" | b"thread" => Scope::Document,
        b"mapline" | b"mapfile" | b"tounicode" => Scope::Global,
        b"obj" | b"object" | b"stream" | b"fstream" | b"put" | b"close" => {
            let Some(name) = args.strip_prefix(b"@") else {
                return Scope::Page;
            };
            let name = &name[..name_len(name)];
            let page_objects: [&[u8]; 9] = [
                b"resources",
                b"thispage",
                b"page",
                b"prevpage",
                b"nextpage",
                b"pages",
                b"catalog",
                b"names",
                b"docinfo",
            ];
            if page_objects.contains(&name) {
                Scope::Page
            } else {
                Scope::Object(name)
            }
        }
        _ => Scope::Page,
    }
}

type Text = Arc<[u8]>;

#[derive(Debug, Clone)]
struct Definition {
    /// `None`: needed by every page.
    object: Option<Text>,
    text: Text,
}

/// What the pages so far have left behind for the next one.
#[derive(Debug, Clone, Default)]
struct Context {
    /// Definitions by number; `true` for native fonts.
    fonts: Arc<HashMap<u32, (bool, Text)>>,
    /// One entry per colour on the stack: the special that pushed it and those that changed
    /// it since.
    colors: Vec<Vec<Text>>,
    background: Option<Text>,
    link: Option<Text>,
    paper: Option<Text>,
    definitions: Arc<Vec<Definition>>,
}

impl Context {
    fn apply(&mut self, operation: &[u8]) {
        if let Some((number, (native, def))) = font_def(operation) {
            let known = self.fonts.get(&number);
            if known.is_none_or(|(n, d)| *n != native || **d != *def) {
                Arc::make_mut(&mut self.fonts).insert(number, (native, def.into()));
            }
            return;
        }
        let Some(text) = special(operation) else {
            return;
        };
        let object = match scope(text) {
            Scope::Page | Scope::Document => return,
            Scope::ColorPush => return self.colors.push(vec![text.into()]),
            Scope::ColorPop => {
                self.colors.pop();
                return;
            }
            Scope::ColorSet => {
                match self.colors.last_mut() {
                    Some(top) => top.push(text.into()),
                    None => self.colors.push(vec![text.into()]),
                }
                return;
            }
            Scope::ColorReset => {
                self.colors = vec![vec![text.into()]];
                return;
            }
            Scope::Background => return self.background = Some(text.into()),
            Scope::LinkStart => return self.link = Some(text.into()),
            Scope::LinkEnd => return self.link = None,
            Scope::PaperSize => return self.paper = Some(text.into()),
            Scope::Global => None,
            Scope::Object(name) => Some(name.into()),
        };
        if !self.definitions.iter().any(|d| *d.text == *text) {
            Arc::make_mut(&mut self.definitions).push(Definition {
                object,
                text: text.into(),
            });
        }
    }
}

#[derive(Debug)]
struct Page {
    /// From `bop` to behind `eop`.
    start: usize,
    end: usize,
    /// Context before the page.
    before: Context,
}

/// An image to embed in place of the one named in the document.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageSubstitute {
    pub path: Vec<u8>,
    /// Natural size of the original divided by that of the substitute.
    pub scale: (f64, f64),
}

/// Index of an XDV file that is still being written.
#[derive(Debug, Default)]
pub struct Xdv {
    /// Everything before this offset has been looked at.
    pos: usize,
    /// Start of the page that is being written.
    open_page: Option<(usize, Context)>,
    context: Context,
    pages: Vec<Page>,
    preamble: Option<[u8; 14]>,
    complete: bool,
}

impl Xdv {
    /// Takes note of what was added to the file. `data` is the whole file so far; if it is
    /// shorter than before, pages that are gone are forgotten.
    pub fn update(&mut self, data: &[u8]) -> Result<(), Error> {
        if data.len() < self.pos {
            self.truncate(data.len());
        }
        while !self.complete {
            let rest = &data[self.pos..];
            let Some(len) = op_len(rest).map_err(|e| match e {
                Error::Opcode { op, offset } => Error::Opcode {
                    op,
                    offset: offset + self.pos,
                },
                e => e,
            })?
            else {
                break;
            };
            let operation = &rest[..len];
            match operation[0] {
                op::PRE if self.pos == 0 => {
                    self.preamble = operation[..14].try_into().ok();
                }
                _ if self.preamble.is_none() => return Err(Error::Preamble),
                op::BOP => self.open_page = Some((self.pos, self.context.clone())),
                op::EOP => {
                    let (start, before) = self.open_page.take().ok_or(Error::Opcode {
                        op: op::EOP,
                        offset: self.pos,
                    })?;
                    self.pages.push(Page {
                        start,
                        end: self.pos + len,
                        before,
                    });
                }
                op::POST => self.complete = true,
                _ => self.context.apply(operation),
            }
            self.pos += len;
        }
        Ok(())
    }

    fn truncate(&mut self, len: usize) {
        // Go back to the start of the first page that is affected.
        let first_gone = self.pages.partition_point(|p| p.end <= len);
        let restart = if first_gone < self.pages.len() {
            let page = self.pages.drain(first_gone..).next().expect("in range");
            Some((page.start, page.before))
        } else {
            self.open_page.take()
        };
        self.open_page = None;
        match restart {
            Some((start, context)) if start <= len => {
                self.pos = start;
                self.context = context;
            }
            _ => {
                // Only the preamble or the postamble was cut, or there is no page left.
                let (pos, context) = match self.pages.pop() {
                    Some(p) => (p.start, p.before),
                    None => (0, Context::default()),
                };
                if pos == 0 {
                    self.preamble = None;
                }
                self.pos = pos;
                self.context = context;
            }
        }
        self.complete = false;
    }

    /// Number of complete pages.
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// Whether the file has ended properly.
    pub fn is_complete(&self) -> bool {
        self.complete
    }

    /// Writes page `index` as a document of its own. `image` may replace images by name.
    pub fn page(
        &self,
        data: &[u8],
        index: usize,
        image: impl FnMut(&[u8]) -> Option<ImageSubstitute>,
    ) -> Option<Vec<u8>> {
        let page = self.pages.get(index)?;
        let preamble = self.preamble.as_ref()?;
        let body = &data.get(page.start..page.end)?[BOP_LEN..];
        Some(Writer::new(&page.before).write(preamble, body, image))
    }
}

/// Operations in `body`, which is known to be well-formed.
fn operations(mut body: &[u8]) -> impl Iterator<Item = &[u8]> {
    std::iter::from_fn(move || {
        let len = op_len(body).ok().flatten()?;
        let (operation, rest) = body.split_at(len);
        body = rest;
        Some(operation)
    })
}

/// Names of PDF objects used in a special.
fn object_names(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    text.split(|&b| b == b'@')
        .skip(1)
        .map(|s| &s[..name_len(s)])
        .filter(|s| !s.is_empty())
}

struct Writer<'a> {
    before: &'a Context,
    out: Vec<u8>,
    fonts: HashMap<u32, (bool, Text)>,
    /// Original font number → number in this document.
    numbers: HashMap<u32, u32>,
    font_order: Vec<u32>,
}

impl<'a> Writer<'a> {
    fn new(before: &'a Context) -> Self {
        Writer {
            before,
            out: Vec::new(),
            fonts: HashMap::new(),
            numbers: HashMap::new(),
            font_order: Vec::new(),
        }
    }

    fn write(
        mut self,
        preamble: &[u8; 14],
        body: &[u8],
        mut image: impl FnMut(&[u8]) -> Option<ImageSubstitute>,
    ) -> Vec<u8> {
        // First pass: which fonts and objects does the page use?
        let mut wanted: HashSet<&[u8]> = HashSet::new();
        let (mut depth, mut max_depth) = (0u16, 0u16);
        for operation in operations(body) {
            if let Some(number) = font_use(operation)
                && !self.numbers.contains_key(&number)
            {
                self.numbers.insert(number, self.font_order.len() as u32);
                self.font_order.push(number);
            } else if let Some((number, (native, def))) = font_def(operation) {
                self.fonts.insert(number, (native, def.into()));
            } else if let Some(text) = special(operation) {
                wanted.extend(object_names(text));
            }
            match operation[0] {
                op::PUSH => depth += 1,
                op::POP => depth = depth.saturating_sub(1),
                _ => {}
            }
            max_depth = max_depth.max(depth);
        }
        let before = self.before;
        if let Some(link) = &before.link {
            wanted.extend(object_names(link));
        }
        // Objects may refer to other objects, in any order.
        loop {
            let known = wanted.len();
            for d in before.definitions.iter() {
                if d.object.as_ref().is_none_or(|o| wanted.contains(&**o)) {
                    wanted.extend(object_names(&d.text));
                }
            }
            if wanted.len() == known {
                break;
            }
        }

        self.out.extend_from_slice(preamble);
        self.out.extend_from_slice(b"\x05texio");
        let bop = self.out.len() as u32;
        self.out.push(op::BOP);
        self.out.extend_from_slice(&[0; 40]);
        self.out.extend_from_slice(&[0xff; 4]);
        // xdvipdfmx takes the fonts from here when it reads from a pipe and from the
        // postamble when it reads a file.
        self.font_definitions();

        for text in before.paper.iter().chain(&before.background) {
            self.special(text);
        }
        for d in before.definitions.iter() {
            if d.object.as_ref().is_none_or(|o| wanted.contains(&**o)) {
                self.special(&d.text);
            }
        }
        for text in before.colors.iter().flatten().chain(&before.link) {
            self.special(text);
        }

        for operation in operations(body) {
            if let Some(number) = font_use(operation) {
                match self.numbers[&number] {
                    n @ 0..64 => self.out.push(op::FNT_NUM_0 + n as u8),
                    n => {
                        self.out.push(op::FNT1 + 3);
                        self.out.extend_from_slice(&n.to_be_bytes());
                    }
                }
            } else if font_def(operation).is_some() {
                // already written
            } else if let Some(text) = special(operation) {
                if scope(text) == Scope::Document {
                    continue;
                }
                match substitute_image(text, &mut image) {
                    Some(text) => self.special(&text),
                    None => self.special(text),
                }
            } else {
                self.out.extend_from_slice(operation);
            }
        }

        let post = self.out.len() as u32;
        self.out.push(op::POST);
        self.out.extend_from_slice(&bop.to_be_bytes());
        // unit and magnification
        self.out.extend_from_slice(&preamble[2..14]);
        // height and width of the largest page: nobody looks at them
        self.out.extend_from_slice(&[0; 8]);
        let stack = (max_depth + 1).min(MAX_STACK);
        self.out.extend_from_slice(&stack.to_be_bytes());
        self.out.extend_from_slice(&1u16.to_be_bytes());
        self.font_definitions();
        self.out.push(op::POST_POST);
        self.out.extend_from_slice(&post.to_be_bytes());
        self.out.push(preamble[1]);
        let padding = 4 + (4 - self.out.len() % 4) % 4;
        self.out.resize(self.out.len() + padding, op::PADDING);
        self.out
    }

    fn font_definitions(&mut self) {
        for (new, old) in self.font_order.iter().enumerate() {
            let Some((native, def)) = self.fonts.get(old).or_else(|| self.before.fonts.get(old))
            else {
                continue;
            };
            self.out.push(if *native {
                op::NATIVE_FONT_DEF
            } else {
                op::FNT_DEF1 + 3
            });
            self.out.extend_from_slice(&(new as u32).to_be_bytes());
            self.out.extend_from_slice(def);
        }
    }

    fn special(&mut self, text: &[u8]) {
        match u8::try_from(text.len()) {
            Ok(n) => self.out.extend_from_slice(&[op::XXX1, n]),
            Err(_) => {
                self.out.push(op::XXX4);
                self.out
                    .extend_from_slice(&(text.len() as u32).to_be_bytes());
            }
        }
        self.out.extend_from_slice(text);
    }
}

/// Rewrites `pdf:image … (name)` if `image` has a substitute for `name`.
fn substitute_image(
    text: &[u8],
    image: &mut impl FnMut(&[u8]) -> Option<ImageSubstitute>,
) -> Option<Vec<u8>> {
    let (first, rest) = word(text.trim_ascii_start());
    if first != b"pdf" {
        return None;
    }
    let (command, _) = word(rest.strip_prefix(b":")?.trim_ascii_start());
    if ![&b"image"[..], b"img", b"epdf"].contains(&command) {
        return None;
    }
    let open = text.iter().position(|&b| b == b'(')?;
    let close = text.iter().rposition(|&b| b == b')')?;
    let substitute = image(text.get(open + 1..close)?)?;

    let head = std::str::from_utf8(&text[..open]).ok()?;
    let mut words: Vec<String> = head.split_whitespace().map(str::to_owned).collect();
    let (sx, sy) = substitute.scale;
    if (sx, sy) != (1.0, 1.0) {
        // Explicit dimensions do not depend on the natural size, a matrix does.
        if let Some(m) = words.iter().position(|w| w == "matrix") {
            for (i, scale) in [sx, sx, sy, sy].into_iter().enumerate() {
                let number = words.get_mut(m + 1 + i)?;
                *number = format!("{:.6}", number.parse::<f64>().ok()? * scale);
            }
        } else if !(words.iter().any(|w| w == "width") && words.iter().any(|w| w == "height")) {
            return None;
        }
    }
    let mut out = words.join(" ").into_bytes();
    out.extend_from_slice(b" (");
    for &b in &substitute.path {
        if b"()\\".contains(&b) {
            out.push(b'\\');
        }
        out.push(b);
    }
    out.extend_from_slice(&text[close..]);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pre() -> Vec<u8> {
        let mut v = vec![op::PRE, 7];
        v.extend([1, 2, 3, 4, 5, 6, 7, 8, 0, 0, 3, 232]);
        v.extend(b"\x02hi");
        v
    }

    fn page(body: &[&[u8]], previous: u32) -> Vec<u8> {
        let mut v = vec![op::BOP];
        v.extend([0, 0, 0, previous as u8]);
        v.extend([0; 36]);
        v.extend(previous.to_be_bytes());
        body.iter().for_each(|b| v.extend_from_slice(b));
        v.push(op::EOP);
        v
    }

    fn sp(text: &str) -> Vec<u8> {
        let mut v = vec![op::XXX1, text.len() as u8];
        v.extend(text.as_bytes());
        v
    }

    fn font(number: u8, name: &str) -> Vec<u8> {
        let mut v = vec![op::FNT_DEF1, number];
        v.extend([0; 12]);
        v.extend([0, name.len() as u8]);
        v.extend(name.as_bytes());
        v
    }

    fn native(number: u32, name: &str, flags: u16) -> Vec<u8> {
        let mut v = vec![op::NATIVE_FONT_DEF];
        v.extend(number.to_be_bytes());
        v.extend([0, 10, 0, 0]);
        v.extend(flags.to_be_bytes());
        v.push(name.len() as u8);
        v.extend(name.as_bytes());
        v.extend([0; 4]);
        v.extend(std::iter::repeat_n(
            9,
            4 * (flags & 0x7200).count_ones() as usize,
        ));
        v
    }

    fn glyphs() -> Vec<u8> {
        let mut v = vec![op::GLYPHS, 0, 0, 0, 9, 0, 2];
        v.extend([1; 20]);
        v
    }

    fn specials(xdv: &[u8]) -> Vec<String> {
        operations(xdv)
            .filter_map(special)
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .collect()
    }

    fn pages(data: &[u8]) -> Vec<Vec<u8>> {
        let mut x = Xdv::default();
        x.update(data).unwrap();
        (0..x.page_count())
            .map(|i| x.page(data, i, |_| None).unwrap())
            .collect()
    }

    #[test]
    fn context_is_carried_over() {
        let mut data = pre();
        data.extend(page(
            &[
                &font(5, "cmr10"),
                &[op::FNT_NUM_0 + 5, b'a'],
                &sp("color push gray 0"),
                &sp("color push rgb 1 0 0"),
                &sp("pdf:scolor [0 1 0]"),
                &sp("pdf:obj @used <<>>"),
                &sp("pdf:obj @inner <<>>"),
                &sp("pdf:put @used << /X @inner >>"),
                &sp("pdf:obj @unused <<>>"),
                &sp("pdf:put @resources << /Y 1 >>"),
                &sp("header=x.pro"),
            ],
            u32::MAX,
        ));
        data.extend(page(
            &[
                &native(70, "/f.otf", 0x0200),
                &[op::FNT1, 70],
                &glyphs(),
                &[op::FNT_NUM_0 + 5, b'b'],
                &sp("color pop"),
                &sp("pdf:put @resources << /Z @used >>"),
                &sp("pdf:out 1 << >>"),
            ],
            0,
        ));
        data.extend(page(&[b"c", &sp("color pop")], 0));

        let p = pages(&data);
        assert_eq!(p.len(), 3);
        assert_eq!(
            specials(&p[1]),
            [
                "pdf:obj @used <<>>",
                "pdf:obj @inner <<>>",
                "pdf:put @used << /X @inner >>",
                "header=x.pro",
                "color push gray 0",
                "color push rgb 1 0 0",
                "pdf:scolor [0 1 0]",
                "color pop",
                "pdf:put @resources << /Z @used >>",
            ]
        );
        assert_eq!(
            specials(&p[2]),
            ["header=x.pro", "color push gray 0", "color pop"]
        );
        // fonts in order of use, defined at the start of the page and in the postamble
        let defs: Vec<u32> = operations(&p[1])
            .filter_map(font_def)
            .map(|(n, _)| n)
            .collect();
        assert_eq!(defs, [0, 1, 0, 1]);
        // (the padding at the end looks like font 52)
        let uses: Vec<u32> = operations(&p[1])
            .take_while(|o| o[0] != op::POST)
            .filter_map(font_use)
            .collect();
        assert_eq!(uses, [0, 1]);
        // every page is a complete document again
        for p in &p {
            assert_eq!(p.len() % 4, 0);
            let mut x = Xdv::default();
            x.update(p).unwrap();
            assert!(x.is_complete());
            assert_eq!(x.page_count(), 1);
        }
    }

    #[test]
    fn equal_pages_give_equal_bytes() {
        let first = |n: u8, extra: &str| {
            let mut data = pre();
            data.extend(page(&[extra.as_bytes()], u32::MAX));
            data.extend(page(
                &[&font(n, "cmr10"), &[op::FNT_NUM_0 + n, b'a']],
                data.len() as u32,
            ));
            pages(&data)
        };
        let (a, b) = (first(3, "x"), first(9, "longer"));
        assert_ne!(a[0], b[0]);
        assert_eq!(a[1], b[1]);
    }

    #[test]
    fn grows_and_shrinks_anywhere() {
        let mut data = pre();
        let body: Vec<Vec<u8>> = vec![
            font(1, "cmr10"),
            sp("color push rgb 1 0 0"),
            glyphs(),
            vec![
                op::PUSH,
                op::RIGHT1 + 2,
                1,
                2,
                3,
                151,
                1,
                2,
                3,
                4,
                166,
                op::POP,
            ],
        ];
        let body: Vec<&[u8]> = body.iter().map(Vec::as_slice).collect();
        for _ in 0..3 {
            data.extend(page(&body, 0));
        }
        let end = data.len();
        data.push(op::POST);
        data.extend([0; 28]);
        let expected = pages(&data);
        assert_eq!(specials(&expected[2]).len(), 3);

        let mut x = Xdv::default();
        for len in (0..=data.len()).chain((0..=data.len()).rev()) {
            x.update(&data[..len]).unwrap();
            for (i, p) in expected.iter().enumerate().take(x.page_count()) {
                assert_eq!(&x.page(&data[..len], i, |_| None).unwrap(), p);
            }
            assert_eq!(x.page_count() == 3, len >= end, "{len}");
            assert_eq!(x.is_complete(), len == data.len());
        }
        // cut at every place and grow again
        for cut in 0..data.len() {
            x.update(&data).unwrap();
            x.update(&data[..cut]).unwrap();
            x.update(&data).unwrap();
            assert_eq!(x.page_count(), 3);
            assert_eq!(x.page(&data, 2, |_| None).unwrap(), expected[2]);
        }
    }

    #[test]
    fn scopes() {
        assert_eq!(scope(b"pdf:pagesize width 1pt"), Scope::Page);
        assert_eq!(scope(b"pdf: bc [1 0 0]"), Scope::ColorPush);
        assert_eq!(scope(b" color rgb 1 0 0"), Scope::ColorReset);
        assert_eq!(scope(b"pdf:docinfo<</Title()>>"), Scope::Document);
        assert_eq!(scope(b"pdf:stream @a (x)"), Scope::Object(b"a"));
        assert_eq!(scope(b"papersize=1pt,2pt"), Scope::PaperSize);
        assert_eq!(scope(b"PST: tx@Dict begin"), Scope::Page);
    }

    #[test]
    fn images_are_substituted() {
        let mut image = |name: &[u8]| {
            (name == b"img/a (1).png").then(|| ImageSubstitute {
                path: b"/cache/a (1).png".to_vec(),
                scale: (2.0, 4.0),
            })
        };
        let text = b"pdf:image matrix 0.5 0 0 0.5 1 2 page 0 (img/a (1).png)";
        assert_eq!(
            String::from_utf8(substitute_image(text, &mut image).unwrap()).unwrap(),
            r"pdf:image matrix 1.000000 0.000000 0.000000 2.000000 1 2 page 0 (/cache/a \(1\).png)"
        );
        assert_eq!(substitute_image(b"pdf:image (b.png)", &mut image), None);
        assert_eq!(substitute_image(b"pdf:literal (a)", &mut image), None);
    }

    #[test]
    fn garbage_is_an_error() {
        assert_eq!(Xdv::default().update(b"%PDF-1.5"), Err(Error::Preamble));
        let mut data = pre();
        data.push(255);
        assert!(matches!(
            Xdv::default().update(&data),
            Err(Error::Opcode { op: 255, .. })
        ));
    }
}
