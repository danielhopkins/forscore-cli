//! Finds values that old versions of forscore-cli may have stored wrong.
//!
//! Those versions made two mistakes when they stored a value:
//! - Keys (2.6.0 and older): they used 0 for a natural and 1 for a sharp. forScore uses 0 for a
//!   flat, 1 for a natural and 2 for a sharp. "C Major" became 100, which forScore reads as
//!   Cb Major.
//! - Rating and difficulty (2.7.0 and older): they stored the number itself, not the ID of the
//!   row that holds it.
//!
//! This module only reads.

use crate::db::{entity, CORE_DATA_EPOCH_OFFSET};
use crate::error::Result;
use crate::models::key::{MusicalKey, NOTES};
use crate::models::scale::{Scale, DIFFICULTY, RATING};
use chrono::{DateTime, Utc};
use rusqlite::Connection;
use serde::Serialize;

/// 2025-12-01 in Core Data time. The first version of this tool is from 2025-12-24, and all
/// versions set the modification date when they changed an item.
const FIRST_VERSION: f64 = (1_764_547_200 - CORE_DATA_EPOCH_OFFSET) as f64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Confidence {
    /// The stored value is not valid, whoever wrote it
    Certain,
    /// The value is valid but rare, and it is what old versions wrote for a common key
    VeryProbable,
    /// The value is normal, but old versions wrote the same value for something else
    Possible,
    /// As above, but the item did not change since before the first version of this tool
    Unlikely,
}

impl std::fmt::Display for Confidence {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Confidence::Certain => "certain",
            Confidence::VeryProbable => "very probable",
            Confidence::Possible => "possible",
            Confidence::Unlikely => "unlikely",
        })
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Suspect {
    pub id: i64,
    /// "score" or "bookmark"
    pub kind: &'static str,
    pub title: String,
    pub path: String,
    /// "key", "rating" or "difficulty"
    pub field: &'static str,
    /// The number in the database
    pub stored: i64,
    /// What the number means to forScore
    pub reads_as: String,
    /// What the user asked for, if an old version of this tool stored the number
    pub intended: Option<String>,
    pub confidence: Confidence,
    pub modified: Option<DateTime<Utc>>,
}

/// List suspect values, the most certain first and then the newest change first
pub fn find_suspects(conn: &Connection) -> Result<Vec<Suspect>> {
    let mut suspects = find_keys(conn)?;
    suspects.extend(find_scale(conn, &RATING)?);
    suspects.extend(find_scale(conn, &DIFFICULTY)?);
    suspects.sort_by_key(|s| (s.confidence, std::cmp::Reverse(s.modified), s.id));
    Ok(suspects)
}

fn find_keys(conn: &Connection) -> Result<Vec<Suspect>> {
    let mut stmt = conn.prepare(
        "SELECT Z_PK, Z_ENT, ZTITLE, ZPATH, ZMODIFIED, ZKEY AS stored FROM ZITEM
         WHERE Z_ENT IN (?, ?) AND ZKEY IS NOT NULL AND ZKEY <> 0",
    )?;
    let mut rows = stmt.query([entity::SCORE, entity::BOOKMARK])?;

    let mut suspects = Vec::new();
    while let Some(row) = rows.next()? {
        let code: i64 = row.get("stored")?;
        if let Some((confidence, reads_as, intended)) = check_key(code) {
            suspects.push(suspect(row, "key", confidence, reads_as, intended)?);
        }
    }
    Ok(suspects)
}

/// Judge a key code. Returns None if old versions could not write it and it is valid.
fn check_key(code: i64) -> Option<(Confidence, String, Option<String>)> {
    let Some(key) = i32::try_from(code)
        .ok()
        .and_then(|c| MusicalKey::try_from(c).ok())
    else {
        return Some((Confidence::Certain, "not a key".to_string(), None));
    };

    let index = (key.code / 100 - 1) as usize;
    let letter = NOTES[index];
    let intended = match (letter, (key.code / 10) % 10) {
        (_, 0) => format!("{letter} {}", key.mode),
        // Old versions had no E# and B#, and stored flats as the sharp of the note below
        ("C" | "D" | "F" | "G" | "A", 1) => {
            format!("{letter}# or {}b {}", NOTES[index + 1], key.mode)
        }
        _ => return None,
    };

    let confidence = match key.note.as_str() {
        "Cb" | "Fb" => Confidence::VeryProbable,
        _ => Confidence::Possible,
    };
    Some((confidence, key.to_string(), Some(intended)))
}

fn find_scale(conn: &Connection, scale: &Scale) -> Result<Vec<Suspect>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT i.Z_PK, i.Z_ENT, i.ZTITLE, i.ZPATH, i.ZMODIFIED, i.{} AS stored,
                m.Z_PK IS NOT NULL AS has_row, m.{} AS value
         FROM ZITEM i
         LEFT JOIN ZMETA m ON m.Z_PK = i.{} AND m.Z_ENT = ?
         WHERE i.Z_ENT IN (?, ?) AND stored IS NOT NULL AND stored <> 0",
        scale.item_column, scale.value_column, scale.item_column
    ))?;
    let mut rows = stmt.query([scale.entity, entity::SCORE, entity::BOOKMARK])?;

    let mut suspects = Vec::new();
    while let Some(row) = rows.next()? {
        let link: i64 = row.get("stored")?;
        let has_row: bool = row.get("has_row")?;
        let value: Option<i64> = row.get("value")?;
        let from_old_version = (1..=scale.old_max).contains(&link);
        let intended = (1..=scale.max as i64)
            .contains(&link)
            .then(|| link.to_string());

        let (confidence, reads_as) = match value {
            Some(v) if (0..=scale.max as i64).contains(&v) => {
                if !from_old_version || v == link {
                    continue;
                }
                (Confidence::Possible, v.to_string())
            }
            Some(v) => (Confidence::Certain, format!("{v}, not valid")),
            // The row is there, so the link can be right
            None if has_row => {
                if !from_old_version {
                    continue;
                }
                (Confidence::Possible, "no value".to_string())
            }
            None => (Confidence::Certain, "broken link".to_string()),
        };
        suspects.push(suspect(row, scale.name, confidence, reads_as, intended)?);
    }
    Ok(suspects)
}

fn suspect(
    row: &rusqlite::Row,
    field: &'static str,
    confidence: Confidence,
    reads_as: String,
    intended: Option<String>,
) -> Result<Suspect> {
    let modified: Option<f64> = row.get("ZMODIFIED")?;
    let is_old = modified.is_some_and(|m| m < FIRST_VERSION);
    let confidence = match confidence {
        Confidence::VeryProbable if is_old => Confidence::Possible,
        Confidence::Possible if is_old => Confidence::Unlikely,
        other => other,
    };

    Ok(Suspect {
        id: row.get("Z_PK")?,
        kind: if row.get::<_, i32>("Z_ENT")? == entity::BOOKMARK {
            "bookmark"
        } else {
            "score"
        },
        title: row.get::<_, Option<String>>("ZTITLE")?.unwrap_or_default(),
        path: row.get::<_, Option<String>>("ZPATH")?.unwrap_or_default(),
        field,
        stored: row.get("stored")?,
        reads_as,
        intended,
        confidence,
        // A damaged library can hold a date that is out of range
        modified: modified
            .and_then(|m| (m as i64).checked_add(CORE_DATA_EPOCH_OFFSET))
            .and_then(|seconds| DateTime::from_timestamp(seconds, 0)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_codes_that_old_versions_wrote() {
        // (code, intended): every value that version 2.6.0 stored for a key name it accepted
        for (code, intended) in [
            (100, "C Major"),
            (111, "C# or Db Minor"),
            (200, "D Major"),
            (210, "D# or Eb Major"),
            (301, "E Minor"),
            (400, "F Major"),
            (410, "F# or Gb Major"),
            (500, "G Major"),
            (511, "G# or Ab Minor"),
            (600, "A Major"),
            (610, "A# or Bb Major"),
            (701, "B Minor"),
        ] {
            let (_, _, found) = check_key(code).unwrap();
            assert_eq!(found.as_deref(), Some(intended), "code {code}");
        }
    }

    #[test]
    fn confidence_of_key_codes() {
        for code in [100, 101, 400, 401] {
            assert_eq!(check_key(code).unwrap().0, Confidence::VeryProbable);
        }
        for code in [200, 300, 500, 600, 700, 110, 210, 410, 510, 610] {
            assert_eq!(check_key(code).unwrap().0, Confidence::Possible);
        }
        for code in [-5, 99, 112, 130, 800, i64::MAX] {
            assert_eq!(check_key(code).unwrap().0, Confidence::Certain);
        }
        // Old versions never wrote these
        for code in [310, 311, 710, 711, 120, 421, 720] {
            assert!(check_key(code).is_none(), "code {code}");
        }
    }
}
