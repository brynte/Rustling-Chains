//! The user's own account.

use crate::authenticate::UserAuthentication;
use crate::error::GenericError;
use rocket::serde::json::Json;
use rocket::serde::{Deserialize, Serialize};
use rocket::State;
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use rocket_okapi::openapi;
use sea_orm::DatabaseConnection;
use service::account;

type Done = Result<&'static str, GenericError>;

#[derive(Serialize, JsonSchema)]
pub struct Me {
    id: i32,
    username: String,
    admin: bool,
    /// Missing for accounts from before addresses were required
    email: Option<String>,
    /// None for the usual look
    theme: Option<String>,
    /// The last day whose results are shown; none for all
    results_until: Option<service::sea_orm::prelude::Date>,
    /// Whether results open before the first hole and not live
    results_from_start: bool,
}

#[openapi(tag = "User")]
#[get("/me")]
pub(crate) async fn get_me(user: UserAuthentication) -> Result<Json<Me>, GenericError> {
    let user = user.to_user_model()?;
    Ok(Json(Me {
        id: user.id,
        username: user.name.clone(),
        admin: user.admin,
        email: user.email.clone(),
        theme: user.theme.clone(),
        results_until: user.results_until,
        results_from_start: user.results_from_start,
    }))
}

#[derive(Deserialize, JsonSchema)]
pub struct NewEmail {
    email: String,
    /// Needed to replace an address
    password: Option<String>,
}

#[openapi(tag = "User")]
#[post("/me/email", data = "<new>")]
pub(crate) async fn set_my_email(
    user: UserAuthentication,
    db: &State<DatabaseConnection>,
    new: Json<NewEmail>,
) -> Done {
    account::set_email(db, user.to_user_model()?, &new.email, new.password.as_deref()).await?;
    Ok("Saved")
}

#[derive(Deserialize, JsonSchema)]
pub struct NewTheme {
    theme: String,
}

#[openapi(tag = "User")]
#[post("/me/theme", data = "<new>")]
pub(crate) async fn set_my_theme(
    user: UserAuthentication,
    db: &State<DatabaseConnection>,
    new: Json<NewTheme>,
) -> Done {
    account::set_theme(db.inner(), user.to_user_model()?.id, &new.theme).await?;
    Ok("Saved")
}

#[derive(Deserialize, JsonSchema)]
pub struct NewPassword {
    current: String,
    new: String,
}

#[openapi(tag = "User")]
#[post("/me/password", data = "<passwords>")]
pub(crate) async fn change_my_password(
    user: UserAuthentication,
    db: &State<DatabaseConnection>,
    passwords: Json<NewPassword>,
) -> Done {
    let id = user.to_user_model()?.id;
    let NewPassword { current, new } = passwords.into_inner();
    account::change_password(db, id, user.session()?, &current, new).await?;
    Ok("Saved")
}

#[derive(Deserialize, JsonSchema)]
pub struct ResetRequest {
    /// Username or e-mail address
    login: String,
}

#[openapi(tag = "User")]
#[post("/password-reset", data = "<request>")]
pub(crate) async fn request_password_reset(
    db: &State<DatabaseConnection>,
    request: Json<ResetRequest>,
) -> Done {
    account::request_reset(db, &request.login).await?;
    Ok("Sent, if there is such an account")
}

#[derive(Deserialize, JsonSchema)]
pub struct ResetConfirm {
    token: String,
    password: String,
}

#[openapi(tag = "User")]
#[post("/password-reset/confirm", data = "<confirm>")]
pub(crate) async fn confirm_password_reset(
    db: &State<DatabaseConnection>,
    confirm: Json<ResetConfirm>,
) -> Done {
    let ResetConfirm { token, password } = confirm.into_inner();
    account::confirm_reset(db, &token, password).await?;
    Ok("Saved")
}
