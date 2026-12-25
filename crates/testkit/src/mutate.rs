//! Changes that tend to break parsers.

use crate::Rng;

/// Values for length, count and offset fields.
fn interesting(rng: &mut Rng, len: usize, current: u64) -> u64 {
    let len = len as u64;
    match rng.below(12) {
        0 => 0,
        1 => 1,
        2 => u64::MAX,
        3 => u64::MAX - 1,
        4 => u64::from(u32::MAX),
        5 => 0x7FFF_FFFF,
        6 => len,
        7 => len.wrapping_add(1),
        8 => len.wrapping_sub(1),
        9 => current.wrapping_add(1),
        10 => current.wrapping_sub(1),
        _ => rng.next_u64(),
    }
}

/// Overwrites a 1, 2, 4 or 8 byte field in either byte order.
fn set_field(rng: &mut Rng, data: &mut [u8]) {
    let width = *rng.pick(&[1usize, 2, 4, 4, 8]);
    if data.len() < width {
        return;
    }
    // Headers come first, so aim there half the time.
    let span = data.len() - width + 1;
    let at = if rng.one_in(2) {
        rng.below(span.min(512))
    } else {
        rng.below(span)
    };
    let big_endian = rng.one_in(2);
    let current = data[at..at + width]
        .iter()
        .fold(0u64, |n, &b| (n << 8) | u64::from(b));
    let value = interesting(rng, data.len(), current);
    for i in 0..width {
        let shift = if big_endian { width - 1 - i } else { i } * 8;
        data[at + i] = value.to_le_bytes()[shift / 8];
    }
}

fn chunk(rng: &mut Rng, len: usize) -> (usize, usize) {
    let start = rng.below(len);
    let longest = (len - start).min(*rng.pick(&[4, 16, 64, 1024, 65_536]));
    (start, start + 1 + rng.below(longest))
}

/// A few random changes: bit flips, truncation, splices with `others`,
/// duplicated or dropped runs and rewritten fields.
pub fn mutate_bytes(rng: &mut Rng, input: &[u8], others: &[Vec<u8>]) -> Vec<u8> {
    let mut data = input.to_vec();
    let most = *rng.pick(&[1, 1, 2, 4, 16]);
    for _ in 0..=rng.below(most - 1) {
        if data.is_empty() {
            break;
        }
        match rng.below(10) {
            0 => {
                let at = rng.below(data.len());
                data[at] ^= 1 << rng.below(8);
            }
            1 => {
                let at = rng.below(data.len());
                data[at] = *rng.pick(&[0, 1, 0x7F, 0x80, 0xFE, 0xFF]);
            }
            2..=4 => set_field(rng, &mut data),
            5 => data.truncate(rng.below(data.len())),
            6 => {
                let (start, end) = chunk(rng, data.len());
                data.drain(start..end);
            }
            7 => {
                let (start, end) = chunk(rng, data.len());
                let copy = data[start..end].to_vec();
                let times = *rng.pick(&[1, 1, 2, 64, 512]);
                if copy.len() * times < 4 << 20 {
                    let at = rng.below(data.len());
                    data.splice(at..at, copy.repeat(times));
                }
            }
            8 => {
                let other = others.get(rng.below(others.len()));
                if let Some(other) = other.filter(|o| !o.is_empty()) {
                    let (start, end) = chunk(rng, other.len());
                    let at = rng.below(data.len());
                    let replaced = (at + (end - start)).min(data.len());
                    data.splice(at..replaced, other[start..end].iter().copied());
                }
            }
            _ => {
                let (start, end) = chunk(rng, data.len());
                for byte in &mut data[start..end] {
                    *byte = rng.next_u64().to_le_bytes()[0];
                }
            }
        }
    }
    data
}

/// XML nested `depth` elements deep around `inner`.
pub fn nested_xml(tag: &str, depth: usize, inner: &str) -> String {
    format!(
        "{}{inner}{}",
        format!("<{tag}>").repeat(depth),
        format!("</{tag}>").repeat(depth)
    )
}

const TOKENS: [&str; 24] = [
    "<",
    ">",
    "</",
    "/>",
    "\"",
    "&",
    ";",
    "&amp;",
    "&#x110000;",
    "]]>",
    "<![CDATA[",
    "<!--",
    "<?",
    "%",
    "%2e%2e%2f",
    "../",
    "#",
    ":",
    "İ",
    "ẞ",
    "\u{feff}",
    "\0",
    "99999999999999999999",
    "-1",
];

fn boundary(text: &str, mut at: usize) -> usize {
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// Random changes that keep the result valid UTF-8: tokens, repeated runs
/// and truncation.
pub fn mutate_text(rng: &mut Rng, input: &str) -> String {
    let mut text = input.to_owned();
    let most = *rng.pick(&[1, 2, 6]);
    for _ in 0..=rng.below(most - 1) {
        let at = boundary(&text, rng.below(text.len() + 1));
        match rng.below(6) {
            0 => text.truncate(at),
            1 => {
                let end = boundary(&text, (at + 1 + rng.below(64)).min(text.len()));
                text.replace_range(at..end.max(at), "");
            }
            2 => {
                let end = boundary(&text, (at + 1 + rng.below(256)).min(text.len()));
                let copy = text[at..end.max(at)].to_owned();
                let times = *rng.pick(&[1, 2, 100, 2000]);
                if copy.len() * times < 1 << 20 {
                    text.insert_str(at, &copy.repeat(times));
                }
            }
            3 => text.insert_str(at, &rng.pick(&TOKENS).repeat(*rng.pick(&[1, 1, 3, 1000]))),
            _ => text.insert_str(at, rng.pick(&TOKENS)),
        }
    }
    text
}

/// XML changes on top of [`mutate_text`]: deep nesting, entity bombs, huge
/// attributes, and elements that are duplicated, emptied or self-closed.
pub fn mutate_xml(rng: &mut Rng, input: &str) -> String {
    let tags: Vec<usize> = input.match_indices('<').map(|(i, _)| i).collect();
    let at = tags.get(rng.below(tags.len())).copied().unwrap_or(0);
    let end = input[at..].find('>').map_or(input.len(), |i| at + i + 1);
    let element = &input[at..end];
    let splice = |insert: &str| format!("{}{insert}{}", &input[..at], &input[at..]);
    match rng.below(10) {
        0 => {
            let depth = *rng.pick(&[100, 2_000, 20_000, 100_000]);
            let tag = *rng.pick(&["a", "span", "div", "metadata", "item", "p"]);
            splice(&nested_xml(tag, depth, "x"))
        }
        1 => {
            let mut dtd = String::from("<!DOCTYPE x [<!ENTITY a0 \"aaaaaaaaaaaaaaaa\">");
            for i in 1..10 {
                let previous = format!("&a{};", i - 1).repeat(10);
                dtd.push_str(&format!("<!ENTITY a{i} \"{previous}\">"));
            }
            dtd.push_str("]>");
            let body = input.find("?>").map_or(0, |i| i + 2);
            let used = format!("<x>&a{};</x>", rng.below(10));
            let at = at.max(body);
            format!(
                "{}{dtd}{}{used}{}",
                &input[..body],
                &input[body..at],
                &input[at..]
            )
        }
        2 => splice(&element.repeat(*rng.pick(&[2, 500, 20_000]))),
        3 => format!(
            "{}{}{}",
            &input[..at],
            element.replacen('>', "/>", 1),
            &input[end..]
        ),
        4 => format!("{}{}", &input[..at], &input[end..]),
        5 => splice(&format!(
            "<x y=\"{}\"/>",
            "a".repeat(*rng.pick(&[1000, 100_000]))
        )),
        _ => mutate_text(rng, input),
    }
}
