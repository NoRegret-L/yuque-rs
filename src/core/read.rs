use super::{
    Core,
    auth::{self, Session},
    ports::Route,
};
use reqwest::StatusCode;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeSet, io};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SearchScope {
    #[default]
    Related,
    Public,
}

impl SearchScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Related => "related",
            Self::Public => "public",
        }
    }

    pub fn prepare(self, query: &str) -> io::Result<String> {
        let lower = query.to_ascii_lowercase();
        if query.trim().is_empty()
            || lower.contains("is:related")
            || lower.contains("is:public")
            || (self == Self::Related && lower.contains("url:"))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Use --scope for visibility; url: requires --scope public",
            ));
        }
        Ok(format!("{query} is:{}", self.as_str()))
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Book {
    pub book_id: u64,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Document {
    pub book_id: u64,
    pub doc_id: u64,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListDocuments {
    pub book_id: u64,
    #[serde(default)]
    pub check_catalog: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GetDocument {
    pub book_id: u64,
    pub doc_id: u64,
    /// Return Markdown instead of native content.
    #[serde(default)]
    pub markdown: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Search {
    pub query: String,
    #[serde(default)]
    pub scope: SearchScope,
    pub page: Option<u64>,
}

impl ListDocuments {
    pub fn execute(&self, core: &Core<'_>) -> io::Result<Value> {
        let query = if self.check_catalog {
            Query::DocsCheck(self.book_id)
        } else {
            Query::Docs(self.book_id)
        };
        execute(core, query)
    }
}

impl GetDocument {
    pub fn execute(&self, core: &Core<'_>) -> io::Result<Value> {
        let query = if self.markdown {
            Query::Markdown {
                book: self.book_id,
                doc: self.doc_id,
            }
        } else {
            Query::Doc {
                book: self.book_id,
                doc: self.doc_id,
            }
        };
        execute(core, query)
    }
}

impl Search {
    pub fn execute(&self, core: &Core<'_>) -> io::Result<Value> {
        execute(
            core,
            Query::Search {
                query: &self.query,
                page: self.page.unwrap_or(1),
                scope: self.scope,
            },
        )
    }
}

#[derive(Clone, Copy)]
pub enum Query<'a> {
    User,
    Books,
    Search {
        query: &'a str,
        page: u64,
        scope: SearchScope,
    },
    Book(u64),
    Toc(u64),
    Docs(u64),
    DocsCheck(u64),
    Doc {
        book: u64,
        doc: u64,
    },
    Markdown {
        book: u64,
        doc: u64,
    },
}

pub(crate) fn project(
    query: Query<'_>,
    status: StatusCode,
    body: Option<&Value>,
) -> io::Result<Value> {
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
        Query::Books | Query::Book(_) => {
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
                    "slug": book["slug"]
                }));
            }
            if let Query::Book(id) = query {
                return result
                    .into_iter()
                    .find(|book| book["id"].as_u64() == Some(id))
                    .ok_or_else(|| io::Error::other("Book not found in personal listing"));
            }
            Ok(json!(result))
        }
        Query::Search { page, scope, .. } => {
            let hits = data
                .get("hits")
                .and_then(Value::as_array)
                .ok_or_else(invalid)?;
            let mut result = Vec::with_capacity(hits.len());
            for hit in hits {
                if !hit.is_object() {
                    return Err(invalid());
                }
                let mut item = fields(
                    hit,
                    &[
                        "id",
                        "title",
                        "abstract",
                        "type",
                        "url",
                        "book_name",
                        "slug",
                    ],
                );
                if let Some(record) = hit.get("_record").filter(|record| record.is_object()) {
                    item["doc"] = fields(record, &["id", "book_id", "slug", "title", "format"]);
                }
                result.push(item);
            }
            Ok(json!({
                "page": page,
                "scope": scope.as_str(),
                "returned": result.len(),
                "total": data.get("totalHits").and_then(Value::as_u64),
                "error_hits": data.get("errorHits").and_then(Value::as_u64),
                "data": result
            }))
        }
        Query::Toc(_) => {
            let nodes = data.as_array().ok_or_else(invalid)?;
            let mut result = Vec::with_capacity(nodes.len());
            for node in nodes {
                if !node.get("uuid").is_some_and(Value::is_string) {
                    return Err(invalid());
                }
                result.push(fields(
                    node,
                    &[
                        "uuid",
                        "type",
                        "title",
                        "url",
                        "doc_id",
                        "slug",
                        "level",
                        "depth",
                        "parent_uuid",
                        "child_uuid",
                        "sibling_uuid",
                        "prev_uuid",
                    ],
                ));
            }
            Ok(json!(result))
        }
        Query::Docs(_) | Query::DocsCheck(_) => {
            let docs = data.as_array().ok_or_else(invalid)?;
            let mut result = Vec::with_capacity(docs.len());
            for doc in docs {
                validate_doc(doc)?;
                result.push(fields(
                    doc,
                    &["id", "title", "slug", "format", "updated_at"],
                ));
            }
            Ok(json!({
                "returned": result.len(),
                "total": body.and_then(|value| value.pointer("/meta/total")).and_then(Value::as_u64),
                "data": result
            }))
        }
        Query::Doc { book, doc } | Query::Markdown { book, doc } => {
            validate_doc(data)?;
            if data
                .get("book_id")
                .is_some_and(|id| id.as_u64() != Some(book))
            {
                return Err(io::Error::other("Yuque book ID mismatch"));
            }
            if data["id"].as_u64() != Some(doc) {
                return Err(io::Error::other("Yuque document ID mismatch"));
            }
            if matches!(query, Query::Markdown { .. }) {
                let markdown = data["sourcecode"]
                    .as_str()
                    .ok_or_else(|| io::Error::other("Yuque Markdown response has no sourcecode"))?;
                let mut result = fields(data, &["id", "title", "slug", "format", "updated_at"]);
                result["body"] = json!(markdown);
                result["body_format"] = json!("markdown");
                return Ok(result);
            }
            if !["body", "content", "body_asl", "content_html"]
                .iter()
                .any(|key| data.get(key).is_some_and(Value::is_string))
            {
                return Err(io::Error::other(
                    "Yuque document has no recognized text field",
                ));
            }
            Ok(fields(
                data,
                &[
                    "id",
                    "title",
                    "slug",
                    "format",
                    "updated_at",
                    "body",
                    "content",
                    "body_asl",
                    "content_html",
                ],
            ))
        }
    }
}

fn fields(value: &Value, keys: &[&str]) -> Value {
    Value::Object(
        keys.iter()
            .filter_map(|key| {
                value
                    .get(*key)
                    .map(|value| ((*key).to_owned(), value.clone()))
            })
            .collect(),
    )
}

fn validate_doc(value: &Value) -> io::Result<()> {
    if value
        .get("id")
        .and_then(Value::as_u64)
        .is_some_and(|id| id > 0)
        && value.get("title").is_some_and(Value::is_string)
    {
        Ok(())
    } else {
        Err(io::Error::other("Unexpected Yuque document"))
    }
}

fn coverage(list: &Value, toc: &Value) -> io::Result<Value> {
    let invalid = || io::Error::other("Unexpected catalog coverage input");
    let docs = list["data"].as_array().ok_or_else(invalid)?;
    let nodes = toc.as_array().ok_or_else(invalid)?;
    let ids: BTreeSet<_> = docs.iter().filter_map(|doc| doc["id"].as_u64()).collect();
    let mut expected = BTreeSet::new();
    for node in nodes {
        if node["type"] == "DOC" {
            let id = node["doc_id"].as_u64().filter(|id| *id > 0);
            expected.insert(id.ok_or_else(invalid)?);
        }
    }
    let missing: Vec<_> = expected.difference(&ids).copied().collect();
    let total = list["total"].as_u64();
    Ok(json!({
        "catalog_documents": expected.len(),
        "unique_listed": ids.len(),
        "duplicate_rows": docs.len() - ids.len(),
        "missing_catalog_ids": missing,
        "catalog_covered": missing.is_empty(),
        "total_matches": total.map(|total| total == ids.len() as u64)
    }))
}

pub fn execute(core: &Core<'_>, query: Query<'_>) -> io::Result<Value> {
    let valid = match query {
        Query::Book(id) | Query::Toc(id) | Query::Docs(id) | Query::DocsCheck(id) => id > 0,
        Query::Doc { book, doc } | Query::Markdown { book, doc } => book > 0 && doc > 0,
        Query::Search { page, .. } => page > 0,
        Query::User | Query::Books => true,
    };
    if !valid {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected positive numeric resource IDs",
        ));
    }
    let prepared = match query {
        Query::Search { query, scope, .. } => Some(scope.prepare(query)?),
        _ => None,
    };
    let cookie = core.stored_cookie()?;
    let route = match query {
        Query::User => Route::User,
        Query::Books | Query::Book(_) => Route::Books,
        Query::Search { page, .. } => Route::Search {
            query: prepared.as_deref().expect("prepared search"),
            page,
        },
        Query::Toc(book) => Route::Toc(book),
        Query::Docs(book) | Query::DocsCheck(book) => Route::Docs(book),
        Query::Doc { book, doc } => Route::Doc { book, doc },
        Query::Markdown { book, doc } => Route::Markdown { book, doc },
    };
    let (status, body) = core.transport.get(&cookie, route)?;
    let mut result = project(query, status, body.as_ref())?;
    if let Query::DocsCheck(book) = query {
        let (status, body) = core.transport.get(&cookie, Route::Toc(book))?;
        let toc = project(Query::Toc(book), status, body.as_ref())?;
        result["coverage"] = coverage(&result, &toc)?;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_requires_sourcecode_and_matching_id() {
        let query = Query::Markdown { book: 1, doc: 7 };
        let body = json!({"data":{"id":7,"title":"Example","format":"lake","sourcecode":"# Example","joinToken":"secret"}});
        let result = project(query, StatusCode::OK, Some(&body)).unwrap();
        assert_eq!(result["body"], "# Example");
        assert_eq!(result["body_format"], "markdown");
        assert!(result.get("joinToken").is_none());
        let wrong = Query::Markdown { book: 1, doc: 8 };
        assert!(project(wrong, StatusCode::OK, Some(&body)).is_err());
        let raw = json!({"data":{"id":7,"title":"Example","content":"<p>raw</p>"}});
        assert!(project(query, StatusCode::OK, Some(&raw)).is_err());
    }

    #[test]
    fn search_scope_and_conflicts() {
        assert_eq!(
            SearchScope::Related.prepare("test").unwrap(),
            "test is:related"
        );
        assert_eq!(
            SearchScope::Public.prepare("test").unwrap(),
            "test is:public"
        );
        assert!(SearchScope::Related.prepare("test is:PUBLIC").is_err());
        assert!(SearchScope::Related.prepare("test url:book").is_err());
    }

    #[test]
    fn catalog_coverage_reports_missing_and_duplicate_ids() {
        let list = json!({"data":[{"id":1},{"id":1}],"total":null});
        let toc = json!([{"type":"DOC","doc_id":1},{"type":"DOC","doc_id":2}]);
        let result = coverage(&list, &toc).unwrap();
        assert_eq!(result["missing_catalog_ids"], json!([2]));
        assert_eq!(result["duplicate_rows"], 1);
        assert_eq!(result["catalog_covered"], false);
        assert!(result["total_matches"].is_null());
    }

    #[test]
    fn search_requires_hits_and_filters_credentials() {
        let query = Query::Search {
            query: "test",
            page: 1,
            scope: SearchScope::Related,
        };
        let body = json!({"data":{"hits":[{"id":1,"title":"Test","_record":{"id":1,"book_id":2,"joinToken":"secret"}}],"totalHits":3}});
        let result = project(query, StatusCode::OK, Some(&body)).unwrap();
        assert_eq!(result["total"], 3);
        assert_eq!(result["returned"], 1);
        assert_eq!(result["data"][0]["doc"], json!({"id":1,"book_id":2}));
        assert!(project(query, StatusCode::OK, Some(&json!({"data":{}}))).is_err());
    }

    #[test]
    fn user_projection_excludes_private_fields() {
        let body = json!({"data":{"id":1,"login":"alice","name":"Alice","email":"private"}});
        let result = project(Query::User, StatusCode::OK, Some(&body)).unwrap();
        assert_eq!(result, json!({"id":1,"login":"alice","name":"Alice"}));
    }

    #[test]
    fn document_projection_excludes_session_fields() {
        let body = json!({"data":{"id":7,"title":"Example","body":"# Hello","joinToken":"secret"}});
        let query = Query::Doc { book: 1, doc: 7 };
        let result = project(query, StatusCode::OK, Some(&body)).unwrap();
        assert_eq!(result, json!({"id":7,"title":"Example","body":"# Hello"}));
        assert!(project(Query::Doc { book: 1, doc: 8 }, StatusCode::OK, Some(&body)).is_err());
    }

    #[test]
    fn toc_preserves_parent_links() {
        let body = json!({"data":[{"uuid":"child","parent_uuid":"root","title":"Example"}]});
        let result = project(Query::Toc(1), StatusCode::OK, Some(&body)).unwrap();
        assert_eq!(result[0]["parent_uuid"], "root");
    }

    #[test]
    fn books_validate_shape() {
        let body = json!({"data":[{"id":1,"name":"Notes","slug":"notes","secret":"hidden"}]});
        let result = project(Query::Books, StatusCode::OK, Some(&body)).unwrap();
        assert_eq!(result, json!([{"id":1,"name":"Notes","slug":"notes"}]));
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
