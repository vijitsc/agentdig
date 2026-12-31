//! Finds likely passwords and keys, so they can be left out of what leaves
//! AgentDig. It goes by known formats and by names such as `password`, so it
//! can miss some and hide things that aren't secret.

use std::{ops::Range, sync::LazyLock};

use regex::{Captures, Regex};

use crate::{
    export::Document,
    transcript::{Item, ToolDetails},
};

const HIDDEN: &str = "[hidden]";

/// Shorter ones, or plain words, would be hidden in unrelated places.
const MIN_KNOWN: usize = 8;

type Check = fn(&Captures) -> Option<Range<usize>>;

static RULES: LazyLock<Vec<(Regex, Check)>> = LazyLock::new(|| {
    let rule = |pattern: &str, check: Check| {
        // `\w` always stands inside brackets here. Letters of every alphabet
        // would make the longer patterns too big.
        let pattern = pattern.replace(r"\w", "A-Za-z0-9_");
        (Regex::new(&pattern).expect("valid"), check)
    };
    let whole: Check = |c| Some(c.get(0)?.range());
    let first: Check = |c| Some(c.get(1)?.range());
    vec![
        rule(
            r"-----BEGIN [A-Z ]*PRIVATE KEY-----(?:(?:[^-]|-[^-])*?-----END [A-Z ]*PRIVATE KEY-----|(?:(?:\s|\\[rn])*[A-Za-z0-9+/=]{16,})+)",
            whole,
        ),
        rule(
            r"\b(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[\w]{40,}|glpat-[\w-]{20,}|xox[abeoprs]-[\w-]{10,}|xapp-[\w-]{20,}|(?:AKIA|ASIA)[A-Z0-9]{16}\b|AIza[\w-]{35}|ya29\.[\w-]{20,}|GOCSPX-[\w-]{20,}|npm_[A-Za-z0-9]{36}|pypi-[\w-]{40,}|hf_[A-Za-z0-9]{30,}|[sr]k_(?:live|test)_[A-Za-z0-9]{16,}|whsec_[\w+/=]{20,}|SG\.[\w-]{16,}\.[\w-]{16,}|dop_v1_[a-f0-9]{40,}|eyJ[\w-]{10,}\.eyJ[\w-]{10,}\.[\w-]{10,}|\d{8,10}:AA[\w-]{33})",
            whole,
        ),
        // Also the start of names such as `sk-toggle-container`.
        rule(r"\bsk-[\w-]{20,}", |c| looks_random(&c[0]).then(|| c.get(0).map(|m| m.range()))?),
        // Cut off at the end of a shortened text.
        rule(
            r"\b(?:gh[pousr]_|github_pat_|glpat-|xox[abeoprs]-|AKIA|AIza|sk-ant-|sk-proj-|npm_|hf_|[sr]k_live_|eyJ)[\w.-]*…$",
            whole,
        ),
        rule(r#"\b[A-Za-z][A-Za-z0-9+.-]*://[^\s/:@"'<>`]*:([^\s/@"'<>`]+)@"#, |c| {
            let value = c.get(1)?;
            (!is_placeholder(value.as_str())).then(|| value.range())
        }),
        rule(r"(?i)\b(?:bearer|basic)\s+([\w.~+/-]{16,}=*)", |c| {
            let value = c.get(1)?;
            looks_random(value.as_str()).then(|| value.range())
        }),
        rule(
            r#"(?i)(password|passwd|passphrase|passcode|pwd|[_-]pass|secret|(?:api|access|account|private|encryption|signing)[_-]?key|token)(?:[_-]?(?:key|value|id))?["'\\*]{0,4}\s{0,3}(:=|=>|={1,3}|:)[\s*]{0,4}(?:\\?"([^"\r\n\\]+)|\\?'([^'\r\n\\]+)|`([^`\r\n]+)|([^\s"'`,;]+))"#,
            |c| {
                let quoted = c.get(3).or(c.get(4)).or(c.get(5));
                let value = trimmed(quoted.or(c.get(6))?);
                let is_shell = &c[2] == "=" && c[1].chars().all(|c| !c.is_lowercase());
                is_secret(&c[1], part(c, &value), quoted.is_some(), is_shell).then_some(value)
            },
        ),
        // `strcpy(config.password, "…")` and `#define WIFI_PASSWORD "…"`
        rule(
            r#"(?i)(?:(?:password|passwd|passphrase|_pass|_psk)\)?\s{0,2},\s{0,2}|#define\s+[\w]*(?:PASS|PASSWD|PASSWORD|PSK|SECRET|API_?KEY|TOKEN)\s+)\\?"([^"\s\\]+)"#,
            |c| {
                let value = trimmed(c.get(1)?);
                let text = part(c, &value);
                let is_word = text.chars().all(|c| c.is_lowercase() || "_-".contains(c));
                (!is_word && is_secret("password", text, true, false)).then_some(value)
            },
        ),
        rule(r"(?i)<(?:password|passwd|secret|token|api[_-]?key)>([^<\s]{4,})</", first),
        rule(
            r#"(?i)(?:--(password|passwd|token|api-key|secret)[ =]|\b(sshpass) -p ?)["']?([^\s"'`,;]+)"#,
            |c| {
                let value = trimmed(c.get(3)?);
                let name = c.get(1).or(c.get(2))?.as_str().to_lowercase();
                let name = if name == "sshpass" { "password" } else { &name };
                is_secret(name, part(c, &value), false, false).then_some(value)
            },
        ),
        rule(r#"\bcurl\b[^\n|]*? (?:-u|--user)[ =]?["']?[^\s:"']+:([^\s"']+)"#, |c| {
            let value = c.get(1)?;
            (!is_placeholder(value.as_str())).then(|| value.range())
        }),
        rule(r#"(?i)\b(?:password|passcode|passphrase|pwd) (?:is|was) ["'`]?([^\s"'`]+)"#, |c| {
            let value = trimmed(c.get(1)?);
            is_secret("password", part(c, &value), false, false).then_some(value)
        }),
    ]
});

/// The text at `range`, which is inside the match.
fn part<'a>(captures: &'a Captures, range: &Range<usize>) -> &'a str {
    let start = captures.get(0).map_or(0, |m| m.start());
    &captures[0][range.start - start..range.end - start]
}

/// Without punctuation that belongs to the sentence or code around it.
fn trimmed(value: regex::Match) -> Range<usize> {
    let text = value.as_str().trim_end_matches(['.', ',', ';', ':', ')', ']', '}', '*', '…', '\\']);
    value.start()..value.start() + text.len()
}

fn is_secret(name: &str, value: &str, quoted: bool, shell: bool) -> bool {
    let length = value.chars().count();
    if !(4..=300).contains(&length) || value.contains(char::is_whitespace) || is_placeholder(value) {
        return false;
    }
    let name = name.to_lowercase();
    // Counts and limits are called tokens too, and so are parts of programs.
    if !name.contains("pass") && name != "pwd" {
        return looks_random(value) || (quoted && name != "token" && length >= 8 && has_digit(value));
    }
    let is_path = value.starts_with(['/', '\\', '.', '~']) || value[1..].starts_with(":\\");
    let is_code = value.contains(['(', ')', '{', '}', '<', '>', '[', ']', '|']) || value.contains("::");
    let is_address = value.starts_with("0x");
    quoted || (!is_path && !is_code && !is_address && (shell || has_digit(value)))
}

/// What stands for a secret in documentation, templates and code.
fn is_placeholder(value: &str) -> bool {
    const WORDS: [&str; 24] = [
        "password", "passwd", "pwd", "pass", "passphrase", "secret", "token", "string", "text", "str",
        "null", "none", "nil", "true", "false", "undefined", "required", "optional", "hidden",
        "redacted", "removed", "value", "default", "bool",
    ];
    let lower = value.to_lowercase();
    let first = value.chars().next();
    value.starts_with(['<', '$', '%', '{', '[', '&'])
        || value.chars().all(|c| Some(c) == first || !c.is_alphanumeric())
        // The name of a secret rather than the secret.
        || ["_password", "-password", "_passkey", "_token", "_key"].iter().any(|e| lower.ends_with(e))
        || lower.contains("your")
        || lower.contains("example")
        || value.contains("${")
        || WORDS.contains(&lower.as_str())
}

fn has_digit(value: &str) -> bool {
    value.contains(|c: char| c.is_ascii_digit())
}

/// Long, and of mixed characters without the shape of code or a path.
fn looks_random(value: &str) -> bool {
    let count = |test: fn(&char) -> bool| value.chars().filter(test).count();
    let is_plain = value.chars().all(|c| c.is_ascii_alphanumeric() || "_-.~+/=".contains(c));
    // Words joined by separators have few digits, and those are together.
    let runs = value.split(|c: char| !c.is_ascii_digit()).filter(|run| !run.is_empty()).count();
    is_plain && value.len() >= 16 && runs >= 3 && count(char::is_ascii_alphabetic) >= 4
}

/// Hides secrets in texts that belong together: one found in any of them is
/// hidden in all of them.
#[derive(Default)]
pub struct Redactor {
    known: Vec<String>,
}

impl Redactor {
    pub fn learn(&mut self, text: &str) {
        for range in find(text) {
            let value = &text[range];
            let is_word = value.chars().all(|c| c.is_ascii_lowercase());
            // Private keys only appear as a whole.
            if value.len() >= MIN_KNOWN
                && !is_word
                && !value.starts_with('-')
                && !self.known.iter().any(|k| k == value)
            {
                self.known.push(value.into());
            }
        }
    }

    /// Returns the number of places where something was hidden.
    pub fn hide(&self, text: &mut String) -> usize {
        let mut ranges: Vec<_> = find(text).collect();
        for known in &self.known {
            ranges.extend(text.match_indices(known.as_str()).map(|(i, k)| i..i + k.len()));
            ranges.extend(cut_off(text, known));
        }
        if ranges.is_empty() {
            return 0;
        }
        ranges.sort_by_key(|r| r.start);
        let mut out = String::with_capacity(text.len());
        let (mut end, mut count) = (0, 0);
        for range in ranges {
            if range.start >= end {
                out += &text[end..range.start];
                out += HIDDEN;
                count += 1;
            }
            end = end.max(range.end);
        }
        out += &text[end..];
        *text = out;
        count
    }
}

fn find(text: &str) -> impl Iterator<Item = Range<usize>> {
    RULES.iter().flat_map(move |(rule, check)| rule.captures_iter(text).filter_map(|c| check(&c)))
}

/// The start of `known` at the end of a shortened text.
fn cut_off(text: &str, known: &str) -> Option<Range<usize>> {
    const MIN: usize = 5;
    let end = text.strip_suffix('…')?.len();
    let lengths = (MIN..known.len()).rev().filter(|n| known.is_char_boundary(*n));
    let length = lengths.into_iter().find(|n| text[..end].ends_with(&known[..*n]))?;
    Some(end - length..end)
}

/// Hides secrets in a single text.
pub fn redact(text: &str) -> String {
    let mut text = text.to_string();
    Redactor::default().hide(&mut text);
    text
}

fn hide_all(mut visit: impl FnMut(&mut dyn FnMut(&mut String))) -> usize {
    let mut redactor = Redactor::default();
    visit(&mut |text| redactor.learn(text));
    let mut count = 0;
    visit(&mut |text| count += redactor.hide(text));
    count
}

fn visit_items(items: &mut [Item], f: &mut dyn FnMut(&mut String)) {
    for item in items {
        match item {
            Item::User { text, .. } | Item::Assistant { text, .. } | Item::Notice { text } => f(text),
            Item::Tool { summary, .. } => f(summary),
        }
    }
}

fn visit_details(details: &mut ToolDetails, f: &mut dyn FnMut(&mut String)) {
    details.input.iter_mut().for_each(|field| f(&mut field.value));
    details.output.iter_mut().for_each(f);
}

pub fn items(items: &mut [Item]) {
    hide_all(|f| visit_items(items, f));
}

/// `context` is the conversation the call belongs to. The diffs, which only
/// the UI shows, are removed.
pub fn tool_details(details: &mut ToolDetails, context: &mut [Item]) {
    details.diffs.clear();
    hide_all(|f| {
        visit_items(context, f);
        visit_details(details, f);
    });
}

/// Also hides secrets in `more`, which belongs to the document. Returns the
/// number of places.
pub fn document(document: &mut Document, more: Option<&mut String>) -> usize {
    let Document { session, labels, items, tools, .. } = document;
    let mut more = more;
    hide_all(|f| {
        f(&mut session.title);
        labels.title.iter_mut().for_each(&mut *f);
        labels.tags.iter_mut().for_each(&mut *f);
        f(&mut labels.note);
        visit_items(items, f);
        tools.values_mut().for_each(|details| visit_details(details, f));
        more.iter_mut().for_each(|text| f(text));
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Put together here, so that scanners don't take them for real ones.
    fn github() -> String {
        format!("{}_{}", "ghp", "a1B2c3D4e5".repeat(4))
    }

    #[test]
    fn hides_known_formats() {
        let jwt = format!("{0}.{0}.abcDEF123456", "eyJhbGciOiJIUzI1NiJ9");
        let keys = [
            github(),
            format!("{}{}", "AKIA", "ABCDEFGH12345678"),
            format!("sk-{}-{}", "ant", "api03-aB3dE5gH7jK9mN1pQ3"),
            format!("{}-{}", "xoxb", "123456789012-abcdef"),
            jwt,
        ];
        for key in keys {
            assert_eq!(redact(&format!("use {key}, ok")), "use [hidden], ok", "{key}");
        }
        let label = "PRIVATE KEY-----";
        let body = "MIIEvQIBADANBgkqhkiG9w0BAQ\nabcdefgh";
        let whole = format!("a\n-----BEGIN RSA {label}\n{body}\n-----END RSA {label}\nb");
        assert_eq!(redact(&whole), "a\n[hidden]\nb");
        let start_only = format!("-----BEGIN {label}\\nMIIEvQIBADANBgkqhkiG9w0BAQ and more");
        assert_eq!(redact(&start_only), "[hidden] and more");
    }

    #[test]
    fn hides_values_by_their_name() {
        for (text, expected) in [
            ("DB_PASSWORD=letmein\nX=1", "DB_PASSWORD=[hidden]\nX=1"),
            (r#"{"password": "hunter2"}"#, r#"{"password": "[hidden]"}"#),
            (r#"{\"password\": \"hunter2\"}"#, r#"{\"password\": \"[hidden]\"}"#),
            ("Password: abc123.", "Password: [hidden]."),
            ("**Password:** `abc!x`", "**Password:** `[hidden]`"),
            ("the password is s3cret!", "the password is [hidden]"),
            ("Server=x;Password=a1b2;Port=1", "Server=x;Password=[hidden];Port=1"),
            ("api_key = 'live-12345678'", "api_key = '[hidden]'"),
            ("token: 9f8a7b6c5d4e3f2a1b0c", "token: [hidden]"),
            ("https://me:pa55@host/x", "https://me:[hidden]@host/x"),
            ("Authorization: Bearer a1b2c3d4e5f6a7b8c9", "Authorization: Bearer [hidden]"),
            ("sshpass -p 'raspberry1' ssh pi@x", "sshpass -p '[hidden]' ssh pi@x"),
            ("curl -s -u admin:letmein http://x", "curl -s -u admin:[hidden] http://x"),
            (r#"strcpy(c.mqtt_password,"AbcBroker");"#, r#"strcpy(c.mqtt_password,"[hidden]");"#),
            (r#"#define WIFI_PASSWORD "home1234""#, r#"#define WIFI_PASSWORD "[hidden]""#),
            ("<password>abcd</password>", "<password>[hidden]</password>"),
        ] {
            assert_eq!(redact(text), expected);
        }
    }

    #[test]
    fn leaves_ordinary_text_and_code() {
        for text in [
            "max_tokens: 4096, \"output_tokens\": 123456}",
            "let token = parse_token(input1)?;",
            "password: string; password = getPassword()",
            "the password is required. The password was wrong",
            "PASSWORD=$DB_PASSWORD password=${pw} --password <password>",
            r#""password": "********", placeholder="Your password""#,
            r"pwd: E:\code\app1 and pwd=/home/me2",
            r#""password_key": "uat_password", autocomplete="new-password""#,
            r#"#define TOKEN_TASK_NAME "Queue1", input(password, "current")"#,
            "secret: Option<String>, token => TokenKind::Number1",
            "http://localhost:3000/@vite/client git@github.com:me/x1.git",
            "class sk-loading-indicator-container-2",
            "basic understanding-of-things",
            "commit 9f8a7b6c5d4e3f2a1b0c9f8a7b6c5d4e3f2a1b0c",
            "session 145ef315-d545-40cc-a252-1b4c150e6756",
        ] {
            assert_eq!(redact(text), text);
        }
    }

    #[test]
    fn hides_a_found_secret_everywhere() {
        let user = |text: &str| Item::User { text: text.into(), time: None };
        let mut list = [
            user("I typed Tr0ub4dor&3 there"),
            user("password: Tr0ub4dor&3"),
            user("echo Tr0ub4d…"),
            user(&format!("{}…", &github()[..12])),
        ];
        items(&mut list);
        let texts: Vec<_> = list.iter().map(|i| i.searchable().unwrap().into_owned()).collect();
        assert_eq!(
            texts,
            ["I typed [hidden] there", "password: [hidden]", "echo [hidden]…", "[hidden]"]
        );
    }
}
