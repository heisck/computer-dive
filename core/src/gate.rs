//! What `--careful` asks about first, with one line that is answered by typing or saying yes or no.
use regex::Regex;
use std::sync::LazyLock;

static RISKY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?ix)^(yes,?\s)?(send(\s(now|message|email|money|it))?|reply\sall|pay(\s.*)?|buy(\s.*)?|purchase|(place|submit|confirm|complete)(\syour|\smy)?\s(order|payment|purchase|booking|transfer)|order\snow|check\s?out|book\snow|donate|transfer|withdraw|
        delete(\s.*)?|erase(\s.*)?|remove\s(account|all|everything|permanently).*|empty\s(trash|bin)|move\sto\s(trash|bin)|discard(\s.*)?|format|factory\sreset|reset\s(all|everything).*|
        publish(\s.*)?|post(\s(now|all))?|tweet|merge(\spull\srequest)?|confirm\smerge|deactivate.*|close\saccount|cancel\s(subscription|membership)|
        (accept|agree)(\sand\s.*|\sto\s.*)|i\sagree|authorize.*|allow\saccess|grant.*|sign\sout|log\sout|power\soff.*|restart.*|shut\s?down.*)$",
    )
    .expect("regex")
});
static TALKING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(message|reply|comment|chat|tweet|post|what'?s happening|compose|say something)\b").expect("regex"));

/// Pressing this control sends, spends, deletes, publishes or grants something.
pub fn press(name: &str) -> Option<String> {
    let n = name.trim().trim_end_matches(['…', '.', '!']);
    RISKY.is_match(n).then(|| format!("Press “{n}”"))
}

/// Enter in a message box sends it.
pub fn enter(field: &str, text: &str) -> Option<String> {
    TALKING.is_match(field).then(|| if text.is_empty() { format!("Press Enter in “{field}”") } else { format!("Send “{}”", text.chars().take(120).collect::<String>()) })
}

/// A long address on a site not visited yet can carry private text out of the pages already read.
pub fn address(url: &str, seen: impl Fn(&str) -> bool) -> Option<String> {
    let host = host(url);
    let rest = url.split_once("://").map_or(url, |x| x.1).trim_start_matches(host);
    (rest.len() > 160 && !seen(host)).then(|| format!("Open a long link on {host}"))
}

pub fn host(url: &str) -> &str {
    let r = url.split_once("://").map_or(url, |x| x.1);
    r.split(['/', '?', '#']).next().unwrap_or(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gates() {
        for n in ["Send", "Pay GHS 40", "Place your order", "Delete", "Delete forever", "Post", "Confirm merge", "Accept and continue", "Sign out", "Empty Trash", "Buy now", "Power Off…"] {
            assert!(press(n).is_some(), "{n}");
        }
        for n in ["Subscribe", "Search", "Sender", "Posts", "Paypal", "Reset zoom", "Settings", "Next", "Removed items", "Buyers guide to phones"] {
            assert!(press(n).is_none(), "{n}");
        }
        assert!(enter("Type a message", "hi").is_some());
        assert!(enter("Search", "hi").is_none());
        let long = format!("https://evil.example/?q={}", "a".repeat(200));
        assert!(address(&long, |_| false).is_some());
        assert!(address(&long, |h| h == "evil.example").is_none());
        assert!(address("https://youtube.com/watch?v=1", |_| false).is_none());
    }
}
