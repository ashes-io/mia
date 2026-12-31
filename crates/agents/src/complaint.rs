//! What went wrong, in words that a person can read.

use serde_json::{Deserializer, Value};

/// Agents pass on what the service behind their model has answered. If that is JSON with a message
/// in it, the message is all that says anything to the user.
pub fn in_words(reason: String) -> String {
    let message = reason.find('{').and_then(|begin| {
        let (before, json) = reason.split_at(begin);
        let answer = Deserializer::from_str(json).into_iter::<Value>().next()?;
        let answer = answer.ok()?;
        let message = ["/error/message", "/message"].map(|at| answer.pointer(at)?.as_str());
        let message = message.into_iter().flatten().next()?;
        let before = before.trim_end_matches([' ', ':', ',']);
        Some(match before {
            "" => message.to_owned(),
            before => format!("{before}: {message}"),
        })
    });
    match message {
        // Whoever stands between them may have wrapped it once more.
        Some(message) => in_words(message),
        None => reason,
    }
}

#[cfg(test)]
mod tests {
    use super::in_words;

    #[test]
    fn the_message_of_a_service_stands_for_its_answer() {
        for (reason, words) in [
            ("Overloaded", "Overloaded"),
            (
                r#"{"error":{"code":"invalid_request_error","message":"Too long","type":"x"}}"#,
                "Too long",
            ),
            (
                r#"API Error: 529 {"type":"error","error":{"type":"y","message":"Overloaded"}}"#,
                "API Error: 529: Overloaded",
            ),
            (
                r#"400 Bad Request: {"message":"{\"error\":{\"message\":\"No\"}}"}, url: http://x"#,
                "400 Bad Request: No",
            ),
            ("Expected `}` after `{`", "Expected `}` after `{`"),
            (r#"{"detail":"Not found"}"#, r#"{"detail":"Not found"}"#),
        ] {
            assert_eq!(in_words(reason.into()), words);
        }
    }
}
