//! A minimal reader for XML property lists, enough for the output of `diskutil ... -plist` (F-SDK-9981).
//! In-house on purpose (house rule: no dependency for a small job). Reads dict, array, string, integer, real,
//! true, false, data and date; unknown tags are kept as strings. It never panics: bad input is an Err.

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Dict(Vec<(String, Value)>),
    Array(Vec<Value>),
    Str(String),
    Int(i64),
    Real(f64),
    Bool(bool),
    Other(String),
}

impl Value {
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Dict(d) => d.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn str(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }
    pub fn bool(&self, key: &str) -> Option<bool> {
        match self.get(key)? {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }
    pub fn int(&self, key: &str) -> Option<u64> {
        match self.get(key)? {
            Value::Int(i) => u64::try_from(*i).ok(),
            Value::Real(r) if *r >= 0.0 => Some(*r as u64),
            _ => None,
        }
    }
    pub fn array(&self, key: &str) -> &[Value] {
        match self.get(key) {
            Some(Value::Array(a)) => a,
            _ => &[],
        }
    }
}

enum Tok {
    Open(String),
    Close(String),
    Empty(String),
    Text(String),
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(j) = rest.find(';') else { break };
        let ent = &rest[1..j];
        match ent {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            _ => {
                let code = ent.strip_prefix("#x").and_then(|h| u32::from_str_radix(h, 16).ok()).or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()));
                match code.and_then(char::from_u32) {
                    Some(c) => out.push(c),
                    None => out.push_str(&rest[..=j]),
                }
            }
        }
        rest = &rest[j + 1..];
    }
    out.push_str(rest);
    out
}

fn tokens(src: &str) -> Result<Vec<Tok>, String> {
    let mut v = Vec::new();
    let mut rest = src;
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix("<!--") {
            rest = &r[r.find("-->").ok_or("unterminated comment")? + 3..];
        } else if let Some(r) = rest.strip_prefix("<?") {
            rest = &r[r.find("?>").ok_or("unterminated declaration")? + 2..];
        } else if let Some(r) = rest.strip_prefix("<!") {
            rest = &r[r.find('>').ok_or("unterminated doctype")? + 1..];
        } else if let Some(r) = rest.strip_prefix('<') {
            let end = r.find('>').ok_or("unterminated tag")?;
            let body = r[..end].trim();
            rest = &r[end + 1..];
            if let Some(n) = body.strip_prefix('/') {
                v.push(Tok::Close(n.trim().to_string()));
            } else if let Some(n) = body.strip_suffix('/') {
                v.push(Tok::Empty(n.split_whitespace().next().unwrap_or("").to_string()));
            } else {
                v.push(Tok::Open(body.split_whitespace().next().unwrap_or("").to_string()));
            }
        } else {
            let end = rest.find('<').unwrap_or(rest.len());
            let t = &rest[..end];
            if !t.trim().is_empty() {
                v.push(Tok::Text(unescape(t)));
            }
            rest = &rest[end..];
        }
    }
    Ok(v)
}

fn value(t: &[Tok], i: &mut usize, depth: usize) -> Result<Value, String> {
    if depth > 32 {
        return Err("plist nested too deeply".into());
    }
    let tok = t.get(*i).ok_or("plist ends too early")?;
    *i += 1;
    match tok {
        Tok::Empty(n) => match n.as_str() {
            "true" => Ok(Value::Bool(true)),
            "false" => Ok(Value::Bool(false)),
            "dict" => Ok(Value::Dict(vec![])),
            "array" => Ok(Value::Array(vec![])),
            "string" | "data" | "date" => Ok(Value::Str(String::new())),
            other => Ok(Value::Other(other.to_string())),
        },
        Tok::Open(n) if n == "dict" => {
            let mut d = Vec::new();
            loop {
                match t.get(*i).ok_or("dict is not closed")? {
                    Tok::Close(c) if c == "dict" => {
                        *i += 1;
                        return Ok(Value::Dict(d));
                    }
                    Tok::Open(k) if k == "key" => {
                        *i += 1;
                        let mut key = String::new();
                        if let Some(Tok::Text(s)) = t.get(*i) {
                            key = s.clone();
                            *i += 1;
                        }
                        match t.get(*i) {
                            Some(Tok::Close(c)) if c == "key" => *i += 1,
                            _ => return Err("key is not closed".into()),
                        }
                        d.push((key, value(t, i, depth + 1)?));
                    }
                    Tok::Empty(k) if k == "key" => {
                        *i += 1;
                        d.push((String::new(), value(t, i, depth + 1)?));
                    }
                    _ => return Err("expected a key inside a dict".into()),
                }
            }
        }
        Tok::Open(n) if n == "array" => {
            let mut a = Vec::new();
            loop {
                if matches!(t.get(*i).ok_or("array is not closed")?, Tok::Close(c) if c == "array") {
                    *i += 1;
                    return Ok(Value::Array(a));
                }
                a.push(value(t, i, depth + 1)?);
            }
        }
        Tok::Open(n) => {
            let mut text = String::new();
            if let Some(Tok::Text(s)) = t.get(*i) {
                text = s.clone();
                *i += 1;
            }
            match t.get(*i) {
                Some(Tok::Close(c)) if c == n => *i += 1,
                _ => return Err(format!("<{n}> is not closed")),
            }
            Ok(match n.as_str() {
                "string" => Value::Str(text),
                "integer" => Value::Int(text.trim().parse().map_err(|_| format!("bad integer {text}"))?),
                "real" => Value::Real(text.trim().parse().map_err(|_| format!("bad real {text}"))?),
                _ => Value::Other(text),
            })
        }
        _ => Err("unexpected text or closing tag in the plist".into()),
    }
}

/// Parse the top value of an XML plist.
pub fn parse(src: &str) -> Result<Value, String> {
    let t = tokens(src)?;
    let mut i = 0;
    while matches!(t.get(i), Some(Tok::Open(n)) if n == "plist") {
        i += 1;
    }
    value(&t, &mut i, 0)
}
