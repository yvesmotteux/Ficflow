use std::collections::BTreeMap;

const MAX_NAME_CHARS: usize = 80;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Slot {
    Source,
    Text,
    Tag,
    Rating,
    Completion,
    Shape,
    Amount,
    Date,
    Language,
    Excluded,
    Other,
}

pub fn search_criteria(path: &str, ticked_names: &BTreeMap<u64, String>) -> Vec<String> {
    let (base, query) = path.split_once('?').unwrap_or((path, ""));
    let mut found = Vec::new();
    let mut user = None;
    let mut pseud = None;
    let mut in_collection = false;
    match base
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["tags", tag, ..] => found.push((Slot::Source, decode(tag))),
        ["collections", name, ..] => {
            in_collection = true;
            found.push((Slot::Source, decode(name)));
        }
        ["users", name, "pseuds", pen, ..] => {
            user = Some(decode(name));
            pseud = Some(decode(pen));
        }
        ["users", name, ..] => user = Some(decode(name)),
        _ => {}
    }

    let (mut words_from, mut words_to) = (None, None);
    let (mut date_from, mut date_to) = (None, None);
    let (mut unnamed, mut unnamed_excluded, mut unknown) = (0, 0, 0);
    for param in query.split('&') {
        let Some((key, value)) = param.split_once('=') else {
            continue;
        };
        let key = decode(key);
        let value = decode(value).trim().to_string();
        if value.is_empty() || value == "0" {
            continue;
        }
        let excluded = key.starts_with("exclude_work_search[");
        let field = match key.split_once('[') {
            Some(("work_search" | "include_work_search" | "exclude_work_search", rest)) => {
                rest.split(']').next().unwrap_or_default()
            }
            _ => &key,
        };
        let names = || value.split(',').map(str::trim).filter(|v| !v.is_empty());
        match field {
            "sort_column" | "sort_direction" | "page" | "commit" | "utf8" | "view_adult"
            | "faceted" => {}
            "collection_id" if in_collection => {}
            "tag_id" => found.push((Slot::Source, value)),
            "user_id" => user = Some(value),
            "pseud_id" => pseud = Some(value),
            "query" => found.push((Slot::Text, value)),
            "title" => found.push((Slot::Text, format!("title: {value}"))),
            "creators" => found.push((Slot::Text, format!("by {value}"))),
            "fandom_names" | "relationship_names" | "character_names" | "freeform_names"
            | "other_tag_names" => found.extend(names().map(|v| (Slot::Tag, v.to_string()))),
            "excluded_tag_names" => {
                found.extend(names().map(|v| (Slot::Excluded, format!("not {v}"))))
            }
            "rating_ids"
            | "archive_warning_ids"
            | "warning_ids"
            | "category_ids"
            | "fandom_ids"
            | "character_ids"
            | "relationship_ids"
            | "freeform_ids"
            | "filter_ids"
            | "excluded_tag_ids" => {
                let excluded = excluded || field == "excluded_tag_ids";
                for id in names().map(|v| v.parse::<u64>().ok()) {
                    let fixed = id.and_then(fixed_name);
                    let slot = if fixed.is_some() {
                        Slot::Rating
                    } else {
                        Slot::Tag
                    };
                    let name = fixed
                        .or_else(|| ticked_names.get(&id?).map(String::as_str))
                        .map(str::to_string);
                    match name {
                        Some(name) if excluded => {
                            found.push((Slot::Excluded, format!("not {name}")))
                        }
                        Some(name) => found.push((slot, name)),
                        None if excluded => unnamed_excluded += 1,
                        None => unnamed += 1,
                    }
                }
            }
            "complete" if value == "T" => found.push((Slot::Completion, "Complete".into())),
            "complete" if value == "F" => found.push((Slot::Completion, "Incomplete".into())),
            "crossover" if value == "T" => found.push((Slot::Shape, "Only crossovers".into())),
            "crossover" if value == "F" => found.push((Slot::Shape, "No crossovers".into())),
            "single_chapter" => found.push((Slot::Shape, "Single chapter".into())),
            "words_from" => words_from = Some(grouped(&value)),
            "words_to" => words_to = Some(grouped(&value)),
            "word_count" => found.push((Slot::Amount, amount(&value, "words"))),
            "hits" => found.push((Slot::Amount, amount(&value, "hits"))),
            "kudos_count" => found.push((Slot::Amount, amount(&value, "kudos"))),
            "comments_count" => found.push((Slot::Amount, amount(&value, "comments"))),
            "bookmarks_count" => found.push((Slot::Amount, amount(&value, "bookmarks"))),
            "date_from" => date_from = Some(value),
            "date_to" => date_to = Some(value),
            "revised_at" => found.push((Slot::Date, format!("updated: {value}"))),
            "language_id" => found.push((Slot::Language, format!("language: {value}"))),
            _ => unknown += 1,
        }
    }

    match (user, pseud) {
        (Some(user), Some(pseud)) if user != pseud => {
            found.push((Slot::Source, format!("{pseud} ({user})")))
        }
        (Some(name), _) | (None, Some(name)) => found.push((Slot::Source, name)),
        (None, None) => {}
    }
    match (words_from, words_to) {
        (Some(from), Some(to)) => found.push((Slot::Amount, format!("{from}\u{2013}{to} words"))),
        (Some(from), None) => found.push((Slot::Amount, format!("{from}+ words"))),
        (None, Some(to)) => found.push((Slot::Amount, format!("up to {to} words"))),
        (None, None) => {}
    }
    match (date_from, date_to) {
        (Some(from), Some(to)) => found.push((Slot::Date, format!("updated {from} to {to}"))),
        (Some(from), None) => found.push((Slot::Date, format!("updated since {from}"))),
        (None, Some(to)) => found.push((Slot::Date, format!("updated until {to}"))),
        (None, None) => {}
    }
    for (slot, count, what) in [
        (Slot::Tag, unnamed, "ticked tag"),
        (Slot::Excluded, unnamed_excluded, "excluded tag"),
        (Slot::Other, unknown, "other filter"),
    ] {
        if count > 0 {
            let plural = if count == 1 { "" } else { "s" };
            found.push((slot, format!("{count} {what}{plural}")));
        }
    }

    found.sort_by_key(|(slot, _)| *slot);
    let mut criteria: Vec<String> = Vec::new();
    for (_, criterion) in found {
        if !criteria.contains(&criterion) {
            criteria.push(criterion);
        }
    }
    criteria
}

pub fn search_name(path: &str, ticked_names: &BTreeMap<u64, String>) -> String {
    let criteria = search_criteria(path, ticked_names);
    if criteria.is_empty() {
        return "AO3 search".to_string();
    }
    let mut name = criteria.join(" \u{00B7} ");
    if name.chars().count() > MAX_NAME_CHARS {
        name = name.chars().take(MAX_NAME_CHARS - 1).collect();
        name = format!("{}\u{2026}", name.trim_end_matches([' ', '\u{00B7}']));
    }
    format!("Search: {name}")
}

pub fn decode(segment: &str) -> String {
    let bytes = segment.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match (bytes[i], hex) {
            (b'%', Some(byte)) => {
                out.push(byte);
                i += 3;
            }
            (b'+', _) => {
                out.push(b' ');
                i += 1;
            }
            (byte, _) => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out)
        .replace("*s*", "/")
        .replace("*a*", "&")
        .replace("*d*", ".")
        .replace("*q*", "?")
        .replace("*h*", "#")
}

fn fixed_name(id: u64) -> Option<&'static str> {
    Some(match id {
        9 => "Not Rated",
        10 => "General",
        11 => "Teen",
        12 => "Mature",
        13 => "Explicit",
        14 => "Creator Chose Not To Use Archive Warnings",
        16 => "No Archive Warnings Apply",
        17 => "Graphic Depictions Of Violence",
        18 => "Major Character Death",
        19 => "Rape/Non-Con",
        20 => "Underage Sex",
        21 => "Gen",
        22 => "F/M",
        23 => "M/M",
        24 => "Other",
        116 => "F/F",
        2246 => "Multi",
        _ => return None,
    })
}

fn amount(value: &str, unit: &str) -> String {
    if let Some(floor) = value.strip_prefix('>') {
        format!("over {} {unit}", grouped(floor))
    } else if let Some(ceiling) = value.strip_prefix('<') {
        format!("under {} {unit}", grouped(ceiling))
    } else if let Some((from, to)) = value.split_once('-') {
        format!("{}\u{2013}{} {unit}", grouped(from), grouped(to))
    } else {
        format!("{} {unit}", grouped(value))
    }
}

fn grouped(value: &str) -> String {
    let value = value.trim();
    let Ok(number) = value.replace(',', "").parse::<u64>() else {
        return value.to_string();
    };
    let digits = number.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}
