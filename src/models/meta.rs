use crate::db::entity;
use crate::error::{ForScoreError, Result};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Composer {
    pub id: i64,
    pub name: String,
    pub score_count: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Genre {
    pub id: i64,
    pub name: String,
    pub score_count: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Keyword {
    pub id: i64,
    pub name: String,
    pub score_count: i32,
}

/// List all composers
pub fn list_composers(conn: &Connection, unused_only: bool) -> Result<Vec<Composer>> {
    let sql = "SELECT m.Z_PK, m.ZVALUE,
                (SELECT COUNT(*) FROM Z_4COMPOSERS c WHERE c.Z_10COMPOSERS = m.Z_PK) as score_count
         FROM ZMETA m WHERE m.Z_ENT = ?
         ORDER BY m.ZVALUE";

    let mut stmt = conn.prepare(sql)?;

    let composers: Vec<Composer> = stmt
        .query_map([entity::COMPOSER], |row| {
            Ok(Composer {
                id: row.get("Z_PK")?,
                name: row.get::<_, Option<String>>("ZVALUE")?.unwrap_or_default(),
                score_count: row.get("score_count")?,
            })
        })?
        .filter_map(|r| r.ok())
        .filter(|c| !unused_only || c.score_count == 0)
        .collect();

    Ok(composers)
}

/// Get composer by name
pub fn get_composer_by_name(conn: &Connection, name: &str) -> Result<Composer> {
    let mut stmt = conn.prepare(
        "SELECT m.Z_PK, m.ZVALUE,
                (SELECT COUNT(*) FROM Z_4COMPOSERS c WHERE c.Z_10COMPOSERS = m.Z_PK) as score_count
         FROM ZMETA m WHERE m.Z_ENT = ? AND m.ZVALUE = ?",
    )?;

    stmt.query_row(rusqlite::params![entity::COMPOSER, name], |row| {
        Ok(Composer {
            id: row.get("Z_PK")?,
            name: row.get::<_, Option<String>>("ZVALUE")?.unwrap_or_default(),
            score_count: row.get("score_count")?,
        })
    })
    .map_err(|_| ForScoreError::ComposerNotFound(name.to_string()))
}

/// Rename a composer
pub fn rename_composer(conn: &Connection, old_name: &str, new_name: &str) -> Result<()> {
    let affected = conn.execute(
        "UPDATE ZMETA SET ZVALUE = ? WHERE Z_ENT = ? AND ZVALUE = ?",
        rusqlite::params![new_name, entity::COMPOSER, old_name],
    )?;

    if affected == 0 {
        return Err(ForScoreError::ComposerNotFound(old_name.to_string()));
    }
    Ok(())
}

/// Merge composers: move all scores from source to target, then delete source
pub fn merge_composers(conn: &Connection, source_name: &str, target_name: &str) -> Result<()> {
    let source = get_composer_by_name(conn, source_name)?;
    let target = get_composer_by_name(conn, target_name)?;

    // Update all references
    conn.execute(
        "UPDATE Z_4COMPOSERS SET Z_10COMPOSERS = ? WHERE Z_10COMPOSERS = ?",
        [target.id, source.id],
    )?;

    // Delete source composer
    conn.execute("DELETE FROM ZMETA WHERE Z_PK = ?", [source.id])?;

    Ok(())
}

/// List all genres
pub fn list_genres(conn: &Connection, unused_only: bool) -> Result<Vec<Genre>> {
    let sql = "SELECT m.Z_PK, m.ZVALUE2,
                (SELECT COUNT(*) FROM Z_4GENRES g WHERE g.Z_12GENRES = m.Z_PK) as score_count
         FROM ZMETA m WHERE m.Z_ENT = ?
         ORDER BY m.ZVALUE2";

    let mut stmt = conn.prepare(sql)?;

    let genres: Vec<Genre> = stmt
        .query_map([entity::GENRE], |row| {
            Ok(Genre {
                id: row.get("Z_PK")?,
                name: row.get::<_, Option<String>>("ZVALUE2")?.unwrap_or_default(),
                score_count: row.get("score_count")?,
            })
        })?
        .filter_map(|r| r.ok())
        .filter(|g| !unused_only || g.score_count == 0)
        .collect();

    Ok(genres)
}

/// List all keywords (tags)
pub fn list_keywords(conn: &Connection, unused_only: bool) -> Result<Vec<Keyword>> {
    let sql = "SELECT m.Z_PK, m.ZVALUE3,
                (SELECT COUNT(*) FROM Z_4KEYWORDS k WHERE k.Z_13KEYWORDS = m.Z_PK) as score_count
         FROM ZMETA m WHERE m.Z_ENT = ?
         ORDER BY m.ZVALUE3";

    let mut stmt = conn.prepare(sql)?;

    let keywords: Vec<Keyword> = stmt
        .query_map([entity::KEYWORD], |row| {
            Ok(Keyword {
                id: row.get("Z_PK")?,
                name: row.get::<_, Option<String>>("ZVALUE3")?.unwrap_or_default(),
                score_count: row.get("score_count")?,
            })
        })?
        .filter_map(|r| r.ok())
        .filter(|k| !unused_only || k.score_count == 0)
        .collect();

    Ok(keywords)
}

/// Get or create a composer, returning its ID
pub fn get_or_create_composer(conn: &Connection, name: &str) -> Result<i64> {
    // Try to find existing
    if let Ok(composer) = get_composer_by_name(conn, name) {
        return Ok(composer.id);
    }

    insert_meta(conn, entity::COMPOSER, "ZVALUE", name)
}

/// Get or create a genre, returning its ID
pub fn get_or_create_genre(conn: &Connection, name: &str) -> Result<i64> {
    // Try to find existing
    let mut stmt = conn.prepare("SELECT Z_PK FROM ZMETA WHERE Z_ENT = ? AND ZVALUE2 = ?")?;

    if let Ok(id) = stmt.query_row(rusqlite::params![entity::GENRE, name], |row| {
        row.get::<_, i64>(0)
    }) {
        return Ok(id);
    }

    insert_meta(conn, entity::GENRE, "ZVALUE2", name)
}

/// Replace the tags of an item. Tags that do not exist yet are created.
pub fn set_tags(conn: &Connection, item_id: i64, tags: &[String]) -> Result<()> {
    conn.execute("DELETE FROM Z_4KEYWORDS WHERE Z_4ITEMS5 = ?", [item_id])?;

    for tag in tags {
        let existing = conn
            .query_row(
                "SELECT Z_PK FROM ZMETA WHERE Z_ENT = ? AND ZVALUE3 = ? ORDER BY Z_PK LIMIT 1",
                rusqlite::params![entity::KEYWORD, tag],
                |row| row.get(0),
            )
            .optional()?;
        let tag_id = match existing {
            Some(id) => id,
            None => insert_meta(conn, entity::KEYWORD, "ZVALUE3", tag)?,
        };
        conn.execute(
            "INSERT INTO Z_4KEYWORDS (Z_4ITEMS5, Z_13KEYWORDS) VALUES (?, ?)",
            [item_id, tag_id],
        )?;
    }

    Ok(())
}

/// Insert a ZMETA row and return its ID.
///
/// All ZMETA types share one key counter. forScore takes the next key from it, so the counter
/// must never be lower than the highest key in use.
fn insert_meta(conn: &Connection, entity: i32, column: &str, value: &str) -> Result<i64> {
    let id: i64 = conn.query_row(
        "SELECT 1 + MAX(
             (SELECT COALESCE(MAX(Z_PK), 0) FROM ZMETA),
             (SELECT COALESCE(MAX(Z_MAX), 0) FROM Z_PRIMARYKEY WHERE Z_ENT = ?))",
        [entity::META],
        |row| row.get(0),
    )?;

    conn.execute(
        &format!("INSERT INTO ZMETA (Z_PK, Z_ENT, Z_OPT, {column}) VALUES (?, ?, 1, ?)"),
        rusqlite::params![id, entity, value],
    )?;
    conn.execute(
        "UPDATE Z_PRIMARYKEY SET Z_MAX = ? WHERE Z_ENT = ?",
        [id, entity::META as i64],
    )?;

    Ok(id)
}
