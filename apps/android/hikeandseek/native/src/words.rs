/*
 * Copyright (c) 2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

//! Repairs Dutch words in the descriptions with letters that look like each other

/// Words that are common in the descriptions of checkpoints
const WORDS: &str = "aan achter afgebroken afgezaagde begin berg berk berkentak bij bocht boom boomstam \
     boompje bord bos boven bosje brievenbus brug bruggetje dikke duiker eik eind elektrakast elektrakastje fietspaal \
     fietspad gemaal glasbak glascontainer glijbaan grenspaal grijze groene grondwater grote heg hek \
     hekje hoogspanningsmast houten huisje hut infobord jachthut kapelletje kruising kruispunt laag ligt \
     liggende lantaarnpaal links luchtalarm meetpunt midden naast oever omgevallen onder onderdak \
     oranje paal paaltje paaltjes pad palen perceelgrens picknicktafel prullenbak put rechts reflectiepaaltje \
     schrikhek schuilhut schuin slagboom sloot speelhuisje speeltuin splitsing staande stapel steen stip \
     stronk stroomhuis stroomhuisje stroomkast stroomkastje tegen trap tussen uitzichttoren uitkijktoren vanaf \
     verkeersbord vogelhuisje water waterleiding waterpunt weg wegwijzer weiland wilg witte zandpad zendmast";

// Letters that look like each other become the same
fn skeleton(word: &str) -> String {
    word.to_lowercase()
        .chars()
        .map(|char| match char {
            'g' | 'q' => 'a',
            'j' | 'l' | '1' | '|' => 'i',
            '0' => 'o',
            char => char,
        })
        .collect()
}

fn correct_word(word: &str) -> String {
    let lower = word.to_lowercase();
    if WORDS.split_whitespace().any(|known| known == lower) {
        return word.to_string();
    }
    let shape = skeleton(word);
    if let Some(known) = WORDS
        .split_whitespace()
        .find(|known| skeleton(known) == shape)
    {
        let capital = word.starts_with(char::is_uppercase);
        return known
            .chars()
            .enumerate()
            .map(|(index, char)| {
                if index == 0 && capital {
                    char.to_ascii_uppercase()
                } else {
                    char
                }
            })
            .collect();
    }
    // No Dutch word has a double i, but a lot of words have ij
    word.replace("ii", "ij")
}

/// Correct the words in a description and normalize the spaces
pub(crate) fn correct_words(text: &str) -> String {
    text.split_whitespace()
        .map(|part| {
            let word = part.trim_matches(|char: char| !char.is_alphanumeric());
            if word.chars().any(char::is_alphabetic) {
                part.replacen(word, &correct_word(word), 1)
            } else {
                part.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_correct_words() {
        for (text, expected) in [
            ("Linker boom bii  slaaboom ", "Linker boom bij slagboom"),
            ("Afqebroken boom", "Afgebroken boom"),
            ("(Onder qlijbaan)", "(Onder glijbaan)"),
            ("Op hondenschiitbak", "Op hondenschijtbak"),
            ("70 of 92?", "70 of 92?"),
            ("Slaappost A", "Slaappost A"),
            ("Aan het gat", "Aan het gat"),
        ] {
            assert_eq!(correct_words(text), expected);
        }
    }
}
