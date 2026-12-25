use rusqlite::Connection;

use crate::Error;

/// What turns an empty database into the current one, step by step. A step that has been
/// released is never edited: a change of the format is a new step at the end.
pub const STEPS: &[&str] = &[
    include_str!("schema/1.sql"),
    include_str!("schema/2.sql"),
    include_str!("schema/3.sql"),
    include_str!("schema/4.sql"),
    include_str!("schema/5.sql"),
    include_str!("schema/6.sql"),
    include_str!("schema/7.sql"),
    include_str!("schema/8.sql"),
];

/// Applies the steps that `db` has not been through yet, all of them or none.
pub fn migrate(db: &mut Connection, steps: &[&str]) -> Result<(), Error> {
    let found: u32 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let known = steps.len() as u32;
    if found > known {
        return Err(Error::Newer { found, known });
    }
    if found < known {
        let transaction = db.transaction()?;
        for step in &steps[found as usize..] {
            transaction.execute_batch(step)?;
        }
        transaction.pragma_update(None, "user_version", known)?;
        transaction.commit()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: &str = "CREATE TABLE notes (text TEXT); INSERT INTO notes VALUES ('kept')";

    fn notes(db: &Connection, column: &str) -> rusqlite::Result<String> {
        db.query_row(&format!("SELECT {column} FROM notes"), (), |row| row.get(0))
    }

    #[test]
    fn an_older_database_goes_through_the_steps_it_has_not_seen() {
        let mut db = Connection::open_in_memory().unwrap();
        migrate(&mut db, &[FIRST]).unwrap();
        let steps = [
            FIRST,
            "ALTER TABLE notes RENAME COLUMN text TO body",
            "UPDATE notes SET body = body || '!'",
        ];
        migrate(&mut db, &steps).unwrap();
        assert_eq!(notes(&db, "body").unwrap(), "kept!");
        migrate(&mut db, &steps).unwrap();
        assert_eq!(notes(&db, "body").unwrap(), "kept!");
    }

    #[test]
    fn a_step_that_fails_leaves_the_database_as_it_was() {
        let mut db = Connection::open_in_memory().unwrap();
        migrate(&mut db, &[FIRST]).unwrap();
        let rename = "ALTER TABLE notes RENAME COLUMN text TO body";
        assert!(migrate(&mut db, &[FIRST, rename, "UPDATE nothing SET x = 1"]).is_err());
        assert_eq!(notes(&db, "text").unwrap(), "kept");

        migrate(&mut db, &[FIRST, rename]).unwrap();
        assert_eq!(notes(&db, "body").unwrap(), "kept");
    }

    #[test]
    fn a_database_with_more_steps_than_are_known_is_refused() {
        let mut db = Connection::open_in_memory().unwrap();
        migrate(&mut db, &[FIRST, "UPDATE notes SET text = 'new'"]).unwrap();
        let refused = migrate(&mut db, &[FIRST]);
        assert!(
            matches!(refused, Err(Error::Newer { found: 2, known: 1 })),
            "{refused:?}"
        );
    }
}
