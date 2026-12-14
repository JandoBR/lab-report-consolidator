use std::sync::OnceLock;

use regex::Regex;

/// A word cut by the end of a PDF line leaves a lone accented vowel behind:
/// `Emisión ó ptica`.
fn rejoin() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b([áéíóú])\s+(\p{Ll}{3,})").unwrap())
}

/// Whitespace of one report cell: runs collapsed, ends trimmed and a lone
/// accented vowel joined to the word it was split from.
pub(crate) fn clean(value: &str) -> String {
    let collapsed = value.split_whitespace().collect::<Vec<_>>().join(" ");
    rejoin().replace_all(&collapsed, "$1$2").into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejoins_a_word_cut_by_the_end_of_the_line() {
        assert_eq!(
            clean("Espectroscopía de Emisión ó ptica"),
            "Espectroscopía de Emisión óptica"
        );
        assert_eq!(clean("Cromatografía í onica"), "Cromatografía íonica");
    }

    #[test]
    fn leaves_a_plain_single_letter_alone() {
        assert_eq!(clean("y ptica"), "y ptica");
        assert_eq!(clean("olor a humedad"), "olor a humedad");
        assert_eq!(clean("una y otra"), "una y otra");
    }

    #[test]
    fn leaves_a_word_after_a_lone_vowel_alone() {
        assert_eq!(clean("Examen de la muestra"), "Examen de la muestra");
        assert_eq!(clean("ó de menos"), "ó de menos");
        assert_eq!(clean("ó 12"), "ó 12");
    }

    #[test]
    fn collapses_whitespace_and_keeps_normal_text() {
        assert_eq!(
            clean("  Agua   clara,\n sin   olor.\t"),
            "Agua clara, sin olor."
        );
        assert_eq!(
            clean("Agua clara, sin olor a cloro; temperatura 22 °C."),
            "Agua clara, sin olor a cloro; temperatura 22 °C."
        );
    }

    #[test]
    fn keeps_the_meaning_of_an_observation() {
        let text = "Muestra tomada del pozo 3, sin olor ni color; se conservó a 4 °C.";
        assert_eq!(clean(text), text);
    }
}
