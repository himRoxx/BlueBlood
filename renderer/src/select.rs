//! CSS selectors. `None` means the selector is not understood; the DOM bindings
//! turn that into a SyntaxError so libraries such as jQuery use their own engine.

use crate::dom::{Document, NodeKind};

pub fn query_all(doc: &Document, root: usize, selector: &str) -> Option<Vec<usize>> {
    let chains = parse(selector)?;
    let mut elements = Vec::new();
    doc.walk_elements(root, &mut elements);
    Some(
        elements
            .into_iter()
            .filter(|id| *id != root)
            .filter(|id| chains.iter().any(|c| match_from(doc, *id, c, c.len() - 1)))
            .collect(),
    )
}

pub fn matches(doc: &Document, id: usize, selector: &str) -> Option<bool> {
    let chains = parse(selector)?;
    Some(doc.is_element(id) && chains.iter().any(|c| match_from(doc, id, c, c.len() - 1)))
}

type Chain = Vec<(Option<Combinator>, Compound)>;
type Compound = Vec<Simple>;

#[derive(Clone, Copy)]
enum Combinator {
    Descendant,
    Child,
    NextSibling,
    LaterSibling,
}

enum Simple {
    Universal,
    Tag(String),
    Id(String),
    Class(String),
    Attr {
        name: String,
        op: Option<char>,
        value: String,
        ignore_case: bool,
    },
    Not(Vec<Compound>),
    Position {
        a: i64,
        b: i64,
        from_end: bool,
        of_type: bool,
    },
    OnlyChild,
    Empty,
    Root,
    Checked,
    Disabled,
    Enabled,
    Link,
    /// Valid CSS that can never match without user interaction or rendering.
    Never,
}

fn parse(selector: &str) -> Option<Vec<Chain>> {
    let chars: Vec<char> = selector.chars().collect();
    let mut groups = Vec::new();
    let mut chain: Chain = Vec::new();
    let mut pending: Option<Combinator> = None;
    let mut spaced = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            spaced = true;
            i += 1;
            continue;
        }
        let combinator = match c {
            '>' => Some(Combinator::Child),
            '+' => Some(Combinator::NextSibling),
            '~' => Some(Combinator::LaterSibling),
            _ => None,
        };
        if combinator.is_some() || c == ',' {
            if chain.is_empty() || pending.is_some() {
                return None;
            }
            if c == ',' {
                groups.push(std::mem::take(&mut chain));
            }
            pending = combinator;
            spaced = false;
            i += 1;
            continue;
        }
        // `parse_compound` fails rather than returning without progress, so this loop ends.
        let (compound, next) = parse_compound(&chars, i)?;
        let link = match pending.take() {
            Some(found) => Some(found),
            None if chain.is_empty() => None,
            None if spaced => Some(Combinator::Descendant),
            None => return None,
        };
        chain.push((link, compound));
        spaced = false;
        i = next;
    }
    if chain.is_empty() || pending.is_some() {
        return None;
    }
    groups.push(chain);
    Some(groups)
}

fn parse_compound(chars: &[char], mut i: usize) -> Option<(Compound, usize)> {
    let mut parts = Vec::new();
    while i < chars.len() {
        match chars[i] {
            '*' => {
                parts.push(Simple::Universal);
                i += 1;
            }
            '#' | '.' => {
                let (name, next) = parse_ident(chars, i + 1);
                if name.is_empty() {
                    return None;
                }
                parts.push(if chars[i] == '#' {
                    Simple::Id(name)
                } else {
                    Simple::Class(name)
                });
                i = next;
            }
            '[' => {
                let (attr, next) = parse_attr(chars, i + 1)?;
                parts.push(attr);
                i = next;
            }
            ':' => {
                let (pseudo, next) = parse_pseudo(chars, i + 1)?;
                parts.push(pseudo);
                i = next;
            }
            c if is_ident(c) || c == '\\' => {
                let (name, next) = parse_ident(chars, i);
                parts.push(Simple::Tag(name.to_ascii_lowercase()));
                i = next;
            }
            _ => break,
        }
    }
    if parts.is_empty() {
        return None;
    }
    Some((parts, i))
}

fn parse_pseudo(chars: &[char], mut i: usize) -> Option<(Simple, usize)> {
    let element = chars.get(i) == Some(&':');
    if element {
        i += 1;
    }
    let (name, mut i) = parse_ident(chars, i);
    let name = name.to_ascii_lowercase();
    let argument = if chars.get(i) == Some(&'(') {
        let start = i + 1;
        let mut depth = 0;
        loop {
            match chars.get(i)? {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            i += 1;
            if depth == 0 {
                break;
            }
        }
        Some(chars[start..i - 1].iter().collect::<String>())
    } else {
        None
    };
    let position = |a, b, from_end, of_type| Simple::Position {
        a,
        b,
        from_end,
        of_type,
    };
    let simple = match (name.as_str(), argument) {
        ("before" | "after" | "first-line" | "first-letter" | "placeholder", None) => Simple::Never,
        _ if element => return None,
        ("hover" | "focus" | "focus-within" | "focus-visible" | "active" | "visited" | "target", None) => Simple::Never,
        ("link" | "any-link", None) => Simple::Link,
        ("first-child", None) => position(0, 1, false, false),
        ("last-child", None) => position(0, 1, true, false),
        ("first-of-type", None) => position(0, 1, false, true),
        ("last-of-type", None) => position(0, 1, true, true),
        ("only-child", None) => Simple::OnlyChild,
        ("empty", None) => Simple::Empty,
        ("root", None) => Simple::Root,
        ("checked", None) => Simple::Checked,
        ("disabled", None) => Simple::Disabled,
        ("enabled", None) => Simple::Enabled,
        ("nth-child" | "nth-last-child" | "nth-of-type" | "nth-last-of-type", Some(arg)) => {
            let (a, b) = parse_nth(&arg)?;
            position(a, b, name.contains("last"), name.ends_with("of-type"))
        }
        ("not", Some(arg)) => {
            let mut inner = Vec::new();
            for chain in parse(&arg)? {
                // Only compound selectors are supported inside :not().
                if chain.len() != 1 {
                    return None;
                }
                inner.extend(chain.into_iter().map(|(_, compound)| compound));
            }
            Simple::Not(inner)
        }
        _ => return None,
    };
    Some((simple, i))
}

/// Parses `odd`, `even`, `3`, `2n+1`, `-n+4`.
fn parse_nth(text: &str) -> Option<(i64, i64)> {
    let text: String = text.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_lowercase();
    match text.as_str() {
        "odd" => return Some((2, 1)),
        "even" => return Some((2, 0)),
        _ => {}
    }
    let Some((a, b)) = text.split_once('n') else {
        return Some((0, text.parse().ok()?));
    };
    let a = match a {
        "" | "+" => 1,
        "-" => -1,
        other => other.parse().ok()?,
    };
    let b = if b.is_empty() { 0 } else { b.parse().ok()? };
    Some((a, b))
}

fn parse_ident(chars: &[char], mut i: usize) -> (String, usize) {
    let mut out = String::new();
    while i < chars.len() {
        let c = chars[i];
        if is_ident(c) {
            out.push(c);
            i += 1;
        } else if c == '\\' && i + 1 < chars.len() {
            i += 1;
            let hex: String = chars[i..].iter().take(6).take_while(|c| c.is_ascii_hexdigit()).collect();
            if hex.is_empty() {
                out.push(chars[i]);
                i += 1;
            } else {
                i += hex.len();
                if chars.get(i).is_some_and(|c| c.is_whitespace()) {
                    i += 1;
                }
                let code = u32::from_str_radix(&hex, 16).unwrap_or(0xFFFD);
                out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
            }
        } else {
            break;
        }
    }
    (out, i)
}

fn skip_space(chars: &[char], mut i: usize) -> usize {
    while chars.get(i).is_some_and(|c| c.is_whitespace()) {
        i += 1;
    }
    i
}

fn parse_attr(chars: &[char], i: usize) -> Option<(Simple, usize)> {
    let (name, i) = parse_ident(chars, skip_space(chars, i));
    if name.is_empty() {
        return None;
    }
    let mut i = skip_space(chars, i);
    let mut op = None;
    let mut value = String::new();
    let mut ignore_case = false;
    if *chars.get(i)? != ']' {
        let first = chars[i];
        if first == '=' {
            op = Some('=');
            i += 1;
        } else if matches!(first, '~' | '|' | '^' | '$' | '*') && chars.get(i + 1) == Some(&'=') {
            op = Some(first);
            i += 2;
        } else {
            return None;
        }
        i = skip_space(chars, i);
        let quote = *chars.get(i)?;
        if quote == '"' || quote == '\'' {
            i += 1;
            while *chars.get(i)? != quote {
                if chars[i] == '\\' && i + 1 < chars.len() {
                    i += 1;
                }
                value.push(chars[i]);
                i += 1;
            }
            i += 1;
        } else {
            while i < chars.len() && chars[i] != ']' && !chars[i].is_whitespace() {
                value.push(chars[i]);
                i += 1;
            }
        }
        i = skip_space(chars, i);
        if let Some(flag @ ('i' | 'I' | 's' | 'S')) = chars.get(i).copied() {
            ignore_case = flag.eq_ignore_ascii_case(&'i');
            i = skip_space(chars, i + 1);
        }
    }
    if chars.get(i) != Some(&']') {
        return None;
    }
    Some((
        Simple::Attr {
            name: name.to_ascii_lowercase(),
            op,
            value,
            ignore_case,
        },
        i + 1,
    ))
}

fn is_ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-' || (!c.is_ascii() && !c.is_whitespace())
}

fn match_from(doc: &Document, id: usize, chain: &[(Option<Combinator>, Compound)], idx: usize) -> bool {
    if !compound_matches(doc, id, &chain[idx].1) {
        return false;
    }
    if idx == 0 {
        return true;
    }
    let up = |from: usize| doc.node(from).parent.filter(|p| doc.is_element(*p));
    match chain[idx].0 {
        Some(Combinator::Child) => up(id).is_some_and(|p| match_from(doc, p, chain, idx - 1)),
        Some(Combinator::NextSibling) => {
            previous_element(doc, id).is_some_and(|p| match_from(doc, p, chain, idx - 1))
        }
        Some(Combinator::LaterSibling) => {
            std::iter::successors(previous_element(doc, id), |p| previous_element(doc, *p))
                .any(|p| match_from(doc, p, chain, idx - 1))
        }
        Some(Combinator::Descendant) | None => {
            std::iter::successors(up(id), |p| up(*p)).any(|p| match_from(doc, p, chain, idx - 1))
        }
    }
}

fn previous_element(doc: &Document, id: usize) -> Option<usize> {
    std::iter::successors(doc.previous_sibling(id), |p| doc.previous_sibling(*p))
        .find(|p| doc.is_element(*p))
}

fn compound_matches(doc: &Document, id: usize, compound: &[Simple]) -> bool {
    compound.iter().all(|p| simple_matches(doc, id, p))
}

fn simple_matches(doc: &Document, id: usize, simple: &Simple) -> bool {
    let tag_in = |tags: &[&str]| doc.tag_name(id).is_some_and(|t| tags.contains(&t));
    let has = |name: &str| doc.attr(id, name).is_some();
    let form_control = || tag_in(&["input", "button", "select", "textarea", "option", "optgroup", "fieldset"]);
    match simple {
        Simple::Universal => doc.is_element(id),
        Simple::Tag(tag) => doc.tag_name(id).is_some_and(|t| t.eq_ignore_ascii_case(tag)),
        Simple::Id(want) => doc.attr(id, "id") == Some(want.as_str()),
        Simple::Class(want) => doc
            .attr(id, "class")
            .is_some_and(|c| c.split_whitespace().any(|p| p == want)),
        Simple::Attr {
            name,
            op,
            value,
            ignore_case,
        } => {
            let Some(actual) = doc.attr(id, name) else {
                return false;
            };
            let (actual, value) = if *ignore_case {
                (actual.to_lowercase(), value.to_lowercase())
            } else {
                (actual.to_string(), value.clone())
            };
            match op {
                None => true,
                Some('=') => actual == value,
                Some('~') => actual.split_whitespace().any(|p| p == value),
                Some('|') => actual == value || actual.starts_with(&format!("{value}-")),
                _ if value.is_empty() => false,
                Some('^') => actual.starts_with(&value),
                Some('$') => actual.ends_with(&value),
                Some('*') => actual.contains(&value),
                _ => false,
            }
        }
        Simple::Not(options) => !options.iter().any(|c| compound_matches(doc, id, c)),
        Simple::Position {
            a,
            b,
            from_end,
            of_type,
        } => {
            let Some(parent) = doc.node(id).parent else {
                return false;
            };
            let mut siblings = doc.element_children(parent);
            if *of_type {
                siblings.retain(|s| doc.tag_name(*s) == doc.tag_name(id));
            }
            if *from_end {
                siblings.reverse();
            }
            let Some(index) = siblings.iter().position(|s| *s == id) else {
                return false;
            };
            let offset = index as i64 + 1 - b;
            if *a == 0 {
                offset == 0
            } else {
                offset % a == 0 && offset / a >= 0
            }
        }
        Simple::OnlyChild => doc
            .node(id)
            .parent
            .is_some_and(|p| doc.element_children(p).len() == 1),
        Simple::Empty => doc.node(id).children.iter().all(|c| match &doc.node(*c).kind {
            NodeKind::Comment { .. } => true,
            NodeKind::Text { data } => data.is_empty(),
            _ => false,
        }),
        Simple::Root => doc.document_element() == Some(id),
        Simple::Checked => (tag_in(&["input"]) && has("checked")) || (tag_in(&["option"]) && has("selected")),
        Simple::Disabled => form_control() && has("disabled"),
        Simple::Enabled => form_control() && !has("disabled"),
        Simple::Link => tag_in(&["a", "area"]) && has("href"),
        Simple::Never => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(html: &str, selector: &str) -> Option<usize> {
        let doc = Document::parse(html);
        query_all(&doc, doc.root, selector).map(|found| found.len())
    }

    #[test]
    fn unsupported_syntax_is_an_error_not_a_hang() {
        for selector in ["li:eq(1)", "li)", "svg|a", "{", "", "> li", "li >", "li,", "[a!=b]", "li:has(a)"] {
            assert_eq!(count("<ul><li></li></ul>", selector), None, "{selector}");
        }
    }

    #[test]
    fn combinators_and_pseudo_classes() {
        let html = "<div><h1></h1> <p id=a></p> <p id=b></p> <p class='x.y'></p></div>";
        for (selector, want) in [
            ("h1 + p", 1),
            ("h1~p", 3),
            ("div > p", 3),
            ("p:first-of-type, p:last-child", 2),
            ("p:nth-child(odd)", 1),
            ("p:not(#a, #b)", 1),
            (".x\\.y", 1),
            ("p[id^='']", 0),
        ] {
            assert_eq!(count(html, selector), Some(want), "{selector}");
        }
    }
}
