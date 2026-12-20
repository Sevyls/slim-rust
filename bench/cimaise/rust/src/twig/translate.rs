//! Twig 3.27 → minijinja source translation.
//!
//! Expressions are parsed with Twig's own precedence table (a Pratt parser,
//! like `Twig\Parser::parseExpression`) and re-emitted fully parenthesized,
//! so precedence never depends on minijinja's grammar. Operators whose PHP
//! semantics differ from Jinja's become helper calls (`__cat`, `__coalesce`,
//! …, see `runtime.rs`). Unsupported syntax is an error, never a guess.

use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Name(String),
    Num(String),
    Str(String),
    /// A double-quoted string with `#{}` interpolation.
    Interp(Vec<Part>),
    Op(&'static str),
    Punc(char),
}

#[derive(Debug, Clone, PartialEq)]
enum Part {
    Lit(String),
    Expr(Vec<Tok>),
}

// Longest first. Word operators need a word boundary (checked in `lex`).
const OPS: &[&str] = &[
    "starts with",
    "ends with",
    "has some",
    "has every",
    "not in",
    "is not",
    "matches",
    "b-and",
    "b-xor",
    "b-or",
    "...",
    "===",
    "!==",
    "<=>",
    "and",
    "xor",
    "not",
    "or",
    "in",
    "is",
    "??",
    "?:",
    "==",
    "!=",
    "<=",
    ">=",
    "..",
    "//",
    "**",
    "=>",
    "<",
    ">",
    "+",
    "-",
    "~",
    "*",
    "/",
    "%",
    "?",
    "=",
    "|",
    ".",
    "[",
    "(",
];

fn is_word(op: &str) -> bool {
    op.as_bytes()[0].is_ascii_alphabetic()
}

/// Lexes one expression from `src[pos..]` until `end` returns true at bracket
/// depth 0. Returns the tokens and the position where `end` matched.
fn lex(src: &str, mut pos: usize, end: &dyn Fn(&str) -> bool) -> Result<(Vec<Tok>, usize), String> {
    let b = src.as_bytes();
    let mut toks = Vec::new();
    let mut depth = 0usize;
    loop {
        while pos < b.len() && b[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos >= b.len() {
            return Err("unexpected end of template inside a tag".into());
        }
        let rest = &src[pos..];
        if depth == 0 && end(rest) {
            return Ok((toks, pos));
        }
        let c = b[pos];
        // Operators (Twig tries them before names).
        if let Some(op) = OPS.iter().find(|op| {
            let words: Vec<&str> = op.split(' ').collect();
            let mut p = 0;
            for (i, w) in words.iter().enumerate() {
                if i > 0 {
                    let ws = rest[p..].len() - rest[p..].trim_start().len();
                    if ws == 0 {
                        return false;
                    }
                    p += ws;
                }
                if !rest[p..].starts_with(w) {
                    return false;
                }
                p += w.len();
            }
            if is_word(op) {
                let before_ok = pos == 0
                    || !(b[pos - 1].is_ascii_alphanumeric()
                        || b[pos - 1] == b'_'
                        || b[pos - 1] == b'$');
                let after = rest[p..].chars().next();
                let after_ok =
                    matches!(after, Some(ch) if ch.is_whitespace() || "([{".contains(ch));
                before_ok && after_ok
            } else {
                true
            }
        }) {
            let len = {
                // Re-measure, since multi-word operators may span more whitespace.
                let mut p = 0;
                for (i, w) in op.split(' ').enumerate() {
                    if i > 0 {
                        p += rest[p..].len() - rest[p..].trim_start().len();
                    }
                    p += w.len();
                }
                p
            };
            if *op == "(" || *op == "[" {
                depth += 1;
            }
            toks.push(Tok::Op(op));
            pos += len;
            continue;
        }
        if c.is_ascii_alphabetic() || c == b'_' || c >= 0x80 {
            let start = pos;
            while pos < b.len()
                && (b[pos].is_ascii_alphanumeric() || b[pos] == b'_' || b[pos] >= 0x80)
            {
                pos += 1;
            }
            toks.push(Tok::Name(src[start..pos].to_owned()));
            continue;
        }
        if c.is_ascii_digit() {
            let start = pos;
            while pos < b.len() && (b[pos].is_ascii_digit() || b[pos] == b'_') {
                pos += 1;
            }
            if pos + 1 < b.len() && b[pos] == b'.' && b[pos + 1].is_ascii_digit() {
                pos += 1;
                while pos < b.len() && b[pos].is_ascii_digit() {
                    pos += 1;
                }
            }
            if pos + 1 < b.len()
                && (b[pos] == b'e' || b[pos] == b'E')
                && (b[pos + 1] == b'+' || b[pos + 1] == b'-')
            {
                pos += 2;
                while pos < b.len() && b[pos].is_ascii_digit() {
                    pos += 1;
                }
            }
            toks.push(Tok::Num(src[start..pos].replace('_', "")));
            continue;
        }
        match c {
            b')' | b']' | b'}' => {
                depth = depth.checked_sub(1).ok_or("unbalanced bracket")?;
                toks.push(Tok::Punc(c as char));
                pos += 1;
            }
            b'{' => {
                depth += 1;
                toks.push(Tok::Punc('{'));
                pos += 1;
            }
            b',' | b':' => {
                toks.push(Tok::Punc(c as char));
                pos += 1;
            }
            b'\'' => {
                let (s, next) = single_quoted(src, pos)?;
                toks.push(Tok::Str(s));
                pos = next;
            }
            b'"' => {
                let (t, next) = double_quoted(src, pos)?;
                toks.push(t);
                pos = next;
            }
            _ => return Err(format!("unexpected character {:?}", c as char)),
        }
    }
}

/// PHP `stripcslashes`, which Twig applies to string literals.
fn stripcslashes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('a') => out.push('\x07'),
            Some('v') => out.push('\x0b'),
            Some('b') => out.push('\x08'),
            Some('f') => out.push('\x0c'),
            Some('x') => {
                let mut v = 0u32;
                let mut n = 0;
                while n < 2 && it.peek().is_some_and(|c| c.is_ascii_hexdigit()) {
                    v = v * 16 + it.next().unwrap().to_digit(16).unwrap();
                    n += 1;
                }
                out.push(char::from_u32(v).unwrap_or('\u{fffd}'));
            }
            Some(d @ '0'..='7') => {
                let mut v = d.to_digit(8).unwrap();
                let mut n = 1;
                while n < 3 && it.peek().is_some_and(|c| ('0'..='7').contains(c)) {
                    v = v * 8 + it.next().unwrap().to_digit(8).unwrap();
                    n += 1;
                }
                out.push(char::from_u32(v & 0xff).unwrap_or('\u{fffd}'));
            }
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

fn single_quoted(src: &str, start: usize) -> Result<(String, usize), String> {
    let b = src.as_bytes();
    let mut p = start + 1;
    while p < b.len() {
        match b[p] {
            b'\\' => p += 2,
            b'\'' => return Ok((stripcslashes(&src[start + 1..p]), p + 1)),
            _ => p += 1,
        }
    }
    Err("unterminated string".into())
}

fn double_quoted(src: &str, start: usize) -> Result<(Tok, usize), String> {
    let b = src.as_bytes();
    let mut p = start + 1;
    let mut parts = Vec::new();
    let mut lit = start + 1;
    while p < b.len() {
        match b[p] {
            b'\\' => p += 2,
            b'"' => {
                parts.push(Part::Lit(stripcslashes(&src[lit..p])));
                let tok = if parts.len() == 1 {
                    let Part::Lit(s) = parts.pop().unwrap() else {
                        unreachable!()
                    };
                    Tok::Str(s)
                } else {
                    Tok::Interp(parts)
                };
                return Ok((tok, p + 1));
            }
            b'#' if b.get(p + 1) == Some(&b'{') => {
                parts.push(Part::Lit(stripcslashes(&src[lit..p])));
                let (toks, end) = lex(src, p + 2, &|r| r.starts_with('}'))?;
                parts.push(Part::Expr(toks));
                p = end + 1;
                lit = p;
            }
            _ => p += 1,
        }
    }
    Err("unterminated string".into())
}

#[derive(Debug, Clone)]
enum Expr {
    Name(String),
    Str(String),
    Num(String),
    Bool(bool),
    Null,
    Interp(Vec<Expr>),
    Array(Vec<Expr>),
    Hash(Vec<(Expr, Expr)>),
    Unary(&'static str, Box<Expr>),
    Binary(&'static str, Box<Expr>, Box<Expr>),
    Ternary(Box<Expr>, Box<Expr>, Box<Expr>),
    Attr(Box<Expr>, String),
    Item(Box<Expr>, Box<Expr>),
    Call(Box<Expr>, Vec<Arg>),
    Filter(Box<Expr>, String, Vec<Arg>),
    Test(Box<Expr>, String, Vec<Arg>, bool),
    Arrow(Vec<String>, Box<Expr>),
}

#[derive(Debug, Clone)]
struct Arg {
    name: Option<String>,
    value: Expr,
}

const TESTS: &[&str] = &[
    "same as",
    "divisible by",
    "defined",
    "null",
    "none",
    "empty",
    "iterable",
    "even",
    "odd",
    "sequence",
    "mapping",
    "string",
    "number",
    "constant",
    "true",
    "false",
];

fn binary(op: &str) -> Option<(u32, bool)> {
    // (precedence, right associative)
    Some(match op {
        "?:" => (5, true),
        "or" => (10, false),
        "xor" => (12, false),
        "and" => (15, false),
        "b-or" => (16, false),
        "b-xor" => (17, false),
        "b-and" => (18, false),
        "==" | "!=" | "<=>" | "<" | ">" | ">=" | "<=" | "not in" | "in" | "matches"
        | "starts with" | "ends with" | "has some" | "has every" | "===" | "!==" => (20, false),
        ".." => (25, false),
        "+" | "-" => (30, false),
        "~" => (40, false),
        "*" | "/" | "//" | "%" => (60, false),
        "**" => (200, true),
        "??" => (300, true),
        _ => return None,
    })
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
}

impl Parser {
    fn new(toks: Vec<Tok>) -> Self {
        Self { toks, pos: 0 }
    }
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }
    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).cloned();
        self.pos += 1;
        t
    }
    fn at_end(&self) -> bool {
        self.pos >= self.toks.len()
    }
    fn is_op(&self, op: &str) -> bool {
        matches!(self.peek(), Some(Tok::Op(o)) if *o == op)
    }
    fn is_punc(&self, c: char) -> bool {
        matches!(self.peek(), Some(Tok::Punc(p)) if *p == c)
    }
    fn is_name(&self, n: &str) -> bool {
        matches!(self.peek(), Some(Tok::Name(x)) if x == n)
    }
    fn expect_punc(&mut self, c: char) -> Result<(), String> {
        if self.is_punc(c) {
            self.pos += 1;
            Ok(())
        } else {
            Err(format!("expected {c:?}, found {:?}", self.peek()))
        }
    }
    fn name(&mut self) -> Result<String, String> {
        match self.next() {
            Some(Tok::Name(n)) => Ok(n),
            t => Err(format!("expected a name, found {t:?}")),
        }
    }

    fn expr(&mut self, min: u32) -> Result<Expr, String> {
        let mut left = match self.peek() {
            Some(Tok::Op("not")) => {
                self.pos += 1;
                Expr::Unary("not", Box::new(self.expr(50)?))
            }
            Some(Tok::Op(op @ ("-" | "+"))) => {
                let op = *op;
                self.pos += 1;
                Expr::Unary(op, Box::new(self.expr(500)?))
            }
            _ => self.primary()?,
        };
        while let Some(Tok::Op(op)) = self.peek().cloned() {
            match op {
                "." | "[" | "(" | "|" => {
                    if min > 512 {
                        break;
                    }
                    self.pos += 1;
                    left = self.postfix(left, op)?;
                }
                "is" | "is not" => {
                    if 100 < min {
                        break;
                    }
                    self.pos += 1;
                    left = self.test(left, op == "is not")?;
                }
                "=>" => {
                    if 250 < min {
                        break;
                    }
                    self.pos += 1;
                    let params = match left {
                        Expr::Name(n) => vec![n],
                        _ => return Err("unsupported arrow parameters".into()),
                    };
                    left = Expr::Arrow(params, Box::new(self.expr(0)?));
                }
                "?" => {
                    if min > 0 {
                        break;
                    }
                    self.pos += 1;
                    let then = self.expr(0)?;
                    let other = if self.is_punc(':') {
                        self.pos += 1;
                        self.expr(0)?
                    } else {
                        Expr::Str(String::new())
                    };
                    left = Expr::Ternary(Box::new(left), Box::new(then), Box::new(other));
                }
                _ => {
                    let Some((prec, right)) = binary(op) else {
                        break;
                    };
                    if prec < min {
                        break;
                    }
                    self.pos += 1;
                    let rhs = self.expr(if right { prec } else { prec + 1 })?;
                    left = Expr::Binary(op, Box::new(left), Box::new(rhs));
                }
            }
        }
        Ok(left)
    }

    fn primary(&mut self) -> Result<Expr, String> {
        match self.next() {
            Some(Tok::Name(n)) => Ok(match n.as_str() {
                "true" | "TRUE" => Expr::Bool(true),
                "false" | "FALSE" => Expr::Bool(false),
                "null" | "NULL" | "none" | "NONE" => Expr::Null,
                _ => Expr::Name(n),
            }),
            Some(Tok::Num(n)) => Ok(Expr::Num(n)),
            Some(Tok::Str(s)) => Ok(Expr::Str(s)),
            Some(Tok::Interp(parts)) => {
                let mut out = Vec::new();
                for p in parts {
                    match p {
                        Part::Lit(s) if s.is_empty() => {}
                        Part::Lit(s) => out.push(Expr::Str(s)),
                        Part::Expr(t) => out.push(parse_all(t)?),
                    }
                }
                Ok(Expr::Interp(out))
            }
            Some(Tok::Op("(")) => {
                let e = self.expr(0)?;
                if self.is_punc(',') {
                    return Err("unsupported multi-parameter arrow function".into());
                }
                self.expect_punc(')')?;
                Ok(e)
            }
            Some(Tok::Op("[")) => {
                let mut items = Vec::new();
                while !self.is_punc(']') {
                    items.push(self.expr(0)?);
                    if !self.is_punc(']') {
                        self.expect_punc(',')?;
                    }
                }
                self.pos += 1;
                Ok(Expr::Array(items))
            }
            Some(Tok::Punc('{')) => {
                let mut items = Vec::new();
                while !self.is_punc('}') {
                    let key = match self.next() {
                        Some(Tok::Name(n)) => Expr::Str(n),
                        Some(Tok::Str(s)) => Expr::Str(s),
                        Some(Tok::Num(n)) => Expr::Num(n),
                        Some(Tok::Op("(")) => {
                            let e = self.expr(0)?;
                            self.expect_punc(')')?;
                            e
                        }
                        t => return Err(format!("invalid hash key {t:?}")),
                    };
                    let value = if self.is_punc(':') {
                        self.pos += 1;
                        self.expr(0)?
                    } else if let Expr::Str(n) = &key {
                        Expr::Name(n.clone())
                    } else {
                        return Err("hash shorthand needs a name".into());
                    };
                    items.push((key, value));
                    if !self.is_punc('}') {
                        self.expect_punc(',')?;
                    }
                }
                self.pos += 1;
                Ok(Expr::Hash(items))
            }
            t => Err(format!("unexpected token {t:?}")),
        }
    }

    fn args(&mut self) -> Result<Vec<Arg>, String> {
        // The opening "(" is consumed.
        let mut args = Vec::new();
        while !self.is_punc(')') {
            let named = matches!(self.toks.get(self.pos), Some(Tok::Name(_)))
                && (matches!(self.toks.get(self.pos + 1), Some(Tok::Punc(':')))
                    || matches!(self.toks.get(self.pos + 1), Some(Tok::Op("="))));
            let name = if named {
                let n = self.name()?;
                self.pos += 1;
                Some(n)
            } else {
                None
            };
            args.push(Arg {
                name,
                value: self.expr(0)?,
            });
            if !self.is_punc(')') {
                self.expect_punc(',')?;
            }
        }
        self.pos += 1;
        Ok(args)
    }

    fn postfix(&mut self, left: Expr, op: &str) -> Result<Expr, String> {
        Ok(match op {
            "." => {
                let attr = match self.next() {
                    Some(Tok::Name(n)) => Expr::Str(n),
                    Some(Tok::Num(n)) => Expr::Num(n),
                    t => return Err(format!("invalid attribute {t:?}")),
                };
                let base = match attr {
                    Expr::Str(n) => Expr::Attr(Box::new(left), n),
                    num => Expr::Item(Box::new(left), Box::new(num)),
                };
                if self.is_op("(") {
                    self.pos += 1;
                    Expr::Call(Box::new(base), self.args()?)
                } else {
                    base
                }
            }
            "[" => {
                if self.is_punc(':') {
                    return Err("slice syntax is unsupported".into());
                }
                let key = self.expr(0)?;
                if self.is_punc(':') {
                    return Err("slice syntax is unsupported".into());
                }
                self.expect_punc(']')?;
                Expr::Item(Box::new(left), Box::new(key))
            }
            "(" => Expr::Call(Box::new(left), self.args()?),
            "|" => {
                let name = self.name()?;
                let args = if self.is_op("(") {
                    self.pos += 1;
                    self.args()?
                } else {
                    Vec::new()
                };
                Expr::Filter(Box::new(left), name, args)
            }
            _ => unreachable!(),
        })
    }

    fn test(&mut self, left: Expr, negated: bool) -> Result<Expr, String> {
        // Two-word tests ("same as", "divisible by") are lexed as two names.
        let first = self.name()?;
        let name = match (first.as_str(), self.peek()) {
            ("same", Some(Tok::Name(n))) if n == "as" => {
                self.pos += 1;
                "same as".to_owned()
            }
            ("divisible", Some(Tok::Name(n))) if n == "by" => {
                self.pos += 1;
                "divisible by".to_owned()
            }
            _ => first,
        };
        if !TESTS.contains(&name.as_str()) {
            return Err(format!("unknown test {name:?}"));
        }
        let args = if self.is_op("(") {
            self.pos += 1;
            self.args()?
        } else if matches!(name.as_str(), "same as" | "divisible by") {
            vec![Arg {
                name: None,
                value: self.expr(100)?,
            }]
        } else {
            Vec::new()
        };
        Ok(Expr::Test(Box::new(left), name, args, negated))
    }
}

fn parse_all(toks: Vec<Tok>) -> Result<Expr, String> {
    let mut p = Parser::new(toks);
    let e = p.expr(0)?;
    if !p.at_end() {
        return Err(format!("unexpected token {:?}", p.peek()));
    }
    Ok(e)
}

fn jstr(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Expressions whose value is used only for truthiness.
#[derive(Clone, Copy, PartialEq)]
enum Ctx {
    Value,
    Cond,
}

struct Emitter<'a> {
    /// Names bound to `_self` by `{% import _self as X %}`.
    self_aliases: &'a HashSet<String>,
    /// `{% from _self import a as b %}`: b → a.
    renames: &'a HashMap<String, String>,
    /// Macro definitions for arrow functions, emitted before the tag.
    preamble: String,
    arrows: &'a mut usize,
}

impl Emitter<'_> {
    fn args(&mut self, args: &[Arg]) -> Result<String, String> {
        let mut out = Vec::new();
        for a in args {
            let v = self.emit(&a.value, Ctx::Value)?;
            out.push(match &a.name {
                Some(n) => format!("{n}={v}"),
                None => v,
            });
        }
        Ok(out.join(", "))
    }

    fn flatten_cat<'e>(e: &'e Expr, out: &mut Vec<&'e Expr>) {
        match e {
            Expr::Binary("~", l, r) => {
                Self::flatten_cat(l, out);
                Self::flatten_cat(r, out);
            }
            Expr::Interp(parts) => out.extend(parts.iter()),
            e => out.push(e),
        }
    }

    fn emit(&mut self, e: &Expr, ctx: Ctx) -> Result<String, String> {
        Ok(match e {
            Expr::Name(n) if n == "_self" => return Err("bare _self is unsupported".into()),
            Expr::Name(n) => self.renames.get(n).cloned().unwrap_or_else(|| n.clone()),
            Expr::Str(s) => jstr(s),
            Expr::Num(n) => n.clone(),
            Expr::Bool(b) => b.to_string(),
            Expr::Null => "none".into(),
            Expr::Interp(_) | Expr::Binary("~", ..) => {
                let mut parts = Vec::new();
                Self::flatten_cat(e, &mut parts);
                let parts: Result<Vec<_>, _> =
                    parts.iter().map(|p| self.emit(p, Ctx::Value)).collect();
                format!("__cat({})", parts?.join(", "))
            }
            Expr::Array(items) => {
                let items: Result<Vec<_>, _> =
                    items.iter().map(|i| self.emit(i, Ctx::Value)).collect();
                format!("[{}]", items?.join(", "))
            }
            Expr::Hash(items) => {
                let mut out = Vec::new();
                for (k, v) in items {
                    out.push(format!(
                        "{}: {}",
                        self.emit(k, Ctx::Value)?,
                        self.emit(v, Ctx::Value)?
                    ));
                }
                format!("{{{}}}", out.join(", "))
            }
            Expr::Unary("not", x) => format!("(not {})", self.emit(x, Ctx::Cond)?),
            Expr::Unary(op, x) => format!("({op}{})", self.emit(x, Ctx::Value)?),
            Expr::Binary(op @ ("and" | "or"), l, r) => {
                let inner = format!(
                    "({} {op} {})",
                    self.emit(l, Ctx::Cond)?,
                    self.emit(r, Ctx::Cond)?
                );
                if ctx == Ctx::Cond {
                    inner
                } else {
                    format!("__bool{inner}")
                }
            }
            Expr::Binary("?:", l, r) => {
                format!(
                    "({} or {})",
                    self.emit(l, Ctx::Value)?,
                    self.emit(r, Ctx::Value)?
                )
            }
            Expr::Binary(op, l, r) => {
                let (l, r) = (self.emit(l, Ctx::Value)?, self.emit(r, Ctx::Value)?);
                match *op {
                    "??" => format!("__coalesce({l}, {r})"),
                    "starts with" => format!("__starts_with({l}, {r})"),
                    "ends with" => format!("__ends_with({l}, {r})"),
                    "matches" => format!("__matches({l}, {r})"),
                    ".." => format!("__range({l}, {r})"),
                    "===" => format!("__same({l}, {r})"),
                    "!==" => format!("(not __same({l}, {r}))"),
                    "in" => format!("__in({l}, {r})"),
                    "not in" => format!("(not __in({l}, {r}))"),
                    "==" | "!=" | "<" | ">" | "<=" | ">=" | "+" | "-" | "*" | "/" | "//" | "%"
                    | "**" => {
                        format!("({l} {op} {r})")
                    }
                    other => return Err(format!("unsupported operator {other:?}")),
                }
            }
            Expr::Ternary(c, a, b) => format!(
                "({} if {} else {})",
                self.emit(a, ctx)?,
                self.emit(c, Ctx::Cond)?,
                self.emit(b, ctx)?
            ),
            Expr::Attr(o, name) => format!("{}.{name}", self.emit(o, Ctx::Value)?),
            Expr::Item(o, k) => format!(
                "{}[{}]",
                self.emit(o, Ctx::Value)?,
                self.emit(k, Ctx::Value)?
            ),
            Expr::Call(f, args) => {
                let args_s = self.args(args)?;
                match &**f {
                    Expr::Name(n) => {
                        let n = self.renames.get(n).map(String::as_str).unwrap_or(n);
                        match n {
                            "parent" => "super()".into(),
                            "range" => format!("__range({args_s})"),
                            "attribute" if args.len() == 2 => format!(
                                "{}[{}]",
                                self.emit(&args[0].value, Ctx::Value)?,
                                self.emit(&args[1].value, Ctx::Value)?
                            ),
                            "block" | "include" | "source" | "constant" => {
                                return Err(format!("unsupported function {n}()"));
                            }
                            n => format!("{n}({args_s})"),
                        }
                    }
                    Expr::Attr(o, m) => match &**o {
                        Expr::Name(a) if a == "_self" || self.self_aliases.contains(a) => {
                            format!("{m}({args_s})")
                        }
                        o => format!("{}.{m}({args_s})", self.emit(o, Ctx::Value)?),
                    },
                    other => format!("{}({args_s})", self.emit(other, Ctx::Value)?),
                }
            }
            Expr::Filter(x, name, args) => {
                let x = self.emit(x, Ctx::Value)?;
                let mut out = Vec::new();
                for a in args {
                    let v = match &a.value {
                        Expr::Arrow(params, body) => self.arrow(params, body)?,
                        v => self.emit(v, Ctx::Value)?,
                    };
                    out.push(match &a.name {
                        Some(n) => format!("{n}={v}"),
                        None => v,
                    });
                }
                let name = match name.as_str() {
                    // minijinja reserves `default` handling for undefined only; ours is Twig's.
                    "e" => "escape",
                    n => n,
                };
                if out.is_empty() {
                    format!("({x}|{name})")
                } else {
                    format!("({x}|{name}({}))", out.join(", "))
                }
            }
            Expr::Test(x, name, args, neg) => {
                let x = self.emit(x, Ctx::Value)?;
                let t = match name.as_str() {
                    "defined" => "defined",
                    "null" | "none" => "__null",
                    "empty" => "__empty",
                    "iterable" => "__iterable",
                    "same as" => "__same_as",
                    "divisible by" => "divisibleby",
                    "even" | "odd" | "sequence" | "mapping" | "string" | "number" | "true"
                    | "false" => name,
                    other => return Err(format!("unsupported test {other:?}")),
                };
                let not = if *neg { "not " } else { "" };
                if args.is_empty() {
                    format!("({x} is {not}{t})")
                } else {
                    format!("({x} is {not}{t}({}))", self.args(args)?)
                }
            }
            Expr::Arrow(params, body) => self.arrow(params, body)?,
        })
    }

    /// Lowers `x => body` to a macro that hands `body` back through `__ret`.
    fn arrow(&mut self, params: &[String], body: &Expr) -> Result<String, String> {
        *self.arrows += 1;
        let name = format!("__arrow{}", self.arrows);
        let body = self.emit(body, Ctx::Value)?;
        self.preamble.push_str(&format!(
            "{{% macro {name}({}) %}}{{{{ __ret({body}) }}}}{{% endmacro %}}",
            params.join(", ")
        ));
        Ok(name)
    }
}

enum Frame {
    /// `placeholder`: slot before the loop for the namespace; `restore`:
    /// slot at the start of each iteration for values set by the previous one.
    For {
        id: usize,
        names: Vec<String>,
        placeholder: usize,
        restore: usize,
    },
    Macro,
    SetBlock(String),
    Other,
}

struct Translator<'a> {
    name: &'a str,
    out: Vec<String>,
    frames: Vec<Frame>,
    self_aliases: HashSet<String>,
    renames: HashMap<String, String>,
    loops: usize,
    arrows: usize,
}

impl Translator<'_> {
    fn emitter(&mut self) -> Emitter<'_> {
        Emitter {
            self_aliases: &self.self_aliases,
            renames: &self.renames,
            preamble: String::new(),
            arrows: &mut self.arrows,
        }
    }

    fn expr(&mut self, toks: Vec<Tok>, ctx: Ctx) -> Result<(String, String), String> {
        let e = parse_all(toks)?;
        let mut em = self.emitter();
        let s = em.emit(&e, ctx)?;
        Ok((em.preamble, s))
    }

    /// Records an assignment so that it survives the innermost Twig `for`.
    fn assigned(&mut self, var: &str) -> String {
        for f in self.frames.iter_mut().rev() {
            match f {
                Frame::For { id, names, .. } => {
                    if !names.iter().any(|n| n == var) {
                        names.push(var.to_owned());
                    }
                    return format!("{{% set __loop{id}.{var} = {var} %}}");
                }
                Frame::Macro => return String::new(),
                _ => {}
            }
        }
        String::new()
    }

    fn tag(&mut self, open: &str, close: &str, tag: &str, toks: Vec<Tok>) -> Result<(), String> {
        let t = |body: &str| format!("{open} {body} {close}");
        let mut p = Parser::new(toks.clone());
        match tag {
            "if" | "elseif" => {
                let (pre, e) = self.expr(toks, Ctx::Cond)?;
                if tag == "if" {
                    self.frames.push(Frame::Other);
                }
                let kw = if tag == "if" { "if" } else { "elif" };
                if !pre.is_empty() && tag == "elseif" {
                    return Err("arrow functions in elseif are unsupported".into());
                }
                self.out.push(pre);
                self.out.push(t(&format!("{kw} {e}")));
            }
            "else" => self.out.push(t("else")),
            "endif" => {
                self.frames.pop();
                self.out.push(t("endif"));
            }
            "for" => {
                let first = p.name()?;
                let second = if p.is_punc(',') {
                    p.pos += 1;
                    Some(p.name()?)
                } else {
                    None
                };
                if !matches!(p.next(), Some(Tok::Op("in"))) {
                    return Err("expected `in` in for".into());
                }
                let (pre, seq) = self.expr(p.toks[p.pos..].to_vec(), Ctx::Value)?;
                self.loops += 1;
                let id = self.loops;
                self.out.push(pre);
                let placeholder = self.out.len();
                self.out.push(String::new());
                self.out.push(match second {
                    Some(v) => t(&format!("for {first}, {v} in ({seq}|__pairs)")),
                    None => t(&format!("for {first} in ({seq}|__iter)")),
                });
                let restore = self.out.len();
                self.out.push(String::new());
                self.frames.push(Frame::For {
                    id,
                    names: Vec::new(),
                    placeholder,
                    restore,
                });
            }
            "endfor" => {
                let Some(Frame::For {
                    id,
                    names,
                    placeholder,
                    restore,
                }) = self.frames.pop()
                else {
                    return Err("endfor without for".into());
                };
                self.out.push(t("endfor"));
                if !names.is_empty() {
                    // Twig shares one context across iterations and with the code
                    // after the loop (for variables that existed before it).
                    self.out[placeholder] = format!("{{% set __loop{id} = namespace() %}}");
                    self.out[restore] = names
                        .iter()
                        .map(|n| format!("{{% if __loop{id}.{n} is defined %}}{{% set {n} = __loop{id}.{n} %}}{{% endif %}}"))
                        .collect();
                    for n in names {
                        let record = self.assigned(&n);
                        self.out.push(format!(
                            "{{% if __loop{id}.{n} is defined and {n} is defined %}}{{% set {n} = __loop{id}.{n} %}}{record}{{% endif %}}"
                        ));
                    }
                }
            }
            "set" => {
                let mut names = vec![p.name()?];
                while p.is_punc(',') {
                    p.pos += 1;
                    names.push(p.name()?);
                }
                if p.at_end() {
                    if names.len() != 1 {
                        return Err("block set with several names".into());
                    }
                    self.out.push(t(&format!("set {}", names[0])));
                    self.frames.push(Frame::SetBlock(names.remove(0)));
                    return Ok(());
                }
                if !matches!(p.next(), Some(Tok::Op("="))) {
                    return Err("expected = in set".into());
                }
                // Split the right-hand side on top-level commas.
                let rest = &p.toks[p.pos..];
                let mut values = vec![Vec::new()];
                let mut depth = 0i32;
                for tok in rest {
                    match tok {
                        Tok::Op("(" | "[") | Tok::Punc('{') => depth += 1,
                        Tok::Punc(')' | ']' | '}') => depth -= 1,
                        Tok::Punc(',') if depth == 0 => {
                            values.push(Vec::new());
                            continue;
                        }
                        _ => {}
                    }
                    values.last_mut().unwrap().push(tok.clone());
                }
                if values.len() != names.len() {
                    return Err("set: name/value count mismatch".into());
                }
                for (n, v) in names.iter().zip(values) {
                    let (pre, e) = self.expr(v, Ctx::Value)?;
                    self.out.push(pre);
                    self.out.push(t(&format!("set {n} = {e}")));
                    let rec = self.assigned(n);
                    self.out.push(rec);
                }
            }
            "endset" => {
                let Some(Frame::SetBlock(n)) = self.frames.pop() else {
                    return Err("endset without set".into());
                };
                self.out.push(t("endset"));
                let rec = self.assigned(&n);
                self.out.push(rec);
            }
            "block" => {
                let name = p.name()?;
                if p.at_end() {
                    self.frames.push(Frame::Other);
                    self.out.push(t(&format!("block {name}")));
                } else {
                    let (pre, e) = self.expr(p.toks[p.pos..].to_vec(), Ctx::Value)?;
                    self.out.push(pre);
                    self.out.push(format!(
                        "{open} block {name} {close}{{{{ {e} }}}}{open} endblock {close}"
                    ));
                }
            }
            "endblock" => {
                self.frames.pop();
                self.out.push(t("endblock"));
            }
            "extends" => {
                let (_, e) = self.expr(toks, Ctx::Value)?;
                self.out.push(t(&format!("extends {e}")));
            }
            "include" => {
                // include EXPR [ignore missing] [with HASH] [only]
                let mut end = toks.len();
                let mut only = false;
                if matches!(toks.last(), Some(Tok::Name(n)) if n == "only") {
                    only = true;
                    end -= 1;
                }
                let with_at = toks[..end]
                    .iter()
                    .rposition(|t| matches!(t, Tok::Name(n) if n == "with"));
                let (head, with) = match with_at {
                    Some(i) => (&toks[..i], Some(toks[i + 1..end].to_vec())),
                    None => (&toks[..end], None),
                };
                let mut head = head.to_vec();
                let mut ignore = "";
                if head.len() >= 2
                    && matches!(&head[head.len() - 2], Tok::Name(n) if n == "ignore")
                    && matches!(&head[head.len() - 1], Tok::Name(n) if n == "missing")
                {
                    head.truncate(head.len() - 2);
                    ignore = " ignore missing";
                }
                let (_, target) = self.expr(head, Ctx::Value)?;
                let include = t(&format!("include {target}{ignore}"));
                match with {
                    None if only => return Err("include … only without with".into()),
                    None => self.out.push(include),
                    Some(w) => {
                        let Expr::Hash(items) = parse_all(w)? else {
                            return Err("include … with needs a literal hash".into());
                        };
                        let mut assigns = Vec::new();
                        let mut em = self.emitter();
                        for (k, v) in &items {
                            let Expr::Str(k) = k else {
                                return Err("include … with: non-string key".into());
                            };
                            assigns.push(format!("{k}={}", em.emit(v, Ctx::Value)?));
                        }
                        let pre = em.preamble;
                        // ponytail: `only` is ignored (the full context stays visible);
                        // the included templates here read only the variables they get.
                        self.out.push(pre);
                        self.out.push(format!(
                            "{open} with {} {close}{include}{open} endwith {close}",
                            assigns.join(", ")
                        ));
                    }
                }
            }
            "import" => {
                let as_at = toks
                    .iter()
                    .rposition(|t| matches!(t, Tok::Name(n) if n == "as"))
                    .ok_or("import without as")?;
                let alias = match &toks[as_at + 1..] {
                    [Tok::Name(a)] => a.clone(),
                    _ => return Err("bad import alias".into()),
                };
                if matches!(&toks[..as_at], [Tok::Name(n)] if n == "_self") {
                    self.self_aliases.insert(alias);
                    self.out.push(t("if false") + &t("endif"));
                } else {
                    let (_, e) = self.expr(toks[..as_at].to_vec(), Ctx::Value)?;
                    self.out.push(t(&format!("import {e} as {alias}")));
                }
            }
            "from" => {
                let imp = toks
                    .iter()
                    .position(|t| matches!(t, Tok::Name(n) if n == "import"))
                    .ok_or("from without import")?;
                let mut names = Vec::new();
                let mut q = Parser::new(toks[imp + 1..].to_vec());
                while !q.at_end() {
                    let n = q.name()?;
                    let a = if q.is_name("as") {
                        q.pos += 1;
                        q.name()?
                    } else {
                        n.clone()
                    };
                    names.push((n, a));
                    if q.is_punc(',') {
                        q.pos += 1;
                    }
                }
                if matches!(&toks[..imp], [Tok::Name(n)] if n == "_self") {
                    for (n, a) in names {
                        self.renames.insert(a, n);
                    }
                    self.out.push(t("if false") + &t("endif"));
                } else {
                    let (_, e) = self.expr(toks[..imp].to_vec(), Ctx::Value)?;
                    let list: Vec<String> = names
                        .iter()
                        .map(|(n, a)| {
                            if n == a {
                                n.clone()
                            } else {
                                format!("{n} as {a}")
                            }
                        })
                        .collect();
                    self.out
                        .push(t(&format!("from {e} import {}", list.join(", "))));
                }
            }
            "macro" => {
                let name = p.name()?;
                if !p.is_op("(") {
                    return Err("macro without parameters".into());
                }
                p.pos += 1;
                let mut params = Vec::new();
                while !p.is_punc(')') {
                    let n = p.name()?;
                    if p.is_op("=") || p.is_punc(':') {
                        p.pos += 1;
                        let mut depth = 0;
                        let start = p.pos;
                        while !p.at_end() {
                            match p.peek() {
                                Some(Tok::Op("(" | "[") | Tok::Punc('{')) => depth += 1,
                                Some(Tok::Punc(')' | ']' | '}')) if depth == 0 => break,
                                Some(Tok::Punc(')' | ']' | '}')) => depth -= 1,
                                Some(Tok::Punc(',')) if depth == 0 => break,
                                _ => {}
                            }
                            p.pos += 1;
                        }
                        let (_, d) = self.expr(p.toks[start..p.pos].to_vec(), Ctx::Value)?;
                        params.push(format!("{n}={d}"));
                    } else {
                        // Twig passes null for a missing argument.
                        params.push(format!("{n}=none"));
                    }
                    if p.is_punc(',') {
                        p.pos += 1;
                    }
                }
                self.frames.push(Frame::Macro);
                self.out
                    .push(t(&format!("macro {name}({})", params.join(", "))));
            }
            "endmacro" => {
                self.frames.pop();
                self.out.push(t("endmacro"));
            }
            "apply" => {
                let mut all = vec![Tok::Name("__apply".into()), Tok::Op("|")];
                all.extend(toks);
                let mut chain = Vec::new();
                let mut e = parse_all(all)?;
                while let Expr::Filter(inner, name, args) = e {
                    chain.push((name, args));
                    e = *inner;
                }
                if !matches!(&e, Expr::Name(n) if n == "__apply") {
                    return Err("unsupported apply expression".into());
                }
                let mut em = self.emitter();
                let mut parts = Vec::new();
                for (name, args) in chain.iter().rev() {
                    parts.push(if args.is_empty() {
                        name.clone()
                    } else {
                        format!("{name}({})", em.args(args)?)
                    });
                }
                if !em.preamble.is_empty() {
                    return Err("arrow functions in apply are unsupported".into());
                }
                self.frames.push(Frame::Other);
                self.out.push(t(&format!("filter {}", parts.join("|"))));
            }
            "endapply" => {
                self.frames.pop();
                self.out.push(t("endfilter"));
            }
            "do" => {
                let (pre, e) = self.expr(toks, Ctx::Value)?;
                self.out.push(pre);
                self.out.push(t(&format!("do {e}")));
            }
            other => return Err(format!("unsupported tag {other:?}")),
        }
        Ok(())
    }

    fn run(&mut self, src: &str) -> Result<(), String> {
        let b = src.as_bytes();
        let mut pos = 0;
        while pos < b.len() {
            let Some(rel) = src[pos..].find('{').map(|i| i + pos) else {
                self.out.push(src[pos..].to_owned());
                break;
            };
            let next = b.get(rel + 1).copied();
            if !matches!(next, Some(b'{' | b'%' | b'#')) {
                self.out.push(src[pos..rel + 1].to_owned());
                pos = rel + 1;
                continue;
            }
            self.out.push(src[pos..rel].to_owned());
            let modifier = match b.get(rel + 2) {
                Some(b'-' | b'~') => "-",
                _ => "",
            };
            let body = rel + 2 + modifier.len();
            match next {
                Some(b'#') => {
                    let end = src[body..].find("#}").ok_or("unterminated comment")? + body;
                    let close = if b[end - 1] == b'-' || b[end - 1] == b'~' {
                        "-#}"
                    } else {
                        "#}"
                    };
                    self.out.push(format!("{{#{modifier} {close}"));
                    pos = end + 2;
                }
                Some(b'{') => {
                    let (toks, end) = lex(src, body, &|r: &str| {
                        r.starts_with("}}") || r.starts_with("-}}") || r.starts_with("~}}")
                    })?;
                    let close = if b[end] == b'}' { "}}" } else { "-}}" };
                    let (pre, e) = self
                        .expr(toks, Ctx::Value)
                        .map_err(|e| format!("{e} in {{{{ }}}} at byte {rel}"))?;
                    self.out.push(pre);
                    self.out.push(format!("{{{{{modifier} {e} {close}"));
                    pos = end + close.len();
                }
                _ => {
                    let (toks, end) = lex(src, body, &|r: &str| {
                        r.starts_with("%}") || r.starts_with("-%}") || r.starts_with("~%}")
                    })?;
                    let close = if b[end] == b'%' { "%}" } else { "-%}" };
                    pos = end + close.len();
                    let open = format!("{{%{modifier}");
                    let mut toks = toks;
                    let tag = match toks.first() {
                        Some(Tok::Name(n)) => n.clone(),
                        Some(Tok::Op(o)) if o.chars().all(|c| c.is_ascii_alphabetic()) => {
                            (*o).to_owned()
                        }
                        t => return Err(format!("bad tag {t:?} at byte {rel}")),
                    };
                    toks.remove(0);
                    if tag == "verbatim" {
                        let end = src[pos..]
                            .find("endverbatim")
                            .ok_or("unterminated verbatim")?
                            + pos;
                        let tag_start = src[..end].rfind("{%").ok_or("bad endverbatim")?;
                        let tag_end = src[end..].find("%}").ok_or("bad endverbatim")? + end + 2;
                        self.out.push(format!(
                            "{open} raw {close}{}{{% endraw %}}",
                            &src[pos..tag_start]
                        ));
                        pos = tag_end;
                        continue;
                    }
                    let name = self.name.to_owned();
                    self.tag(&open, close, &tag, toks)
                        .map_err(|e| format!("{e} in {{% {tag} %}} at byte {rel} of {name}"))?;
                }
            }
        }
        if !self.frames.is_empty() {
            return Err("unclosed tag at end of template".into());
        }
        Ok(())
    }
}

/// Translates one Twig template to minijinja syntax.
pub fn translate(name: &str, src: &str) -> Result<String, String> {
    let mut t = Translator {
        name,
        out: Vec::new(),
        frames: Vec::new(),
        self_aliases: HashSet::new(),
        renames: HashMap::new(),
        loops: 0,
        arrows: 0,
    };
    t.run(src).map_err(|e| format!("{name}: {e}"))?;
    Ok(t.out.concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tr(s: &str) -> String {
        translate("t", s).unwrap()
    }

    // SPEC: CIM-5
    #[test]
    fn follows_twig_precedence() {
        assert_eq!(
            tr("{{ a ? b : c ? d : e }}"),
            "{{ (b if a else (d if c else e)) }}"
        );
        assert_eq!(
            tr("{{ a ?? 'x' ~ b }}"),
            "{{ __cat(__coalesce(a, \"x\"), b) }}"
        );
        assert_eq!(tr("{{ not a == b }}"), "{{ ((not a) == b) }}");
        assert_eq!(tr("{{ -x|abs }}"), "{{ (-(x|abs)) }}");
        assert_eq!(tr("{{ a ~ b + c }}"), "{{ (__cat(a, b) + c) }}");
        assert_eq!(tr("{{ a ?: 'd' }}"), "{{ (a or \"d\") }}");
        assert_eq!(tr("{{ a ? 'y' }}"), "{{ (\"y\" if a else \"\") }}");
        assert_eq!(
            tr("{% if a and b %}{% elseif x starts with 'h' %}{% endif %}"),
            "{% if (a and b) %}{% elif __starts_with(x, \"h\") %}{% endif %}"
        );
        assert_eq!(tr("{{ a and b }}"), "{{ __bool(a and b) }}");
        assert_eq!(tr("{{ \"a#{b}c\" }}"), "{{ __cat(\"a\", b, \"c\") }}");
        assert_eq!(
            tr("{{ {a: 1, 'b': x.y, (k): 2}|json_encode|raw }}"),
            "{{ (({\"a\": 1, \"b\": x.y, k: 2}|json_encode)|raw) }}"
        );
        assert_eq!(
            tr("{{ x is not same as(false) and y is divisible by(3) }}"),
            "{{ __bool((x is not __same_as(false)) and (y is divisibleby(3))) }}"
        );
    }

    // SPEC: CIM-5
    #[test]
    fn statements() {
        assert_eq!(
            tr("{% set f = false %}{% for i in xs %}{% set f = true %}{% endfor %}"),
            "{% set f = false %}{% set __loop1 = namespace() %}{% for i in (xs|__iter) %}{% if __loop1.f is defined %}{% set f = __loop1.f %}{% endif %}{% set f = true %}{% set __loop1.f = f %}{% endfor %}{% if __loop1.f is defined and f is defined %}{% set f = __loop1.f %}{% endif %}"
        );
        assert_eq!(
            tr("{% for k, v in m %}{% endfor %}"),
            "{% for k, v in (m|__pairs) %}{% endfor %}"
        );
        assert_eq!(
            tr("{% include 'x.twig' with { a: 1 } %}"),
            "{% with a=1 %}{% include \"x.twig\" %}{% endwith %}"
        );
        assert_eq!(
            tr("{% import _self as H %}{{ H.m(1) }}{{ _self.m(2) }}"),
            "{% if false %}{% endif %}{{ m(1) }}{{ m(2) }}"
        );
        assert_eq!(
            tr("{% macro m(a, b = 2) %}{% endmacro %}"),
            "{% macro m(a=none, b=2) %}{% endmacro %}"
        );
        assert_eq!(
            tr("{%- apply spaceless %}x{% endapply -%}"),
            "{%- filter spaceless %}x{% endfilter -%}"
        );
        assert_eq!(
            tr("{% block title 'T' %}"),
            "{% block title %}{{ \"T\" }}{% endblock %}"
        );
        assert_eq!(
            tr("{{ xs|filter(c => c.n > 0)|length }}"),
            "{% macro __arrow1(c) %}{{ __ret((c.n > 0)) }}{% endmacro %}{{ ((xs|filter(__arrow1))|length) }}"
        );
        assert!(translate("t", "{% embed 'x' %}{% endembed %}").is_err());
    }
}
#[cfg(test)]
#[test]
#[ignore]
fn print_translation() {
    let path = std::env::var("TWIG_FILE").unwrap();
    println!(
        "{}",
        translate(&path, &std::fs::read_to_string(&path).unwrap()).unwrap()
    );
}
