use serde_json::{Value, json};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;

const MAX_UPLOAD_BYTES: usize = 50 * 1024 * 1024;

// Match the browser's encodeURIComponent. The plus sign is literal in a
// path or filename header. Preserve old raw names containing a bare percent.
pub(super) fn decode_component(value: &str) -> Option<String> {
    let mut rest = value.as_bytes();
    let mut decoded = Vec::with_capacity(rest.len());
    while let Some((&byte, tail)) = rest.split_first() {
        if byte == b'%'
            && let [a, b, more @ ..] = tail
            && let (Some(hi), Some(lo)) = (char::from(*a).to_digit(16), char::from(*b).to_digit(16))
        {
            decoded.push((hi * 16 + lo) as u8);
            rest = more;
        } else {
            decoded.push(byte);
            rest = tail;
        }
    }
    String::from_utf8(decoded).ok()
}

fn safe_component(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && value.len() <= 160
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn question<'a>(contract: &'a Value, question_id: &str) -> Option<&'a Value> {
    contract["questionGroups"]
        .as_array()?
        .iter()
        .flat_map(|g| g["questions"].as_array().into_iter().flatten())
        .find(|q| q["id"] == question_id)
}

pub(super) fn valid_media_type(media: &str) -> bool {
    let Some((kind, subtype)) = media.split_once('/') else {
        return false;
    };
    [kind, subtype].iter().all(|part| {
        !part.is_empty()
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
    })
}

pub(super) fn media_matches(media: &str, allowed: &Value) -> bool {
    allowed.as_array().is_some_and(|items| {
        items.is_empty()
            || items.iter().filter_map(Value::as_str).any(|pattern| {
                let Some((ptype, psub)) = pattern.split_once('/') else {
                    return false;
                };
                let Some((mtype, msub)) = media.split_once('/') else {
                    return false;
                };
                (ptype == "*" || ptype.eq_ignore_ascii_case(mtype))
                    && (psub == "*" || psub.eq_ignore_ascii_case(msub))
            })
    })
}

pub(super) fn store(
    root: &Path,
    ask_id: &str,
    contract: &Value,
    question_id: &str,
    file_name: &str,
    media_type: &str,
    bytes: &[u8],
) -> Result<Value, String> {
    if bytes.is_empty() || bytes.len() > MAX_UPLOAD_BYTES {
        return Err("Attachment size is empty or exceeds the 50 MiB limit.".into());
    }
    if file_name.trim().is_empty()
        || file_name.len() > 255
        || file_name.chars().any(char::is_control)
    {
        return Err("Attachment filename is invalid.".into());
    }
    if !valid_media_type(media_type) || media_type.contains('*') {
        return Err("Attachment media type is invalid.".into());
    }
    let q = question(contract, question_id).ok_or("Attachment question was not found.")?;
    if !matches!(q["type"].as_str(), Some("file" | "audio")) {
        return Err("This question does not accept attachments.".into());
    }
    let constraints = q.get("constraints").and_then(Value::as_object);
    let max = constraints
        .and_then(|c| c.get("maxAttachmentBytes"))
        .and_then(Value::as_u64)
        .unwrap_or(MAX_UPLOAD_BYTES as u64) as usize;
    if bytes.len() > max {
        return Err("Attachment exceeds the configured size limit.".into());
    }
    if let Some(allowed) = constraints.and_then(|c| c.get("allowedMediaTypes"))
        && !media_matches(media_type, allowed)
    {
        return Err("Attachment media type is not allowed.".into());
    }
    if q["type"] == "audio" && !media_type.to_ascii_lowercase().starts_with("audio/") {
        return Err("Audio questions accept audio media only.".into());
    }
    let id = super::random_hex(16).map_err(|e| e.to_string())?;
    if !safe_component(&id) {
        return Err("Attachment id generation failed.".into());
    }
    let directory = root.join(ask_id).join("attachments");
    super::apply_private_directory(&directory).map_err(|e| e.to_string())?;
    let path = directory.join(&id);
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(&path).map_err(|e| e.to_string())?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|e| e.to_string())?;
    Ok(
        json!({"attachmentId":id,"questionId":question_id,"fileName":file_name,"mediaType":media_type,"length":bytes.len(),"sha256":super::sha256(bytes)}),
    )
}

pub(super) fn verified_bytes(
    root: &Path,
    ask_id: &str,
    metadata: &Value,
) -> Result<Vec<u8>, String> {
    let id = metadata["attachmentId"]
        .as_str()
        .ok_or("Attachment id missing")?;
    if !safe_component(id) {
        return Err("Attachment id invalid".into());
    }
    let expected = metadata["length"]
        .as_u64()
        .ok_or("Attachment length missing")?;
    if expected == 0 || expected > MAX_UPLOAD_BYTES as u64 {
        return Err("Attachment length invalid".into());
    }
    let mut bytes = Vec::with_capacity(expected as usize);
    File::open(root.join(ask_id).join("attachments").join(id))
        .map_err(|e| e.to_string())?
        .take(MAX_UPLOAD_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 != expected
        || metadata["sha256"].as_str() != Some(super::sha256(&bytes).as_str())
    {
        return Err("Attachment content does not match its receipt metadata".into());
    }
    Ok(bytes)
}

pub(crate) fn verify_file(root: &Path, ask_id: &str, metadata: &Value) -> Result<(), String> {
    verified_bytes(root, ask_id, metadata).map(|_| ())
}

pub(super) fn read(root: &Path, ask_id: &str, id: &str) -> Result<(Value, Vec<u8>), String> {
    if !safe_component(id) {
        return Err("Attachment id invalid".into());
    }
    let state = super::read_state(root, ask_id).map_err(|e| e.to_string())?;
    let metadata = state["attachments"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|m| m["attachmentId"] == id)
        .cloned()
        .ok_or("Attachment was not found")?;
    let bytes = verified_bytes(root, ask_id, &metadata)?;
    Ok((metadata, bytes))
}
