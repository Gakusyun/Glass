use gpui_kit::SharedString;

/// Well-known terminal fonts that do not always carry "Mono" in their name.
const COMMON_MONOSPACE: [&str; 16] = [
    "Cascadia Mono",
    "Cascadia Code",
    "Consolas",
    "Courier New",
    "Lucida Console",
    "JetBrains Mono",
    "Fira Code",
    "Fira Mono",
    "Source Code Pro",
    "DejaVu Sans Mono",
    "Ubuntu Mono",
    "Menlo",
    "Monaco",
    "Hack",
    "Inconsolata",
    "IBM Plex Mono",
];

/// Orders installed font families for the font picker: the preferred font and
/// other monospace fonts (names containing "mono", case-insensitively, plus
/// common monospace families) come first, then every other installed family.
pub fn ordered_font_families(available: &[String], preferred: &str) -> Vec<SharedString> {
    let mut ordered: Vec<String> = Vec::new();
    let mut push_unique = |name: &str| {
        if !name.is_empty()
            && !ordered
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(name))
        {
            ordered.push(name.to_owned());
        }
    };

    let find_installed = |wanted: &str| {
        available
            .iter()
            .find(|name| name.eq_ignore_ascii_case(wanted))
            .map(String::as_str)
    };

    // The preferred font (and the current selection, if it happens to be
    // missing from the list) always stays reachable at the top.
    push_unique(find_installed(preferred).unwrap_or(preferred));
    for family in COMMON_MONOSPACE {
        if let Some(installed) = find_installed(family) {
            push_unique(installed);
        }
    }

    let mut mono: Vec<&String> = available
        .iter()
        .filter(|name| name.to_ascii_lowercase().contains("mono"))
        .collect();
    mono.sort_by_key(|name| name.to_ascii_lowercase());
    for family in mono {
        push_unique(family);
    }

    let mut others: Vec<&String> = available.iter().collect();
    others.sort_by_key(|name| name.to_ascii_lowercase());
    for family in others {
        push_unique(family);
    }

    ordered.into_iter().map(SharedString::from).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn mono_and_common_families_come_first_then_the_rest_alphabetically() {
        let available = names(&[
            "Arial",
            "Cascadia Mono",
            "Consolas",
            "Courier New",
            "Georgia",
            "JetBrains Mono",
            "Segoe UI",
        ]);
        let ordered = ordered_font_families(&available, "Cascadia Mono");
        let ordered: Vec<&str> = ordered.iter().map(|family| family.as_ref()).collect();
        assert_eq!(
            ordered,
            vec![
                "Cascadia Mono",
                "Consolas",
                "Courier New",
                "JetBrains Mono",
                "Arial",
                "Georgia",
                "Segoe UI",
            ]
        );
    }

    #[test]
    fn mono_matching_is_case_insensitive_and_deduplicated() {
        let available = names(&[
            "Arial",
            "Fira Code",
            "ROBOTO MONO",
            "roboto mono",
            "Segoe UI",
        ]);
        let ordered = ordered_font_families(&available, "Consolas");
        let ordered: Vec<&str> = ordered.iter().map(|family| family.as_ref()).collect();
        assert_eq!(
            ordered,
            vec!["Consolas", "Fira Code", "ROBOTO MONO", "Arial", "Segoe UI",]
        );
    }

    #[test]
    fn preferred_font_is_included_even_when_it_is_not_installed() {
        let ordered = ordered_font_families(&[], "Consolas");
        assert_eq!(
            ordered.iter().map(|f| f.as_ref()).collect::<Vec<_>>(),
            vec!["Consolas"]
        );
    }
}
