use crate::error::{ForScoreError, Result};
use serde::{Deserialize, Serialize};
use std::str::FromStr;

/// Note letters in the order of the first digit of a key code (1 = C ... 7 = B)
pub const NOTES: [&str; 7] = ["C", "D", "E", "F", "G", "A", "B"];

/// Musical key representation
///
/// forScore stores a key as a three-digit code: note (1-7 = C-B), accidental (0 = flat,
/// 1 = natural, 2 = sharp), mode (0 = major, 1 = minor). For example, 110 = C Major,
/// 421 = F# Minor, 700 = Bb Major.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MusicalKey {
    pub code: i32,
    pub note: String,
    pub mode: String,
}

impl FromStr for MusicalKey {
    type Err = ForScoreError;

    /// Parse a key string like "C Major", "F# Minor", "Bb Major"
    fn from_str(s: &str) -> Result<Self> {
        let s = s.trim();
        let invalid = || ForScoreError::InvalidKey(s.to_string());

        let parts: Vec<&str> = s.split_whitespace().collect();
        let [note_str, mode_str] = parts[..] else {
            return Err(invalid());
        };

        let note_str = note_str.to_uppercase();
        let (note_index, letter) = NOTES
            .iter()
            .enumerate()
            .find(|(_, letter)| note_str.starts_with(**letter))
            .ok_or_else(invalid)?;

        let accidental = match &note_str[letter.len()..] {
            "B" | "♭" => 0,
            "" => 1,
            "#" | "♯" => 2,
            _ => return Err(invalid()),
        };

        let mode_num = match mode_str.to_lowercase().as_str() {
            "major" | "maj" => 0,
            "minor" | "min" => 1,
            _ => return Err(invalid()),
        };

        MusicalKey::try_from((note_index as i32 + 1) * 100 + accidental * 10 + mode_num)
    }
}

impl TryFrom<i32> for MusicalKey {
    type Error = ForScoreError;

    fn try_from(code: i32) -> Result<Self> {
        let invalid = || ForScoreError::InvalidKeyCode(code);

        if !(100..800).contains(&code) {
            return Err(invalid());
        }

        let tonic = NOTES[(code / 100 - 1) as usize];
        let accidental = match (code / 10) % 10 {
            0 => "b",
            1 => "",
            2 => "#",
            _ => return Err(invalid()),
        };
        let mode = match code % 10 {
            0 => "Major",
            1 => "Minor",
            _ => return Err(invalid()),
        };

        Ok(MusicalKey {
            code,
            note: format!("{tonic}{accidental}"),
            mode: mode.to_string(),
        })
    }
}

impl std::fmt::Display for MusicalKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}", self.note, self.mode)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All 42 keys with their codes, written out so that the test does not repeat the code
    const ALL_KEYS: [(i32, &str); 42] = [
        (100, "Cb Major"),
        (101, "Cb Minor"),
        (110, "C Major"),
        (111, "C Minor"),
        (120, "C# Major"),
        (121, "C# Minor"),
        (200, "Db Major"),
        (201, "Db Minor"),
        (210, "D Major"),
        (211, "D Minor"),
        (220, "D# Major"),
        (221, "D# Minor"),
        (300, "Eb Major"),
        (301, "Eb Minor"),
        (310, "E Major"),
        (311, "E Minor"),
        (320, "E# Major"),
        (321, "E# Minor"),
        (400, "Fb Major"),
        (401, "Fb Minor"),
        (410, "F Major"),
        (411, "F Minor"),
        (420, "F# Major"),
        (421, "F# Minor"),
        (500, "Gb Major"),
        (501, "Gb Minor"),
        (510, "G Major"),
        (511, "G Minor"),
        (520, "G# Major"),
        (521, "G# Minor"),
        (600, "Ab Major"),
        (601, "Ab Minor"),
        (610, "A Major"),
        (611, "A Minor"),
        (620, "A# Major"),
        (621, "A# Minor"),
        (700, "Bb Major"),
        (701, "Bb Minor"),
        (710, "B Major"),
        (711, "B Minor"),
        (720, "B# Major"),
        (721, "B# Minor"),
    ];

    #[test]
    fn all_codes_in_both_directions() {
        for (code, name) in ALL_KEYS {
            assert_eq!(MusicalKey::try_from(code).unwrap().to_string(), name);
            assert_eq!(name.parse::<MusicalKey>().unwrap().code, code);
        }
    }

    #[test]
    fn every_other_code_is_refused() {
        for code in -1000..2000 {
            let known = ALL_KEYS.iter().any(|(c, _)| *c == code);
            assert_eq!(MusicalKey::try_from(code).is_ok(), known, "code {code}");
        }
        assert!(MusicalKey::try_from(i32::MAX).is_err());
        assert!(MusicalKey::try_from(i32::MIN).is_err());
    }

    #[test]
    fn other_spellings() {
        for (name, code) in [
            ("bb minor", 701),
            ("B♭ major", 700),
            ("F♯ maj", 420),
            ("  c   MIN ", 111),
            ("b major", 710),
        ] {
            assert_eq!(name.parse::<MusicalKey>().unwrap().code, code, "{name}");
        }
    }

    #[test]
    fn invalid_names_are_refused() {
        for name in [
            "",
            "C",
            "Am",
            "Bb",
            "H Major",
            "C## Major",
            "Cbb Major",
            "C Dorian",
            "C Major x",
            "♭ Major",
            "é Major",
        ] {
            assert!(name.parse::<MusicalKey>().is_err(), "{name}");
        }
    }
}
