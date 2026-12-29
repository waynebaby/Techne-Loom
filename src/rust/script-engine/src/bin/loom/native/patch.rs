use super::*;

enum Encoding {
    Utf8,
    Wide { width: usize, big: bool },
}
fn decode(bytes: &[u8]) -> Result<(String, &[u8], Encoding)> {
    for (sig, width, big) in [
        (&[0xff, 0xfe, 0, 0][..], 4, false),
        (&[0, 0, 0xfe, 0xff], 4, true),
        (&[0xff, 0xfe], 2, false),
        (&[0xfe, 0xff], 2, true),
    ] {
        if let Some(body) = bytes.strip_prefix(sig) {
            if body.len() % width != 0 {
                return Err("incomplete Unicode code unit".into());
            }
            let units = body.chunks_exact(width).map(|chunk| {
                chunk
                    .iter()
                    .enumerate()
                    .map(|(i, b)| (*b as u32) << (8 * if big { width - 1 - i } else { i }))
                    .sum::<u32>()
            });
            let text = if width == 2 {
                String::from_utf16(&units.map(|u| u as u16).collect::<Vec<_>>())?
            } else {
                units
                    .map(char::from_u32)
                    .collect::<Option<String>>()
                    .ok_or("invalid UTF-32")?
            };
            return Ok((text, &bytes[..width], Encoding::Wide { width, big }));
        }
    }
    let n = if bytes.starts_with(&[0xef, 0xbb, 0xbf]) {
        3
    } else {
        0
    };
    Ok((
        std::str::from_utf8(&bytes[n..])?.to_owned(),
        &bytes[..n],
        Encoding::Utf8,
    ))
}
fn lines(mut s: &str) -> Vec<(&str, &str)> {
    let mut lines = Vec::new();
    while let Some(index) = s.find(['\r', '\n']) {
        let end = index + if s[index..].starts_with("\r\n") { 2 } else { 1 };
        lines.push((&s[..index], &s[index..end]));
        s = &s[end..];
    }
    if !s.is_empty() {
        lines.push((s, ""))
    }
    lines
}
pub(super) fn apply(o: &Options) -> Result<V> {
    let path = fs::canonicalize(o.get("--patch-target")?)?;
    let from = o.number("--from-line", 0)?;
    let to = o.number("--to-line", 0)?;
    let bytes = fs::read(&path)?;
    let (text, bom, encoding) = decode(&bytes)?;
    let (patch, ..) = decode(&fs::read(o.get("--patch-content-file")?)?)?;
    let target = lines(&text);
    let content = lines(&patch);
    let to = to.min(target.len());
    if from == 0 || from > to {
        return Err("invalid 1-based patch range".into());
    }
    let newline = target
        .iter()
        .map(|(_, n)| *n)
        .find(|n| !n.is_empty())
        .unwrap_or(if cfg!(windows) { "\r\n" } else { "\n" });
    let mut updated = String::new();
    for (s, n) in &target[..from - 1] {
        updated.push_str(s);
        updated.push_str(n);
    }
    for (i, (s, _)) in content.iter().enumerate() {
        updated.push_str(s);
        if i + 1 < content.len() || to < target.len() || !target[to - 1].1.is_empty() {
            updated.push_str(newline);
        }
    }
    for (s, n) in &target[to..] {
        updated.push_str(s);
        updated.push_str(n);
    }
    let mut output = bom.to_vec();
    match encoding {
        Encoding::Utf8 => output.extend(updated.as_bytes()),
        Encoding::Wide { width, big } => {
            let mut put = |u: u32| {
                if big {
                    output.extend(&u.to_be_bytes()[4 - width..])
                } else {
                    output.extend(&u.to_le_bytes()[..width])
                }
            };
            if width == 2 {
                updated.encode_utf16().map(u32::from).for_each(put)
            } else {
                for c in updated.chars() {
                    put(c as u32)
                }
            }
        }
    }
    replace(&path, false, |f| {
        f.set_permissions(fs::metadata(&path)?.permissions())?;
        f.write_all(&output)?;
        Ok(())
    })?;
    Ok(
        json!({"patch_target":path,"applied_from_line":from,"applied_to_line":to,"patch_line_count":content.len(),
      "original_line_count":target.len(),"updated_line_count":target.len()-(to-from+1)+content.len()}),
    )
}
