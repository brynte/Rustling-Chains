//! Pictures of the players. They are kept on disk, so that PDGA is not asked for
//! the same ones again and again.

use crate::calendar::client;
use log::error;
use sea_orm::DatabaseConnection;
use std::path::PathBuf;
use std::time::Duration;
use tokio::sync::Semaphore;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const LARGEST: usize = 2_000_000;
/// How many are fetched at the same time.
static FETCHING: Semaphore = Semaphore::const_new(3);

fn folder() -> PathBuf {
    crate::mail::env("PORTRAITS")
        .unwrap_or_else(|| "cache/portraits".into())
        .into()
}

/// The size that the app needs, instead of the smallest or largest.
fn sized(url: &str) -> String {
    let Some((before, rest)) = url.split_once("/styles/") else {
        return url.to_owned();
    };
    match rest.split_once('/') {
        Some((_, after)) => format!("{before}/styles/medium/{after}"),
        None => url.to_owned(),
    }
}

/// None when the player has no picture, or it cannot be fetched.
pub async fn of(db: &DatabaseConnection, player: i32) -> Option<Vec<u8>> {
    let file = folder().join(player.to_string());
    let saved = tokio::fs::read(&file).await.ok();
    if let Some(bytes) = &saved {
        let age = tokio::fs::metadata(&file)
            .await
            .and_then(|m| m.modified())
            .ok()
            .and_then(|m| m.elapsed().ok())
            .unwrap_or_default();
        // An empty file says that there was none
        if age < DAY * if bytes.is_empty() { 1 } else { 30 } {
            return saved.filter(|b| !b.is_empty());
        }
    }
    let url = crate::get_player_image_path(db, player).await.ok()??;
    let _turn = FETCHING.acquire().await.ok()?;
    let new = match fetch(&sized(&url)).await {
        Ok(bytes) => bytes,
        Err(e) => {
            error!("Unable to fetch the picture of {player}: {e}");
            // Rather an old one than none
            if saved.as_ref().is_some_and(|b| !b.is_empty()) {
                return saved;
            }
            Vec::new()
        }
    };
    if let Err(e) = save(&file, &new).await {
        error!("Unable to save the picture of {player}: {e}");
    }
    Some(new).filter(|b| !b.is_empty())
}

async fn fetch(url: &str) -> Result<Vec<u8>, String> {
    let answer = client()?
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?;
    let is_image = answer
        .headers()
        .get("content-type")
        .and_then(|t| t.to_str().ok())
        .is_some_and(|t| t.starts_with("image/"));
    let bytes = answer.bytes().await.map_err(|e| e.to_string())?;
    if !is_image || bytes.len() > LARGEST {
        return Err("not a picture that can be used".into());
    }
    Ok(bytes.to_vec())
}

async fn save(file: &PathBuf, bytes: &[u8]) -> std::io::Result<()> {
    tokio::fs::create_dir_all(folder()).await?;
    // Two may be fetching it at once
    let part = file.with_extension(format!("{:x}.part", rand::random::<u64>()));
    tokio::fs::write(&part, bytes).await?;
    tokio::fs::rename(part, file).await
}

#[cfg(test)]
mod tests {
    #[test]
    fn chooses_the_size() {
        let url = |style| format!("https://www.pdga.com/files/styles/{style}/public/pictures/p.jpg?itok=1");
        assert_eq!(super::sized(&url("large")), url("medium"));
        assert_eq!(super::sized("https://x/p.jpg"), "https://x/p.jpg");
    }
}
