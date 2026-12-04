//! Automatic titles of abilities and roles.

use crate::ability::Ability;

/// "edit_posts" or "edit-posts" to "Edit posts"; a pound sign gets a space before it ("edit post#4" to "Edit post #4").
#[must_use]
pub fn humanize(value: &str) -> String {
    let snake = snake_case(&value.replace(' ', "_"));
    let mut spaced = String::with_capacity(snake.len());
    let mut previous_separator = false;

    for character in snake.chars() {
        if character == '-' || character == '_' {
            if !previous_separator {
                spaced.push(' ');
            }

            previous_separator = true;
        } else {
            spaced.push(character);
            previous_separator = false;
        }
    }

    let mut out = String::with_capacity(spaced.len() + 2);
    let mut last: Option<char> = None;
    let mut chars = spaced.chars().peekable();

    while let Some(character) = chars.next() {
        if character == '#' {
            if last.is_some_and(|previous| previous != ' ') {
                out.push(' ');
            }

            out.push('#');

            while chars.peek() == Some(&'#') {
                chars.next();
            }

            last = Some('#');
            continue;
        }

        out.push(character);
        last = Some(character);
    }

    let mut letters = out.chars();

    match letters.next() {
        Some(first) => first.to_uppercase().collect::<String>() + letters.as_str(),
        None => out,
    }
}

/// Laravel's `Str::snake`: "editPosts" to "edit_posts". Existing separators are kept.
#[must_use]
pub fn snake_case(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 4);
    let chars: Vec<char> = value.chars().collect();

    for (index, &character) in chars.iter().enumerate() {
        if character.is_uppercase() {
            if index > 0 {
                out.push('_');
            }

            out.extend(character.to_lowercase());
        } else {
            out.push(character);
        }
    }

    out
}

/// The English plural of a word: enough rules for model names ("Post" to "Posts", "Category" to "Categories",
/// "Person" to "People").
#[must_use]
pub fn pluralize(word: &str) -> String {
    if word.is_empty() {
        return String::new();
    }

    let lower = word.to_lowercase();
    const UNCOUNTABLE: [&str; 8] = [
        "sheep",
        "fish",
        "deer",
        "series",
        "species",
        "equipment",
        "information",
        "news",
    ];
    const IRREGULAR: [(&str, &str); 8] = [
        ("person", "people"),
        ("man", "men"),
        ("woman", "women"),
        ("child", "children"),
        ("foot", "feet"),
        ("tooth", "teeth"),
        ("mouse", "mice"),
        ("goose", "geese"),
    ];

    if UNCOUNTABLE.contains(&lower.as_str()) {
        return word.to_owned();
    }

    for (singular, plural) in IRREGULAR {
        if lower == singular {
            return match_case(word, plural);
        }

        if let Some(prefix) = lower.strip_suffix(singular)
            && !prefix.is_empty()
            && word.is_char_boundary(prefix.len())
        {
            return format!("{}{}", &word[..prefix.len()], match_case(&word[prefix.len()..], plural));
        }
    }

    let ends = |suffixes: &[&str]| suffixes.iter().any(|suffix| lower.ends_with(suffix));

    if lower.ends_with('y') && lower.len() > 1 && !"aeiou".contains(lower.chars().nth(lower.len() - 2).unwrap_or('a')) {
        return format!("{}ies", &word[..word.len() - 1]);
    }

    if ends(&["s", "x", "z", "ch", "sh"]) {
        return format!("{word}es");
    }

    if ends(&["fe"]) {
        return format!("{}ves", &word[..word.len() - 2]);
    }

    if lower.ends_with('f') && !lower.ends_with("ff") {
        return format!("{}ves", &word[..word.len() - 1]);
    }

    format!("{word}s")
}

fn match_case(original: &str, replacement: &str) -> String {
    if original.chars().next().is_some_and(char::is_uppercase) {
        let mut letters = replacement.chars();

        match letters.next() {
            Some(first) => first.to_uppercase().collect::<String>() + letters.as_str(),
            None => String::new(),
        }
    } else {
        replacement.to_owned()
    }
}

fn basename(kind: &str) -> &str {
    kind.rsplit(['\\', '/']).next().unwrap_or(kind)
}

/// The title Bouncer gives a new ability, from its name, entity and ownership flag.
#[must_use]
pub fn ability_title(ability: &Ability) -> String {
    let name = ability.name.as_str();
    let entity_type = ability.entity_type.as_deref();
    let wildcard_type = entity_type == Some("*");

    if name == "*" && wildcard_type {
        return if ability.only_owned {
            "Manage everything owned".to_owned()
        } else {
            "All abilities".to_owned()
        };
    }

    if name == "*" && entity_type.is_none() {
        return "All simple abilities".to_owned();
    }

    let Some(kind) = entity_type else {
        return humanize(name);
    };

    if ability.only_owned && name != "*" && wildcard_type {
        return humanize(&format!("{name} everything owned"));
    }

    if !wildcard_type && ability.entity_id.is_none() {
        let verb = if name == "*" { "manage" } else { name };

        return humanize(&format!("{verb} {}", pluralize(basename(kind))));
    }

    if !wildcard_type && let Some(id) = ability.entity_id {
        let verb = if name == "*" { "manage" } else { name };

        return humanize(&format!("{verb} {} #{id}", basename(kind)));
    }

    if name != "*" && wildcard_type && ability.entity_id.is_none() {
        return humanize(&format!("{name} everything"));
    }

    String::new()
}

/// The title Bouncer gives a new role.
#[must_use]
pub fn role_title(name: &str) -> String {
    humanize(name)
}
