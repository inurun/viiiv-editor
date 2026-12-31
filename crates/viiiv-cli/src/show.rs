use std::fmt::Write;

use serde_json::Value;

/// For a person. Programs use `--json`.
pub(crate) fn show(answer: &Value, language: &str) -> String {
    let mut out = String::new();
    match answer.get("rows").and_then(Value::as_array) {
        Some(rows) if rows.iter().all(Value::is_object) => {
            for row in rows {
                show_row(&mut out, row);
            }
        }
        _ => show_value(&mut out, answer, language, 0),
    }
    out
}

/// The answer to `text`, exactly as `apply` takes it.
pub(crate) fn script_text(answer: &Value, language: &str) -> Option<String> {
    in_one_line(answer.get("text")?, language)
}

fn show_row(out: &mut String, row: &Value) {
    let text = row["text"].as_str().unwrap_or_default();
    let mark = if row["kind"] == "section" { "# " } else { "" };
    let time = |end: &str| row["time"][end].as_u64();
    let time = match (time("startMs"), time("endMs")) {
        (None, None) => String::new(),
        (start, end) => {
            let show = |ms: Option<u64>| ms.map(|ms| ms.to_string()).unwrap_or_default();
            format!("\t{}-{}", show(start), show(end))
        }
    };
    let _ = writeln!(out, "{}\t{mark}{text}{time}", row["id"]);
    if let Some(ext) = row["ext"].as_object() {
        for (ns, value) in ext {
            let _ = writeln!(out, "\t{ns}: {value}");
        }
    }
}

/// What a value says in one line. Nothing if it needs more.
fn in_one_line(value: &Value, language: &str) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Object(texts) => {
            // A text of the Host in all of its languages.
            let is_text = texts.contains_key("en") && texts.values().all(Value::is_string);
            let text = texts.get(language).or_else(|| texts.get("en"));
            text.filter(|_| is_text)?.as_str().map(str::to_owned)
        }
        Value::Array(items) => {
            let items = items.iter().map(|item| match item {
                Value::Object(_) | Value::Array(_) => None,
                item => in_one_line(item, language),
            });
            let items: Option<Vec<_>> = items.collect();
            items.map(|items| items.join(", "))
        }
        Value::Null => Some("-".to_owned()),
        value => Some(value.to_string()),
    }
}

fn show_value(out: &mut String, value: &Value, language: &str, depth: usize) {
    let indent = "  ".repeat(depth);
    if let Some(line) = in_one_line(value, language) {
        let _ = writeln!(out, "{indent}{line}");
        return;
    }
    match value {
        Value::Object(fields) => {
            for (name, value) in fields {
                if let Some(line) = in_one_line(value, language) {
                    let _ = writeln!(out, "{indent}{name}: {line}");
                } else {
                    let _ = writeln!(out, "{indent}{name}:");
                    show_value(out, value, language, depth + 1);
                }
            }
        }
        Value::Array(items) => {
            for (at, item) in items.iter().enumerate() {
                if at > 0 {
                    out.push('\n');
                }
                show_value(out, item, language, depth);
            }
        }
        _ => {}
    }
}
