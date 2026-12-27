fn parse_scaled_size(value: &str) -> Option<f64> {
    let lower = value.trim().to_lowercase();
    let multiplier = if lower.ends_with("gb") {
        1_000_000_000.0
    } else if lower.ends_with("mb") {
        1_000_000.0
    } else if lower.ends_with("kb") {
        1_000.0
    } else if lower.ends_with('g') {
        1_000_000_000.0
    } else if lower.ends_with('m') {
        1_000_000.0
    } else if lower.ends_with('k') {
        1_000.0
    } else {
        1.0
    };
    let numeric = lower
        .trim_end_matches("gb")
        .trim_end_matches("mb")
        .trim_end_matches("kb")
        .trim_end_matches(['g', 'm', 'k', 'b'])
        .trim();
    numeric.parse::<f64>().ok().map(|value| value * multiplier)
}

pub fn scaled_size_query_match(actual: f64, query: &str) -> bool {
    let query = query.trim();
    if let Some(negated) = query.strip_prefix('!') {
        return !scaled_size_query_match(actual, negated);
    }
    if let Some(value) = query.strip_prefix(">=") {
        return parse_scaled_size(value).is_some_and(|value| actual >= value);
    }
    if let Some(value) = query.strip_prefix("<=") {
        return parse_scaled_size(value).is_some_and(|value| actual <= value);
    }
    if let Some(value) = query.strip_prefix('>') {
        return parse_scaled_size(value).is_some_and(|value| actual > value);
    }
    if let Some(value) = query.strip_prefix('<') {
        return parse_scaled_size(value).is_some_and(|value| actual < value);
    }
    let separator = if query.contains("..") { ".." } else { "-" };
    if let Some((minimum, maximum)) = query.split_once(separator) {
        return parse_scaled_size(minimum).is_some_and(|minimum| actual >= minimum)
            && parse_scaled_size(maximum).is_some_and(|maximum| actual <= maximum);
    }
    parse_scaled_size(query).is_some_and(|value| actual >= value)
}

pub fn numeric_query_match(actual: Option<f64>, query: &str) -> bool {
    let query = query.trim();
    if let Some(negated) = query.strip_prefix('!') {
        return actual.is_some() && !numeric_query_match(actual, negated);
    }
    let Some(actual) = actual else {
        return false;
    };
    if let Some(value) = query.strip_prefix(">=") {
        return value.parse::<f64>().is_ok_and(|value| actual >= value);
    }
    if let Some(value) = query.strip_prefix("<=") {
        return value.parse::<f64>().is_ok_and(|value| actual <= value);
    }
    if let Some(value) = query.strip_prefix('>') {
        return value.parse::<f64>().is_ok_and(|value| actual > value);
    }
    if let Some(value) = query.strip_prefix('<') {
        return value.parse::<f64>().is_ok_and(|value| actual < value);
    }
    let separator = if query.contains("..") { ".." } else { "-" };
    if let Some((minimum, maximum)) = query.split_once(separator) {
        return minimum
            .parse::<f64>()
            .is_ok_and(|minimum| actual >= minimum)
            && maximum
                .parse::<f64>()
                .is_ok_and(|maximum| actual <= maximum);
    }
    query
        .parse::<f64>()
        .is_ok_and(|value| (actual - value).abs() < 0.001)
}

#[cfg(test)]
mod tests {
    use super::{numeric_query_match, scaled_size_query_match};

    #[test]
    fn numeric_queries_support_comparisons_ranges_and_negation() {
        assert!(numeric_query_match(Some(12.0), "12"));
        assert!(numeric_query_match(Some(12.0), ">=10"));
        assert!(numeric_query_match(Some(12.0), "10..20"));
        assert!(numeric_query_match(Some(12.0), "!>20"));
        assert!(!numeric_query_match(None, ">0"));
        assert!(!numeric_query_match(Some(12.0), "!12"));
    }

    #[test]
    fn scaled_size_queries_parse_units_ranges_and_negation() {
        assert!(scaled_size_query_match(2_000_000.0, "2mb"));
        assert!(scaled_size_query_match(2_000_000.0, ">=1m"));
        assert!(scaled_size_query_match(2_000_000.0, "1mb..3mb"));
        assert!(scaled_size_query_match(2_000_000.0, "!<1kb"));
        assert!(!scaled_size_query_match(2_000_000.0, "<1mb"));
    }
}
