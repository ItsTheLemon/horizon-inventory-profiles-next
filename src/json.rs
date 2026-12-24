//! `kotlinx.serialization`'s `JsonElement`, with the pretty printer the config files are written with.

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    /// As written
    Number(String),
    Text(String),
    Array(Vec<Json>),
    /// In insertion order
    Object(Vec<(String, Json)>),
}

impl Json {
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(o) => o.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn object(&self) -> Option<&[(String, Json)]> {
        if let Json::Object(o) = self { Some(o) } else { None }
    }
    pub fn array(&self) -> Option<&[Json]> {
        if let Json::Array(a) = self { Some(a) } else { None }
    }
    /// `jsonPrimitive.content`
    pub fn content(&self) -> Option<String> {
        match self {
            Json::Null => Some("null".into()),
            Json::Bool(b) => Some(b.to_string()),
            Json::Number(s) | Json::Text(s) => Some(s.clone()),
            _ => None,
        }
    }
    pub fn int(&self) -> Option<i64> {
        self.content()?.parse().ok()
    }
    pub fn bool(&self) -> Option<bool> {
        match self.content()?.to_lowercase().as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        }
    }

    pub fn parse(text: &str) -> Result<Json, String> {
        let mut p = Parser { s: text.as_bytes(), i: 0 };
        let v = p.value()?;
        p.space();
        if p.i < p.s.len() { Err(format!("Unexpected text at offset {}", p.i)) } else { Ok(v) }
    }

    /// `Json { prettyPrint = true; prettyPrintIndent = indent }`
    pub fn pretty(&self, indent: &str) -> String {
        let mut out = String::new();
        self.write(&mut out, indent, 0);
        out
    }
    fn write(&self, out: &mut String, indent: &str, depth: usize) {
        let line = |out: &mut String, depth: usize| {
            out.push('\n');
            out.push_str(&indent.repeat(depth));
        };
        match self {
            Json::Text(s) => quote(out, s),
            Json::Array(a) => {
                out.push('[');
                for (i, v) in a.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    line(out, depth + 1);
                    v.write(out, indent, depth + 1);
                }
                line(out, depth);
                out.push(']');
            }
            Json::Object(o) => {
                out.push('{');
                for (i, (k, v)) in o.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    line(out, depth + 1);
                    quote(out, k);
                    out.push_str(": ");
                    v.write(out, indent, depth + 1);
                }
                line(out, depth);
                out.push('}');
            }
            other => out.push_str(&other.content().unwrap_or_default()),
        }
    }
}

fn quote(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}
impl Parser<'_> {
    fn space(&mut self) {
        while self.s.get(self.i).is_some_and(u8::is_ascii_whitespace) {
            self.i += 1;
        }
    }
    fn error<T>(&self, what: &str) -> Result<T, String> {
        Err(format!("Expected {what} at offset {}", self.i))
    }
    fn eat(&mut self, c: u8) -> bool {
        self.space();
        let ok = self.s.get(self.i) == Some(&c);
        self.i += usize::from(ok);
        ok
    }
    fn value(&mut self) -> Result<Json, String> {
        self.space();
        match self.s.get(self.i) {
            Some(b'{') => {
                self.i += 1;
                let mut o: Vec<(String, Json)> = Vec::new();
                if self.eat(b'}') {
                    return Ok(Json::Object(o));
                }
                loop {
                    self.space();
                    let k = self.string()?;
                    if !self.eat(b':') {
                        return self.error("':'");
                    }
                    let v = self.value()?;
                    match o.iter_mut().find(|(old, _)| *old == k) {
                        Some(old) => old.1 = v,
                        None => o.push((k, v)),
                    }
                    if self.eat(b'}') {
                        return Ok(Json::Object(o));
                    }
                    if !self.eat(b',') {
                        return self.error("',' or '}'");
                    }
                }
            }
            Some(b'[') => {
                self.i += 1;
                let mut a = Vec::new();
                if self.eat(b']') {
                    return Ok(Json::Array(a));
                }
                loop {
                    a.push(self.value()?);
                    if self.eat(b']') {
                        return Ok(Json::Array(a));
                    }
                    if !self.eat(b',') {
                        return self.error("',' or ']'");
                    }
                }
            }
            Some(b'"') => Ok(Json::Text(self.string()?)),
            _ => {
                let from = self.i;
                while self.s.get(self.i).is_some_and(|c| c.is_ascii_alphanumeric() || b"+-.".contains(c)) {
                    self.i += 1;
                }
                let word = std::str::from_utf8(&self.s[from..self.i]).unwrap_or("");
                match word {
                    "null" => Ok(Json::Null),
                    "true" | "false" => Ok(Json::Bool(word == "true")),
                    w if w.parse::<f64>().is_ok() => Ok(Json::Number(w.to_owned())),
                    _ => self.error("a value"),
                }
            }
        }
    }
    fn hex(&mut self) -> Result<u16, String> {
        let digits = self.s.get(self.i..self.i + 4).and_then(|h| std::str::from_utf8(h).ok());
        let Some(v) = digits.and_then(|h| u16::from_str_radix(h, 16).ok()) else { return self.error("four hex digits") };
        self.i += 4;
        Ok(v)
    }
    fn string(&mut self) -> Result<String, String> {
        if self.s.get(self.i) != Some(&b'"') {
            return self.error("a string");
        }
        self.i += 1;
        let mut out = Vec::new();
        loop {
            let Some(&c) = self.s.get(self.i) else { return self.error("the end of a string") };
            self.i += 1;
            match c {
                b'"' => return Ok(String::from_utf8_lossy(&out).into_owned()),
                b'\\' => {
                    let Some(&e) = self.s.get(self.i) else { return self.error("an escape") };
                    self.i += 1;
                    let c = match e {
                        b'n' => '\n',
                        b't' => '\t',
                        b'r' => '\r',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'u' => {
                            let mut units = vec![self.hex()?];
                            if (0xD800..0xDC00).contains(&units[0]) && self.s[self.i..].starts_with(b"\\u") {
                                self.i += 2;
                                units.push(self.hex()?);
                            }
                            out.extend(String::from_utf16_lossy(&units).bytes());
                            continue;
                        }
                        c => c as char,
                    };
                    out.extend(c.to_string().bytes());
                }
                c => out.push(c),
            }
        }
    }
}
