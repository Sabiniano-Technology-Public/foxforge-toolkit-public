//! Local Git pre-push policy. Only the remote ref identifies the target.

const INVALID: &str = "invalid Git pre-push input";

fn valid_oid(id: &str, size: usize) -> bool {
    id.len() == size && id.bytes().all(|b| b.is_ascii_hexdigit())
}

fn valid_ref(name: &str) -> bool {
    name.starts_with("refs/")
        && !name.ends_with('.')
        && !name.contains("..")
        && !name.contains("@{")
        && !name.contains(['~', '^', ':', '?', '*', '[', '\\'])
        && name
            .split('/')
            .all(|part| !part.is_empty() && !part.starts_with('.') && !part.ends_with(".lock"))
}

/// Reject the entire push if any update targets main. Validate every record
/// even after a denial so a malformed batch is always reported as an error.
pub fn check(raw: &str) -> Result<bool, &'static str> {
    if raw.len() > crate::MAX_BYTES {
        return Err(INVALID);
    }
    let mut allowed = true;
    let mut width = None;
    for line in raw.lines() {
        let mut fields = line.split(' ');
        let source = fields.next().ok_or(INVALID)?;
        let new = fields.next().ok_or(INVALID)?;
        let target = fields.next().ok_or(INVALID)?;
        let old = fields.next().ok_or(INVALID)?;
        let size = *width.get_or_insert(new.len());

        // The source may be a revision expression such as HEAD~1. Deletions
        // have a special source and zero object ID. Git supports SHA-1 and SHA-256.
        if fields.next().is_some()
            || line.chars().any(char::is_control)
            || source.is_empty()
            || !valid_ref(target)
            || !matches!(size, 40 | 64)
            || !valid_oid(new, size)
            || !valid_oid(old, size)
            || (source == "(delete)") != new.bytes().all(|b| b == b'0')
        {
            return Err(INVALID);
        }
        allowed &= target != "refs/heads/main";
    }
    Ok(allowed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_the_destination_of_every_update() {
        assert_eq!(check(""), Ok(true));
        for size in [40, 64] {
            let a = "a".repeat(size);
            let b = "b".repeat(size);
            let zero = "0".repeat(size);
            let clean = format!(
                "refs/heads/main {a} refs/heads/main-fix {zero}\n\
                 HEAD~1 {b} refs/tags/main {zero}\n\
                 (delete) {zero} refs/heads/topic {a}\n"
            );
            assert_eq!(check(&clean), Ok(true));
            for update in [
                format!("HEAD {b} refs/heads/main {zero}\n"),
                format!("{b} {b} refs/heads/main {a}\n"),
                format!("(delete) {zero} refs/heads/main {a}\n"),
            ] {
                assert_eq!(check(&format!("{clean}{update}")), Ok(false));
                assert_eq!(check(&format!("{update}{clean}")), Ok(false));
            }
        }
    }

    #[test]
    fn malformed_batches_fail_closed() {
        let a = "a".repeat(40);
        let zero = "0".repeat(40);
        let long = "a".repeat(64);
        let valid = format!("HEAD {a} refs/heads/topic {zero}\n");
        for bad in [
            format!("HEAD {a} refs/heads/main {zero}\nbad\n"),
            format!("HEAD {a} refs/heads/topic"),
            format!("HEAD {a} refs/heads/topic {zero} extra"),
            format!("HEAD {a}  refs/heads/topic {zero}"),
            format!("HEAD {a} main {zero}"),
            format!("HEAD {a} refs/heads/../main {zero}"),
            format!("HEAD {a} refs/heads/main\t {zero}"),
            format!("HEAD {a} refs/heads/topic {long}"),
            format!("HEAD {} refs/heads/topic {zero}", "g".repeat(40)),
            format!("{valid}HEAD {long} refs/heads/topic {long}"),
            format!("(delete) {a} refs/heads/topic {a}"),
            format!("HEAD {zero} refs/heads/topic {a}"),
            valid.repeat(crate::MAX_BYTES / valid.len() + 1),
        ] {
            assert_eq!(check(&bad), Err(INVALID));
        }
    }
}
