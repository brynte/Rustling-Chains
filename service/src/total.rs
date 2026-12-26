//! The standings of a main tournament and its sub-tournaments together, where the
//! points of each are worth what its rules say.

use crate::dto::User;
use crate::error::GenericError;
use crate::{parts, rules};
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::ConnectionTrait;
use serde::Serialize;
use std::collections::BTreeMap;

type Result<T> = std::result::Result<T, GenericError>;

#[derive(Serialize, JsonSchema, Debug)]
struct Column {
    id: i32,
    name: String,
    /// In percent
    weight: u32,
}

#[derive(Serialize, JsonSchema, Debug)]
struct Row {
    user: User,
    /// What each part gives, in the order of the columns
    scores: Vec<i32>,
    total: i32,
}

#[derive(Serialize, JsonSchema, Debug)]
pub struct Total {
    parts: Vec<Column>,
    /// Best first
    rows: Vec<Row>,
}

fn weighed(score: i32, percent: u32) -> i32 {
    (f64::from(score) * f64::from(percent) / 100.0).round() as i32
}

/// The same whichever of the parts is asked about.
pub async fn show(db: &impl ConnectionTrait, id: i32) -> Result<Total> {
    let mut main = rules::find(db, id).await?;
    if let Some(parent) = main.parent_id {
        main = rules::find(db, parent).await?;
    }
    let subs = parts::subs_of(db, main.id).await?;
    let mut columns = Vec::new();
    let mut rows: BTreeMap<i32, Row> = BTreeMap::new();
    for (i, t) in std::iter::once(main).chain(subs).enumerate() {
        let weight = rules::of(&t).weight.unwrap_or(100);
        for p in crate::get_user_participants_in_tournament(db, t.id).await? {
            let row = rows.entry(p.user.id).or_insert_with(|| Row {
                user: p.user,
                scores: Vec::new(),
                total: 0,
            });
            let score = weighed(p.score, weight);
            row.scores.resize(i, 0);
            row.scores.push(score);
            row.total += score;
        }
        columns.push(Column {
            id: t.id,
            name: t.name,
            weight,
        });
    }
    let mut rows: Vec<Row> = rows.into_values().collect();
    for r in &mut rows {
        r.scores.resize(columns.len(), 0);
    }
    rows.sort_by_key(|r| (-r.total, r.user.username.to_lowercase()));
    Ok(Total { parts: columns, rows })
}

#[cfg(test)]
mod tests {
    use super::weighed;

    #[test]
    fn weighs() {
        assert_eq!([weighed(75, 50), weighed(-3, 100), weighed(9, 0)], [38, -3, 0]);
    }
}
