//! The subset of cakephp/validation the app uses, with its semantics: presence → emptiness → every
//! rule in order, errors as `field => [messages]` (ValidationException's output format).

use crate::php;
use crate::web::{AppError, Errors};
use regex::Regex;
use serde_json::{Map, Value, json};
use std::sync::LazyLock;

type Rule<'a> = Box<dyn Fn(&Value, &Map<String, Value>) -> bool + Send + 'a>;

#[derive(Default)]
struct Field<'a> {
    name: String,
    required: bool,
    presence_msg: Option<String>,
    allow_empty: bool,
    empty_string_is_empty: bool,
    empty_msg: Option<String>,
    rules: Vec<(Rule<'a>, String, bool)>,
}

#[derive(Default)]
pub struct Validator<'a> {
    fields: Vec<Field<'a>>,
}

static EMAIL: LazyLock<Regex> = LazyLock::new(|| {
    let host = r"(?:[_\p{L}0-9][-_\p{L}0-9]*\.)*(?:[\p{L}0-9][-\p{L}0-9]{0,62})\.(?:(?:[a-z]{2}\.)?[a-z]{2,})";
    Regex::new(&format!(r"(?i)^[\p{{L}}0-9!#$%&'*+/=?^_`{{|}}~-]+(?:\.[\p{{L}}0-9!#$%&'*+/=?^_`{{|}}~-]+)*@{host}$")).unwrap()
});

fn is_scalar(v: &Value) -> bool {
    matches!(v, Value::String(_) | Value::Number(_) | Value::Bool(_))
}

fn len(v: &Value) -> usize {
    php::to_str(v).chars().count()
}

impl<'a> Validator<'a> {
    pub fn new() -> Self {
        Self::default()
    }

    fn field(&mut self, name: &str) -> &mut Field<'a> {
        if let Some(i) = self.fields.iter().position(|f| f.name == name) {
            return &mut self.fields[i];
        }
        self.fields.push(Field { name: name.into(), ..Default::default() });
        self.fields.last_mut().unwrap()
    }

    pub fn require_presence(&mut self, name: &str, required: bool, msg: Option<String>) -> &mut Self {
        let f = self.field(name);
        f.required = required;
        if msg.is_some() {
            f.presence_msg = msg;
        }
        self
    }

    pub fn not_empty_string(&mut self, name: &str, msg: String) -> &mut Self {
        let f = self.field(name);
        (f.allow_empty, f.empty_string_is_empty, f.empty_msg) = (false, true, Some(msg));
        self
    }

    /// `allowEmptyString` / `allowEmptyDate` (the app sends dates as strings).
    pub fn allow_empty_string(&mut self, name: &str) -> &mut Self {
        let f = self.field(name);
        (f.allow_empty, f.empty_string_is_empty) = (true, true);
        self
    }

    pub fn rule(&mut self, name: &str, msg: String, rule: impl Fn(&Value, &Map<String, Value>) -> bool + Send + 'a) -> &mut Self {
        self.field(name).rules.push((Box::new(rule), msg, false));
        self
    }

    /// A rule with `'last' => true`: when it fails, the field's later rules don't run.
    pub fn rule_last(&mut self, name: &str, msg: String, rule: impl Fn(&Value, &Map<String, Value>) -> bool + Send + 'a) -> &mut Self {
        self.field(name).rules.push((Box::new(rule), msg, true));
        self
    }

    pub fn min_length(&mut self, name: &str, min: usize, msg: String) -> &mut Self {
        self.rule(name, msg, move |v, _| is_scalar(v) && len(v) >= min)
    }

    pub fn max_length(&mut self, name: &str, max: usize, msg: String) -> &mut Self {
        self.rule(name, msg, move |v, _| is_scalar(v) && len(v) <= max)
    }

    pub fn email(&mut self, name: &str, msg: String) -> &mut Self {
        self.rule(name, msg, |v, _| v.as_str().is_some_and(|s| EMAIL.is_match(s)))
    }

    pub fn numeric(&mut self, name: &str, msg: String) -> &mut Self {
        self.rule(name, msg, |v, _| php::is_numeric(v))
    }

    pub fn in_list(&mut self, name: &str, list: &'a [&'a str], msg: String) -> &mut Self {
        self.rule(name, msg, move |v, _| is_scalar(v) && list.contains(&php::to_str(v).as_str()))
    }

    pub fn validate(&self, data: &Map<String, Value>) -> Errors {
        let mut errors = Errors::new();
        for f in &self.fields {
            let Some(value) = data.get(&f.name) else {
                if f.required {
                    errors.insert(f.name.clone(), json!([f.presence_msg.as_deref().unwrap_or("This field is required")]));
                }
                continue;
            };
            let is_empty = value.is_null() || (f.empty_string_is_empty && value.as_str() == Some(""));
            if is_empty {
                if !f.allow_empty {
                    let msg = f.empty_msg.as_deref().unwrap_or("This field cannot be left empty");
                    errors.insert(f.name.clone(), json!([msg]));
                }
                continue;
            }
            let mut failed: Vec<&str> = vec![];
            for (rule, msg, last) in &f.rules {
                if !rule(value, data) {
                    failed.push(msg);
                    if *last {
                        break;
                    }
                }
            }
            if !failed.is_empty() {
                errors.insert(f.name.clone(), json!(failed));
            }
        }
        errors
    }

    /// `validate()` and throw a ValidationException on errors.
    pub fn check(&self, data: &Map<String, Value>) -> Result<(), AppError> {
        let errors = self.validate(data);
        if errors.is_empty() { Ok(()) } else { Err(AppError::Validation(errors)) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cake_semantics() {
        let mut v = Validator::new();
        v.require_presence("email", true, Some("Field is required".into()))
            .email("email", "Invalid email".into())
            .require_presence("password", true, None)
            .not_empty_string("password", "Invalid password".into())
            .min_length("password", 3, "Min 3".into())
            .max_length("password", 5, "Max 5".into())
            .min_length("name", 2, "Min 2".into());
        let data = |v: Value| v.as_object().unwrap().clone();
        assert_eq!(
            Value::Object(v.validate(&data(json!({"password": ""})))),
            json!({"email": ["Field is required"], "password": ["Invalid password"]})
        );
        assert_eq!(Value::Object(v.validate(&data(json!({"email": "a@b.ch", "password": "x", "name": null})))), json!({
            "password": ["Min 3"], "name": ["This field cannot be left empty"]
        }));
        assert!(v.validate(&data(json!({"email": "Ä@b.ch", "password": "abc"}))).is_empty());
        assert!(!v.validate(&data(json!({"email": "a@b", "password": "abc"}))).is_empty());
    }
}
