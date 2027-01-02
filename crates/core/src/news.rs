//! What changed in a release, out of the words of its page: one short line for each change.

/// The first sentence of every point, in plain text. Without points, every line that says something.
pub fn lines(changes: &str) -> Vec<String> {
    let mut points: Vec<String> = Vec::new();
    let mut open = false;
    for line in changes.lines() {
        let bare = line.trim();
        let deep = line.len() - line.trim_start().len();
        match bare.strip_prefix("- ").or_else(|| bare.strip_prefix("* ")) {
            Some(point) if deep < 2 => {
                points.push(point.to_owned());
                open = true;
            }
            // A point under a point says more than fits here.
            Some(_) => open = false,
            None if bare.is_empty() || deep == 0 => open = false,
            // The rest of a point that was broken over several lines.
            None => {
                if let (true, Some(p)) = (open, points.last_mut()) {
                    p.push(' ');
                    p.push_str(bare);
                }
            }
        }
    }
    if points.is_empty() {
        points = changes.lines().map(|l| l.trim().trim_start_matches('#').trim().to_owned()).collect();
    }
    points.iter().map(|p| sentence(&plain(p))).filter(|p| !p.is_empty()).collect()
}

/// Without the marks of the page's writing, links as their words.
fn plain(text: &str) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some(i) = rest.find('[') {
        out.push_str(&rest[..i]);
        let link = rest[i + 1..].split_once("](").and_then(|(words, after)| Some((words, after.split_once(')')?.1)));
        match link {
            Some((words, after)) if !words.contains('[') => {
                out.push_str(words);
                rest = after;
            }
            _ => {
                out.push('[');
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(rest);
    out.replace("**", "").replace(['`', '*'], "")
}

/// The first sentence, without its full stop and without the numbers of reports at its end.
fn sentence(text: &str) -> String {
    let mut end = text.len();
    for (i, _) in text.match_indices(". ") {
        let next = text[i + 2..].chars().next();
        if next.is_some_and(char::is_uppercase) && text[..i].chars().next_back().is_some_and(|c| !c.is_uppercase()) {
            end = i;
            break;
        }
    }
    let mut s = text[..end].trim().trim_end_matches('.').trim_end();
    if let Some(i) = s.rfind(" (").filter(|i| s.ends_with(')') && s[*i..].contains('#')) {
        s = s[..i].trim_end();
    }
    s.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_release_page_becomes_short_lines() {
        let page = "Since 0.2.2:\n\n- A stutter that came back about every second is fixed. It came on PCs with less than about 4 GB\n  of memory free.\n- On AMD RX 5000 and 6000 cards the crash or white screen at the start is fixed. It was\n  tested.\n- Choosing an option no longer changes a **button** (issue #71).\n  - a detail\n- Faster with the [new way](https://example.com/x) of `drawing`.\n\nMore soon.";
        assert_eq!(
            lines(page),
            [
                "A stutter that came back about every second is fixed",
                "On AMD RX 5000 and 6000 cards the crash or white screen at the start is fixed",
                "Choosing an option no longer changes a button",
                "Faster with the new way of drawing",
            ]
        );
        assert_eq!(lines("First release. More to come."), ["First release"]);
        assert_eq!(lines("- Quality Preset has a new step, Original (PS4 Pro) (issue #4). The game was run."), ["Quality Preset has a new step, Original (PS4 Pro)"]);
        assert_eq!(lines("- Runs at v1.2 on DX. 12 cards [x"), ["Runs at v1.2 on DX. 12 cards [x"]);
        assert!(lines("").is_empty());
    }
}
