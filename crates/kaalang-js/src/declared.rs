//! What [`crate::declared_ranges`] answers: where a source text declares what
//! kaalang draws.

use kaalang_compiler::{Declared, SourceFile};
use serde_json::{Value, json};

use crate::utf16;

fn value(declared: Declared) -> Value {
    match declared {
        Declared::Flow(position, path) => json!({ "flow": position, "path": path }),
        Declared::Type(path, datatype) => json!({ "type": path, "datatype": datatype }),
    }
}

/// The answer as JSON, or why the text cannot be read.
pub(crate) fn ranges(text: &str, cfg: &str) -> Result<String, String> {
    let file = crate::parse(text, cfg)?;
    Ok(listed(&file, &utf16::Offsets::new(text)).to_string())
}

/// What `file` declares, its text's UTF-16 `offsets`, as the answer lists it.
pub(crate) fn listed(file: &SourceFile, offsets: &utf16::Offsets) -> Value {
    file.declared_ranges()
        .into_iter()
        .map(|(range, declared)| {
            let (start, end) = offsets.range(&range);
            json!([start, end, value(declared)])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{SOURCE, unit};

    #[test]
    fn declarations_reach_javascript_as_utf16_ranges_in_json() {
        let plain = unit(SOURCE, "struct Plain");
        let expected = json!([
            [unit(SOURCE, "#[kaa]"), unit(SOURCE, "\nstruct"), { "flow": 0, "path": "settle" }],
            [plain, plain + 13, { "type": "Plain", "datatype": false }],
        ]);
        assert_eq!(ranges(SOURCE, ""), Ok(expected.to_string()));
    }
}
