use crate::cli::ScoresCommand;
use crate::db::{mark_modified, open_readonly, open_readwrite, warn_if_running};
use crate::error::Result;
use crate::itm::{update_itm, ItmUpdate};
use crate::models::key::MusicalKey;
use crate::models::library::resolve_library;
use crate::models::meta::{get_or_create_composer, get_or_create_genre, set_tags};
use crate::models::scale::{DIFFICULTY, RATING};
use crate::models::score::{
    list_scores, list_scores_in_library, list_scores_in_setlist, resolve_score, search_scores,
};
use crate::models::setlist::resolve_setlist;
use crate::output::{output, output_score};
use std::process::Command;

pub fn handle(cmd: ScoresCommand) -> Result<()> {
    match cmd {
        ScoresCommand::Ls {
            library,
            setlist,
            limit,
            sort,
            desc,
            scores_only,
            json,
        } => {
            let conn = open_readonly()?;

            let is_filtered = setlist.is_some() || library.is_some();

            let mut scores = if let Some(setlist_id) = setlist {
                let sl = resolve_setlist(&conn, &setlist_id)?;
                list_scores_in_setlist(&conn, sl.id)?
            } else if let Some(library_id) = library {
                let lib = resolve_library(&conn, &library_id)?;
                list_scores_in_library(&conn, lib.id)?
            } else {
                list_scores(&conn, &sort, desc, limit, scores_only)?
            };

            // Apply limit for setlist/library views (they don't support it natively)
            if is_filtered {
                scores.truncate(limit);
            }

            // Load metadata for each score
            for score in &mut scores {
                let _ = score.load_metadata(&conn);
            }

            output(&scores, json);
        }

        ScoresCommand::Search {
            query,
            title,
            composer,
            genre,
            key,
            no_key,
            rating,
            no_rating,
            difficulty,
            limit,
            scores_only,
            json,
        } => {
            let conn = open_readonly()?;

            let key_code = if let Some(k) = key {
                Some(k.parse::<MusicalKey>()?.code)
            } else {
                None
            };

            let mut scores = search_scores(
                &conn,
                query.as_deref(),
                title.as_deref(),
                composer.as_deref(),
                genre.as_deref(),
                key_code,
                no_key,
                rating,
                no_rating,
                difficulty,
                limit,
                scores_only,
            )?;

            // Load metadata for each score
            for score in &mut scores {
                let _ = score.load_metadata(&conn);
            }

            output(&scores, json);
        }

        ScoresCommand::Show { identifier, json } => {
            let conn = open_readonly()?;
            let score = resolve_score(&conn, &identifier)?;
            output_score(&score, json);
        }

        ScoresCommand::Open { identifier } => {
            let conn = open_readonly()?;
            let score = resolve_score(&conn, &identifier)?;

            // Use forScore URL scheme
            let url = format!("forscore://open?path={}", urlencoding::encode(&score.path));

            Command::new("open").arg(&url).spawn()?;
            println!("Opening {} in forScore...", score.title);
        }

        ScoresCommand::Edit {
            identifier,
            title,
            composer,
            genre,
            key,
            rating,
            difficulty,
            tags,
            dry_run,
        } => {
            if !dry_run {
                warn_if_running();
            }

            let conn = if dry_run {
                open_readonly()?
            } else {
                open_readwrite()?
            };

            let score = resolve_score(&conn, &identifier)?;

            // Check all values before the first write, so that an error changes nothing
            let key = key
                .as_deref()
                .map(|k| k.parse::<MusicalKey>())
                .transpose()?;
            let rating_row = rating.map(|r| RATING.find_row(&conn, r)).transpose()?;
            let difficulty_row = difficulty
                .map(|d| DIFFICULTY.find_row(&conn, d))
                .transpose()?;
            let tags = tags.as_deref().map(parse_tags);
            let conn = conn.unchecked_transaction()?;

            if dry_run {
                println!("Dry run - would update score ID {}:", score.id);
            }

            // Update title
            if let Some(new_title) = &title {
                if dry_run {
                    println!("  Title: {} -> {}", score.title, new_title);
                } else {
                    let sort_title = new_title.to_lowercase();
                    conn.execute(
                        "UPDATE ZITEM SET ZTITLE = ?, ZSORTTITLE = ? WHERE Z_PK = ?",
                        rusqlite::params![new_title, sort_title, score.id],
                    )?;
                }
            }

            // Update key
            if let Some(key) = &key {
                if dry_run {
                    println!(
                        "  Key: {} -> {}",
                        score
                            .key
                            .as_ref()
                            .map(|k| k.to_string())
                            .unwrap_or_default(),
                        key
                    );
                } else {
                    conn.execute(
                        "UPDATE ZITEM SET ZKEY = ? WHERE Z_PK = ?",
                        [key.code as i64, score.id],
                    )?;
                }
            }

            // Update rating
            if let (Some(r), Some(row_id)) = (rating, rating_row) {
                if dry_run {
                    println!("  Rating: {} -> {}", score.rating.unwrap_or(0), r);
                } else {
                    RATING.link(&conn, score.id, row_id)?;
                }
            }

            // Update difficulty
            if let (Some(d), Some(row_id)) = (difficulty, difficulty_row) {
                if dry_run {
                    println!("  Difficulty: {} -> {}", score.difficulty.unwrap_or(0), d);
                } else {
                    DIFFICULTY.link(&conn, score.id, row_id)?;
                }
            }

            // Update composer
            if let Some(composer_name) = &composer {
                if dry_run {
                    println!(
                        "  Composer: {} -> {}",
                        score.composers.first().cloned().unwrap_or_default(),
                        composer_name
                    );
                } else {
                    let composer_id = get_or_create_composer(&conn, composer_name)?;

                    // Remove existing composer links
                    conn.execute("DELETE FROM Z_4COMPOSERS WHERE Z_4ITEMS1 = ?", [score.id])?;

                    // Add new link
                    conn.execute(
                        "INSERT INTO Z_4COMPOSERS (Z_4ITEMS1, Z_10COMPOSERS) VALUES (?, ?)",
                        [score.id, composer_id],
                    )?;
                }
            }

            // Update genre
            if let Some(genre_name) = &genre {
                if dry_run {
                    println!(
                        "  Genre: {} -> {}",
                        score.genres.first().cloned().unwrap_or_default(),
                        genre_name
                    );
                } else {
                    let genre_id = get_or_create_genre(&conn, genre_name)?;

                    // Remove existing genre links
                    conn.execute("DELETE FROM Z_4GENRES WHERE Z_4ITEMS4 = ?", [score.id])?;

                    // Add new link
                    conn.execute(
                        "INSERT INTO Z_4GENRES (Z_4ITEMS4, Z_12GENRES) VALUES (?, ?)",
                        [score.id, genre_id],
                    )?;
                }
            }

            // Update tags
            if let Some(tags) = &tags {
                if dry_run {
                    println!(
                        "  Tags: {} -> {}",
                        score.keywords.join(", "),
                        tags.join(", ")
                    );
                } else {
                    set_tags(&conn, score.id, tags)?;
                }
            }

            if !dry_run {
                // Mark the score as modified (update timestamp and version)
                mark_modified(&conn, score.id)?;
                conn.commit()?;

                // Also update the ITM file for sync
                let mut itm_update = ItmUpdate::new();
                itm_update.title = title.clone();
                itm_update.composer = composer.clone();
                itm_update.genre = genre.clone();
                itm_update.key = key.map(|k| k.code as i64);
                itm_update.tags = tags.clone();
                itm_update.rating = rating.map(|r| r as i64);
                itm_update.difficulty = difficulty.map(|d| d as i64);

                match update_itm(&score.path, &itm_update) {
                    Ok(true) => println!("Updated score and ITM: {}", score.title),
                    Ok(false) => println!("Updated score: {} (no ITM file)", score.title),
                    Err(e) => {
                        println!("Updated score: {}", score.title);
                        eprintln!("Warning: Failed to update ITM file: {}", e);
                    }
                }
            }
        }
    }

    Ok(())
}

/// Split a comma-separated list of tags. An empty string gives an empty list.
fn parse_tags(list: &str) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for tag in list.split(',').map(str::trim).filter(|t| !t.is_empty()) {
        if !tags.iter().any(|t| t == tag) {
            tags.push(tag.to_string());
        }
    }
    tags
}
