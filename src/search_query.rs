//! Search query parser, evaluator and indexed candidate extraction.
//!
//! Supports whitespace/`AND` conjunction, `OR`/`||` disjunction, `-`/`!`/`NOT`
//! negation, parentheses, quoted phrases, trailing `*` wildcards and field
//! scopes. Text terms are evaluated with case-insensitive substring semantics
//! to preserve the previous Aerie behaviour, while candidate IDs are fetched
//! from the SQLite FTS5 trigram index for large-library performance.

use crate::model::Asset;
use crate::query::{numeric_query_match, scaled_size_query_match};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchField {
    Name,
    Notes,
    Tags,
    Folders,
    Extension,
    Url,
    Comment,
    Rating,
    Type,
    Duration,
    Bpm,
    Width,
    Height,
    Size,
    Iso,
    Aperture,
    Focal,
    Shutter,
    Camera,
    Shape,
    Similar,
    Ai,
}

impl SearchField {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name.to_ascii_lowercase().as_str() {
            "name" | "filename" | "title" => Self::Name,
            "note" | "notes" | "annotation" => Self::Notes,
            "tag" | "tags" => Self::Tags,
            "folder" | "folders" => Self::Folders,
            "ext" | "extension" | "format" => Self::Extension,
            "url" | "source" => Self::Url,
            "comment" | "comments" => Self::Comment,
            "rating" | "stars" | "star" => Self::Rating,
            "type" | "kind" => Self::Type,
            "duration" => Self::Duration,
            "bpm" => Self::Bpm,
            "width" => Self::Width,
            "height" => Self::Height,
            "size" => Self::Size,
            "iso" => Self::Iso,
            "aperture" => Self::Aperture,
            "focal" => Self::Focal,
            "shutter" => Self::Shutter,
            "camera" => Self::Camera,
            "shape" => Self::Shape,
            "similar" => Self::Similar,
            "ai" => Self::Ai,
            _ => return None,
        })
    }

    pub fn fts_column(self) -> Option<&'static str> {
        match self {
            Self::Name => Some("name"),
            Self::Notes => Some("notes"),
            Self::Tags => Some("tags"),
            Self::Folders => Some("folders"),
            Self::Extension => Some("extension"),
            Self::Url => Some("url"),
            Self::Comment => Some("comments"),
            _ => None,
        }
    }

    pub fn is_content(self) -> bool {
        self.fts_column().is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchTerm {
    pub field: Option<SearchField>,
    pub value: String,
    pub phrase: bool,
    pub wildcard: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchExpr {
    Empty,
    Term(SearchTerm),
    Not(Box<SearchExpr>),
    And(Vec<SearchExpr>),
    Or(Vec<SearchExpr>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    LParen,
    RParen,
    And,
    Or,
    Not,
    Term(SearchTerm),
}

fn read_quoted(chars: &[char], mut index: usize) -> Result<(String, usize), String> {
    let mut value = String::new();
    let mut closed = false;
    while index < chars.len() {
        let ch = chars[index];
        if ch == '\\' {
            if index + 1 >= chars.len() {
                return Err("dangling escape in quoted phrase".into());
            }
            value.push(chars[index + 1]);
            index += 2;
            continue;
        }
        if ch == '"' {
            index += 1;
            closed = true;
            break;
        }
        value.push(ch);
        index += 1;
    }
    if !closed {
        return Err("unterminated quoted phrase".into());
    }
    Ok((value.trim().to_lowercase(), index))
}

fn normalize_value(raw: &str) -> (String, bool) {
    let mut value = raw.trim().to_lowercase();
    let wildcard = value.contains('*');
    if value.ends_with('*') {
        while value.ends_with('*') {
            value.pop();
        }
    }
    (value, wildcard)
}

fn lex(input: &str) -> Result<Vec<Token>, String> {
    let chars = input.chars().collect::<Vec<_>>();
    let mut tokens = Vec::new();
    let mut index = 0usize;
    while index < chars.len() {
        let ch = chars[index];
        if ch.is_whitespace() {
            index += 1;
            continue;
        }
        match ch {
            '(' => {
                tokens.push(Token::LParen);
                index += 1;
                continue;
            }
            ')' => {
                tokens.push(Token::RParen);
                index += 1;
                continue;
            }
            '|' if chars.get(index + 1) == Some(&'|') => {
                tokens.push(Token::Or);
                index += 2;
                continue;
            }
            '&' if chars.get(index + 1) == Some(&'&') => {
                tokens.push(Token::And);
                index += 2;
                continue;
            }
            '-' | '!' => {
                tokens.push(Token::Not);
                index += 1;
                continue;
            }
            '"' => {
                let (value, next) = read_quoted(&chars, index + 1)?;
                index = next;
                if !value.is_empty() {
                    tokens.push(Token::Term(SearchTerm {
                        field: None,
                        value,
                        phrase: true,
                        wildcard: false,
                    }));
                }
                continue;
            }
            _ => {}
        }

        // Check for a recognized field prefix at the current token start.
        let mut colon = index;
        while colon < chars.len()
            && !chars[colon].is_whitespace()
            && !matches!(chars[colon], '(' | ')' | '"')
            && chars[colon] != ':'
        {
            colon += 1;
        }
        if colon < chars.len() && chars[colon] == ':' && colon > index {
            let prefix = chars[index..colon].iter().collect::<String>();
            if let Some(field) = SearchField::from_name(&prefix) {
                index = colon + 1;
                if chars.get(index) == Some(&'"') {
                    let (value, next) = read_quoted(&chars, index + 1)?;
                    index = next;
                    if value.is_empty() {
                        return Err(format!("field `{prefix}:` needs a value"));
                    }
                    tokens.push(Token::Term(SearchTerm {
                        field: Some(field),
                        value,
                        phrase: true,
                        wildcard: false,
                    }));
                    continue;
                }
                let start = index;
                while index < chars.len()
                    && !chars[index].is_whitespace()
                    && !matches!(chars[index], '(' | ')' | '"')
                {
                    index += 1;
                }
                let raw = chars[start..index].iter().collect::<String>();
                let (value, wildcard) = normalize_value(&raw);
                if value.is_empty() {
                    return Err(format!("field `{prefix}:` needs a value"));
                }
                tokens.push(Token::Term(SearchTerm {
                    field: Some(field),
                    value,
                    phrase: false,
                    wildcard,
                }));
                continue;
            }
        }

        let start = index;
        while index < chars.len()
            && !chars[index].is_whitespace()
            && !matches!(chars[index], '(' | ')' | '"')
        {
            index += 1;
        }
        if index == start {
            return Err(format!("unexpected character `{}`", chars[index]));
        }
        let raw = chars[start..index].iter().collect::<String>();
        let lower = raw.to_ascii_lowercase();
        match lower.as_str() {
            "or" => tokens.push(Token::Or),
            "and" => tokens.push(Token::And),
            "not" => tokens.push(Token::Not),
            "|" | "&" => return Err(format!("unexpected operator `{raw}` (use OR/AND or ||/&&)")),
            _ => {
                let (value, wildcard) = normalize_value(&raw);
                if !value.is_empty() {
                    tokens.push(Token::Term(SearchTerm {
                        field: None,
                        value,
                        phrase: false,
                        wildcard,
                    }));
                }
            }
        }
    }
    Ok(tokens)
}

struct Parser {
    tokens: Vec<Token>,
    index: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.index)
    }

    fn next(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.index).cloned();
        if token.is_some() {
            self.index += 1;
        }
        token
    }

    fn parse_or(&mut self) -> Result<SearchExpr, String> {
        if matches!(self.peek(), Some(Token::Or)) {
            return Err("missing expression before OR".into());
        }
        let first = self.parse_and()?;
        let mut branches = Vec::new();
        if !matches!(first, SearchExpr::Empty) {
            branches.push(first);
        }
        while matches!(self.peek(), Some(Token::Or)) {
            self.index += 1;
            if matches!(
                self.peek(),
                None | Some(Token::Or) | Some(Token::RParen) | Some(Token::And)
            ) {
                return Err("missing expression after OR".into());
            }
            let branch = self.parse_and()?;
            if matches!(branch, SearchExpr::Empty) {
                return Err("missing expression after OR".into());
            }
            branches.push(branch);
        }
        Ok(match branches.len() {
            0 => SearchExpr::Empty,
            1 => branches.into_iter().next().unwrap_or(SearchExpr::Empty),
            _ => SearchExpr::Or(branches),
        })
    }

    fn parse_and(&mut self) -> Result<SearchExpr, String> {
        let mut parts = Vec::new();
        loop {
            match self.peek() {
                Some(Token::And) => {
                    if parts.is_empty() {
                        return Err("missing expression before AND".into());
                    }
                    self.index += 1;
                    if matches!(
                        self.peek(),
                        None | Some(Token::And) | Some(Token::Or) | Some(Token::RParen)
                    ) {
                        return Err("missing expression after AND".into());
                    }
                    let part = self.parse_unary()?;
                    if matches!(part, SearchExpr::Empty) {
                        return Err("missing expression after AND".into());
                    }
                    parts.push(part);
                }
                Some(Token::Not) | Some(Token::LParen) | Some(Token::Term(_)) => {
                    let part = self.parse_unary()?;
                    if !matches!(part, SearchExpr::Empty) {
                        parts.push(part);
                    }
                }
                _ => break,
            }
        }
        Ok(match parts.len() {
            0 => SearchExpr::Empty,
            1 => parts.into_iter().next().unwrap_or(SearchExpr::Empty),
            _ => SearchExpr::And(parts),
        })
    }

    fn parse_unary(&mut self) -> Result<SearchExpr, String> {
        match self.peek() {
            Some(Token::Not) => {
                self.index += 1;
                if matches!(self.peek(), None | Some(Token::RParen)) {
                    return Err("missing expression after NOT".into());
                }
                let inner = self.parse_unary()?;
                if matches!(inner, SearchExpr::Empty) {
                    return Err("missing expression after NOT".into());
                }
                Ok(SearchExpr::Not(Box::new(inner)))
            }
            Some(Token::LParen) => {
                self.index += 1;
                if matches!(self.peek(), Some(Token::RParen)) {
                    return Err("empty parentheses".into());
                }
                let inner = self.parse_or()?;
                if !matches!(self.peek(), Some(Token::RParen)) {
                    return Err("unclosed parenthesis".into());
                }
                self.index += 1;
                if matches!(inner, SearchExpr::Empty) {
                    return Err("empty parentheses".into());
                }
                Ok(inner)
            }
            Some(Token::Term(_)) => {
                if let Some(Token::Term(term)) = self.next() {
                    Ok(SearchExpr::Term(term))
                } else {
                    Err("invalid term".into())
                }
            }
            Some(Token::RParen) => Err("unmatched closing parenthesis".into()),
            Some(Token::And) | Some(Token::Or) => Err("unexpected operator".into()),
            None => Ok(SearchExpr::Empty),
        }
    }
}

pub fn parse_query_checked(input: &str) -> Result<SearchExpr, String> {
    let tokens = lex(input)?;
    if tokens.is_empty() {
        return Ok(SearchExpr::Empty);
    }
    let mut parser = Parser { tokens, index: 0 };
    let expr = parser.parse_or()?;
    if parser.index < parser.tokens.len() {
        return Err(match parser.peek() {
            Some(Token::RParen) => "unmatched closing parenthesis".into(),
            Some(Token::And) | Some(Token::Or) => "unexpected operator".into(),
            _ => "unexpected token".into(),
        });
    }
    Ok(expr)
}

pub fn parse_query(input: &str) -> SearchExpr {
    parse_query_checked(input).unwrap_or(SearchExpr::Empty)
}

fn query_is_empty(expr: &SearchExpr) -> bool {
    matches!(expr, SearchExpr::Empty)
}

pub fn query_is_blank(expr: &SearchExpr) -> bool {
    query_is_empty(expr)
}

fn contains_pattern(text: &str, value: &str, wildcard: bool) -> bool {
    let text = text.to_lowercase();
    if value.is_empty() {
        return true;
    }
    if !wildcard || !value.contains('*') {
        return text.contains(value);
    }
    let mut remaining = text.as_str();
    for segment in value.split('*').filter(|segment| !segment.is_empty()) {
        let Some(found) = remaining.find(segment) else {
            return false;
        };
        remaining = &remaining[found + segment.len()..];
    }
    true
}

fn is_content_term(term: &SearchTerm) -> bool {
    match term.field {
        None => true,
        Some(field) => field.is_content(),
    }
}

fn can_match_without_content(expr: &SearchExpr) -> bool {
    match expr {
        SearchExpr::Empty => true,
        SearchExpr::Term(term) => !is_content_term(term),
        SearchExpr::Not(_) => true,
        SearchExpr::And(items) => items.iter().all(can_match_without_content),
        SearchExpr::Or(items) => items.iter().any(can_match_without_content),
    }
}

/// True when the expression requires at least one positive content term and
/// the candidate ID set can safely narrow evaluation.
pub fn requires_content_candidates(expr: &SearchExpr) -> bool {
    !can_match_without_content(expr)
}

pub fn collect_positive_content_terms(expr: &SearchExpr, output: &mut Vec<SearchTerm>) {
    match expr {
        SearchExpr::Term(term) => {
            if is_content_term(term) {
                output.push(term.clone());
            }
        }
        SearchExpr::And(items) | SearchExpr::Or(items) => {
            for item in items {
                collect_positive_content_terms(item, output);
            }
        }
        SearchExpr::Not(_) | SearchExpr::Empty => {}
    }
}

/// Build a safe FTS5 trigram MATCH expression for one term. Returns `None`
/// when the index cannot narrow candidates without risking false negatives
/// (too-short strings or unsupported wildcard patterns).
pub fn fts_match_expression(term: &SearchTerm) -> Option<String> {
    let value = term.value.trim();
    if value.is_empty() || value.contains('*') || value.chars().count() < 3 {
        return None;
    }
    let escaped = value.replace('"', "\"\"");
    let quoted = format!("\"{escaped}\"");
    match term.field.and_then(|field| field.fts_column()) {
        Some(column) => Some(format!("{column} : {quoted}")),
        None => Some(quoted),
    }
}

fn matches_term(
    asset: &Asset,
    term: &SearchTerm,
    comments: &HashMap<String, String>,
    ai_match: &dyn Fn(&Asset, &str) -> bool,
    similar_match: &dyn Fn(&Asset, &str) -> bool,
) -> bool {
    let value = term.value.as_str();
    let wildcard = term.wildcard;
    let comment_text = comments
        .get(&asset.id)
        .map(String::as_str)
        .unwrap_or_default();
    match term.field {
        None => {
            contains_pattern(&asset.name, value, wildcard)
                || contains_pattern(&asset.extension, value, wildcard)
                || contains_pattern(&asset.notes, value, wildcard)
                || contains_pattern(&asset.url, value, wildcard)
                || asset
                    .tags
                    .iter()
                    .any(|tag| contains_pattern(tag, value, wildcard))
                || asset
                    .folders
                    .iter()
                    .any(|folder| contains_pattern(folder, value, wildcard))
                || contains_pattern(comment_text, value, wildcard)
        }
        Some(SearchField::Name) => contains_pattern(&asset.name, value, wildcard),
        Some(SearchField::Notes) => contains_pattern(&asset.notes, value, wildcard),
        Some(SearchField::Tags) => asset
            .tags
            .iter()
            .any(|tag| contains_pattern(tag, value, wildcard)),
        Some(SearchField::Folders) => asset
            .folders
            .iter()
            .any(|folder| contains_pattern(folder, value, wildcard)),
        Some(SearchField::Extension) => {
            if wildcard {
                contains_pattern(&asset.extension, value, true)
            } else {
                asset.extension.eq_ignore_ascii_case(value)
            }
        }
        Some(SearchField::Url) => contains_pattern(&asset.url, value, wildcard),
        Some(SearchField::Comment) => contains_pattern(comment_text, value, wildcard),
        Some(SearchField::Rating) => {
            if let Ok(rating) = value.parse::<u8>() {
                asset.rating >= rating
            } else {
                numeric_query_match(Some(f64::from(asset.rating)), value)
            }
        }
        Some(SearchField::Type) => asset.kind().to_lowercase().replace(' ', "-") == value,
        Some(SearchField::Duration) => numeric_query_match(asset.duration_seconds, value),
        Some(SearchField::Bpm) => numeric_query_match(asset.bpm, value),
        Some(SearchField::Width) => numeric_query_match(asset.width.map(f64::from), value),
        Some(SearchField::Height) => numeric_query_match(asset.height.map(f64::from), value),
        Some(SearchField::Size) => scaled_size_query_match(asset.size_bytes as f64, value),
        Some(SearchField::Iso) => numeric_query_match(asset.iso, value),
        Some(SearchField::Aperture) => numeric_query_match(asset.aperture, value),
        Some(SearchField::Focal) => numeric_query_match(asset.focal_length, value),
        Some(SearchField::Shutter) => numeric_query_match(asset.shutter_speed, value),
        Some(SearchField::Camera) => {
            contains_pattern(asset.camera.as_deref().unwrap_or_default(), value, wildcard)
        }
        Some(SearchField::Shape) => {
            if value.contains(':') {
                return match (asset.width, asset.height) {
                    (Some(width), Some(height)) => {
                        crate::model::aspect_ratio_query_match(width, height, value)
                    }
                    _ => false,
                };
            }
            let shape = match (asset.width, asset.height) {
                (Some(width), Some(height)) if (width as f64) / (height as f64) >= 2.5 => {
                    "panoramic-landscape"
                }
                (Some(width), Some(height)) if width > height => "landscape",
                (Some(width), Some(height)) if (height as f64) / (width as f64) >= 2.5 => {
                    "panoramic-portrait"
                }
                (Some(width), Some(height)) if height > width => "portrait",
                (Some(_), Some(_)) => "square",
                _ => "",
            };
            shape == value
        }
        Some(SearchField::Similar) => similar_match(asset, value),
        Some(SearchField::Ai) => ai_match(asset, value),
    }
}

fn evaluate_recursive(
    expr: &SearchExpr,
    asset: &Asset,
    comments: &HashMap<String, String>,
    ai_match: &dyn Fn(&Asset, &str) -> bool,
    similar_match: &dyn Fn(&Asset, &str) -> bool,
) -> bool {
    match expr {
        SearchExpr::Empty => true,
        SearchExpr::Term(term) => matches_term(asset, term, comments, ai_match, similar_match),
        SearchExpr::Not(inner) => {
            !evaluate_recursive(inner, asset, comments, ai_match, similar_match)
        }
        SearchExpr::And(items) => items
            .iter()
            .all(|item| evaluate_recursive(item, asset, comments, ai_match, similar_match)),
        SearchExpr::Or(items) => items
            .iter()
            .any(|item| evaluate_recursive(item, asset, comments, ai_match, similar_match)),
    }
}

/// Evaluate a parsed query against an asset. `ai_match` and `similar_match`
/// provide the runtime hooks for semantic and visual-similarity tokens.
pub fn evaluate_query(
    expr: &SearchExpr,
    asset: &Asset,
    comments: &HashMap<String, String>,
    ai_match: &dyn Fn(&Asset, &str) -> bool,
    similar_match: &dyn Fn(&Asset, &str) -> bool,
) -> bool {
    evaluate_recursive(expr, asset, comments, ai_match, similar_match)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Asset;
    use chrono::Utc;
    use std::collections::{BTreeMap, HashMap};

    fn sample_asset() -> Asset {
        Asset {
            id: "asset-1".into(),
            name: "Blue Tower.jpg".into(),
            managed_path: Default::default(),
            thumbnail_path: None,
            original_path: None,
            url: "https://example.com/architecture".into(),
            attribution: None,
            license: None,
            extension: "jpg".into(),
            mime: "image/jpeg".into(),
            size_bytes: 2_000_000,
            duration_seconds: None,
            camera: Some("Synthetic Camera".into()),
            iso: Some(200.0),
            aperture: Some(2.8),
            focal_length: Some(35.0),
            shutter_speed: Some(0.01),
            captured_at: None,
            bpm: None,
            width: Some(1600),
            height: Some(900),
            rating: 4,
            notes: "Night architecture reference".into(),
            tags: vec!["blue".into(), "featured".into()],
            folders: vec!["References/Architecture".into()],
            order: BTreeMap::new(),
            pinned: BTreeMap::new(),
            palette: vec![],
            palette_ratios: vec![],
            sha256: "hash".into(),
            imported_at: Utc::now(),
            modified_at: None,
            trashed: false,
        }
    }

    fn eval(query: &str) -> bool {
        let expr = parse_query(query);
        let asset = sample_asset();
        let mut comments = HashMap::new();
        comments.insert("asset-1".into(), "client note about facade".into());
        evaluate_query(&expr, &asset, &comments, &|_, _| false, &|_, reference| {
            reference == "asset-ref"
        })
    }

    #[test]
    fn parser_handles_boolean_precedence_quotes_and_field_scopes() {
        let expr = parse_query("wave -city OR \"red chair\" tag:blue");
        assert!(matches!(expr, SearchExpr::Or(_)));
        let SearchExpr::Or(branches) = expr else {
            unreachable!()
        };
        assert_eq!(branches.len(), 2);
        assert!(matches!(&branches[0], SearchExpr::And(_)));
        assert!(matches!(&branches[1], SearchExpr::And(_)));
        let SearchExpr::And(right) = &branches[1] else {
            unreachable!()
        };
        assert!(matches!(
            &right[0],
            SearchExpr::Term(SearchTerm {
                phrase: true,
                value,
                ..
            }) if value == "red chair"
        ));
        assert!(matches!(
            &right[1],
            SearchExpr::Term(SearchTerm {
                field: Some(SearchField::Tags),
                value,
                ..
            }) if value == "blue"
        ));
        assert!(matches!(
            parse_query("name:\"blue tower\" ext:jpg"),
            SearchExpr::And(ref items) if items.len() == 2
        ));
        assert_eq!(parse_query(""), SearchExpr::Empty);
        assert_eq!(parse_query("   "), SearchExpr::Empty);
    }

    #[test]
    fn evaluator_supports_negation_or_quotes_fields_and_comments() {
        assert!(eval("blue tower"));
        assert!(eval("blue -city"));
        assert!(!eval("blue -tower"));
        assert!(eval("tower OR missing"));
        assert!(eval("(tower OR lake) featured"));
        assert!(eval("\"night architecture\""));
        assert!(!eval("\"architecture night\""));
        assert!(eval("ext:jpg"));
        assert!(eval("tag:blue"));
        assert!(eval("folder:references/architecture"));
        assert!(eval("url:example.com"));
        assert!(eval("comment:facade"));
        assert!(eval("rating:4"));
        assert!(!eval("rating:5"));
        assert!(eval("size:>=1mb"));
        assert!(eval("width:>=1600"));
        assert!(eval("camera:synthetic"));
        assert!(eval("shape:16:9"));
        assert!(!eval("similar:other"));
        assert!(eval("similar:asset-ref"));
        assert!(eval("NOT missing"));
        assert!(!eval("NOT tower"));
    }

    #[test]
    fn candidate_requirements_skip_pure_negative_and_short_terms() {
        let expr = parse_query("blue -city");
        assert!(requires_content_candidates(&expr));
        let mut terms = Vec::new();
        collect_positive_content_terms(&expr, &mut terms);
        assert_eq!(terms.len(), 1);
        assert_eq!(terms[0].value, "blue");
        assert!(fts_match_expression(&terms[0]).is_some());

        assert!(!requires_content_candidates(&parse_query("-blue")));
        assert!(!requires_content_candidates(&parse_query(
            "blue OR rating:5"
        )));
        assert!(requires_content_candidates(&parse_query("blue OR tower")));
        let short = parse_query("ab");
        let mut terms = Vec::new();
        collect_positive_content_terms(&short, &mut terms);
        assert!(fts_match_expression(&terms[0]).is_none());
    }

    #[test]
    fn checked_parser_reports_invalid_grammar_instead_of_showing_all() {
        for invalid in [
            "(",
            ")",
            "()",
            "\"unterminated",
            "blue OR",
            "OR blue",
            "blue AND",
            "NOT",
            "-",
            "tag:",
            "tag:\"\"",
            "blue || || tower",
        ] {
            assert!(
                parse_query_checked(invalid).is_err(),
                "query {invalid:?} should be reported as invalid"
            );
        }
        for valid in [
            "",
            "wave -city",
            "(tower OR lake) featured",
            "name:\"blue tower\"",
            "tag:blue",
            "-blue",
            "NOT tower",
            "a OR b AND c",
        ] {
            assert!(
                parse_query_checked(valid).is_ok(),
                "query {valid:?} should remain valid"
            );
        }
    }
}
