use crate::cli::ImportCommand;
use crate::db::{mark_modified, open_readonly, open_readwrite, warn_if_running};
use crate::error::{ForScoreError, Result};
use crate::models::key::MusicalKey;
use crate::models::meta::{get_or_create_composer, get_or_create_genre};
use crate::models::scale::{Scale, DIFFICULTY, RATING};
use crate::models::score::get_score_by_id;
use csv::Reader;
use rusqlite::Connection;
use std::fs::File;

pub fn handle(cmd: ImportCommand) -> Result<()> {
    match cmd {
        ImportCommand::Csv { file, dry_run } => {
            if !dry_run {
                warn_if_running();
            }

            let conn = if dry_run {
                open_readonly()?
            } else {
                open_readwrite()?
            };

            // One transaction, so that an error in the middle of the file changes nothing
            let conn = conn.unchecked_transaction()?;

            let csv_file = File::open(&file)?;
            let mut rdr = Reader::from_reader(csv_file);

            let headers = rdr.headers()?.clone();

            // Find column indices
            let id_idx = headers.iter().position(|h| h == "id");
            let title_idx = headers.iter().position(|h| h == "title");
            let composer_idx = headers.iter().position(|h| h == "composer");
            let genre_idx = headers.iter().position(|h| h == "genre");
            let key_idx = headers.iter().position(|h| h == "key");
            let rating_idx = headers.iter().position(|h| h == "rating");
            let difficulty_idx = headers.iter().position(|h| h == "difficulty");

            let id_idx =
                id_idx.ok_or_else(|| ForScoreError::Other("CSV must have 'id' column".into()))?;

            let mut updated = 0;
            let mut errors = 0;
            let mut refused_keys = 0;
            let mut refused_ratings = 0;
            let mut refused_difficulties = 0;

            for result in rdr.records() {
                let record = result?;

                let id: i64 = match record.get(id_idx).and_then(|s| s.parse().ok()) {
                    Some(id) => id,
                    None => {
                        errors += 1;
                        continue;
                    }
                };

                // Verify score exists
                let Ok(score) = get_score_by_id(&conn, id) else {
                    eprintln!("Score ID {} not found, skipping", id);
                    errors += 1;
                    continue;
                };

                if dry_run {
                    println!("Score ID {}:", id);
                }

                // Empty cells, refused values and values that the score has already are no change
                let mut changed = false;

                // Update title
                if let Some(idx) = title_idx {
                    if let Some(title) = record.get(idx) {
                        if !title.is_empty() && title != score.title {
                            changed = true;
                            if dry_run {
                                println!("  title = {}", title);
                            } else {
                                let sort_title = title.to_lowercase();
                                conn.execute(
                                    "UPDATE ZITEM SET ZTITLE = ?, ZSORTTITLE = ? WHERE Z_PK = ?",
                                    rusqlite::params![title, sort_title, id],
                                )?;
                            }
                        }
                    }
                }

                // Update key
                if let Some(idx) = key_idx {
                    if let Some(key_str) = record.get(idx).map(str::trim) {
                        if !key_str.is_empty() {
                            match key_str.parse::<MusicalKey>() {
                                Ok(key) if score.key.as_ref().map(|k| k.code) == Some(key.code) => {
                                }
                                Ok(key) => {
                                    changed = true;
                                    if dry_run {
                                        println!("  key = {key}");
                                    } else {
                                        conn.execute(
                                            "UPDATE ZITEM SET ZKEY = ? WHERE Z_PK = ?",
                                            [key.code as i64, id],
                                        )?;
                                    }
                                }
                                Err(e) => {
                                    eprintln!("Score ID {id}: key refused. {e}");
                                    refused_keys += 1;
                                }
                            }
                        }
                    }
                }

                // Update rating
                if let Some(text) = rating_idx.and_then(|idx| record.get(idx)) {
                    match import_scale(&conn, &RATING, id, score.rating, text, dry_run)? {
                        Some(new) => changed |= new,
                        None => refused_ratings += 1,
                    }
                }

                // Update difficulty
                if let Some(text) = difficulty_idx.and_then(|idx| record.get(idx)) {
                    match import_scale(&conn, &DIFFICULTY, id, score.difficulty, text, dry_run)? {
                        Some(new) => changed |= new,
                        None => refused_difficulties += 1,
                    }
                }

                // Update composer
                if let Some(idx) = composer_idx {
                    if let Some(composer) = record.get(idx) {
                        // `export csv` joins the names in the same way
                        if !composer.is_empty() && composer != score.composers.join("; ") {
                            changed = true;
                            if dry_run {
                                println!("  composer = {}", composer);
                            } else {
                                let composer_id = get_or_create_composer(&conn, composer)?;
                                conn.execute("DELETE FROM Z_4COMPOSERS WHERE Z_4ITEMS1 = ?", [id])?;
                                conn.execute(
                                    "INSERT INTO Z_4COMPOSERS (Z_4ITEMS1, Z_10COMPOSERS) VALUES (?, ?)",
                                    [id, composer_id],
                                )?;
                            }
                        }
                    }
                }

                // Update genre
                if let Some(idx) = genre_idx {
                    if let Some(genre) = record.get(idx) {
                        if !genre.is_empty() && genre != score.genres.join("; ") {
                            changed = true;
                            if dry_run {
                                println!("  genre = {}", genre);
                            } else {
                                let genre_id = get_or_create_genre(&conn, genre)?;
                                conn.execute("DELETE FROM Z_4GENRES WHERE Z_4ITEMS4 = ?", [id])?;
                                conn.execute(
                                    "INSERT INTO Z_4GENRES (Z_4ITEMS4, Z_12GENRES) VALUES (?, ?)",
                                    [id, genre_id],
                                )?;
                            }
                        }
                    }
                }

                if changed {
                    // Mark score as modified (update timestamp and version)
                    if !dry_run {
                        mark_modified(&conn, id)?;
                    }
                    updated += 1;
                } else if dry_run {
                    println!("  no change");
                }
            }

            if !dry_run {
                conn.commit()?;
            }

            if refused_keys + refused_ratings + refused_difficulties > 0 {
                println!(
                    "\nRefused values (see the messages above): {refused_keys} key(s), \
                     {refused_ratings} rating(s), {refused_difficulties} difficulty value(s)"
                );
            }

            if dry_run {
                println!(
                    "\nDry run complete. Would update {} scores ({} errors)",
                    updated, errors
                );
            } else {
                println!("Updated {} scores ({} errors)", updated, errors);
            }
        }
    }

    Ok(())
}

/// Import a rating or difficulty cell. Returns None if the value was refused, or else whether it
/// is a change.
fn import_scale(
    conn: &Connection,
    scale: &Scale,
    id: i64,
    current: Option<i32>,
    text: &str,
    dry_run: bool,
) -> Result<Option<bool>> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(Some(false));
    }

    let name = scale.name;
    let Ok(value) = text.parse::<i32>() else {
        eprintln!("Score ID {id}: {name} refused. Not a number: {text}");
        return Ok(None);
    };

    match scale.find_row(conn, value) {
        Ok(_) if current == Some(value) => return Ok(Some(false)),
        Ok(_) if dry_run => println!("  {name} = {value}"),
        Ok(row_id) => scale.link(conn, id, row_id)?,
        Err(ForScoreError::Database(e)) => return Err(e.into()),
        Err(e) => {
            eprintln!("Score ID {id}: {name} refused. {e}");
            return Ok(None);
        }
    }
    Ok(Some(true))
}
