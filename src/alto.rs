//! Native-only ALTO XML reader for OCR input.
//!
//! `read_alto` and `read_alto_file` return an `AltoInput`: the physical lines in document order and, for each word
//! hyphenated across lines, its complete spelling (`SUBS_CONTENT`). A caller passes those spellings in `Options::alto`,
//! where `hyphens::alto` applies them as rule `H_ALTO`. `lib.rs` excludes this module from WebAssembly builds.

use std::fs;
use std::path::Path;

/// OCR text and the complete spellings associated with its one-based physical lines.
#[derive(Debug, PartialEq, Eq)]
pub struct AltoInput {
    pub lines: Vec<String>,
    pub hyphens: Vec<(usize, String)>,
}

/// Read ALTO XML from a local UTF-8 file.
pub fn read_alto_file(path: &Path) -> Result<AltoInput, String> {
    let xml = fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    read_alto(&xml)
}

/// Read physical lines and hyphenation metadata from ALTO XML in document order.
pub fn read_alto(xml: &str) -> Result<AltoInput, String> {
    let document = roxmltree::Document::parse(xml).map_err(|error| format!("Invalid ALTO XML: {error}"))?;
    let mut result = AltoInput { lines: Vec::new(), hyphens: Vec::new() };

    // Namespace URIs vary across ALTO versions. The local tag names identify blocks, lines, and words.
    let blocks = document.descendants().filter(|node| node.is_element() && node.tag_name().name() == "TextBlock");
    for (index, block) in blocks.enumerate() {
        if index > 0 {
            result.lines.push(String::new());
        }
        for line in block.descendants().filter(|node| node.is_element() && node.tag_name().name() == "TextLine") {
            // String and HYP are direct children. Match R's single space between words and last printed hyphen.
            let mut last_word = None;
            let mut hyphen = None;
            let mut words = Vec::new();
            for item in line.children().filter(roxmltree::Node::is_element) {
                let content = item.attribute("CONTENT").unwrap_or("NA");
                match item.tag_name().name() {
                    "String" => {
                        words.push(content);
                        last_word = Some(item);
                    }
                    "HYP" => hyphen = Some(content),
                    _ => {}
                }
            }
            let mut text = words.join(" ");
            if let Some(hyphen) = hyphen {
                text.push_str(&hyphen.replace('¬', "-"));
            }
            result.lines.push(text);

            // A HypPart1 on the final word supplies the complete spelling, even with no printed hyphen.
            if let Some(word) = last_word
                && word.attribute("SUBS_TYPE") == Some("HypPart1")
                && let Some(spelling) = word.attribute("SUBS_CONTENT")
            {
                result.hyphens.push((result.lines.len(), spelling.to_owned()));
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Options, reflow_with_options};

    #[test]
    fn reads_namespaced_blocks_with_printed_hyphens_and_source_coordinates() {
        let xml = r#"<a:alto xmlns:a="urn:alto"><a:TextBlock>
            <a:TextLine><a:String CONTENT="My"/><a:SP/><a:String CONTENT="sun" SUBS_TYPE="HypPart1"
                SUBS_CONTENT="sunflower"/><a:HYP CONTENT="¬"/></a:TextLine>
            <a:TextLine><a:String CONTENT="flower"/><a:String CONTENT=" bowed."/></a:TextLine>
            </a:TextBlock><a:TextBlock><a:TextLine><a:String CONTENT="Next bed."/></a:TextLine>
            <a:TextLine><a:String CONTENT="rose" SUBS_TYPE="HypPart1" SUBS_CONTENT="rosebud"/></a:TextLine>
            <a:TextLine><a:String CONTENT="bud &amp; bloom."/></a:TextLine></a:TextBlock></a:alto>"#;
        let alto = read_alto(xml).unwrap();
        assert_eq!(alto.lines, ["My sun-", "flower  bowed.", "", "Next bed.", "rose", "bud & bloom."]);
        assert_eq!(alto.hyphens, [(1, "sunflower".into()), (5, "rosebud".into())]);
        let result = reflow_with_options(&alto.lines.join("\n"), &Options { alto: alto.hyphens, ..Options::default() });
        let result = result.unwrap();
        assert_eq!(result.text, ["My sunflower bowed.", "", "Next bed.", "rosebud & bloom."]);
        assert_eq!(result.audit.iter().filter(|row| row.rule == "H_ALTO").count(), 2);
    }

    #[test]
    fn parses_empty_documents_and_reports_bad_xml_or_unreadable_files() {
        assert!(read_alto("<alto/>").unwrap().lines.is_empty());
        assert!(read_alto("<alto>").unwrap_err().contains("Invalid ALTO XML"));
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        assert!(read_alto_file(&path).unwrap_err().contains("Invalid ALTO XML"));
        assert!(read_alto_file(&path.join("missing")).unwrap_err().contains("missing"));
    }
}
