//! Conservative, byte-preserving edits for the XML-compatible Lake subset.
//! Parsing never serializes the document. All coordinates refer to its original bytes.
use roxmltree::Document;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{io, ops::Range};

const HEADER: &str = "<!doctype lake>";
const WRAPPER: &str = "<yuque-fragment>";

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

pub fn digest(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub path: Vec<usize>,
    pub native_id: Option<String>,
    pub sha256: String,
    pub range: Range<usize>,
    pub editable: bool,
}

#[derive(Clone, Debug)]
pub enum Target {
    Id(String),
    Path { path: Vec<usize>, sha256: String },
}

#[derive(Clone, Debug)]
pub enum Operation {
    Replace { target: Target, fragment: String },
    InsertBefore { target: Target, fragment: String },
    Delete { target: Target },
    MoveBefore { source: Target, target: Target },
}

fn plain_tag(name: &str) -> bool {
    matches!(
        name,
        "p" | "span"
            | "strong"
            | "em"
            | "b"
            | "i"
            | "u"
            | "s"
            | "br"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "blockquote"
    )
}

fn plain(node: roxmltree::Node<'_, '_>) -> bool {
    node.descendants().all(|child| {
        child.is_text()
            || (child.is_element()
                && child.tag_name().namespace().is_none()
                && plain_tag(child.tag_name().name())
                && child.attributes().all(|attr| {
                    attr.namespace().is_none()
                        && matches!(attr.name(), "id" | "data-lake-id" | "style" | "class")
                }))
    })
}

fn wrapped(fragment: &str) -> String {
    format!("{WRAPPER}{fragment}</yuque-fragment>")
}

fn parse(text: &str) -> io::Result<Document<'_>> {
    let tree =
        Document::parse(text).map_err(|_| invalid("Unsupported or malformed Lake XML subset"))?;
    if tree.root_element().range() != (0..text.len()) {
        return Err(invalid("Invalid Lake fragment boundary"));
    }
    Ok(tree)
}

pub fn nodes(lake: &str) -> io::Result<Vec<Node>> {
    let body = lake
        .strip_prefix(HEADER)
        .ok_or_else(|| invalid("Expected native Lake header"))?;
    let input = wrapped(body);
    let tree = parse(&input)?;
    let root = tree.root_element();
    let mut result = Vec::new();
    for node in root
        .descendants()
        .filter(|node| node.is_element() && *node != root)
    {
        let path = node
            .ancestors()
            .take_while(|ancestor| *ancestor != root)
            .map(|ancestor| {
                ancestor
                    .prev_siblings()
                    .filter(|sibling| sibling.is_element() && *sibling != ancestor)
                    .count()
            })
            .collect::<Vec<_>>();
        let path = path.into_iter().rev().collect();
        let raw = node.range();
        let range =
            raw.start - WRAPPER.len() + HEADER.len()..raw.end - WRAPPER.len() + HEADER.len();
        let native_id = node
            .attribute("data-lake-id")
            .or_else(|| node.attribute("id"))
            .filter(|id| !id.is_empty())
            .map(str::to_owned);
        // Only top-level plain blocks are mutable in the initial subset.
        // Unknown nodes and descendants of unknown nodes remain byte-identical.
        let editable = node.parent() == Some(root) && plain(node);
        result.push(Node {
            path,
            native_id,
            sha256: digest(&lake[range.clone()]),
            range,
            editable,
        });
    }
    if result.is_empty() {
        return Err(invalid("No Lake elements"));
    }
    Ok(result)
}

pub fn index_json(lake: &str) -> io::Result<Value> {
    let index = nodes(lake)?;
    Ok(json!(
        index
            .iter()
            .map(|node| json!({
                "path": node.path,
                "native_id": node.native_id,
                "sha256": node.sha256,
                "start": node.range.start,
                "end": node.range.end,
                "editable": node.editable
            }))
            .collect::<Vec<_>>()
    ))
}

fn fields(value: &Value, expected: &[&str]) -> io::Result<()> {
    if value.as_object().is_some_and(|object| {
        object.len() == expected.len() && expected.iter().all(|key| object.contains_key(*key))
    }) {
        Ok(())
    } else {
        Err(invalid("Unexpected Lake edit fields"))
    }
}

fn string(value: &Value) -> io::Result<String> {
    value
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| invalid("Expected string"))
}

fn target(value: &Value) -> io::Result<Target> {
    if value.get("id").is_some() {
        fields(value, &["id"])?;
        return Ok(Target::Id(string(&value["id"])?));
    }
    fields(value, &["path", "sha256"])?;
    let path = value["path"]
        .as_array()
        .ok_or_else(|| invalid("Expected node path"))?
        .iter()
        .map(|part| {
            part.as_u64()
                .and_then(|number| usize::try_from(number).ok())
                .ok_or_else(|| invalid("Invalid node path"))
        })
        .collect::<io::Result<Vec<_>>>()?;
    Ok(Target::Path {
        path,
        sha256: string(&value["sha256"])?,
    })
}

pub(crate) fn operations(value: &Value) -> io::Result<Vec<Operation>> {
    value
        .as_array()
        .ok_or_else(|| invalid("Expected operation array"))?
        .iter()
        .map(|op| match op["op"].as_str() {
            Some("replace" | "insert_before") => {
                fields(op, &["op", "target", "fragment"])?;
                let target = target(&op["target"])?;
                let fragment = string(&op["fragment"])?;
                if op["op"] == "replace" {
                    Ok(Operation::Replace { target, fragment })
                } else {
                    Ok(Operation::InsertBefore { target, fragment })
                }
            }
            Some("delete") => {
                fields(op, &["op", "target"])?;
                Ok(Operation::Delete {
                    target: target(&op["target"])?,
                })
            }
            Some("move_before") => {
                fields(op, &["op", "source", "target"])?;
                Ok(Operation::MoveBefore {
                    source: target(&op["source"])?,
                    target: target(&op["target"])?,
                })
            }
            _ => Err(invalid("Unsupported Lake operation")),
        })
        .collect()
}

fn resolve<'a>(nodes: &'a [Node], target: &Target) -> io::Result<&'a Node> {
    let mut matches = nodes.iter().filter(|node| match target {
        Target::Id(id) => node.native_id.as_ref() == Some(id),
        Target::Path { path, sha256 } => &node.path == path && &node.sha256 == sha256,
    });
    let node = matches
        .next()
        .ok_or_else(|| invalid("Missing or stale node"))?;
    if matches.next().is_some() {
        return Err(invalid("Ambiguous node ID"));
    }
    Ok(node)
}

fn fragment_valid(fragment: &str) -> io::Result<()> {
    let input = wrapped(fragment);
    let tree = parse(&input)?;
    let root = tree.root_element();
    let mut elements = root.children().filter(|node| node.is_element());
    if !elements.next().is_some_and(plain)
        || elements.next().is_some()
        || root.children().any(|node| !node.is_element())
    {
        return Err(invalid("Expected one supported plain Lake block"));
    }
    Ok(())
}

fn editable(node: &Node) -> io::Result<()> {
    if !node.editable {
        return Err(invalid("Unsupported or protected Lake node"));
    }
    Ok(())
}

#[derive(Debug)]
struct Patch {
    range: Range<usize>,
    text: String,
}

fn replace(range: Range<usize>, text: &str) -> Patch {
    Patch {
        range,
        text: text.to_owned(),
    }
}

pub fn edit(lake: &str, expected_sha256: &str, operations: &[Operation]) -> io::Result<String> {
    if digest(lake) != expected_sha256 {
        return Err(invalid("Stale Lake content hash"));
    }
    if operations.is_empty() {
        return Err(invalid("Empty edit batch"));
    }
    let index = nodes(lake)?;
    let mut patches = Vec::new();
    let mut used = Vec::new();
    for operation in operations {
        let (target, source) = match operation {
            Operation::Replace { target, .. }
            | Operation::InsertBefore { target, .. }
            | Operation::Delete { target } => (target, None),
            Operation::MoveBefore { source, target } => (target, Some(source)),
        };
        let node = resolve(&index, target)?;
        editable(node)?;
        used.push(node.range.clone());
        match operation {
            Operation::Replace { fragment, .. } => {
                fragment_valid(fragment)?;
                patches.push(replace(node.range.clone(), fragment));
            }
            Operation::InsertBefore { fragment, .. } => {
                fragment_valid(fragment)?;
                patches.push(replace(node.range.start..node.range.start, fragment));
            }
            Operation::Delete { .. } => patches.push(replace(node.range.clone(), "")),
            Operation::MoveBefore { .. } => {
                let source = resolve(&index, source.expect("move has a source"))?;
                editable(source)?;
                used.push(source.range.clone());
                patches.push(replace(source.range.clone(), ""));
                patches.push(replace(
                    node.range.start..node.range.start,
                    &lake[source.range.clone()],
                ));
            }
        }
    }
    used.sort_unstable_by_key(|range| range.start);
    if used.windows(2).any(|pair| pair[0].end > pair[1].start) {
        return Err(invalid("Overlapping or repeated batch targets"));
    }
    patches.sort_by_key(|patch| (patch.range.start, patch.range.end));
    let mut result = String::new();
    let mut cursor = 0;
    for patch in patches {
        if patch.range.start < cursor {
            return Err(invalid("Overlapping byte patches"));
        }
        result.push_str(&lake[cursor..patch.range.start]);
        result.push_str(&patch.text);
        cursor = patch.range.end;
    }
    result.push_str(&lake[cursor..]);
    if result.len() > crate::write::MAX_BODY_BYTES as usize {
        return Err(invalid("Edited Lake exceeds size limit"));
    }
    let after = nodes(&result)?;
    // Reject newly introduced duplicate IDs. Existing ambiguous IDs are not
    // editable by ID, but unrelated protected bytes may still be preserved.
    let mut old_counts = std::collections::HashMap::new();
    for node in &index {
        if let Some(id) = &node.native_id {
            *old_counts.entry(id).or_insert(0usize) += 1;
        }
    }
    let mut new_counts = std::collections::HashMap::new();
    for node in &after {
        if let Some(id) = &node.native_id {
            let count = new_counts.entry(id).or_insert(0usize);
            *count += 1;
            if *count > 1 && *count > *old_counts.get(id).unwrap_or(&0) {
                return Err(invalid("Edit introduces duplicate node ID"));
            }
        }
    }
    if result == lake {
        return Err(invalid("No content change"));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAKE: &str = "<!doctype lake><p id='a'>中文 &amp; text</p>\r\n<card name='image' value='opaque'/><p id='b'>B</p><p>C</p>";

    fn id(value: &str) -> Target {
        Target::Id(value.into())
    }

    #[test]
    fn replaces_exact_bytes_without_reserializing_unknown_nodes() {
        let result = edit(
            LAKE,
            &digest(LAKE),
            &[Operation::Replace {
                target: id("a"),
                fragment: "<p id='a'>新内容</p>".into(),
            }],
        )
        .unwrap();
        assert_eq!(
            result,
            LAKE.replace("<p id='a'>中文 &amp; text</p>", "<p id='a'>新内容</p>")
        );
    }

    #[test]
    fn supports_batch_insert_delete_and_move_using_original_coordinates() {
        let last = nodes(LAKE).unwrap().pop().unwrap();
        let result = edit(
            LAKE,
            &digest(LAKE),
            &[
                Operation::MoveBefore {
                    source: id("b"),
                    target: id("a"),
                },
                Operation::Replace {
                    target: Target::Path {
                        path: last.path,
                        sha256: last.sha256,
                    },
                    fragment: "<p>D</p>".into(),
                },
            ],
        )
        .unwrap();
        assert_eq!(
            result,
            "<!doctype lake><p id='b'>B</p><p id='a'>中文 &amp; text</p>\r\n<card name='image' value='opaque'/><p>D</p>"
        );
        let result = edit(
            LAKE,
            &digest(LAKE),
            &[
                Operation::InsertBefore {
                    target: id("a"),
                    fragment: "<p>new</p>".into(),
                },
                Operation::Delete { target: id("b") },
            ],
        )
        .unwrap();
        assert_eq!(
            result,
            "<!doctype lake><p>new</p><p id='a'>中文 &amp; text</p>\r\n<card name='image' value='opaque'/><p>C</p>"
        );
    }

    #[test]
    fn rejects_conflicts_protected_nodes_and_stale_input() {
        let operation = Operation::Delete { target: id("a") };
        assert!(edit(LAKE, "stale", std::slice::from_ref(&operation)).is_err());
        assert!(edit(LAKE, &digest(LAKE), &[operation.clone(), operation]).is_err());
        let card = &nodes(LAKE).unwrap()[1];
        let target = Target::Path {
            path: card.path.clone(),
            sha256: card.sha256.clone(),
        };
        assert!(edit(LAKE, &digest(LAKE), &[Operation::Delete { target }]).is_err());
        assert!(nodes("<!doctype lake><p><br></p>").is_err());
        let duplicate = "<!doctype lake><p id='a'>A</p><p id='a'>B</p>";
        assert!(
            edit(
                duplicate,
                &digest(duplicate),
                &[Operation::Delete { target: id("a") }]
            )
            .is_err()
        );
    }
}
