//! Ability constraints: conditions on the target's attributes (and the authority's), stored in an ability's options.
//!
//! The data format matches the PHP package's, so a database shared with `silber/bouncer` reads the same constraints.
//! Like the PHP package, the clipboard itself does not evaluate constraints during a check; you evaluate them where
//! you load the ability, with [`Constraint::check`].

use std::cmp::Ordering;

use serde_json::{Value, json};

use crate::entity::Entity;
use crate::error::{Error, Result};

const GROUP_CLASS: &str = "Silber\\Bouncer\\Constraints\\Group";
const VALUE_CLASS: &str = "Silber\\Bouncer\\Constraints\\ValueConstraint";
const COLUMN_CLASS: &str = "Silber\\Bouncer\\Constraints\\ColumnConstraint";

/// How a constraint joins the result before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Logical {
    /// `and` (the default).
    #[default]
    And,
    /// `or`.
    Or,
}

impl Logical {
    fn as_str(self) -> &'static str {
        match self {
            Self::And => "and",
            Self::Or => "or",
        }
    }

    fn parse(text: &str) -> Result<Self> {
        match text {
            "and" => Ok(Self::And),
            "or" => Ok(Self::Or),
            other => Err(Error::InvalidConstraint(format!(
                "{other} is an invalid logical operator"
            ))),
        }
    }
}

/// A comparison operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    /// `=`
    Eq,
    /// `==` (the same as `=`)
    EqEq,
    /// `!=`
    Ne,
    /// `<`
    Lt,
    /// `>`
    Gt,
    /// `<=`
    Le,
    /// `>=`
    Ge,
}

impl Operator {
    /// Parse `=`, `==`, `!=`, `<`, `>`, `<=` or `>=`.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConstraint`] for any other text.
    pub fn parse(text: &str) -> Result<Self> {
        match text {
            "=" => Ok(Self::Eq),
            "==" => Ok(Self::EqEq),
            "!=" => Ok(Self::Ne),
            "<" => Ok(Self::Lt),
            ">" => Ok(Self::Gt),
            "<=" => Ok(Self::Le),
            ">=" => Ok(Self::Ge),
            other => Err(Error::InvalidConstraint(format!("{other} is not a valid operator"))),
        }
    }

    /// The operator as written.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Eq => "=",
            Self::EqEq => "==",
            Self::Ne => "!=",
            Self::Lt => "<",
            Self::Gt => ">",
            Self::Le => "<=",
            Self::Ge => ">=",
        }
    }

    fn compare(self, left: &Value, right: &Value) -> bool {
        match self {
            Self::Eq | Self::EqEq => loose_cmp(left, right) == Some(Ordering::Equal),
            Self::Ne => loose_cmp(left, right) != Some(Ordering::Equal),
            Self::Lt => loose_cmp(left, right) == Some(Ordering::Less),
            Self::Gt => loose_cmp(left, right) == Some(Ordering::Greater),
            Self::Le => matches!(loose_cmp(left, right), Some(Ordering::Less | Ordering::Equal)),
            Self::Ge => matches!(loose_cmp(left, right), Some(Ordering::Greater | Ordering::Equal)),
        }
    }
}

fn number_of(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse::<f64>().ok(),
        Value::Bool(flag) => Some(f64::from(u8::from(*flag))),
        Value::Null => Some(0.0),
        _ => None,
    }
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|number| number != 0.0),
        Value::String(text) => !text.is_empty() && text != "0",
        Value::Array(items) => !items.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}

/// PHP-style loose comparison, the way the original compares a column with a value (`"5" == 5`).
fn loose_cmp(left: &Value, right: &Value) -> Option<Ordering> {
    match (left, right) {
        (Value::Bool(_) | Value::Null, _) | (_, Value::Bool(_) | Value::Null) => {
            if matches!((left, right), (Value::Null, Value::String(text)) | (Value::String(text), Value::Null) if !text.is_empty())
            {
                return Some(Ordering::Less);
            }

            if matches!(left, Value::Null) && matches!(right, Value::Null) {
                return Some(Ordering::Equal);
            }

            Some(truthy(left).cmp(&truthy(right)))
        }
        (Value::String(a), Value::String(b)) => match (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
            (Ok(a), Ok(b)) => a.partial_cmp(&b),
            _ => Some(a.cmp(b)),
        },
        _ => match (number_of(left), number_of(right)) {
            (Some(a), Some(b)) => a.partial_cmp(&b),
            _ => {
                if left == right {
                    Some(Ordering::Equal)
                } else {
                    None
                }
            }
        },
    }
}

/// One condition, or a nested group of conditions.
#[derive(Debug, Clone, PartialEq)]
pub enum Constraint {
    /// `column <operator> value`, read from the target.
    Value {
        /// The target's attribute.
        column: String,
        /// The comparison.
        operator: Operator,
        /// The value to compare with.
        value: Value,
        /// How it joins the previous result.
        logical: Logical,
    },
    /// `target.a <operator> authority.b`.
    Column {
        /// The target's attribute.
        a: String,
        /// The comparison.
        operator: Operator,
        /// The authority's attribute.
        b: String,
        /// How it joins the previous result.
        logical: Logical,
    },
    /// A nested group.
    Group(Group),
}

impl Constraint {
    /// `column = value` or another operator, joined with `and`.
    #[must_use]
    pub fn where_value(column: impl Into<String>, operator: Operator, value: impl Into<Value>) -> Self {
        Self::Value {
            column: column.into(),
            operator,
            value: value.into(),
            logical: Logical::And,
        }
    }

    /// Compare a target attribute with an authority attribute, joined with `and`.
    #[must_use]
    pub fn where_column(a: impl Into<String>, operator: Operator, b: impl Into<String>) -> Self {
        Self::Column {
            a: a.into(),
            operator,
            b: b.into(),
            logical: Logical::And,
        }
    }

    /// Join with `or` instead of `and`.
    #[must_use]
    pub fn or(self) -> Self {
        self.with_logical(Logical::Or)
    }

    /// Set the logical operator.
    #[must_use]
    pub fn with_logical(mut self, logical: Logical) -> Self {
        match &mut self {
            Self::Value { logical: slot, .. } | Self::Column { logical: slot, .. } => *slot = logical,
            Self::Group(group) => group.logical = logical,
        }

        self
    }

    /// The logical operator.
    #[must_use]
    pub fn logical(&self) -> Logical {
        match self {
            Self::Value { logical, .. } | Self::Column { logical, .. } => *logical,
            Self::Group(group) => group.logical,
        }
    }

    /// Whether the target passes. A column constraint without an authority fails.
    #[must_use]
    pub fn check(&self, entity: &Entity, authority: Option<&Entity>) -> bool {
        match self {
            Self::Value {
                column,
                operator,
                value,
                ..
            } => operator.compare(entity.attribute(column).unwrap_or(&Value::Null), value),
            Self::Column { a, operator, b, .. } => authority.is_some_and(|authority| {
                operator.compare(
                    entity.attribute(a).unwrap_or(&Value::Null),
                    authority.attribute(b).unwrap_or(&Value::Null),
                )
            }),
            Self::Group(group) => group.check(entity, authority),
        }
    }

    /// The stored form (`{"class": ..., "params": ...}`), the same as the PHP package writes.
    #[must_use]
    pub fn data(&self) -> Value {
        match self {
            Self::Value {
                column,
                operator,
                value,
                logical,
            } => json!({
                "class": VALUE_CLASS,
                "params": {
                    "column": column,
                    "operator": operator.as_str(),
                    "value": value,
                    "logicalOperator": logical.as_str(),
                },
            }),
            Self::Column {
                a,
                operator,
                b,
                logical,
            } => json!({
                "class": COLUMN_CLASS,
                "params": {
                    "a": a,
                    "operator": operator.as_str(),
                    "b": b,
                    "logicalOperator": logical.as_str(),
                },
            }),
            Self::Group(group) => group.data(),
        }
    }

    /// Read the stored form back.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConstraint`] for an unknown class or a missing field.
    pub fn from_data(data: &Value) -> Result<Self> {
        let class = data
            .get("class")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::InvalidConstraint("missing class".into()))?;
        let params = data
            .get("params")
            .ok_or_else(|| Error::InvalidConstraint("missing params".into()))?;
        let text = |key: &str| -> Result<String> {
            params
                .get(key)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| Error::InvalidConstraint(format!("missing `{key}`")))
        };
        let logical = || Logical::parse(&text("logicalOperator")?);

        match class {
            VALUE_CLASS => Ok(Self::Value {
                column: text("column")?,
                operator: Operator::parse(&text("operator")?)?,
                value: params.get("value").cloned().unwrap_or(Value::Null),
                logical: logical()?,
            }),
            COLUMN_CLASS => Ok(Self::Column {
                a: text("a")?,
                operator: Operator::parse(&text("operator")?)?,
                b: text("b")?,
                logical: logical()?,
            }),
            GROUP_CLASS => Group::from_params(params).map(Self::Group),
            other => Err(Error::InvalidConstraint(format!("unknown constraint class `{other}`"))),
        }
    }
}

/// A list of constraints joined by their logical operators.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Group {
    constraints: Vec<Constraint>,
    logical: Logical,
}

impl Group {
    /// An empty group joined with `and`.
    #[must_use]
    pub fn with_and() -> Self {
        Self::default()
    }

    /// An empty group joined with `or`.
    #[must_use]
    pub fn with_or() -> Self {
        Self {
            constraints: Vec::new(),
            logical: Logical::Or,
        }
    }

    /// A group of these constraints.
    #[must_use]
    pub fn new(constraints: Vec<Constraint>) -> Self {
        Self {
            constraints,
            logical: Logical::And,
        }
    }

    /// Add a constraint.
    #[must_use]
    pub fn push(mut self, constraint: Constraint) -> Self {
        self.constraints.push(constraint);
        self
    }

    /// The constraints.
    #[must_use]
    pub fn constraints(&self) -> &[Constraint] {
        &self.constraints
    }

    /// Whether the group has no constraints.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.constraints.is_empty()
    }

    /// An empty group passes. Otherwise the first result is joined with each next one by that one's logical operator.
    #[must_use]
    pub fn check(&self, entity: &Entity, authority: Option<&Entity>) -> bool {
        let mut result: Option<bool> = None;

        for constraint in &self.constraints {
            let passes = constraint.check(entity, authority);

            result = Some(match result {
                None => passes,
                Some(previous) => match constraint.logical() {
                    Logical::Or => previous || passes,
                    Logical::And => previous && passes,
                },
            });
        }

        result.unwrap_or(true)
    }

    /// The stored form.
    #[must_use]
    pub fn data(&self) -> Value {
        json!({
            "class": GROUP_CLASS,
            "params": {
                "logicalOperator": self.logical.as_str(),
                "constraints": self.constraints.iter().map(Constraint::data).collect::<Vec<_>>(),
            },
        })
    }

    fn from_params(params: &Value) -> Result<Self> {
        let logical = params
            .get("logicalOperator")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::InvalidConstraint("missing `logicalOperator`".into()))?;
        let items = params
            .get("constraints")
            .and_then(Value::as_array)
            .ok_or_else(|| Error::InvalidConstraint("missing `constraints`".into()))?;

        Ok(Self {
            constraints: items.iter().map(Constraint::from_data).collect::<Result<_>>()?,
            logical: Logical::parse(logical)?,
        })
    }

    /// Read the stored form back.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConstraint`] for data that is not a group.
    pub fn from_data(data: &Value) -> Result<Self> {
        match Constraint::from_data(data)? {
            Constraint::Group(group) => Ok(group),
            single => Ok(Self::new(vec![single])),
        }
    }
}

/// Builds a [`Constraint`] with a fluent API, like the PHP package's `Builder`.
///
/// ```
/// use laravel_bouncer::constraints::{Builder, Operator};
///
/// let constraint = Builder::new()
///     .where_value("active", Operator::Eq, true)
///     .or_where_value("owner_id", Operator::Eq, 7)
///     .build();
/// # let _ = constraint;
/// ```
#[derive(Debug, Clone, Default)]
pub struct Builder {
    constraints: Vec<Constraint>,
}

impl Builder {
    /// An empty builder.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// `column <operator> value`, joined with `and`.
    #[must_use]
    pub fn where_value(mut self, column: impl Into<String>, operator: Operator, value: impl Into<Value>) -> Self {
        self.constraints.push(Constraint::where_value(column, operator, value));
        self
    }

    /// `column <operator> value`, joined with `or`.
    #[must_use]
    pub fn or_where_value(mut self, column: impl Into<String>, operator: Operator, value: impl Into<Value>) -> Self {
        self.constraints
            .push(Constraint::where_value(column, operator, value).or());
        self
    }

    /// `target.a <operator> authority.b`, joined with `and`.
    #[must_use]
    pub fn where_column(mut self, a: impl Into<String>, operator: Operator, b: impl Into<String>) -> Self {
        self.constraints.push(Constraint::where_column(a, operator, b));
        self
    }

    /// `target.a <operator> authority.b`, joined with `or`.
    #[must_use]
    pub fn or_where_column(mut self, a: impl Into<String>, operator: Operator, b: impl Into<String>) -> Self {
        self.constraints.push(Constraint::where_column(a, operator, b).or());
        self
    }

    /// A nested group joined with `and`.
    #[must_use]
    pub fn where_nested(mut self, build: impl FnOnce(Self) -> Self) -> Self {
        self.constraints.push(build(Self::new()).build());
        self
    }

    /// A nested group joined with `or`.
    #[must_use]
    pub fn or_where_nested(mut self, build: impl FnOnce(Self) -> Self) -> Self {
        self.constraints.push(build(Self::new()).build().or());
        self
    }

    /// One constraint stays itself; several become a group.
    #[must_use]
    pub fn build(mut self) -> Constraint {
        if self.constraints.len() == 1 {
            return self.constraints.remove(0);
        }

        Constraint::Group(Group::new(self.constraints))
    }
}
