//! How passwords are kept: as Argon2id hashes, each with its own salt. Those
//! from before are bcrypt's, and are replaced when their user logs in.

use crate::error::GenericError;
use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};
use entity::user_authentication;
use log::error;
use sea_orm::sea_query::Expr;
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter};
use tokio::sync::Semaphore;

/// In KiB. What each guess costs an attacker too.
const MEMORY: u32 = 64 * 1024;
const PASSES: u32 = 3;
const LANES: u32 = 1;

/// So that many logins at once cannot use up the memory or all processors.
static AT_ONCE: Semaphore = Semaphore::const_new(2);

fn argon2() -> Argon2<'static> {
    let params = Params::new(MEMORY, PASSES, LANES, None).expect("the numbers above are allowed");
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
}

fn hash_now(password: &str) -> Option<String> {
    let salt = SaltString::generate(&mut OsRng);
    let hash = argon2().hash_password(password.as_bytes(), &salt).ok()?;
    Some(hash.to_string())
}

fn matches_now(password: &str, hashed: &str) -> bool {
    if is_bcrypt(hashed) {
        return bcrypt::verify(password, hashed).unwrap_or(false);
    }
    // With the numbers in the hash, which may be older than the ones above
    PasswordHash::new(hashed).is_ok_and(|h| argon2().verify_password(password.as_bytes(), &h).is_ok())
}

fn is_bcrypt(hashed: &str) -> bool {
    hashed.starts_with("$2")
}

/// Whether it was made in another way than new ones are.
fn is_old(hashed: &str) -> bool {
    !hashed.starts_with(&format!("$argon2id$v=19$m={MEMORY},t={PASSES},p={LANES}$"))
}

/// Away from the threads that answer requests, as it takes a while.
async fn heavy<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let _turn = AT_ONCE.acquire().await.ok()?;
    tokio::task::spawn_blocking(work).await.ok()
}

pub async fn hash(password: &str) -> Result<String, GenericError> {
    let password = password.to_owned();
    heavy(move || hash_now(&password))
        .await
        .flatten()
        .ok_or(GenericError::UnknownError("Unable to save the password"))
}

pub(crate) async fn matches(password: &str, hashed: &str) -> bool {
    let (password, hashed) = (password.to_owned(), hashed.to_owned());
    heavy(move || matches_now(&password, &hashed))
        .await
        .unwrap_or(false)
}

/// After the right password has been given. The login works even if this fails.
pub(crate) async fn renew(db: &impl ConnectionTrait, user: i32, password: &str, hashed: &str) {
    if !is_old(hashed) {
        return;
    }
    let Ok(new) = hash(password).await else {
        return error!("Unable to renew the password hash of user {user}");
    };
    let saved = user_authentication::Entity::update_many()
        .col_expr(user_authentication::Column::HashedPassword, Expr::value(new))
        .filter(user_authentication::Column::UserId.eq(user))
        // Not if the password has been changed meanwhile
        .filter(user_authentication::Column::HashedPassword.eq(hashed))
        .exec(db)
        .await;
    if let Err(e) = saved {
        error!("Unable to renew the password hash of user {user}: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_the_right_password_matches() {
        let old = bcrypt::hash("right password", 4).unwrap();
        let new = hash("right password").await.unwrap();
        assert!(is_old(&old) && !is_old(&new), "{new}");
        for hashed in [&old, &new] {
            assert!(matches("right password", hashed).await);
            assert!(!matches("wrong password", hashed).await);
            assert!(!matches("", hashed).await);
        }
        for broken in ["not a hash", "", "$2b$", "$argon2id$v=19$m=65536,t=3,p=1$"] {
            assert!(!matches("right password", broken).await, "{broken}");
        }
    }

    #[test]
    fn the_same_password_gives_different_hashes() {
        assert_ne!(hash_now("åäö password"), hash_now("åäö password"));
    }

    /// bcrypt only looked at the first 72 bytes.
    #[test]
    fn all_of_a_long_password_counts() {
        let long = "x".repeat(80);
        let hashed = hash_now(&long).unwrap();
        assert!(matches_now(&long, &hashed));
        assert!(!matches_now(&long[..79], &hashed));
    }

    /// Hashes from before the numbers were changed still work, and are renewed.
    #[test]
    fn other_numbers() {
        let params = Params::new(1024, 1, 1, None).unwrap();
        let weak = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
        let salt = SaltString::generate(&mut OsRng);
        let hashed = weak.hash_password(b"password", &salt).unwrap().to_string();
        assert!(matches_now("password", &hashed) && is_old(&hashed));
    }
}
