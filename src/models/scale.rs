use crate::db::entity;
use crate::error::{ForScoreError, Result};
use rusqlite::{Connection, OptionalExtension};

/// A value on a fixed scale (rating or difficulty).
///
/// `ZITEM` does not hold the number. `item_column` holds the primary key of a `ZMETA` row of
/// type `entity`, and `value_column` of that row holds the number.
pub struct Scale {
    pub name: &'static str,
    pub entity: i32,
    pub item_column: &'static str,
    pub value_column: &'static str,
    pub max: i32,
    /// Highest number that forscore-cli 2.7.0 and older accepted
    pub old_max: i64,
}

pub const RATING: Scale = Scale {
    name: "rating",
    entity: entity::RATING,
    item_column: "ZRATING",
    value_column: "ZVALUE5",
    max: 5,
    old_max: 6,
};

pub const DIFFICULTY: Scale = Scale {
    name: "difficulty",
    entity: entity::DIFFICULTY,
    item_column: "ZDIFFICULTY",
    value_column: "ZVALUE1",
    max: 3,
    old_max: 5,
};

impl Scale {
    /// Find the `ZMETA` row for a value.
    ///
    /// It is not confirmed how forScore creates a missing row, so this never creates one.
    pub fn find_row(&self, conn: &Connection, value: i32) -> Result<i64> {
        if !(1..=self.max).contains(&value) {
            return Err(ForScoreError::InvalidScaleValue {
                name: self.name,
                value,
                max: self.max,
            });
        }

        conn.query_row(
            &format!(
                "SELECT Z_PK FROM ZMETA WHERE Z_ENT = ? AND {} = ? ORDER BY Z_PK LIMIT 1",
                self.value_column
            ),
            [self.entity, value],
            |row| row.get(0),
        )
        .optional()?
        .ok_or(ForScoreError::MissingScaleRow {
            name: self.name,
            value,
        })
    }

    /// Link an item to a `ZMETA` row from `find_row`
    pub fn link(&self, conn: &Connection, item_id: i64, row_id: i64) -> Result<()> {
        conn.execute(
            &format!("UPDATE ZITEM SET {} = ? WHERE Z_PK = ?", self.item_column),
            [row_id, item_id],
        )?;
        Ok(())
    }
}
