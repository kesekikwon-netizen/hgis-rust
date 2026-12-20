//! Minimal pure-Rust XML scanning helpers for `.xlsx` parts.

pub(super) fn local_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

pub(super) fn next_tag<'a>(xml: &'a str, from: usize, want: &str) -> Option<(&'a str, usize)> {
    let mut pos = from;
    while let Some(rel) = xml[pos..].find('<') {
        let lt = pos + rel;
        let after = lt + 1;
        let gt_rel = xml[after..].find('>')?;
        let gt = after + gt_rel;
        let inner = xml[after..gt].trim_end_matches('/');
        if !inner.starts_with('/') && !inner.starts_with('!') && !inner.starts_with('?') {
            let name_end = inner.find(|c: char| c.is_ascii_whitespace()).unwrap_or(inner.len());
            if local_name(&inner[..name_end]) == local_name(want) {
                return Some((&inner[name_end..], gt + 1));
            }
        }
        pos = gt + 1;
    }
    None
}

pub(super) fn next_element_body<'a>(xml: &'a str, from: usize, want: &str) -> Option<(&'a str, usize)> {
    let (_, body, end) = next_element(xml, from, want)?;
    Some((body, end))
}

pub(super) fn next_element<'a>(xml: &'a str, from: usize, want: &str) -> Option<(&'a str, &'a str, usize)> {
    let mut pos = from;
    while let Some(rel) = xml[pos..].find('<') {
        let lt = pos + rel;
        let after = lt + 1;
        let gt_rel = xml[after..].find('>')?;
        let gt = after + gt_rel;
        let raw = &xml[after..gt];
        if raw.starts_with('/') || raw.starts_with('!') || raw.starts_with('?') {
            pos = gt + 1;
            continue;
        }
        let self_close = raw.ends_with('/');
        let inner = raw.trim_end_matches('/');
        let name_end = inner.find(|c: char| c.is_ascii_whitespace()).unwrap_or(inner.len());
        let name = &inner[..name_end];
        if local_name(name) != local_name(want) {
            pos = gt + 1;
            continue;
        }
        let attrs = &inner[name_end..];
        if self_close {
            return Some((attrs, "", gt + 1));
        }
        let close_start = find_closing_tag(xml, gt + 1, name)?;
        let close_end = xml[close_start..].find('>')? + close_start + 1;
        return Some((attrs, &xml[gt + 1..close_start], close_end));
    }
    None
}

fn find_closing_tag(xml: &str, from: usize, tag: &str) -> Option<usize> {
    let target = local_name(tag);
    let mut pos = from;
    let mut depth = 1_usize;
    while let Some(rel) = xml[pos..].find('<') {
        let lt = pos + rel;
        let after = lt + 1;
        let gt_rel = xml[after..].find('>')?;
        let gt = after + gt_rel;
        let raw = &xml[after..gt];
        if let Some(close_name) = raw.strip_prefix('/') {
            if local_name(close_name.trim()) == target {
                depth -= 1;
                if depth == 0 {
                    return Some(lt);
                }
            }
        } else if !raw.starts_with('!') && !raw.starts_with('?') && !raw.ends_with('/') {
            let name_end = raw.find(|c: char| c.is_ascii_whitespace()).unwrap_or(raw.len());
            if local_name(&raw[..name_end]) == target {
                depth += 1;
            }
        }
        pos = gt + 1;
    }
    None
}

/// Removes `<rPh>...</rPh>` phonetic guide blocks so their `<t>` children are not joined into text.
pub(super) fn strip_phonetic_runs(fragment: &str) -> String {
    let mut out = String::with_capacity(fragment.len());
    let mut pos = 0;
    while let Some((rel_attrs, _, end)) = next_element(fragment, pos, "rPh") {
        // Locate the `<rPh` start immediately preceding its attributes.
        let attrs_ptr = rel_attrs.as_ptr() as usize - fragment.as_ptr() as usize;
        let tag_start = fragment[..attrs_ptr].rfind('<').unwrap_or(pos);
        out.push_str(&fragment[pos..tag_start]);
        pos = end;
    }
    out.push_str(&fragment[pos..]);
    out
}

pub(super) fn first_tag_attr(xml: &str, tag: &str, attr: &str) -> Option<String> {
    let (attrs, _) = next_tag(xml, 0, tag)?;
    attr_of(attrs, attr)
}

pub(super) fn attr_of(attrs: &str, want: &str) -> Option<String> {
    let mut rest = attrs;
    while !rest.is_empty() {
        rest = rest.trim_start();
        let eq = rest.find('=')?;
        let key = rest[..eq].trim();
        let after_eq = rest[eq + 1..].trim_start();
        let quote = after_eq.chars().next()?;
        if quote != '"' && quote != '\'' {
            return None;
        }
        let end = after_eq[1..].find(quote)? + 1;
        let val = &after_eq[1..end];
        if key == want || local_name(key) == want {
            return Some(unescape_xml(val));
        }
        rest = &after_eq[end + 1..];
    }
    None
}

pub(super) fn unescape_xml(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let tail = &rest[amp + 1..];
        let Some(semi) = tail.find(';') else {
            out.push_str(&rest[amp..]);
            return out;
        };
        let ent = &tail[..semi];
        match ent {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            _ => {
                let ch = ent
                    .strip_prefix("#x")
                    .and_then(|h| u32::from_str_radix(h, 16).ok())
                    .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse::<u32>().ok()))
                    .and_then(char::from_u32);
                match ch {
                    Some(c) => out.push(c),
                    None => {
                        out.push('&');
                        out.push_str(ent);
                        out.push(';');
                    }
                }
            }
        }
        rest = &tail[semi + 1..];
    }
    out.push_str(rest);
    out
}
