//! Bundle a local report viewer. Only the built-in fictional fixtures enter the page.
use super::qos;

const PAGE: &str = include_str!("../assets/workspace/review.html");
const APP: &str = include_str!("../assets/workspace/app.js");

pub fn run(args: &[String]) -> Result<(String, u8), &'static str> {
    if !args.is_empty() {
        return Err("usage: foxforge workspace > review.local.html");
    }
    let fixtures = [
        ("meraki", include_str!("../examples/qos/meraki.json")),
        ("assess", include_str!("../examples/qos/measurements.tsv")),
        ("calls", include_str!("../examples/qos/calls.tsv")),
    ];
    let mut summaries = Vec::new();
    for (command, input) in fixtures {
        let (json, _) = qos::evaluate(command, input)?;
        if json.contains(['<', '>', '&']) {
            return Err("unexpected characters in built-in reports");
        }
        summaries.push(json);
    }
    let html = PAGE
        .replace("{{samples}}", &summaries.join(","))
        .replace("{{runtime}}", APP);
    Ok((html, 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embeds_the_offline_runtime_and_rust_reports() {
        let (page, status) = run(&[]).unwrap();
        assert_eq!(status, 0);
        assert!(page.contains(APP));
        assert!(page.contains("default-src 'none'"));
        assert!(page.contains("script-src 'sha256-"));
        assert!(!page.contains("{{samples}}"));
        assert_eq!(page.matches(r#""authorized":false"#).count(), 3);
        assert!(run(&["untrusted".into()]).is_err());
    }
}
