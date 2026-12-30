/*
 * Copyright (c) 2023-2026 Bastiaan van der Plaat
 *
 * SPDX-License-Identifier: MIT
 */

use anyhow::Result;
use bsql::{Connection, run_migrations};

use crate::models::{Person, Relation};

// MARK: Context
#[derive(Clone)]
pub(crate) struct Context {
    pub database: Connection,
}

impl Context {
    pub(crate) fn with_database(path: &str) -> Result<Self> {
        let database = small_web_framework::open_database(path)?;
        run_migrations!(database, "src/migrations")?;
        database_seed(&database)?;
        Ok(Self { database })
    }

    #[cfg(test)]
    pub(crate) fn with_test_database() -> Result<Self> {
        let database = small_web_framework::open_test_database()?;
        run_migrations!(database, "src/migrations")?;
        Ok(Self { database })
    }
}

// MARK: Database Helpers
pub(crate) trait DatabaseHelpers {
    fn insert_person(&self, person: Person) -> Result<()>;
}

impl DatabaseHelpers for Connection {
    fn insert_person(&self, person: Person) -> Result<()> {
        self.execute(
            format!(
                "INSERT INTO persons ({}) VALUES ({})",
                Person::columns(),
                Person::values()
            ),
            person,
        )?;
        Ok(())
    }
}

fn database_seed(database: &Connection) -> Result<()> {
    database.transaction(|database| {
        // Insert persons
        if database.query_some::<i64>("SELECT COUNT(id) FROM persons", ())? == 0 {
            database.insert_person(Person {
                name: "Bastiaan".to_string(),
                age_in_years: 20,
                relation: Relation::Me,
                ..Default::default()
            })?;
            database.insert_person(Person {
                name: "Sander".to_string(),
                age_in_years: 19,
                relation: Relation::Brother,
                ..Default::default()
            })?;
            database.insert_person(Person {
                name: "Leonard".to_string(),
                age_in_years: 16,
                relation: Relation::Brother,
                ..Default::default()
            })?;
            database.insert_person(Person {
                name: "Jiska".to_string(),
                age_in_years: 14,
                relation: Relation::Sister,
                ..Default::default()
            })?;
        }
        Ok(())
    })
}
