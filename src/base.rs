use dotenvy::var;
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, Condition, Database, DatabaseConnection,
    EntityTrait, QueryFilter,
};

use crate::{
    crypto::{self, create_jwt, hash_password},
    entity::{mail, users},
};

#[derive(thiserror::Error, Debug)]
pub enum BaseError {
    #[error("username is taken")]
    InvalidUsername,
    #[error("wrong password")]
    InvalidPassword,
    #[error("internal error: {0}")]
    InternalError(String),
}

#[derive(Clone)]
pub struct Base {
    pub db: DatabaseConnection,
    secret: String,
}

impl Base {
    pub async fn new() -> anyhow::Result<Self> {
        let db_url = var("DATABASE_URL")?;
        log::debug!("db url: {}", db_url);
        let db = Database::connect(db_url).await?;
        let secret = var("JWT_SECRET")?;
        Ok(Base { db, secret })
    }

    pub async fn new_mail(
        &self,
        sender_id: i32,
        receiver_id: i32,
        theme: String,
        text: String,
    ) -> Result<(), anyhow::Error> {
        let mail = mail::ActiveModel {
            sender_id: Set(sender_id),
            receiver_id: Set(receiver_id),
            theme: Set(theme),
            text: Set(text),
            read_status: Set("Unread".to_string()),
            ..Default::default()
        };
        log::debug!("Trying to insert mail");
        let mail = mail.insert(&self.db).await?;
        log::info!("Mail {:?} has been inserted", mail);
        Ok(())
    }

    pub async fn get_mail(
        &self,
        user_id: i32,
        get_read: bool,
        get_unread: bool,
        get_sent: bool,
    ) -> Result<Vec<mail::Model>, anyhow::Error> {
        if get_read {
            let mails: Vec<mail::Model> = mail::Entity::find()
                .filter(mail::Column::ReceiverId.eq(user_id))
                .filter(mail::Column::ReadStatus.eq("Read"))
                .all(&self.db)
                .await
                .unwrap();
            return Ok(mails);
        } else if get_unread {
            let mails: Vec<mail::Model> = mail::Entity::find()
                .filter(mail::Column::ReceiverId.eq(user_id))
                .filter(mail::Column::ReadStatus.eq("Unread"))
                .all(&self.db)
                .await
                .unwrap();
            return Ok(mails);
        } else if get_sent {
            let mails: Vec<mail::Model> = mail::Entity::find()
                .filter(mail::Column::SenderId.eq(user_id))
                .all(&self.db)
                .await
                .unwrap();
            return Ok(mails);
        } else {
            let mails: Vec<mail::Model> = mail::Entity::find()
                .filter(
                    Condition::any()
                        .add(mail::Column::ReceiverId.eq(user_id))
                        .add(mail::Column::SenderId.eq(user_id)),
                )
                .all(&self.db)
                .await
                .unwrap();
            return Ok(mails);
        }
    }

    pub async fn get_id_by_username(&self, username: String) -> Option<i32> {
        let user = users::Entity::find()
            .filter(users::Column::Username.eq(username))
            .one(&self.db)
            .await
            .unwrap();

        match user {
            Some(user) => Some(user.id),
            None => None,
        }
    }

    pub async fn get_username_by_id(&self, id: i32) -> Option<String> {
        let user = users::Entity::find_by_id(id).one(&self.db).await.unwrap();
        match user {
            Some(user) => Some(user.username),
            None => None,
        }
    }

    pub async fn username_validation(&self, username: &String) -> bool {
        match users::Entity::find()
            .filter(users::Column::Username.eq(username))
            .one(&self.db)
            .await
            .unwrap()
        {
            Some(_) => return false,
            None => return true,
        }
    }

    pub async fn register_user(
        &self,
        username: String,
        password: String,
    ) -> Result<String, BaseError> {
        if !self.username_validation(&username).await {
            return Err(BaseError::InvalidUsername);
        }

        let password_hash = hash_password(password)?;
        println!("{}", password_hash);

        let user = users::ActiveModel {
            username: Set(username),
            password_hash: Set(password_hash),
            ..Default::default()
        };

        log::debug!("Trying to insert new user");
        let user = user.insert(&self.db).await.unwrap();
        log::info!("User {:?} has been inserted", user);

        Ok(create_jwt(user.id, &self.secret))
    }

    pub async fn login_user(
        &self,
        username: String,
        password: String,
    ) -> Result<String, BaseError> {
        match users::Entity::find()
            .filter(users::Column::Username.eq(username))
            .one(&self.db)
            .await
        {
            Ok(user) => match user {
                Some(user) => {
                    if crypto::verify_password(password, user.password_hash)? {
                        Ok(create_jwt(user.id, &self.secret))
                    } else {
                        Err(BaseError::InvalidPassword)
                    }
                }
                None => Err(BaseError::InvalidUsername),
            },
            Err(error) => Err(BaseError::InternalError(format!("{error}"))),
        }
    }
}
