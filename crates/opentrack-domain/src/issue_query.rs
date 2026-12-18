use crate::{Error, IssueFilter, IssuePage, Result};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

pub const ISSUE_QUERY_VERSION: u16 = 1;
pub const ISSUE_FILTER_MAX_DEPTH: usize = 4;
pub const ISSUE_FILTER_MAX_PREDICATES: usize = 50;
pub const ISSUE_FILTER_MAX_NODES: usize = 201;
pub const ISSUE_FILTER_MAX_VALUES: usize = 100;
pub const ISSUE_FILTER_MAX_RELATIVE_DAYS: i32 = 36_500;

fn query_version() -> u16 {
    ISSUE_QUERY_VERSION
}
fn page_limit() -> i64 {
    50
}
fn timezone() -> String {
    "UTC".into()
}

/// A read-only query. The timezone is specific to this query, not a saved
/// workspace setting. Its server clock is returned and bound into page cursors.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct IssueQuery {
    #[schema(minimum = 1, maximum = 1)]
    pub version: u16,
    #[schema(required = true)]
    #[serde(deserialize_with = "query_filter")]
    pub filter: Option<IssueFilterNode>,
    #[serde(default)]
    pub sort: IssueQuerySort,
    pub team_id: Option<Uuid>,
    #[schema(max_length = 256)]
    pub q: Option<String>,
    #[serde(default)]
    pub archived: bool,
    #[serde(default = "page_limit")]
    #[schema(default = 50, minimum = 1, maximum = 100)]
    pub limit: i64,
    #[schema(max_length = 2048)]
    pub cursor: Option<String>,
    #[serde(default = "timezone")]
    #[schema(default = "UTC", min_length = 1, max_length = 100)]
    pub timezone: String,
}

fn query_filter<'de, D: Deserializer<'de>>(
    input: D,
) -> std::result::Result<Option<IssueFilterNode>, D::Error> {
    Option::<IssueFilterNode>::deserialize(input)
}

impl Default for IssueQuery {
    fn default() -> Self {
        Self {
            version: query_version(),
            filter: None,
            sort: IssueQuerySort::Created,
            team_id: None,
            q: None,
            archived: false,
            limit: page_limit(),
            cursor: None,
            timezone: timezone(),
        }
    }
}

impl IssueQuery {
    pub fn validate(&self) -> Result<()> {
        if self.version != ISSUE_QUERY_VERSION {
            return Err(Error::Invalid(
                "This issue query version is unsupported; repair or clear the filter".into(),
            ));
        }
        if !(1..=100).contains(&self.limit)
            || self
                .q
                .as_ref()
                .is_some_and(|q| q.chars().count() > 256 || q.contains('\0'))
            || self
                .cursor
                .as_ref()
                .is_some_and(|cursor| cursor.len() > 2048)
            || self.timezone.is_empty()
            || self.timezone.len() > 100
            || self.timezone.chars().any(char::is_control)
        {
            return Err(Error::Invalid(
                "Invalid issue query, timezone or page size".into(),
            ));
        }
        if self.sort == IssueQuerySort::Manual && (self.team_id.is_none() || self.archived) {
            return Err(Error::Invalid(
                "Manual sorting requires one explicit active team and excludes archived work"
                    .into(),
            ));
        }
        if let Some(filter) = &self.filter {
            filter.validate()?;
        }
        Ok(())
    }

    pub fn flat_filter(&self) -> IssueFilter {
        IssueFilter {
            team_id: self.team_id,
            q: self.q.clone(),
            archived: self.archived,
            limit: Some(self.limit),
            sort: Some(self.sort.as_str().into()),
            ..IssueFilter::default()
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum IssueQuerySort {
    #[default]
    Created,
    Priority,
    Manual,
}
impl IssueQuerySort {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Priority => "priority",
            Self::Manual => "manual",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum IssueFilterNode {
    All {
        #[schema(no_recursion, min_items = 1, max_items = 50)]
        children: Vec<IssueFilterNode>,
    },
    Any {
        #[schema(no_recursion, min_items = 1, max_items = 50)]
        children: Vec<IssueFilterNode>,
    },
    Predicate {
        field: IssueQueryField,
        op: IssueQueryOperator,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "optional_value"
        )]
        #[schema(nullable = false)]
        value: Option<IssueQueryValue>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "optional_values"
        )]
        #[schema(nullable = false, min_items = 1, max_items = 100)]
        values: Option<Vec<IssueQueryValue>>,
    },
}

fn optional_value<'de, D: Deserializer<'de>>(
    input: D,
) -> std::result::Result<Option<IssueQueryValue>, D::Error> {
    IssueQueryValue::deserialize(input).map(Some)
}
fn optional_values<'de, D: Deserializer<'de>>(
    input: D,
) -> std::result::Result<Option<Vec<IssueQueryValue>>, D::Error> {
    Vec::<IssueQueryValue>::deserialize(input).map(Some)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum IssueQueryField {
    Status,
    Priority,
    Assignee,
    Project,
    Cycle,
    Label,
    Team,
    CreatedAt,
    UpdatedAt,
    DueDate,
}
impl IssueQueryField {
    pub fn identifier(self) -> bool {
        matches!(
            self,
            Self::Status | Self::Assignee | Self::Project | Self::Cycle | Self::Label | Self::Team
        )
    }
    pub fn nullable(self) -> bool {
        matches!(
            self,
            Self::Assignee | Self::Project | Self::Cycle | Self::Label | Self::DueDate
        )
    }
    pub fn date(self) -> bool {
        matches!(self, Self::CreatedAt | Self::UpdatedAt | Self::DueDate)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum IssueQueryOperator {
    Eq,
    In,
    NotIn,
    Before,
    After,
    IsNull,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(untagged)]
pub enum IssueQueryValue {
    Text(String),
    Integer(i64),
    Boolean(bool),
    Relative(IssueQueryRelativeDate),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct IssueQueryRelativeDate {
    #[schema(minimum = -36500, maximum = 36500)]
    pub relative_days: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct IssueQueryContext {
    pub timezone: String,
    pub as_of: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct IssueQueryPage {
    #[serde(flatten)]
    pub page: IssuePage,
    pub query_context: IssueQueryContext,
}

impl IssueFilterNode {
    pub fn validate(&self) -> Result<()> {
        self.validate_node(1, &mut 0, &mut 0)
    }

    fn validate_node(&self, depth: usize, nodes: &mut usize, predicates: &mut usize) -> Result<()> {
        *nodes += 1;
        if depth > ISSUE_FILTER_MAX_DEPTH || *nodes > ISSUE_FILTER_MAX_NODES {
            return Err(Error::Invalid(
                "Issue filters exceed the supported depth or node budget".into(),
            ));
        }
        match self {
            Self::All { children } | Self::Any { children } => {
                if children.is_empty() {
                    return Err(Error::Invalid("Filter groups must contain at least one condition; clear the filter explicitly instead".into()));
                }
                for child in children {
                    child.validate_node(depth + 1, nodes, predicates)?;
                }
            }
            Self::Predicate {
                field,
                op,
                value,
                values,
            } => {
                *predicates += 1;
                if *predicates > ISSUE_FILTER_MAX_PREDICATES {
                    return Err(Error::Invalid(
                        "Issue filters support at most 50 predicates".into(),
                    ));
                }
                match op {
                    IssueQueryOperator::In | IssueQueryOperator::NotIn => {
                        let values = values.as_ref().ok_or_else(invalid_predicate)?;
                        if value.is_some()
                            || values.is_empty()
                            || values.len() > ISSUE_FILTER_MAX_VALUES
                        {
                            return Err(invalid_predicate());
                        }
                        for value in values {
                            validate_value(*field, value)?;
                        }
                    }
                    IssueQueryOperator::IsNull => {
                        if !field.nullable()
                            || values.is_some()
                            || !matches!(value, Some(IssueQueryValue::Boolean(_)))
                        {
                            return Err(invalid_predicate());
                        }
                    }
                    IssueQueryOperator::Eq
                    | IssueQueryOperator::Before
                    | IssueQueryOperator::After => {
                        if values.is_some()
                            || matches!(op, IssueQueryOperator::Before | IssueQueryOperator::After)
                                && !field.date()
                        {
                            return Err(invalid_predicate());
                        }
                        validate_value(*field, value.as_ref().ok_or_else(invalid_predicate)?)?;
                    }
                }
            }
        }
        Ok(())
    }
}

fn invalid_predicate() -> Error {
    Error::Invalid("Invalid filter field, operator or value; repair or clear this condition".into())
}

fn validate_value(field: IssueQueryField, value: &IssueQueryValue) -> Result<()> {
    if field.identifier() {
        return match value {
            IssueQueryValue::Text(value) if Uuid::parse_str(value).is_ok() => Ok(()),
            _ => Err(invalid_predicate()),
        };
    }
    if field == IssueQueryField::Priority {
        return match value {
            IssueQueryValue::Integer(0..=4) => Ok(()),
            _ => Err(invalid_predicate()),
        };
    }
    if field.date() {
        return match value {
            IssueQueryValue::Relative(relative)
                if relative.relative_days.abs_diff(0) <= ISSUE_FILTER_MAX_RELATIVE_DAYS as u32 =>
            {
                Ok(())
            }
            IssueQueryValue::Text(value)
                if value.len() <= 64
                    && (value.len() == 10
                        && NaiveDate::parse_from_str(value, "%Y-%m-%d").is_ok()
                        || field != IssueQueryField::DueDate && exact_timestamp(value)) =>
            {
                Ok(())
            }
            _ => Err(invalid_predicate()),
        };
    }
    Err(invalid_predicate())
}

fn exact_timestamp(value: &str) -> bool {
    let Ok(time) = DateTime::parse_from_rfc3339(value) else {
        return false;
    };
    // Chrono can retain leap seconds and silently consume fraction digits after
    // its nanosecond precision. PostgreSQL timestamps cannot retain those
    // distinctions. Inspect the original fraction before binding any instant.
    if time.timestamp_subsec_nanos() >= 1_000_000_000 {
        return false;
    }
    value.split_once('.').is_none_or(|(_, fraction)| {
        fraction
            .bytes()
            .take_while(u8::is_ascii_digit)
            .skip(6)
            .all(|digit| digit == b'0')
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn predicate() -> IssueFilterNode {
        serde_json::from_value(json!({"kind":"predicate","field":"priority","op":"eq","value":1}))
            .unwrap()
    }

    #[test]
    fn canonical_query_roundtrips_and_preserves_explicit_context() {
        let value = include_str!("../tests/fixtures/issue-query-v1.json");
        let query: IssueQuery = serde_json::from_str(value).unwrap();
        query.validate().unwrap();
        assert_eq!(query.timezone, "UTC");
        let encoded = serde_json::to_value(&query).unwrap();
        let restored: IssueQuery = serde_json::from_value(encoded).unwrap();
        restored.validate().unwrap();
        assert!(serde_json::from_value::<IssueQuery>(json!({})).is_err());
        assert!(serde_json::from_value::<IssueQuery>(json!({"version":1})).is_err());
        assert!(serde_json::from_value::<IssueQuery>(json!({"filter":null})).is_err());
        serde_json::from_value::<IssueQuery>(json!({"version":1,"filter":null}))
            .unwrap()
            .validate()
            .unwrap();
    }

    #[test]
    fn invalid_operators_unknown_fields_null_operands_and_empty_groups_fail_closed() {
        for value in [
            json!({"kind":"all","children":[]}),
            json!({"kind":"any","children":[]}),
            json!({"kind":"predicate","field":"priority","op":"eq","value":5}),
            json!({"kind":"predicate","field":"priority","op":"before","value":1}),
            json!({"kind":"predicate","field":"priority","op":"is_null","value":true}),
            json!({"kind":"predicate","field":"due_date","op":"eq","value":"2026-13-01"}),
            json!({"kind":"predicate","field":"due_date","op":"eq","value":"2026-01-01T12:00:00Z"}),
            json!({"kind":"predicate","field":"created_at","op":"eq","value":"2026-01-01T12:00:00.000000001Z"}),
            json!({"kind":"predicate","field":"assignee","op":"eq","value":null}),
            json!({"kind":"predicate","field":"priority","op":"in","values":[]}),
            json!({"kind":"predicate","field":"priority","op":"eq","value":1,"values":[]}),
            json!({"kind":"predicate","field":"title);DROP TABLE issues;--","op":"eq","value":1}),
            json!({"kind":"predicate","field":"priority","op":"contains","value":1}),
            json!({"kind":"predicate","field":"priority","op":"eq","value":1,"sql":"true"}),
            json!({"kind":"all","children":[{"kind":"predicate","field":"priority","op":"eq","value":1}],"any":[]}),
        ] {
            if let Ok(node) = serde_json::from_value::<IssueFilterNode>(value.clone()) {
                assert!(node.validate().is_err(), "accepted invalid filter {value}");
            }
        }
    }

    #[test]
    fn maximum_filter_remains_usable_and_each_budget_is_enforced() {
        let maximum = IssueFilterNode::All {
            children: (0..50)
                .map(|_| IssueFilterNode::Any {
                    children: vec![IssueFilterNode::All {
                        children: vec![predicate()],
                    }],
                })
                .collect(),
        };
        maximum.validate().unwrap();
        let too_many_predicates = IssueFilterNode::All {
            children: (0..51).map(|_| predicate()).collect(),
        };
        assert!(too_many_predicates.validate().is_err());
        let extra = IssueFilterNode::All {
            children: vec![maximum.clone(), predicate()],
        };
        assert!(extra.validate().is_err());
        let too_deep = IssueFilterNode::All {
            children: vec![maximum],
        };
        assert!(too_deep.validate().is_err());
        let ids = (0..100)
            .map(|_| IssueQueryValue::Text(Uuid::new_v4().to_string()))
            .collect::<Vec<_>>();
        let mut node = IssueFilterNode::Predicate {
            field: IssueQueryField::Team,
            op: IssueQueryOperator::In,
            value: None,
            values: Some(ids),
        };
        node.validate().unwrap();
        if let IssueFilterNode::Predicate {
            values: Some(values),
            ..
        } = &mut node
        {
            values.push(IssueQueryValue::Text(Uuid::new_v4().to_string()));
        }
        assert!(node.validate().is_err());
        let many_empty = IssueFilterNode::All {
            children: (0..1000)
                .map(|_| IssueFilterNode::All { children: vec![] })
                .collect(),
        };
        assert!(many_empty.validate().is_err());
    }

    #[test]
    fn nullable_fields_require_explicit_null_operator_and_relative_dates_are_bounded() {
        for field in ["assignee", "project", "cycle", "label", "due_date"] {
            let node: IssueFilterNode = serde_json::from_value(
                json!({"kind":"predicate","field":field,"op":"is_null","value":true}),
            )
            .unwrap();
            node.validate().unwrap();
        }
        for days in [-36_500, 0, 36_500] {
            let node: IssueFilterNode = serde_json::from_value(json!({"kind":"predicate","field":"created_at","op":"before","value":{"relative_days":days}})).unwrap();
            node.validate().unwrap();
        }
        let node: IssueFilterNode = serde_json::from_value(json!({"kind":"predicate","field":"created_at","op":"before","value":{"relative_days":i32::MIN}})).unwrap();
        assert!(node.validate().is_err());
        assert!(
            IssueQuery {
                version: 2,
                ..IssueQuery::default()
            }
            .validate()
            .is_err()
        );
        assert!(
            IssueQuery {
                sort: IssueQuerySort::Manual,
                ..IssueQuery::default()
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn timestamp_operands_never_discard_significant_fraction_or_leap_seconds() {
        for text in [
            "2026-01-01T12:00:00.0000000001Z",
            "2026-01-01T12:00:00.1234560001Z",
            "2016-12-31T23:59:60Z",
            "2017-01-01T00:59:60+01:00",
        ] {
            let node: IssueFilterNode = serde_json::from_value(json!({
                "kind":"predicate","field":"created_at","op":"eq","value":text,
            }))
            .unwrap();
            assert!(node.validate().is_err(), "lossy timestamp accepted: {text}");
        }
        for text in [
            "2026-01-01T12:00:00.123456Z",
            "2026-01-01T12:00:00.123456000000Z",
            "2026-01-01T12:00:00.000000000000Z",
            "2026-01-01T13:00:00.123456+01:00",
            "2026-01-01T12:00:00.123456-00:00",
            "2026-01-01T23:59:00+23:59",
        ] {
            let node: IssueFilterNode = serde_json::from_value(json!({
                "kind":"predicate","field":"created_at","op":"eq","value":text,
            }))
            .unwrap();
            node.validate().unwrap();
        }
    }
}

pub mod export {
    use crate::{Error, ISSUE_QUERY_VERSION, IssueFilterNode, IssueQuery, IssueQuerySort, Result};
    use serde::{Deserialize, Deserializer, Serialize};
    use utoipa::ToSchema;

    /// A single export is deliberately bounded so a broad filter cannot turn into
    /// an unbounded database read or response body.
    pub const ISSUE_EXPORT_MAX_ROWS: usize = 1_000;

    fn default_timezone() -> String {
        "UTC".into()
    }
    fn default_columns() -> Vec<IssueExportColumn> {
        IssueExportColumn::ALL.to_vec()
    }
    fn export_filter<'de, D: Deserializer<'de>>(
        input: D,
    ) -> std::result::Result<Option<IssueFilterNode>, D::Error> {
        Option::<IssueFilterNode>::deserialize(input)
    }

    /// The ordered CSV field mapping. The wire value is also the stable header.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
    #[serde(rename_all = "snake_case")]
    pub enum IssueExportColumn {
        Id,
        Key,
        Team,
        Title,
        Description,
        Status,
        Priority,
        Assignee,
        Labels,
        Estimate,
        DueDate,
        CreatedAt,
        UpdatedAt,
    }
    impl IssueExportColumn {
        pub const ALL: &'static [Self] = &[
            Self::Id,
            Self::Key,
            Self::Team,
            Self::Title,
            Self::Description,
            Self::Status,
            Self::Priority,
            Self::Assignee,
            Self::Labels,
            Self::Estimate,
            Self::DueDate,
            Self::CreatedAt,
            Self::UpdatedAt,
        ];
        pub fn header(self) -> &'static str {
            match self {
                Self::Id => "id",
                Self::Key => "key",
                Self::Team => "team",
                Self::Title => "title",
                Self::Description => "description",
                Self::Status => "status",
                Self::Priority => "priority",
                Self::Assignee => "assignee",
                Self::Labels => "labels",
                Self::Estimate => "estimate",
                Self::DueDate => "due_date",
                Self::CreatedAt => "created_at",
                Self::UpdatedAt => "updated_at",
            }
        }
        pub fn value(self, row: &IssueExportRow) -> &str {
            match self {
                Self::Id => &row.id,
                Self::Key => &row.key,
                Self::Team => &row.team,
                Self::Title => &row.title,
                Self::Description => &row.description,
                Self::Status => &row.status,
                Self::Priority => &row.priority,
                Self::Assignee => &row.assignee,
                Self::Labels => &row.labels,
                Self::Estimate => &row.estimate,
                Self::DueDate => &row.due_date,
                Self::CreatedAt => &row.created_at,
                Self::UpdatedAt => &row.updated_at,
            }
        }
    }

    /// Export uses the same structured filter language as issue queries, but has
    /// no cursor or page size: the server applies the hard row limit.
    #[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
    #[serde(deny_unknown_fields)]
    pub struct IssueExportRequest {
        #[schema(minimum = 1, maximum = 1)]
        pub version: u16,
        #[schema(required = true)]
        #[serde(deserialize_with = "export_filter")]
        pub filter: Option<IssueFilterNode>,
        #[serde(default)]
        pub sort: IssueQuerySort,
        pub team_id: Option<uuid::Uuid>,
        #[schema(max_length = 256)]
        pub q: Option<String>,
        #[serde(default)]
        pub archived: bool,
        #[serde(default = "default_timezone")]
        #[schema(default = "UTC", min_length = 1, max_length = 100)]
        pub timezone: String,
        #[serde(default = "default_columns")]
        pub columns: Vec<IssueExportColumn>,
    }
    impl IssueExportRequest {
        pub fn query(&self) -> IssueQuery {
            IssueQuery {
                version: self.version,
                filter: self.filter.clone(),
                sort: self.sort,
                team_id: self.team_id,
                q: self.q.clone(),
                archived: self.archived,
                limit: 1,
                cursor: None,
                timezone: self.timezone.clone(),
            }
        }
        pub fn validate(&self) -> Result<()> {
            if self.version != ISSUE_QUERY_VERSION {
                return Err(Error::Invalid(
                    "This issue export version is unsupported; repair or clear the filter".into(),
                ));
            }
            self.query().validate()?;
            if self.columns.is_empty() || self.columns.len() > IssueExportColumn::ALL.len() {
                return Err(Error::Invalid(
                    "Choose at least one supported export column".into(),
                ));
            }
            for (index, column) in self.columns.iter().enumerate() {
                if self.columns[..index].contains(column) {
                    return Err(Error::Invalid(
                        "Each export column may appear only once".into(),
                    ));
                }
            }
            Ok(())
        }
    }

    #[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
    pub struct IssueExportPreview {
        /// Rows that would be exported. When `exceeds_limit` is true this is the
        /// hard limit, not the exact number of matching rows.
        pub count: u64,
        pub limit: u64,
        pub exceeds_limit: bool,
        pub columns: Vec<IssueExportColumn>,
        pub headers: Vec<String>,
    }

    /// A fully resolved row. Lookup values are resolved inside the same authorized
    /// transaction as the issue selection.
    #[derive(Debug, Clone, Default, PartialEq, Eq)]
    pub struct IssueExportRow {
        pub id: String,
        pub key: String,
        pub team: String,
        pub title: String,
        pub description: String,
        pub status: String,
        pub priority: String,
        pub assignee: String,
        pub labels: String,
        pub estimate: String,
        pub due_date: String,
        pub created_at: String,
        pub updated_at: String,
    }

    /// Spreadsheet programs execute a cell that starts with one of these characters.
    /// Prefixing an apostrophe keeps the original text visible while making the cell
    /// inert in Excel and LibreOffice.
    fn formula_leading(value: &str) -> bool {
        value.starts_with(['=', '+', '-', '@', '\t', '\r'])
    }

    pub fn neutralize_formula(value: &str) -> String {
        if formula_leading(value) {
            format!("'{value}")
        } else {
            value.into()
        }
    }

    /// RFC 4180 field encoding: quote comma, quote and line-break content, double
    /// embedded quotes, and never emit a spreadsheet formula as executable text.
    pub fn encode_csv_field(value: &str) -> String {
        let value = neutralize_formula(value);
        if value.contains([',', '"', '\r', '\n']) {
            format!("\"{}\"", value.replace('"', "\"\""))
        } else {
            value
        }
    }

    fn csv_record(fields: impl IntoIterator<Item = String>) -> String {
        let mut record = fields.into_iter().collect::<Vec<_>>().join(",");
        record.push_str("\r\n");
        record
    }

    /// UTF-8 CSV with a stable header and CRLF records, including a header-only
    /// document for an empty result.
    pub fn issue_export_csv(columns: &[IssueExportColumn], rows: &[IssueExportRow]) -> String {
        let mut output = csv_record(
            columns
                .iter()
                .map(|column| encode_csv_field(column.header())),
        );
        for row in rows {
            output.push_str(&csv_record(
                columns
                    .iter()
                    .map(|column| encode_csv_field(column.value(row))),
            ));
        }
        output
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn row() -> IssueExportRow {
            IssueExportRow {
                id: "00000000-0000-4000-8000-000000000001".into(),
                key: "ENG-1".into(),
                team: "ENG".into(),
                title: "A title".into(),
                description: "A description".into(),
                status: "In progress".into(),
                priority: "2".into(),
                assignee: "Example User".into(),
                labels: "alpha; beta".into(),
                estimate: "3".into(),
                due_date: "2026-12-31".into(),
                created_at: "2026-12-15T10:00:00Z".into(),
                updated_at: "2026-12-15T11:00:00Z".into(),
            }
        }

        #[test]
        fn mapping_has_a_stable_header_and_requested_order() {
            let columns = [IssueExportColumn::Key, IssueExportColumn::Title];
            let csv = issue_export_csv(&columns, &[row()]);
            assert_eq!(csv, "key,title\r\nENG-1,A title\r\n");
            assert_eq!(IssueExportColumn::ALL[0].header(), "id");
            assert_eq!(
                IssueExportColumn::ALL.last().unwrap().header(),
                "updated_at"
            );
            assert_eq!(issue_export_csv(&columns, &[]), "key,title\r\n");
        }

        #[test]
        fn rfc4180_quotes_commas_quotes_and_line_breaks() {
            assert_eq!(encode_csv_field("plain"), "plain");
            assert_eq!(encode_csv_field("a,b"), "\"a,b\"");
            assert_eq!(encode_csv_field("a\"b"), "\"a\"\"b\"");
            assert_eq!(encode_csv_field("a\nb"), "\"a\nb\"");
            assert_eq!(encode_csv_field("a\r\nb"), "\"a\r\nb\"");
            let mut value = row();
            value.title = "Comma, quote \" and\nnewline".into();
            let csv = issue_export_csv(&[IssueExportColumn::Title], &[value]);
            assert_eq!(csv, "title\r\n\"Comma, quote \"\" and\nnewline\"\r\n");
        }

        #[test]
        fn formula_leading_cells_are_neutralized_before_quoting() {
            for value in ["=1+1", "+SUM(A1)", "-2+3", "@cmd", "\tcmd", "\rcmd"] {
                let encoded = encode_csv_field(value);
                assert!(
                    encoded.starts_with('\'') || encoded.starts_with("\"'"),
                    "{value:?} was not neutralized: {encoded:?}"
                );
                assert!(!encoded.starts_with('='), "{value:?}");
            }
            assert_eq!(encode_csv_field("=1+1"), "'=1+1");
            assert_eq!(encode_csv_field("+1"), "'+1");
            assert_eq!(encode_csv_field("-1"), "'-1");
            assert_eq!(encode_csv_field("@x"), "'@x");
            assert_eq!(encode_csv_field("\tx"), "'\tx");
            assert_eq!(encode_csv_field("\rx"), "\"'\rx\"");
            assert_eq!(encode_csv_field("a=b"), "a=b");
            assert_eq!(encode_csv_field(" =1"), " =1");
        }

        #[test]
        fn request_requires_a_valid_query_and_unique_supported_columns() {
            let mut request = IssueExportRequest {
                version: 1,
                filter: None,
                sort: IssueQuerySort::Created,
                team_id: None,
                q: None,
                archived: false,
                timezone: "UTC".into(),
                columns: IssueExportColumn::ALL.to_vec(),
            };
            request.validate().unwrap();
            request.columns = vec![];
            assert!(request.validate().is_err());
            request.columns = vec![IssueExportColumn::Key, IssueExportColumn::Key];
            assert!(request.validate().is_err());
            request.columns = vec![IssueExportColumn::Key];
            request.version = 2;
            assert!(request.validate().is_err());
            request.version = 1;
            request.timezone = String::new();
            assert!(request.validate().is_err());
        }
    }
}
pub use export::*;
