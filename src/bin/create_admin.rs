//! Create an admin login, or give an existing user admin rights and a new password.
//! The password is read from stdin so that it never shows in the process list:
//!   printf %s "$PASSWORD" | create_admin <username>
use std::io::Read;

use entity::{user, user_authentication};
use migration::MigratorTrait;
use sea_orm::ActiveValue::Set;
use sea_orm::{sea_query::OnConflict, ColumnTrait, EntityTrait, QueryFilter, TransactionTrait};

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();
    let name = std::env::args().nth(1).expect("usage: create_admin <username>");
    let mut password = String::new();
    std::io::stdin()
        .read_to_string(&mut password)
        .expect("password on stdin");
    let password = password.trim_end_matches('\n');
    assert!(
        password.len() >= 12,
        "the password must be at least 12 characters"
    );
    let hashed_password = service::password::hash(password)
        .await
        .expect("hashing should work");

    let db = api::get_db().await;
    migration::Migrator::up(&db, None)
        .await
        .expect("database migration failed");
    let txn = db.begin().await.expect("begin");

    user::Entity::insert(user::ActiveModel {
        name: Set(name.clone()),
        admin: Set(true),
        ..Default::default()
    })
    .on_conflict(
        OnConflict::column(user::Column::Name)
            .update_column(user::Column::Admin)
            .to_owned(),
    )
    .exec_without_returning(&txn)
    .await
    .expect("insert user");
    let user = user::Entity::find()
        .filter(user::Column::Name.eq(&name))
        .one(&txn)
        .await
        .expect("find user")
        .expect("user exists");
    user_authentication::Entity::insert(user_authentication::ActiveModel {
        user_id: Set(user.id),
        hashed_password: Set(hashed_password),
    })
    .on_conflict(
        OnConflict::column(user_authentication::Column::UserId)
            .update_column(user_authentication::Column::HashedPassword)
            .to_owned(),
    )
    .exec_without_returning(&txn)
    .await
    .expect("insert password");
    txn.commit().await.expect("commit");
    println!("{name} is an admin (id {})", user.id);
}
