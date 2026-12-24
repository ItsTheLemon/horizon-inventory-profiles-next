//! `IndentedDataFileParser`

use crate::log;

pub struct Data {
    pub line: i32,
    pub raw: String,
    pub text: String,
    pub sub: Vec<Data>,
}
impl Data {
    /// It and all below: line number, text as written
    pub fn lines(&self) -> Vec<(i32, String)> {
        let mut out = vec![(self.line, self.raw.clone())];
        out.extend(self.sub.iter().flat_map(Data::lines));
        out
    }
}
fn indented(s: &str) -> bool {
    s.starts_with(char::is_whitespace)
}
pub fn parse<'a>(lines: impl Iterator<Item = &'a str>, file: &str) -> Vec<Data> {
    let mut errors: Vec<(i32, String)> = Vec::new();
    let kept = lines.enumerate().filter(|(_, l)| !l.trim().is_empty() && !l.trim_start().starts_with("//"));
    let mut all: Vec<Data> = kept.map(|(i, l)| Data { line: i as i32 + 1, raw: l.to_owned(), text: l.to_owned(), sub: Vec::new() }).collect();
    let bad = all.iter().take_while(|d| indented(&d.text)).count();
    errors.extend(all.drain(..bad).map(|d| (d.line, "unexpected indent".to_owned())));
    let out = deepen(all, &mut errors);
    errors.sort_by_key(|(line, _)| *line);
    for (line, what) in errors {
        log::warn(format_args!("Indent Error while parsing {file}: {what} at line {line}"));
    }
    out
}
fn deepen(all: Vec<Data>, errors: &mut Vec<(i32, String)>) -> Vec<Data> {
    let Some(first) = all.first() else { return all };
    let indent = first.text[..first.text.len() - first.text.trim_start().len()].to_owned();
    let mut out: Vec<Data> = Vec::new();
    for mut data in all {
        let Some(text) = data.text.strip_prefix(&indent) else {
            errors.push((data.line, "indent mismatch".to_owned()));
            continue;
        };
        data.text = text.to_owned();
        match out.last_mut() {
            Some(last) if indented(&data.text) => last.sub.push(data),
            _ => out.push(data),
        }
    }
    for data in &mut out {
        data.sub = deepen(std::mem::take(&mut data.sub), errors);
    }
    out
}
