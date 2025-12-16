pub use sea_orm_migration::prelude::*;

mod m20220101_000001_create_table;
mod m20251211_152228_add_read_column;
mod m20251213_105938_add_columns_to_user;

pub struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![
            Box::new(m20220101_000001_create_table::Migration),
            Box::new(m20251211_152228_add_read_column::Migration),
            Box::new(m20251213_105938_add_columns_to_user::Migration),
        ]
    }
}
