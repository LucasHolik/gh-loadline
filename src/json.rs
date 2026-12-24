//! Writes the JSON that commands print with `--json` (D-020).

use std::fmt::{self, Write};

use crate::text::is_unsafe;

/// Raised only if a field or kind is removed or changes meaning.
const VERSION: usize = 1;

/// A JSON value. Displays as JSON on one line, with every character that could
/// alter a terminal escaped, which makes no difference to a parser.
pub enum Value {
    Text(String),
    Number(usize),
    List(Vec<Value>),
    Object(Fields),
}

/// The fields of an object, in the order to write them. One that does not apply
/// is left out, so nothing is ever `null`.
pub type Fields = Vec<(&'static str, Value)>;

/// The one object that a command prints: the version of the format, the status,
/// and then the command's own fields.
pub fn document(status: &str, fields: Fields) -> Value {
    let mut all = vec![
        ("version", Value::Number(VERSION)),
        ("status", Value::from(status)),
    ];
    all.extend(fields);
    Value::Object(all)
}

impl From<&str> for Value {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(text) => write_text(f, text),
            Self::Number(number) => write!(f, "{number}"),
            Self::List(values) => {
                f.write_char('[')?;
                for (index, value) in values.iter().enumerate() {
                    if index > 0 {
                        f.write_char(',')?;
                    }
                    write!(f, "{value}")?;
                }
                f.write_char(']')
            }
            Self::Object(fields) => {
                f.write_char('{')?;
                for (index, (name, value)) in fields.iter().enumerate() {
                    if index > 0 {
                        f.write_char(',')?;
                    }
                    write_text(f, name)?;
                    write!(f, ":{value}")?;
                }
                f.write_char('}')
            }
        }
    }
}

fn write_text(f: &mut fmt::Formatter<'_>, text: &str) -> fmt::Result {
    f.write_char('"')?;
    for character in text.chars() {
        match character {
            '"' | '\\' => write!(f, "\\{character}")?,
            // JSON has only four digits for each, so a character that needs
            // more is written as two halves.
            _ if is_unsafe(character) => {
                for unit in character.encode_utf16(&mut [0; 2]) {
                    write!(f, "\\u{unit:04x}")?;
                }
            }
            _ => f.write_char(character)?,
        }
    }
    f.write_char('"')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_every_kind_of_value() {
        let value = Value::Object(vec![
            ("none", Value::List(Vec::new())),
            (
                "some",
                Value::List(vec![Value::Number(1), Value::from("a")]),
            ),
            ("inner", Value::Object(vec![("n", Value::Number(0))])),
        ]);
        assert_eq!(
            value.to_string(),
            r#"{"none":[],"some":[1,"a"],"inner":{"n":0}}"#
        );
    }

    /// E-006. An independent parser must read back exactly what went in.
    #[test]
    fn any_character_survives_and_none_can_alter_the_terminal() {
        let all: String = (char::MIN..=char::MAX).collect();
        let json = Value::from(all.as_str()).to_string();
        assert!(!json.contains(is_unsafe));
        assert_eq!(serde_json::from_str::<String>(&json).unwrap(), all);
        let some = Value::from("\"\\\n\u{1b}\u{7f}\u{9b}\u{2028}\u{202e}é🚢");
        let expected = r#""\"\\\u000a\u001b\u007f\u009b\u2028\u202eé🚢""#;
        assert_eq!(some.to_string(), expected);
    }
}
