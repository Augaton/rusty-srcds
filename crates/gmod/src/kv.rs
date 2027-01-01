#[derive(Debug, Clone)]
pub enum KvValue {
    Str(String),
    Block(Vec<(String, KvValue)>),
}

struct Lexer<'a> {
    s: &'a [u8],
    p: usize,
    escapes: bool,
}

#[derive(Debug, PartialEq)]
enum Tok {
    Str(String),
    /// A word without quotes that has something between square brackets, such as `[$WIN32]`.
    Cond(String),
    Equal,
    Open,
    Close,
}

impl Lexer<'_> {
    fn next(&mut self) -> Option<Tok> {
        loop {
            while self.p < self.s.len() && self.s[self.p].is_ascii_whitespace() {
                self.p += 1;
            }
            if self.p + 1 < self.s.len() && self.s[self.p] == b'/' && self.s[self.p + 1] == b'/' {
                while self.p < self.s.len() && self.s[self.p] != b'\n' {
                    self.p += 1;
                }
                continue;
            }
            break;
        }
        if self.p >= self.s.len() {
            return None;
        }
        let c = self.s[self.p];
        match c {
            b'{' => {
                self.p += 1;
                Some(Tok::Open)
            }
            b'}' => {
                self.p += 1;
                Some(Tok::Close)
            }
            b'"' => {
                self.p += 1;
                let mut out = Vec::new();
                while self.p < self.s.len() && self.s[self.p] != b'"' {
                    if self.escapes && self.s[self.p] == b'\\' && self.p + 1 < self.s.len() {
                        self.p += 1;
                        out.push(match self.s[self.p] {
                            b'n' => b'\n',
                            b't' => b'\t',
                            other => other,
                        });
                    } else {
                        out.push(self.s[self.p]);
                    }
                    self.p += 1;
                }
                self.p += 1;
                Some(Tok::Str(String::from_utf8_lossy(&out).into_owned()))
            }
            b'=' => {
                self.p += 1;
                Some(Tok::Equal)
            }
            _ => {
                let start = self.p;
                let (mut open, mut closed) = (false, false);
                while self.p < self.s.len() && !matches!(self.s[self.p], b'{' | b'}' | b'"' | b'=') {
                    match self.s[self.p] {
                        b'[' => open = true,
                        b']' if open => closed = true,
                        // Spaces are part of a condition.
                        c if c.is_ascii_whitespace() && (closed || !open) => break,
                        _ => {}
                    }
                    self.p += 1;
                }
                let word = String::from_utf8_lossy(&self.s[start..self.p]).into_owned();
                Some(if closed { Tok::Cond(word) } else { Tok::Str(word) })
            }
        }
    }
}

/// What a condition such as `[$WIN32||!$X360]` says. As on stock, `$WIN32` stands for any computer, and what cannot be read is false.
fn condition(word: &str) -> bool {
    fn term(t: &str) -> Option<bool> {
        let t = t.trim_matches(|c: char| c == '(' || c == ')' || c.is_ascii_whitespace());
        let (not, name) = t.strip_prefix('!').map_or((false, t), |n| (true, n));
        let name = name.strip_prefix('$')?.to_ascii_uppercase();
        let on = match name.as_str() {
            "WIN32" => true,
            "WINDOWS" => cfg!(windows),
            "LINUX" | "POSIX" => cfg!(unix),
            _ => false,
        };
        Some(on != not)
    }
    let inner = word.split_once('[').map_or("", |(_, w)| w.split(']').next().unwrap_or(""));
    let terms: Option<Vec<bool>> = inner.split("||").map(|any| any.split("&&").map(term).collect::<Option<Vec<_>>>().map(|all| !all.contains(&false))).collect();
    terms.is_some_and(|t| t.contains(&true))
}

fn parse_block(lx: &mut Lexer, depth: usize) -> Vec<(String, KvValue)> {
    let mut out = Vec::new();
    if depth > 64 {
        return out;
    }
    loop {
        // As on stock, an empty name ends the block, and a name without a value holds an empty block.
        let key = match lx.next() {
            Some(Tok::Str(s)) if s.is_empty() => return out,
            Some(Tok::Str(s) | Tok::Cond(s)) => s,
            Some(Tok::Equal) => "=".to_string(),
            Some(Tok::Open) => "{".to_string(),
            Some(Tok::Close) | None => return out,
        };
        let mut value = lx.next();
        if value == Some(Tok::Equal) {
            value = lx.next();
        }
        let mut wanted = true;
        if let Some(Tok::Cond(c)) = &value {
            wanted = condition(c);
            value = lx.next();
        }
        let v = match value {
            Some(Tok::Str(v) | Tok::Cond(v)) => {
                let save = lx.p;
                match lx.next() {
                    Some(Tok::Cond(c)) => wanted &= condition(&c),
                    _ => lx.p = save,
                }
                KvValue::Str(v)
            }
            Some(Tok::Equal) => KvValue::Str("=".to_string()),
            Some(Tok::Open) => KvValue::Block(parse_block(lx, depth + 1)),
            Some(Tok::Close) | None => {
                out.push((key, KvValue::Block(Vec::new())));
                return out;
            }
        };
        if wanted {
            out.push((key, v));
        }
    }
}

pub fn parse(text: &str, escapes: bool) -> Option<(String, KvValue)> {
    let mut lx = Lexer { s: text.as_bytes(), p: 0, escapes };
    let name = loop {
        match lx.next()? {
            Tok::Str(s) if s.eq_ignore_ascii_case("#include") || s.eq_ignore_ascii_case("#base") => drop(lx.next()),
            Tok::Str(s) | Tok::Cond(s) => break s,
            _ => return None,
        }
    };
    let mut value = lx.next()?;
    if let Tok::Cond(c) = &value {
        if !condition(c) {
            return None;
        }
        value = lx.next()?;
    }
    match value {
        Tok::Open => Some((name, KvValue::Block(parse_block(&mut lx, 1)))),
        Tok::Str(v) | Tok::Cond(v) => Some((name, KvValue::Str(v))),
        Tok::Equal | Tok::Close => None,
    }
}
