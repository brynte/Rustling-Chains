//! What users do with their own account: e-mail address, password and a
//! forgotten password.

use crate::admin::{db_error, end_sessions, unique_or};
use crate::error::GenericError;
use crate::mail::{env, Mailer};
use chrono::{Duration, Utc};
use entity::{password_reset, user, user_authentication, user_cookies};
use log::error;
use rand::distributions::Alphanumeric;
use rand::Rng;
use sea_orm::sea_query::{Expr, Func};
use sea_orm::ActiveValue::Set;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DatabaseConnection, EntityTrait,
    IntoActiveModel, QueryFilter, TransactionTrait,
};
use sha2::{Digest, Sha256};

type Result<T> = std::result::Result<T, GenericError>;

const MIN_PASSWORD: usize = 8;
/// How long a link works.
const LINK_MINUTES: i64 = 60;
/// At most one mail per account this often, however often the form is sent.
const RESEND_MINUTES: i64 = 2;
pub const EMAIL_TAKEN: &str = "Another account has this e-mail address";

pub fn check_password(password: &str) -> Result<()> {
    if password.chars().count() < MIN_PASSWORD {
        return Err(GenericError::BadRequest(
            "The password must be at least 8 characters",
        ));
    }
    Ok(())
}

pub fn checked_email(email: &str) -> Result<String> {
    let email = email.trim();
    // lettre also takes addresses without a dot in the domain, which are typing errors here
    let domain_ok = email
        .rsplit_once('@')
        .is_some_and(|(_, d)| d.contains('.') && !d.starts_with('.') && !d.ends_with('.'));
    if domain_ok && email.parse::<lettre::Address>().is_ok() {
        Ok(email.to_owned())
    } else {
        Err(GenericError::BadRequest("That is not an e-mail address"))
    }
}

async fn require_password(db: &impl ConnectionTrait, user_id: i32, password: &str) -> Result<()> {
    let stored = user_authentication::Entity::find_by_id(user_id)
        .one(db)
        .await
        .map_err(db_error)?;
    if let Some(s) = stored {
        if crate::password::matches(password, &s.hashed_password).await {
            return Ok(());
        }
    }
    Err(GenericError::NotPermitted("The current password is wrong"))
}

/// Whoever controls the address can take over the account, so changing it takes
/// the password. Giving the first address does not.
pub async fn set_email(
    db: &DatabaseConnection,
    user: &user::Model,
    email: &str,
    password: Option<&str>,
) -> Result<()> {
    let email = checked_email(email)?;
    if user.email.is_some() {
        require_password(db, user.id, password.unwrap_or_default()).await?;
    }
    let mut user = user.clone().into_active_model();
    user.email = Set(Some(email));
    user.update(db).await.map_err(|e| unique_or(e, EMAIL_TAKEN))?;
    Ok(())
}

/// The looks of the site, which has their colours.
const THEMES: [&str; 5] = ["rust", "forest", "midnight", "daylight", "contrast"];

pub async fn set_theme(db: &DatabaseConnection, user_id: i32, theme: &str) -> Result<()> {
    if !THEMES.contains(&theme) {
        return Err(GenericError::BadRequest("There is no such theme"));
    }
    user::Entity::update_many()
        .col_expr(user::Column::Theme, Expr::value(theme))
        .filter(user::Column::Id.eq(user_id))
        .exec(db)
        .await
        .map_err(db_error)?;
    Ok(())
}

/// Also logs out every other browser; `session` is the one asking.
pub async fn change_password(
    db: &DatabaseConnection,
    user_id: i32,
    session: &str,
    current: &str,
    new: String,
) -> Result<()> {
    require_password(db, user_id, current).await?;
    check_password(&new)?;
    crate::update_password(db, user_id, new).await?;
    user_cookies::Entity::delete_many()
        .filter(user_cookies::Column::UserId.eq(user_id))
        .filter(user_cookies::Column::Cookie.ne(session))
        .exec(db)
        .await
        .map_err(db_error)?;
    Ok(())
}

/// Only the hash is stored, so that the database alone does not open accounts.
pub(crate) fn token_hash(token: &str) -> String {
    format!("{:x}", Sha256::digest(token.as_bytes()))
}

pub(crate) fn new_token() -> String {
    rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(40)
        .map(char::from)
        .collect()
}

/// For links in mails. Never built from the request's own Host header, which
/// the sender chooses.
pub(crate) fn site() -> String {
    let site = env("PUBLIC_URL").unwrap_or_else(|| "https://rustlingchains.levandevideo.se".into());
    site.trim_end_matches('/').to_owned()
}

/// Mails a link to the account with this username or address. The answer is the
/// same when there is none, so that it does not tell who has an account.
pub async fn request_reset(db: &DatabaseConnection, login: &str) -> Result<()> {
    let mailer = match Mailer::from_env() {
        Ok(Some(mailer)) => mailer,
        other => {
            if let Err(e) = other {
                error!("The mail settings are wrong: {e}");
            }
            return Err(GenericError::BadRequest(
                "The server cannot send e-mail yet. Ask an admin for a new password",
            ));
        }
    };
    let db = db.clone();
    let login = login.trim().to_lowercase();
    // Not awaited: the time it takes would tell whether the account exists
    tokio::spawn(async move {
        if let Err(e) = send_links(&db, &mailer, &login).await {
            error!("Unable to send a password reset: {e:?}");
        }
    });
    Ok(())
}

async fn send_links(db: &DatabaseConnection, mailer: &Mailer, login: &str) -> Result<()> {
    let now = Utc::now().fixed_offset();
    password_reset::Entity::delete_many()
        .filter(password_reset::Column::CreatedAt.lt(now - Duration::minutes(LINK_MINUTES)))
        .exec(db)
        .await
        .map_err(db_error)?;
    let lower = |column| Expr::expr(Func::lower(Expr::col((user::Entity, column))));
    let users = user::Entity::find()
        .filter(
            Condition::any()
                .add(lower(user::Column::Name).eq(login))
                .add(lower(user::Column::Email).eq(login)),
        )
        .all(db)
        .await
        .map_err(db_error)?;
    for user in users {
        let Some(email) = user.email else { continue };
        let recent = password_reset::Entity::find()
            .filter(password_reset::Column::UserId.eq(user.id))
            .filter(password_reset::Column::CreatedAt.gt(now - Duration::minutes(RESEND_MINUTES)))
            .one(db)
            .await
            .map_err(db_error)?;
        if recent.is_some() {
            continue;
        }
        let token = new_token();
        password_reset::ActiveModel {
            token_hash: Set(token_hash(&token)),
            user_id: Set(user.id),
            created_at: Set(now),
        }
        .insert(db)
        .await
        .map_err(db_error)?;
        let text = format!(
            "Hi {}!\n\nSomeone, hopefully you, asked for a new password on Rustling Chains. \
             Choose one here:\n\n{}/#/reset/{token}\n\n\
             The link works for one hour and only once. If you did not ask for this, \
             ignore this mail: your password has not changed.\n",
            user.name,
            site(),
        );
        if let Err(e) = mailer.send(&email, "New password on Rustling Chains", text).await {
            error!("Unable to mail a password reset: {e}");
            // Let the user try again at once
            password_reset::Entity::delete_by_id(token_hash(&token))
                .exec(db)
                .await
                .map_err(db_error)?;
        }
    }
    Ok(())
}

pub async fn confirm_reset(db: &DatabaseConnection, token: &str, password: String) -> Result<()> {
    check_password(&password)?;
    let txn = db.begin().await.map_err(db_error)?;
    let oldest = Utc::now().fixed_offset() - Duration::minutes(LINK_MINUTES);
    let reset = password_reset::Entity::find_by_id(token_hash(token))
        .filter(password_reset::Column::CreatedAt.gt(oldest))
        .one(&txn)
        .await
        .map_err(db_error)?
        .ok_or(GenericError::BadRequest(
            "The link has expired or has been used. Ask for a new one",
        ))?;
    // Whoever deletes the link gets to use it, should two requests come at once
    let deleted = password_reset::Entity::delete_many()
        .filter(password_reset::Column::UserId.eq(reset.user_id))
        .exec(&txn)
        .await
        .map_err(db_error)?;
    if deleted.rows_affected == 0 {
        return Err(GenericError::BadRequest(
            "The link has expired or has been used. Ask for a new one",
        ));
    }
    crate::update_password(&txn, reset.user_id, password).await?;
    end_sessions(&txn, reset.user_id).await?;
    txn.commit().await.map_err(db_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert_eq!(checked_email(" a@b.se ").unwrap(), "a@b.se");
        assert!(checked_email("björn@exempel.se").is_ok());
        for bad in [
            "",
            "a",
            "a@b",
            "a@.se",
            "a@b.",
            "a b@c.se",
            "a@b.se, c@d.se",
            "a@b.se\nBcc: c@d.se",
        ] {
            assert!(checked_email(bad).is_err(), "{bad}");
        }
    }
}
