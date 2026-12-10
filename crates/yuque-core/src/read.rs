use crate::{
    auth::{self, Session},
    http::{self, Route},
};
use reqwest::StatusCode;
use serde_json::{Value, json};
use std::io;

#[derive(Clone, Copy)]
pub enum Query {
    User,
    Books,
}

fn project(query: Query, status: StatusCode, body: Option<&Value>) -> io::Result<Value> {
    if status == StatusCode::UNAUTHORIZED {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Not authenticated; run yuque auth login",
        ));
    }
    if !status.is_success() {
        return Err(io::Error::other(format!("Yuque HTTP {}", status.as_u16())));
    }
    let invalid = || io::Error::other("Unexpected Yuque response");
    let data = body
        .and_then(|value| value.get("data"))
        .ok_or_else(invalid)?;
    match query {
        Query::User => {
            if auth::classify(status, body) != Session::Authenticated {
                return Err(invalid());
            }
            Ok(json!({"id": data["id"], "login": data["login"], "name": data["name"]}))
        }
        Query::Books => {
            let books = data.as_array().ok_or_else(invalid)?;
            let mut result = Vec::with_capacity(books.len());
            for book in books {
                if !book
                    .get("id")
                    .and_then(Value::as_u64)
                    .is_some_and(|id| id > 0)
                    || !book.get("name").is_some_and(Value::is_string)
                {
                    return Err(invalid());
                }
                result.push(json!({
                    "id": book["id"],
                    "name": book["name"],
                    "slug": book["slug"],
                    "namespace": book["namespace"]
                }));
            }
            Ok(json!(result))
        }
    }
}

pub fn execute(query: Query) -> io::Result<String> {
    let cookie = match auth::credential()?.get_password() {
        Ok(cookie) => cookie,
        Err(keyring::Error::NoEntry) => {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Not authenticated; run yuque auth login",
            ));
        }
        Err(_) => return Err(io::Error::other("Could not read credential")),
    };
    let route = match query {
        Query::User => Route::User,
        Query::Books => Route::Books,
    };
    let (status, body) = http::get(&cookie, route)?;
    Ok(project(query, status, body.as_ref())?.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_projection_excludes_private_fields() {
        let body = json!({"data":{"id":1,"login":"alice","name":"Alice","email":"private"}});
        let result = project(Query::User, StatusCode::OK, Some(&body)).unwrap();
        assert_eq!(result, json!({"id":1,"login":"alice","name":"Alice"}));
    }

    #[test]
    fn books_validate_shape() {
        let body = json!({"data":[{"id":1,"name":"Notes","slug":"notes","secret":"hidden"}]});
        let result = project(Query::Books, StatusCode::OK, Some(&body)).unwrap();
        assert_eq!(
            result,
            json!([{"id":1,"name":"Notes","slug":"notes","namespace":null}])
        );
        for body in [json!({}), json!({"data":{}}), json!({"data":[{"id":0}]})] {
            assert!(project(Query::Books, StatusCode::OK, Some(&body)).is_err());
        }
        assert_eq!(
            project(Query::Books, StatusCode::UNAUTHORIZED, None)
                .unwrap_err()
                .kind(),
            io::ErrorKind::PermissionDenied
        );
    }
}
