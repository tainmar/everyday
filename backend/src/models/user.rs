use laravel::auth::{Authenticatable, RememberToken};
use laravel::hash::PasswordHash;
use laravel::model::{Faker, HasMany, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::{AccessToken, Track};

#[model]
#[derive(Authenticatable)]
pub struct User {
    pub id: u64,
    #[auth(username)]
    #[serde(skip)]
    pub apple_sub: String,
    #[default]
    pub name: String,
    pub email: Option<String>,
    pub email_verified_at: Option<Timestamp>,
    #[serde(skip)]
    pub password: PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[has_many]
    pub tracks: HasMany<Track>,
    #[has_many]
    pub access_tokens: HasMany<AccessToken>,
}

#[factory(User)]
pub struct UserFactory;

impl UserFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<User> {
        create!(User {
            apple_sub: fake.unique().alphanumeric(24),
            name: fake.name(),
            email: fake.unique().email(),
            password: "password",
        })
    }
}
