use nsh_core::element::JsObject;

#[derive(JsObject, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(JsObject, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct RecognizedText {
    pub text: String,
    pub blocks: Vec<TextBlock>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct TextBlock {
    pub text: String,
    pub lines: Vec<TextLine>,
    pub bounding_box: Rect,
    pub languages: Vec<String>,
    pub corner_points: Vec<Point>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct TextLine {
    pub text: String,
    pub elements: Vec<TextElement>,
    pub bounding_box: Rect,
    pub languages: Vec<String>,
    pub corner_points: Vec<Point>,
    pub confidence: Option<f32>,
    pub angle: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct TextElement {
    pub text: String,
    pub symbols: Vec<TextSymbol>,
    pub bounding_box: Rect,
    pub languages: Vec<String>,
    pub corner_points: Vec<Point>,
    pub confidence: Option<f32>,
    pub angle: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct TextSymbol {
    pub text: String,
    pub bounding_box: Rect,
    pub languages: Vec<String>,
    pub corner_points: Vec<Point>,
    pub confidence: Option<f32>,
    pub angle: Option<f32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tree_carries_every_level_and_the_optional_values_stay_distinct() {
        let symbol = TextSymbol {
            text: "a".to_owned(),
            bounding_box: Rect {
                left: 0,
                top: 1,
                right: 2,
                bottom: 3,
            },
            languages: vec!["en-US".to_owned()],
            corner_points: vec![Point { x: 0, y: 1 }],
            confidence: Some(0.5),
            angle: None,
        };
        let element = TextElement {
            text: "a".to_owned(),
            symbols: vec![symbol.clone()],
            ..TextElement::default()
        };
        let line = TextLine {
            text: "a".to_owned(),
            elements: vec![element],
            confidence: None,
            angle: Some(2.5),
            ..TextLine::default()
        };
        let block = TextBlock {
            text: "a".to_owned(),
            lines: vec![line],
            ..TextBlock::default()
        };
        let text = RecognizedText {
            text: "a".to_owned(),
            blocks: vec![block],
        };
        let symbol = &text.blocks[0].lines[0].elements[0].symbols[0];
        assert_eq!(symbol.text, "a");
        assert_eq!(symbol.bounding_box.bottom, 3);
        assert_eq!(symbol.confidence, Some(0.5));
        assert_eq!(symbol.angle, None);
        assert_eq!(text.blocks[0].lines[0].angle, Some(2.5));
        assert_eq!(
            text,
            text.clone(),
            "the tree compares by value, so a test can assert on it"
        );
    }

    #[test]
    fn an_empty_answer_is_the_default() {
        let empty = RecognizedText::default();
        assert!(empty.text.is_empty());
        assert!(empty.blocks.is_empty());
    }
}
