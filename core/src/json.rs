//! Just enough JSON for session files.

#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    List(Vec<Json>),
    Map(Vec<(String, Json)>),
}

impl Json {
    pub fn get(&self, k: &str) -> Option<&Json> {
        match self {
            Json::Map(m) => m.iter().find(|x| x.0 == k).map(|x| &x.1),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn parse(s: &str) -> Option<Json> {
        let mut p = P { b: s.as_bytes(), i: 0 };
        let v = p.value(0)?;
        p.ws();
        (p.i == p.b.len()).then_some(v)
    }

    pub fn write(&self) -> String {
        match self {
            Json::Null => "null".into(),
            Json::Bool(b) => b.to_string(),
            Json::Num(n) => n.to_string(),
            Json::Str(s) => quote(s),
            Json::List(l) => format!("[{}]", l.iter().map(|x| x.write()).collect::<Vec<_>>().join(", ")),
            Json::Map(m) => {
                let v: Vec<String> = m.iter().map(|(k, v)| format!("{}: {}", quote(k), v.write())).collect();
                format!("{{{}}}", v.join(", "))
            }
        }
    }
}

fn quote(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o += "\\\"",
            '\\' => o += "\\\\",
            '\n' => o += "\\n",
            c if (c as u32) < 32 => o += &format!("\\u{:04x}", c as u32),
            c => o.push(c),
        }
    }
    o + "\""
}

struct P<'a> {
    b: &'a [u8],
    i: usize,
}

impl P<'_> {
    fn ws(&mut self) {
        while self.b.get(self.i).is_some_and(|c| c.is_ascii_whitespace()) {
            self.i += 1;
        }
    }
    fn eat(&mut self, s: &str) -> bool {
        self.ws();
        let hit = self.b[self.i..].starts_with(s.as_bytes());
        if hit {
            self.i += s.len();
        }
        hit
    }
    fn value(&mut self, depth: usize) -> Option<Json> {
        if depth > 64 {
            return None;
        }
        self.ws();
        match self.b.get(self.i)? {
            b'"' => self.string().map(Json::Str),
            b'[' => {
                self.i += 1;
                let mut v = Vec::new();
                if self.eat("]") {
                    return Some(Json::List(v));
                }
                loop {
                    v.push(self.value(depth + 1)?);
                    if self.eat("]") {
                        return Some(Json::List(v));
                    }
                    if !self.eat(",") {
                        return None;
                    }
                }
            }
            b'{' => {
                self.i += 1;
                let mut v = Vec::new();
                if self.eat("}") {
                    return Some(Json::Map(v));
                }
                loop {
                    self.ws();
                    let k = self.string()?;
                    if !self.eat(":") {
                        return None;
                    }
                    v.push((k, self.value(depth + 1)?));
                    if self.eat("}") {
                        return Some(Json::Map(v));
                    }
                    if !self.eat(",") {
                        return None;
                    }
                }
            }
            _ if self.eat("null") => Some(Json::Null),
            _ if self.eat("true") => Some(Json::Bool(true)),
            _ if self.eat("false") => Some(Json::Bool(false)),
            _ => {
                let st = self.i;
                while self.b.get(self.i).is_some_and(|c| c.is_ascii_digit() || b"+-.eE".contains(c)) {
                    self.i += 1;
                }
                std::str::from_utf8(&self.b[st..self.i]).ok()?.parse().ok().map(Json::Num)
            }
        }
    }
    fn hex4(&mut self) -> Option<u32> {
        let h = std::str::from_utf8(self.b.get(self.i..self.i + 4)?).ok()?;
        self.i += 4;
        u32::from_str_radix(h, 16).ok()
    }
    fn string(&mut self) -> Option<String> {
        if self.b.get(self.i) != Some(&b'"') {
            return None;
        }
        self.i += 1;
        let mut out = Vec::new();
        loop {
            let c = *self.b.get(self.i)?;
            self.i += 1;
            match c {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => {
                    let e = *self.b.get(self.i)?;
                    self.i += 1;
                    let ch = match e {
                        b'n' => '\n',
                        b't' => '\t',
                        b'r' => '\r',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'u' => {
                            let mut x = self.hex4()?;
                            if (0xd800..0xdc00).contains(&x) && self.b[self.i..].starts_with(b"\\u") {
                                self.i += 2;
                                x = 0x10000 + ((x - 0xd800) << 10) + (self.hex4()?.wrapping_sub(0xdc00) & 0x3ff);
                            }
                            char::from_u32(x).unwrap_or('\u{fffd}')
                        }
                        e => e as char,
                    };
                    out.extend(ch.to_string().bytes());
                }
                c => out.push(c),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let s = r#"{"args": ["-f", "a\\b.f"], "forced": {"X": null, "Y": "1"}, "n": -2.5, "u": "\u00e9"}"#;
        let j = Json::parse(s).unwrap();
        assert_eq!(j.get("u").unwrap().as_str(), Some("é"));
        assert_eq!(Json::parse(&j.write()), Some(j));
        assert_eq!(Json::parse("[1,"), None);
    }
}
