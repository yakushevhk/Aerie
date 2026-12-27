use aerie::model::SmartRule;
use gpui_kit::Entity;
use gpui_kit::component::input::InputState;

pub(crate) struct SmartRuleBuilderRow {
    pub(crate) value_input: Entity<InputState>,
    pub(crate) field_index: usize,
    pub(crate) op_index: usize,
}

pub(crate) struct SmartConditionBuilder {
    pub(crate) rows: Vec<SmartRuleBuilderRow>,
    pub(crate) match_any: bool,
    pub(crate) boolean_true: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct SmartRuleFieldSpec {
    pub(crate) field: &'static str,
    pub(crate) label: &'static str,
    pub(crate) operators: &'static [&'static str],
    pub(crate) placeholder: &'static str,
}

pub(crate) fn smart_rule_fields() -> &'static [SmartRuleFieldSpec] {
    const TEXT_OPS: &[&str] = &[
        "contain",
        "equal",
        "unequal",
        "startWith",
        "endWith",
        "regex",
        "empty",
        "not-empty",
    ];
    const SET_OPS: &[&str] = &[
        "intersection",
        "union",
        "identity",
        "equal",
        "empty",
        "not-empty",
    ];
    const NUMERIC_OPS: &[&str] = &["=", "unequal", ">", ">=", "<", "<=", "between"];
    const DATE_OPS: &[&str] = &["on", "before", "after", "between", "within"];
    &[
        SmartRuleFieldSpec {
            field: "name",
            label: "Name",
            operators: TEXT_OPS,
            placeholder: "text or regular expression",
        },
        SmartRuleFieldSpec {
            field: "url",
            label: "URL",
            operators: TEXT_OPS,
            placeholder: "URL text",
        },
        SmartRuleFieldSpec {
            field: "annotation",
            label: "Annotation",
            operators: TEXT_OPS,
            placeholder: "annotation text",
        },
        SmartRuleFieldSpec {
            field: "tags",
            label: "Tags",
            operators: SET_OPS,
            placeholder: "tag, other tag",
        },
        SmartRuleFieldSpec {
            field: "folders",
            label: "Folders",
            operators: SET_OPS,
            placeholder: "folder, other folder",
        },
        SmartRuleFieldSpec {
            field: "type",
            label: "Type",
            operators: &["equal", "unequal"],
            placeholder: "png, video, audio, font…",
        },
        SmartRuleFieldSpec {
            field: "rating",
            label: "Rating",
            operators: NUMERIC_OPS,
            placeholder: "0–5 or min, max",
        },
        SmartRuleFieldSpec {
            field: "width",
            label: "Width",
            operators: NUMERIC_OPS,
            placeholder: "pixels or min, max",
        },
        SmartRuleFieldSpec {
            field: "height",
            label: "Height",
            operators: NUMERIC_OPS,
            placeholder: "pixels or min, max",
        },
        SmartRuleFieldSpec {
            field: "fileSize",
            label: "File size",
            operators: NUMERIC_OPS,
            placeholder: "bytes or min, max",
        },
        SmartRuleFieldSpec {
            field: "duration",
            label: "Duration",
            operators: NUMERIC_OPS,
            placeholder: "seconds or min, max",
        },
        SmartRuleFieldSpec {
            field: "shape",
            label: "Shape",
            operators: &["equal", "unequal"],
            placeholder: "landscape, portrait, square…",
        },
        SmartRuleFieldSpec {
            field: "color",
            label: "Color",
            operators: &["similar", "accuracy", "grayscale"],
            placeholder: "#0087ef",
        },
        SmartRuleFieldSpec {
            field: "createTime",
            label: "Import date",
            operators: DATE_OPS,
            placeholder: "YYYY-MM-DD or days",
        },
        SmartRuleFieldSpec {
            field: "mtime",
            label: "Modified date",
            operators: DATE_OPS,
            placeholder: "YYYY-MM-DD or days",
        },
        SmartRuleFieldSpec {
            field: "timestamp",
            label: "Captured date",
            operators: DATE_OPS,
            placeholder: "YYYY-MM-DD or days",
        },
        SmartRuleFieldSpec {
            field: "camera",
            label: "Camera",
            operators: TEXT_OPS,
            placeholder: "camera model",
        },
        SmartRuleFieldSpec {
            field: "iso",
            label: "ISO",
            operators: NUMERIC_OPS,
            placeholder: "ISO or min, max",
        },
        SmartRuleFieldSpec {
            field: "aperture",
            label: "Aperture",
            operators: NUMERIC_OPS,
            placeholder: "f-number or min, max",
        },
        SmartRuleFieldSpec {
            field: "focalLength",
            label: "Focal length",
            operators: NUMERIC_OPS,
            placeholder: "mm or min, max",
        },
        SmartRuleFieldSpec {
            field: "shutter",
            label: "Shutter",
            operators: NUMERIC_OPS,
            placeholder: "denominator or min, max",
        },
        SmartRuleFieldSpec {
            field: "bpm",
            label: "BPM",
            operators: NUMERIC_OPS,
            placeholder: "BPM or min, max",
        },
        SmartRuleFieldSpec {
            field: "fontActivated",
            label: "Font activation",
            operators: &["activate", "deactivate"],
            placeholder: "no value needed",
        },
    ]
}

pub(crate) fn builder_smart_rule(field: &str, op: &str, value: &str) -> SmartRule {
    let (field, value) = match field {
        "annotation" => ("notes", value),
        "fileSize" => ("size", value),
        other => (other, value),
    };
    SmartRule {
        field: field.to_string(),
        op: op.to_string(),
        value: value.to_string(),
    }
}
