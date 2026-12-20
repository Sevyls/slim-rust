use super::{not_found, resolve_arg, respond_with_data};
use crate::domain::user::SharedUserRepository;
use slim::prelude::*;

/// `GET /users`
pub struct ListUsersAction {
    repository: SharedUserRepository,
}

impl FromContainer for ListUsersAction {
    fn from_container(c: &Container) -> slim::Result<Self> {
        Ok(Self { repository: (*c.get::<SharedUserRepository>()?).clone() })
    }
}

impl Action for ListUsersAction {
    async fn handle(&self, _req: Request, res: Response, _args: RouteArgs) -> slim::Result<Response> {
        let users = self.repository.find_all();
        tracing::info!("Users list was viewed.");
        respond_with_data(res, users, 200)
    }
}

/// `GET /users/{id}`
pub struct ViewUserAction {
    repository: SharedUserRepository,
}

impl FromContainer for ViewUserAction {
    fn from_container(c: &Container) -> slim::Result<Self> {
        Ok(Self { repository: (*c.get::<SharedUserRepository>()?).clone() })
    }
}

impl Action for ViewUserAction {
    async fn handle(&self, _req: Request, res: Response, args: RouteArgs) -> slim::Result<Response> {
        let id = resolve_arg(&args, "id")?;
        let user_id: u64 = id.parse().map_err(|_| HttpError::bad_request().with_message(format!("Invalid user id `{id}`.")))?;
        let user = self.repository.find_user_of_id(user_id).map_err(not_found)?;
        tracing::info!("User of id `{user_id}` was viewed.");
        respond_with_data(res, user, 200)
    }
}
