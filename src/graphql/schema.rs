//! Resolved GraphQL schema model: built from SDL or introspection results,
//! printed back to SDL, and validated.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use serde_json::Value;

use super::parser::{
    Comment, DirectiveDef, DirectiveUse, EnumValueDef, ExecutableOperation, FieldDef, FragmentDef,
    InputValueDef, Pos, SchemaDoc, Selection, TypeKind as AstTypeKind, TypeRef,
};
use crate::spec::{Diagnostic, Severity, SourceRange};

pub const BUILTIN_SCALARS: &[&str] = &["String", "Int", "Float", "Boolean", "ID"];

pub fn is_builtin_scalar(name: &str) -> bool {
    BUILTIN_SCALARS.contains(&name)
}

#[derive(Clone, Debug, Default)]
pub struct Schema {
    pub description: Option<String>,
    pub query: Option<String>,
    pub mutation: Option<String>,
    pub subscription: Option<String>,
    pub types: BTreeMap<String, NamedType>,
    pub directives: Vec<DirectiveDef>,
    pub servers: Vec<String>,
    /// Interface name → object types known to implement it (from introspection
    /// `possibleTypes`, in addition to `implements` declarations).
    pub interface_implementors: BTreeMap<String, Vec<String>>,
    /// Comments from the source, kept so formatting can put them back.
    pub comments: Vec<Comment>,
    /// Executable operations found in the document, if any.
    pub operations: Vec<ExecutableOperation>,
    /// Fragment definitions found in the document, if any.
    pub fragments: Vec<FragmentDef>,
}

#[derive(Clone, Debug)]
pub struct NamedType {
    pub name: String,
    pub description: Option<String>,
    pub kind: NamedKind,
    pub pos: Pos,
    pub end: Pos,
}

#[derive(Clone, Debug)]
pub enum NamedKind {
    Scalar,
    Object {
        interfaces: Vec<String>,
        fields: Vec<FieldDef>,
    },
    Interface {
        interfaces: Vec<String>,
        fields: Vec<FieldDef>,
    },
    Union {
        members: Vec<String>,
    },
    Enum {
        values: Vec<EnumValueDef>,
    },
    InputObject {
        fields: Vec<InputValueDef>,
    },
}

impl NamedKind {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Scalar => "scalar",
            Self::Object { .. } => "type",
            Self::Interface { .. } => "interface",
            Self::Union { .. } => "union",
            Self::Enum { .. } => "enum",
            Self::InputObject { .. } => "input",
        }
    }

    pub fn fields(&self) -> &[FieldDef] {
        match self {
            Self::Object { fields, .. } | Self::Interface { fields, .. } => fields,
            _ => &[],
        }
    }
}

impl NamedType {
    fn from_ast(definition: super::parser::TypeDef) -> Self {
        let kind = match definition.kind {
            AstTypeKind::Scalar => NamedKind::Scalar,
            AstTypeKind::Object { interfaces, fields } => NamedKind::Object { interfaces, fields },
            AstTypeKind::Interface { interfaces, fields } => {
                NamedKind::Interface { interfaces, fields }
            }
            AstTypeKind::Union { members } => NamedKind::Union { members },
            AstTypeKind::Enum { values } => NamedKind::Enum { values },
            AstTypeKind::InputObject { fields } => NamedKind::InputObject { fields },
        };
        Self {
            name: definition.name,
            description: definition.description,
            kind,
            pos: definition.pos,
            end: definition.end,
        }
    }

    fn merge_extension(&mut self, extension: super::parser::TypeDef) {
        match (&mut self.kind, extension.kind) {
            (
                NamedKind::Object { interfaces, fields },
                AstTypeKind::Object {
                    interfaces: new_interfaces,
                    fields: new_fields,
                },
            )
            | (
                NamedKind::Interface { interfaces, fields },
                AstTypeKind::Interface {
                    interfaces: new_interfaces,
                    fields: new_fields,
                },
            ) => {
                interfaces.extend(new_interfaces);
                fields.extend(new_fields);
            }
            (
                NamedKind::Union { members },
                AstTypeKind::Union {
                    members: new_members,
                },
            ) => {
                members.extend(new_members);
            }
            (NamedKind::Enum { values }, AstTypeKind::Enum { values: new_values }) => {
                values.extend(new_values);
            }
            (
                NamedKind::InputObject { fields },
                AstTypeKind::InputObject { fields: new_fields },
            ) => {
                fields.extend(new_fields);
            }
            _ => {}
        }
        if self.description.is_none() {
            self.description = extension.description;
        }
    }
}

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or("").trim()
}

fn optional_string(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

fn type_ref_from_introspection(value: &Value) -> TypeRef {
    match value.get("kind").and_then(Value::as_str) {
        Some("NON_NULL") => TypeRef::NonNull(Box::new(type_ref_from_introspection(
            value.get("ofType").unwrap_or(&Value::Null),
        ))),
        Some("LIST") => TypeRef::List(Box::new(type_ref_from_introspection(
            value.get("ofType").unwrap_or(&Value::Null),
        ))),
        _ => TypeRef::Named(
            value
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("Unknown")
                .to_string(),
        ),
    }
}

fn directives_from_introspection(value: &Value) -> Vec<DirectiveUse> {
    let mut directives = Vec::new();
    if value.get("isDeprecated").and_then(Value::as_bool) == Some(true) {
        let reason = optional_string(value.get("deprecationReason")).unwrap_or_default();
        directives.push(DirectiveUse {
            name: "deprecated".to_string(),
            args: vec![(
                "reason".to_string(),
                serde_json::to_string(&reason).unwrap_or_default(),
            )],
            pos: Pos::default(),
        });
    }
    directives
}

fn input_value_from_introspection(value: &Value) -> InputValueDef {
    InputValueDef {
        name: value
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        description: optional_string(value.get("description")),
        ty: type_ref_from_introspection(value.get("type").unwrap_or(&Value::Null)),
        default: value
            .get("defaultValue")
            .and_then(Value::as_str)
            .map(str::to_string),
        directives: directives_from_introspection(value),
        pos: Pos::default(),
    }
}

fn field_from_introspection(value: &Value) -> FieldDef {
    FieldDef {
        name: value
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        description: optional_string(value.get("description")),
        args: value
            .get("args")
            .and_then(Value::as_array)
            .map(|args| args.iter().map(input_value_from_introspection).collect())
            .unwrap_or_default(),
        ty: type_ref_from_introspection(value.get("type").unwrap_or(&Value::Null)),
        directives: directives_from_introspection(value),
        pos: Pos::default(),
        end: Pos::default(),
    }
}

fn enum_value_from_introspection(value: &Value) -> EnumValueDef {
    EnumValueDef {
        name: value
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        description: optional_string(value.get("description")),
        directives: directives_from_introspection(value),
        pos: Pos::default(),
    }
}

fn names_of(values: Option<&Value>) -> Vec<String> {
    values
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value.get("name").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

impl Schema {
    /// Builds a schema from parsed SDL, merging `extend` definitions.
    pub fn from_doc(document: SchemaDoc) -> (Self, Vec<Diagnostic>) {
        let mut diagnostics = Vec::new();
        let mut types: BTreeMap<String, NamedType> = BTreeMap::new();
        for definition in document.types {
            let name = definition.name.clone();
            let extend = definition.extend;
            match types.get_mut(&name) {
                Some(existing) if extend => existing.merge_extension(definition),
                Some(_) => diagnostics.push(diagnostic(
                    Severity::Error,
                    format!("Duplicate type definition `{name}`"),
                    definition.pos,
                    definition.end,
                )),
                None => {
                    types.insert(name, NamedType::from_ast(definition));
                }
            }
        }
        let schema_definition = document.schema.unwrap_or_default();
        let query = schema_definition
            .query
            .or_else(|| types.contains_key("Query").then(|| "Query".to_string()));
        let mutation = schema_definition.mutation.or_else(|| {
            types
                .contains_key("Mutation")
                .then(|| "Mutation".to_string())
        });
        let subscription = schema_definition.subscription.or_else(|| {
            types
                .contains_key("Subscription")
                .then(|| "Subscription".to_string())
        });
        let schema = Self {
            description: None,
            query,
            mutation,
            subscription,
            types,
            directives: document.directives,
            servers: servers_from_comments(&document.comments),
            interface_implementors: BTreeMap::new(),
            comments: document.comments,
            operations: document.operations,
            fragments: document.fragments,
        };
        (schema, diagnostics)
    }

    /// Builds a schema from a GraphQL introspection result.
    pub fn from_introspection(value: &Value) -> Result<(Self, Vec<Diagnostic>), String> {
        let schema_value = value
            .pointer("/data/__schema")
            .or_else(|| value.pointer("/__schema"))
            .ok_or_else(|| "No `__schema` object found".to_string())?;
        let mut types = BTreeMap::new();
        for type_value in schema_value
            .get("types")
            .and_then(Value::as_array)
            .ok_or_else(|| "`__schema.types` is missing".to_string())?
        {
            let Some(name) = type_value.get("name").and_then(Value::as_str) else {
                continue;
            };
            if name.starts_with("__") || is_builtin_scalar(name) {
                continue;
            }
            let kind = match type_value.get("kind").and_then(Value::as_str).unwrap_or("") {
                "SCALAR" => NamedKind::Scalar,
                "OBJECT" => NamedKind::Object {
                    interfaces: names_of(type_value.get("interfaces")),
                    fields: type_value
                        .get("fields")
                        .and_then(Value::as_array)
                        .map(|fields| fields.iter().map(field_from_introspection).collect())
                        .unwrap_or_default(),
                },
                "INTERFACE" => NamedKind::Interface {
                    interfaces: names_of(type_value.get("interfaces")),
                    fields: type_value
                        .get("fields")
                        .and_then(Value::as_array)
                        .map(|fields| fields.iter().map(field_from_introspection).collect())
                        .unwrap_or_default(),
                },
                "UNION" => NamedKind::Union {
                    members: names_of(type_value.get("possibleTypes")),
                },
                "ENUM" => NamedKind::Enum {
                    values: type_value
                        .get("enumValues")
                        .and_then(Value::as_array)
                        .map(|values| values.iter().map(enum_value_from_introspection).collect())
                        .unwrap_or_default(),
                },
                "INPUT_OBJECT" => NamedKind::InputObject {
                    fields: type_value
                        .get("inputFields")
                        .and_then(Value::as_array)
                        .map(|fields| fields.iter().map(input_value_from_introspection).collect())
                        .unwrap_or_default(),
                },
                _ => continue,
            };
            types.insert(
                name.to_string(),
                NamedType {
                    name: name.to_string(),
                    description: optional_string(type_value.get("description")),
                    kind,
                    pos: Pos::default(),
                    end: Pos::default(),
                },
            );
        }
        let root_name = |key: &str| {
            schema_value
                .get(key)
                .and_then(|root| root.get("name"))
                .and_then(Value::as_str)
                .map(str::to_string)
        };
        let directives = schema_value
            .get("directives")
            .and_then(Value::as_array)
            .map(|directives| {
                directives
                    .iter()
                    .filter_map(|directive| {
                        let name = directive.get("name").and_then(Value::as_str)?;
                        Some(DirectiveDef {
                            name: name.to_string(),
                            description: optional_string(directive.get("description")),
                            args: directive
                                .get("args")
                                .and_then(Value::as_array)
                                .map(|args| {
                                    args.iter().map(input_value_from_introspection).collect()
                                })
                                .unwrap_or_default(),
                            repeatable: false,
                            locations: directive
                                .get("locations")
                                .and_then(Value::as_array)
                                .map(|locations| {
                                    locations
                                        .iter()
                                        .filter_map(Value::as_str)
                                        .map(str::to_string)
                                        .collect()
                                })
                                .unwrap_or_default(),
                            pos: Pos::default(),
                            end: Pos::default(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let interface_implementors = schema_value
            .get("types")
            .and_then(Value::as_array)
            .map(|types| {
                types
                    .iter()
                    .filter_map(|type_value| {
                        if type_value.get("kind").and_then(Value::as_str) != Some("INTERFACE") {
                            return None;
                        }
                        let name = type_value.get("name").and_then(Value::as_str)?;
                        let implementors = names_of(type_value.get("possibleTypes"));
                        (!implementors.is_empty()).then(|| (name.to_string(), implementors))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let schema = Self {
            description: optional_string(schema_value.get("description")),
            query: root_name("queryType"),
            mutation: root_name("mutationType"),
            subscription: root_name("subscriptionType"),
            types,
            directives,
            servers: servers_from_value(value),
            interface_implementors,
            comments: Vec::new(),
            operations: Vec::new(),
            fragments: Vec::new(),
        };
        Ok((schema, Vec::new()))
    }

    /// Merges another schema into this one: existing types, roots, servers and
    /// directives win; the other schema only fills the gaps.
    pub fn merge(&mut self, other: Schema) {
        for (name, named) in other.types {
            self.types.entry(name).or_insert(named);
        }
        if self.query.is_none() {
            self.query = other.query;
        }
        if self.mutation.is_none() {
            self.mutation = other.mutation;
        }
        if self.subscription.is_none() {
            self.subscription = other.subscription;
        }
        for server in other.servers {
            if !self.servers.contains(&server) {
                self.servers.push(server);
            }
        }
        for (name, implementors) in other.interface_implementors {
            let entry = self.interface_implementors.entry(name).or_default();
            for implementor in implementors {
                if !entry.contains(&implementor) {
                    entry.push(implementor);
                }
            }
        }
        for directive in other.directives {
            if !self
                .directives
                .iter()
                .any(|existing| existing.name == directive.name)
            {
                self.directives.push(directive);
            }
        }
        if self.description.is_none() {
            self.description = other.description;
        }
    }

    pub fn root_types(&self) -> Vec<(&'static str, &'static str, &NamedType)> {
        [
            ("query", "Query", self.query.as_deref()),
            ("mutation", "Mutation", self.mutation.as_deref()),
            ("subscription", "Subscription", self.subscription.as_deref()),
        ]
        .into_iter()
        .filter_map(|(keyword, tag, name)| {
            let name = name?;
            let ty = self.types.get(name)?;
            Some((keyword, tag, ty))
        })
        .collect()
    }

    /// `(preview path, operation label, operation)` for every executable
    /// operation, keeping paths unique when names repeat.
    pub fn executable_operation_paths(&self) -> Vec<(String, String, &ExecutableOperation)> {
        let mut entries: Vec<(String, String, &ExecutableOperation)> = Vec::new();
        for (index, operation) in self.operations.iter().enumerate() {
            let mut label = operation
                .name
                .clone()
                .unwrap_or_else(|| format!("anonymous_{}", index + 1));
            let mut path = format!("/operation/{label}");
            while entries.iter().any(|(candidate, _, _)| candidate == &path) {
                label.push('_');
                path = format!("/operation/{label}");
            }
            entries.push((path, label, operation));
        }
        entries
    }

    pub fn title(&self) -> String {
        self.description
            .as_deref()
            .map(first_line)
            .filter(|line| !line.is_empty())
            .unwrap_or("GraphQL API")
            .to_string()
    }

    /// Pretty-prints the schema as SDL. Types keep source order and comments
    /// stay attached to the node that follows them.
    pub fn to_sdl(&self) -> String {
        let mut output = String::new();
        let mut comments = self.comments.iter().peekable();
        if let Some(description) = &self.description {
            output.push_str(&print_description(description, 0));
        }
        enum TopLevel<'a> {
            Type(&'a NamedType),
            Directive(&'a DirectiveDef),
        }
        let mut nodes = self
            .types
            .values()
            .map(TopLevel::Type)
            .chain(self.directives.iter().map(TopLevel::Directive))
            .collect::<Vec<_>>();
        nodes.sort_by_key(|node| match node {
            TopLevel::Type(named) => (named.pos.line, named.pos.column),
            TopLevel::Directive(directive) => (directive.pos.line, directive.pos.column),
        });
        for node in nodes {
            match node {
                TopLevel::Type(named) => {
                    flush_comments(&mut comments, named.pos, &mut output, 0);
                    print_named_type(named, &mut output, &mut comments);
                }
                TopLevel::Directive(directive) => {
                    flush_comments(&mut comments, directive.pos, &mut output, 0);
                    print_directive_def(directive, &mut output);
                }
            }
        }
        let needs_schema_block = self.query.as_deref().is_some_and(|name| name != "Query")
            || self
                .mutation
                .as_deref()
                .is_some_and(|name| name != "Mutation")
            || self
                .subscription
                .as_deref()
                .is_some_and(|name| name != "Subscription");
        if needs_schema_block
            && (self.query.is_some() || self.mutation.is_some() || self.subscription.is_some())
        {
            output.push_str("schema {\n");
            if let Some(query) = &self.query {
                output.push_str(&format!("  query: {query}\n"));
            }
            if let Some(mutation) = &self.mutation {
                output.push_str(&format!("  mutation: {mutation}\n"));
            }
            if let Some(subscription) = &self.subscription {
                output.push_str(&format!("  subscription: {subscription}\n"));
            }
            output.push_str("}\n\n");
        }
        for comment in comments {
            output.push_str(comment.text.trim_end());
            output.push('\n');
        }
        output.trim_end().to_string() + "\n"
    }

    /// Serializes the schema as a standard introspection result
    /// (`{ "data": { "__schema": … } }`).
    pub fn to_introspection(&self) -> Value {
        let mut types = BUILTIN_SCALARS
            .iter()
            .map(|scalar| {
                serde_json::json!({
                    "kind": "SCALAR",
                    "name": scalar,
                    "description": null,
                    "fields": null,
                    "inputFields": null,
                    "interfaces": null,
                    "enumValues": null,
                    "possibleTypes": null,
                })
            })
            .collect::<Vec<_>>();
        types.extend(
            self.types
                .values()
                .map(|named| self.introspection_type(named)),
        );
        serde_json::json!({
            "data": {
                "__schema": {
                    "description": self.description,
                    "queryType": self.query.as_ref().map(|name| serde_json::json!({ "name": name })),
                    "mutationType": self.mutation.as_ref().map(|name| serde_json::json!({ "name": name })),
                    "subscriptionType": self.subscription.as_ref().map(|name| serde_json::json!({ "name": name })),
                    "types": types,
                    "directives": self
                        .directives
                        .iter()
                        .map(|directive| {
                            serde_json::json!({
                                "name": directive.name,
                                "description": directive.description,
                                "locations": directive.locations,
                                "args": directive
                                    .args
                                    .iter()
                                    .map(|argument| self.input_value_json(argument))
                                    .collect::<Vec<_>>(),
                            })
                        })
                        .collect::<Vec<_>>(),
                }
            }
        })
    }

    fn introspection_type(&self, named: &NamedType) -> Value {
        let mut value = serde_json::json!({
            "kind": "SCALAR",
            "name": named.name,
            "description": named.description,
            "fields": null,
            "inputFields": null,
            "interfaces": null,
            "enumValues": null,
            "possibleTypes": null,
        });
        match &named.kind {
            NamedKind::Scalar => {}
            NamedKind::Object { interfaces, fields } => {
                value["kind"] = serde_json::json!("OBJECT");
                value["fields"] =
                    Value::Array(fields.iter().map(|field| self.field_json(field)).collect());
                value["interfaces"] = Value::Array(
                    interfaces
                        .iter()
                        .map(|name| serde_json::json!({ "kind": "INTERFACE", "name": name }))
                        .collect(),
                );
            }
            NamedKind::Interface { interfaces, fields } => {
                value["kind"] = serde_json::json!("INTERFACE");
                value["fields"] =
                    Value::Array(fields.iter().map(|field| self.field_json(field)).collect());
                value["interfaces"] = Value::Array(
                    interfaces
                        .iter()
                        .map(|name| serde_json::json!({ "kind": "INTERFACE", "name": name }))
                        .collect(),
                );
                let implementors = possible_object_types(self, &named.name);
                if !implementors.is_empty() {
                    value["possibleTypes"] = Value::Array(
                        implementors
                            .into_iter()
                            .map(|name| serde_json::json!({ "kind": "OBJECT", "name": name }))
                            .collect(),
                    );
                }
            }
            NamedKind::Union { members } => {
                value["kind"] = serde_json::json!("UNION");
                value["possibleTypes"] = Value::Array(
                    members
                        .iter()
                        .map(|name| serde_json::json!({ "kind": "OBJECT", "name": name }))
                        .collect(),
                );
            }
            NamedKind::Enum { values } => {
                value["kind"] = serde_json::json!("ENUM");
                value["enumValues"] = Value::Array(
                    values
                        .iter()
                        .map(|entry| {
                            serde_json::json!({
                                "name": entry.name,
                                "description": entry.description,
                                "isDeprecated": false,
                                "deprecationReason": null,
                            })
                        })
                        .collect(),
                );
            }
            NamedKind::InputObject { fields } => {
                value["kind"] = serde_json::json!("INPUT_OBJECT");
                value["inputFields"] = Value::Array(
                    fields
                        .iter()
                        .map(|field| self.input_value_json(field))
                        .collect(),
                );
            }
        }
        value
    }

    fn field_json(&self, field: &FieldDef) -> Value {
        let deprecated = field
            .directives
            .iter()
            .find(|directive| directive.name == "deprecated");
        serde_json::json!({
            "name": field.name,
            "description": field.description,
            "args": field
                .args
                .iter()
                .map(|argument| self.input_value_json(argument))
                .collect::<Vec<_>>(),
            "type": self.type_ref_json(&field.ty),
            "isDeprecated": deprecated.is_some(),
            "deprecationReason": deprecated
                .and_then(|directive| {
                    directive
                        .args
                        .iter()
                        .find(|(name, _)| name == "reason")
                        .map(|(_, value)| value.trim_matches('"').to_string())
                }),
        })
    }

    fn input_value_json(&self, value: &InputValueDef) -> Value {
        serde_json::json!({
            "name": value.name,
            "description": value.description,
            "type": self.type_ref_json(&value.ty),
            "defaultValue": value.default,
        })
    }

    fn type_ref_json(&self, ty: &TypeRef) -> Value {
        match ty {
            TypeRef::NonNull(inner) => serde_json::json!({
                "kind": "NON_NULL",
                "name": null,
                "ofType": self.type_ref_json(inner),
            }),
            TypeRef::List(inner) => serde_json::json!({
                "kind": "LIST",
                "name": null,
                "ofType": self.type_ref_json(inner),
            }),
            TypeRef::Named(name) => serde_json::json!({
                "kind": self.kind_label(name),
                "name": name,
                "ofType": null,
            }),
        }
    }

    fn kind_label(&self, name: &str) -> &'static str {
        if is_builtin_scalar(name) {
            return "SCALAR";
        }
        match self.types.get(name).map(|named| &named.kind) {
            Some(NamedKind::Scalar) => "SCALAR",
            Some(NamedKind::Object { .. }) => "OBJECT",
            Some(NamedKind::Interface { .. }) => "INTERFACE",
            Some(NamedKind::Union { .. }) => "UNION",
            Some(NamedKind::Enum { .. }) => "ENUM",
            Some(NamedKind::InputObject { .. }) => "INPUT_OBJECT",
            None => "SCALAR",
        }
    }

    pub fn locations(&self) -> std::collections::HashMap<String, SourceRange> {
        let mut locations = std::collections::HashMap::new();
        for named in self.types.values() {
            locations.insert(
                format!("/components/schemas/{}", escape_pointer(&named.name)),
                range(named.pos, named.end),
            );
            if let Some(root_slug) = root_slug_for_field(self, &named.name) {
                for field in named.kind.fields() {
                    locations.insert(
                        format!(
                            "/paths/{}/post",
                            escape_pointer(&format!("/{root_slug}/{}", field.name))
                        ),
                        range(field.pos, field.end),
                    );
                }
            }
        }
        for (path, _, operation) in self.executable_operation_paths() {
            locations.insert(
                format!("/paths/{}/post", escape_pointer(&path)),
                range(operation.pos, operation.end),
            );
        }
        locations
    }
}

fn escape_pointer(segment: &str) -> String {
    segment.replace('~', "~0").replace('/', "~1")
}

fn root_slug_for_field(schema: &Schema, type_name: &str) -> Option<&'static str> {
    if schema.query.as_deref() == Some(type_name) {
        Some("query")
    } else if schema.mutation.as_deref() == Some(type_name) {
        Some("mutation")
    } else if schema.subscription.as_deref() == Some(type_name) {
        Some("subscription")
    } else {
        None
    }
}

pub fn range(pos: Pos, end: Pos) -> SourceRange {
    SourceRange {
        start_line: pos.line,
        start_column: pos.column,
        end_line: end.line.max(pos.line),
        end_column: if end.line == pos.line && end.column <= pos.column {
            pos.column + 1
        } else {
            end.column
        },
    }
}

pub fn diagnostic(severity: Severity, message: String, pos: Pos, end: Pos) -> Diagnostic {
    Diagnostic {
        severity,
        message,
        pointer: None,
        range: range(pos, end),
    }
}

fn servers_from_comments(comments: &[Comment]) -> Vec<String> {
    let mut servers = Vec::new();
    for comment in comments {
        for marker in ["@server", "@endpoint", "@url"] {
            if let Some(rest) = comment.text.split(marker).nth(1)
                && let Some(url) = first_http_url(rest)
                && !servers.contains(&url)
            {
                servers.push(url);
            }
        }
    }
    servers
}

fn servers_from_value(value: &Value) -> Vec<String> {
    let mut servers = Vec::new();
    let mut push = |candidate: &str| {
        if (candidate.starts_with("http://") || candidate.starts_with("https://"))
            && !servers.iter().any(|server: &String| server == candidate)
        {
            servers.push(candidate.to_string());
        }
    };
    for key in ["server", "endpoint", "url"] {
        if let Some(candidate) = value.get(key).and_then(Value::as_str) {
            push(candidate);
        }
    }
    if let Some(list) = value.get("servers").and_then(Value::as_array) {
        for entry in list {
            if let Some(url) = entry
                .as_str()
                .or_else(|| entry.get("url").and_then(Value::as_str))
            {
                push(url);
            }
        }
    }
    servers
}

fn first_http_url(text: &str) -> Option<String> {
    let trimmed = text.trim().trim_start_matches([':', '=', ' ']);
    let candidate = trimmed.split_whitespace().next()?;
    if candidate.starts_with("http://") || candidate.starts_with("https://") {
        Some(candidate.trim_end_matches([',', ';']).to_string())
    } else {
        None
    }
}

fn print_description(description: &str, indent: usize) -> String {
    let pad = "  ".repeat(indent);
    if description.contains('\n') {
        let mut output = format!("{pad}\"\"\"\n");
        for line in description.lines() {
            let escaped = line.replace("\"\"\"", "\\\"\"\"");
            output.push_str(&format!("{pad}{escaped}\n"));
        }
        output.push_str(&format!("{pad}\"\"\"\n"));
        output
    } else {
        format!(
            "{pad}{}\n",
            serde_json::to_string(description).unwrap_or_else(|_| "\"\"".to_string())
        )
    }
}

fn print_implements(interfaces: &[String]) -> String {
    if interfaces.is_empty() {
        String::new()
    } else {
        format!(" implements {}", interfaces.join(" & "))
    }
}

fn print_directives(directives: &[DirectiveUse]) -> String {
    let mut output = String::new();
    for directive in directives {
        output.push_str(&format!(" @{}", directive.name));
        if !directive.args.is_empty() {
            output.push('(');
            output.push_str(
                &directive
                    .args
                    .iter()
                    .map(|(name, value)| format!("{name}: {value}"))
                    .collect::<Vec<_>>()
                    .join(", "),
            );
            output.push(')');
        }
    }
    output
}

fn render_input_value(value: &InputValueDef) -> String {
    let mut output = value.name.clone();
    output.push_str(&format!(": {}", value.ty));
    if let Some(default) = &value.default {
        output.push_str(&format!(" = {default}"));
    }
    output.push_str(&print_directives(&value.directives));
    output
}

fn print_input_value(value: &InputValueDef, indent: usize) -> String {
    let pad = "  ".repeat(indent);
    let mut output = String::new();
    if let Some(description) = &value.description {
        output.push_str(&print_description(description, indent));
    }
    output.push_str(&format!("{pad}{}\n", render_input_value(value)));
    output
}

fn print_field(field: &FieldDef, indent: usize) -> String {
    let pad = "  ".repeat(indent);
    let mut output = String::new();
    if let Some(description) = &field.description {
        output.push_str(&print_description(description, indent));
    }
    output.push_str(&format!("{pad}{}", field.name));
    if !field.args.is_empty() {
        output.push('(');
        output.push_str(
            &field
                .args
                .iter()
                .map(render_input_value)
                .collect::<Vec<_>>()
                .join(", "),
        );
        output.push(')');
    }
    output.push_str(&format!(": {}", field.ty));
    output.push_str(&print_directives(&field.directives));
    output.push('\n');
    output
}

fn flush_comments(
    comments: &mut std::iter::Peekable<std::slice::Iter<'_, Comment>>,
    before: Pos,
    output: &mut String,
    indent: usize,
) {
    while let Some(comment) = comments.peek() {
        if comment.pos > before {
            break;
        }
        output.push_str(&"  ".repeat(indent));
        output.push_str(comment.text.trim_end());
        output.push('\n');
        comments.next();
    }
}

fn print_named_type(
    named: &NamedType,
    output: &mut String,
    comments: &mut std::iter::Peekable<std::slice::Iter<'_, Comment>>,
) {
    if let Some(description) = &named.description {
        output.push_str(&print_description(description, 0));
    }
    match &named.kind {
        NamedKind::Scalar => {
            output.push_str(&format!("scalar {}\n\n", named.name));
        }
        NamedKind::Object { interfaces, fields } => {
            output.push_str(&format!("type {}", named.name));
            output.push_str(&print_implements(interfaces));
            output.push_str(" {\n");
            for field in fields {
                flush_comments(comments, field.pos, output, 1);
                output.push_str(&print_field(field, 1));
            }
            output.push_str("}\n\n");
        }
        NamedKind::Interface { interfaces, fields } => {
            output.push_str(&format!("interface {}", named.name));
            output.push_str(&print_implements(interfaces));
            output.push_str(" {\n");
            for field in fields {
                flush_comments(comments, field.pos, output, 1);
                output.push_str(&print_field(field, 1));
            }
            output.push_str("}\n\n");
        }
        NamedKind::Union { members } => {
            output.push_str(&format!(
                "union {} = {}\n\n",
                named.name,
                members.join(" | ")
            ));
        }
        NamedKind::Enum { values } => {
            output.push_str(&format!("enum {} {{\n", named.name));
            for value in values {
                flush_comments(comments, value.pos, output, 1);
                if let Some(description) = &value.description {
                    output.push_str(&print_description(description, 1));
                }
                output.push_str(&format!("  {}", value.name));
                output.push_str(&print_directives(&value.directives));
                output.push('\n');
            }
            output.push_str("}\n\n");
        }
        NamedKind::InputObject { fields } => {
            output.push_str(&format!("input {} {{\n", named.name));
            for field in fields {
                flush_comments(comments, field.pos, output, 1);
                output.push_str(&print_input_value(field, 1));
            }
            output.push_str("}\n\n");
        }
    }
}

fn print_directive_def(directive: &DirectiveDef, output: &mut String) {
    if let Some(description) = &directive.description {
        output.push_str(&print_description(description, 0));
    }
    output.push_str(&format!("directive @{}", directive.name));
    if !directive.args.is_empty() {
        output.push('(');
        output.push_str(
            &directive
                .args
                .iter()
                .map(render_input_value)
                .collect::<Vec<_>>()
                .join(", "),
        );
        output.push(')');
    }
    if directive.repeatable {
        output.push_str(" repeatable");
    }
    output.push_str(&format!(" on {}\n\n", directive.locations.join(" | ")));
}

/// Validates structural rules that can be checked without a full spec engine.
pub fn validate(schema: &Schema) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    let known = |name: &str| is_builtin_scalar(name) || schema.types.contains_key(name);
    let input_type = |name: &str| {
        is_builtin_scalar(name)
            || schema.types.get(name).is_some_and(|ty| {
                matches!(
                    ty.kind,
                    NamedKind::Scalar | NamedKind::Enum { .. } | NamedKind::InputObject { .. }
                )
            })
    };

    if schema.query.is_none() && !schema.types.is_empty() {
        diagnostics.push(diagnostic(
            Severity::Warning,
            "No Query root type defined; GraphQL schemas must expose at least one query field"
                .to_string(),
            Pos::default(),
            Pos::default(),
        ));
    }
    for (keyword, _, name) in [
        ("query", "Query", schema.query.as_deref()),
        ("mutation", "Mutation", schema.mutation.as_deref()),
        (
            "subscription",
            "Subscription",
            schema.subscription.as_deref(),
        ),
    ] {
        if let Some(name) = name {
            match schema.types.get(name) {
                Some(ty) if matches!(ty.kind, NamedKind::Object { .. }) => {}
                Some(ty) => diagnostics.push(diagnostic(
                    Severity::Error,
                    format!(
                        "Root {keyword} type `{name}` must be an object type, found {}",
                        ty.kind.label()
                    ),
                    ty.pos,
                    ty.end,
                )),
                None => diagnostics.push(diagnostic(
                    Severity::Error,
                    format!("Root {keyword} type `{name}` is not defined"),
                    Pos::default(),
                    Pos::default(),
                )),
            }
        }
    }

    for named in schema.types.values() {
        match &named.kind {
            NamedKind::Object { interfaces, fields }
            | NamedKind::Interface { interfaces, fields } => {
                if fields.is_empty() {
                    diagnostics.push(diagnostic(
                        Severity::Error,
                        format!(
                            "{} `{}` must define at least one field",
                            if matches!(named.kind, NamedKind::Interface { .. }) {
                                "Interface"
                            } else {
                                "Type"
                            },
                            named.name
                        ),
                        named.pos,
                        named.end,
                    ));
                }
                let mut seen = BTreeSet::new();
                for field in fields {
                    if !seen.insert(field.name.clone()) {
                        diagnostics.push(diagnostic(
                            Severity::Error,
                            format!("Duplicate field `{}` on `{}`", field.name, named.name),
                            field.pos,
                            field.end,
                        ));
                    }
                    check_field_types(&mut diagnostics, &known, &input_type, &named.name, field);
                }
                for interface in interfaces {
                    match schema.types.get(interface) {
                        Some(ty) if matches!(ty.kind, NamedKind::Interface { .. }) => {}
                        Some(_) => diagnostics.push(diagnostic(
                            Severity::Error,
                            format!(
                                "`{}` implements `{}`, which is not an interface",
                                named.name, interface
                            ),
                            named.pos,
                            named.end,
                        )),
                        None => diagnostics.push(diagnostic(
                            Severity::Error,
                            format!(
                                "`{}` implements unknown interface `{}`",
                                named.name, interface
                            ),
                            named.pos,
                            named.end,
                        )),
                    }
                }
            }
            NamedKind::Union { members } => {
                if members.is_empty() {
                    diagnostics.push(diagnostic(
                        Severity::Error,
                        format!(
                            "Union `{}` must include at least one member type",
                            named.name
                        ),
                        named.pos,
                        named.end,
                    ));
                }
                let mut seen = BTreeSet::new();
                for member in members {
                    if !seen.insert(member.clone()) {
                        diagnostics.push(diagnostic(
                            Severity::Error,
                            format!("Union `{}` lists `{}` more than once", named.name, member),
                            named.pos,
                            named.end,
                        ));
                    }
                    match schema.types.get(member) {
                        Some(ty) if matches!(ty.kind, NamedKind::Object { .. }) => {}
                        Some(_) => diagnostics.push(diagnostic(
                            Severity::Error,
                            format!(
                                "Union `{}` member `{}` must be an object type",
                                named.name, member
                            ),
                            named.pos,
                            named.end,
                        )),
                        None => diagnostics.push(diagnostic(
                            Severity::Error,
                            format!(
                                "Union `{}` references unknown type `{}`",
                                named.name, member
                            ),
                            named.pos,
                            named.end,
                        )),
                    }
                }
            }
            NamedKind::Enum { values } => {
                if values.is_empty() {
                    diagnostics.push(diagnostic(
                        Severity::Error,
                        format!("Enum `{}` must define at least one value", named.name),
                        named.pos,
                        named.end,
                    ));
                }
                let mut seen = BTreeSet::new();
                for value in values {
                    if !seen.insert(value.name.clone()) {
                        diagnostics.push(diagnostic(
                            Severity::Error,
                            format!("Duplicate enum value `{}` in `{}`", value.name, named.name),
                            value.pos,
                            value.pos,
                        ));
                    }
                }
            }
            NamedKind::InputObject { fields } => {
                if fields.is_empty() {
                    diagnostics.push(diagnostic(
                        Severity::Error,
                        format!("Input `{}` must define at least one field", named.name),
                        named.pos,
                        named.end,
                    ));
                }
                let mut seen = BTreeSet::new();
                for field in fields {
                    if !seen.insert(field.name.clone()) {
                        diagnostics.push(diagnostic(
                            Severity::Error,
                            format!("Duplicate input field `{}` on `{}`", field.name, named.name),
                            field.pos,
                            field.pos,
                        ));
                    }
                    if !known(field.ty.named_type()) {
                        diagnostics.push(diagnostic(
                            Severity::Error,
                            format!(
                                "Unknown type `{}` referenced by input field `{}.{}`",
                                field.ty.named_type(),
                                named.name,
                                field.name
                            ),
                            field.pos,
                            field.pos,
                        ));
                    } else if !input_type(field.ty.named_type()) {
                        diagnostics.push(diagnostic(
                            Severity::Error,
                            format!(
                                "Input field `{}.{}` must use an input type, found `{}`",
                                named.name,
                                field.name,
                                field.ty.named_type()
                            ),
                            field.pos,
                            field.pos,
                        ));
                    }
                }
            }
            NamedKind::Scalar => {}
        }
    }
    validate_operations(schema, &mut diagnostics);
    diagnostics
}

/// Checks executable operations against the type system: unknown fields,
/// arguments, variables, fragments and type conditions.
fn validate_operations(schema: &Schema, diagnostics: &mut Vec<Diagnostic>) {
    let fragments = schema
        .fragments
        .iter()
        .map(|fragment| (fragment.name.clone(), fragment))
        .collect::<BTreeMap<_, _>>();

    // Fragments are checked on their own as well; variable usage is validated
    // at spread sites, where the operation's variables are known.
    for fragment in &schema.fragments {
        if !schema.types.contains_key(&fragment.type_condition) {
            diagnostics.push(diagnostic(
                Severity::Error,
                format!(
                    "Fragment `{}` has unknown type condition `{}`",
                    fragment.name, fragment.type_condition
                ),
                fragment.pos,
                fragment.end,
            ));
            continue;
        }
        if !is_composite_type(schema, &fragment.type_condition) {
            diagnostics.push(diagnostic(
                Severity::Error,
                format!(
                    "Fragment `{}` type condition `{}` must be an object, interface or union type",
                    fragment.name, fragment.type_condition
                ),
                fragment.pos,
                fragment.end,
            ));
            continue;
        }
        walk_selections(
            schema,
            &fragment.selections,
            Some(&fragment.type_condition),
            &fragments,
            &BTreeMap::new(),
            false,
            &mut HashSet::new(),
            diagnostics,
        );
    }

    let mut operation_names = BTreeSet::new();
    for operation in &schema.operations {
        let label = operation
            .name
            .clone()
            .unwrap_or_else(|| format!("anonymous {}", operation.kind));
        if let Some(name) = &operation.name
            && !operation_names.insert(name.clone())
        {
            diagnostics.push(diagnostic(
                Severity::Error,
                format!("Duplicate operation name `{name}`"),
                operation.pos,
                operation.end,
            ));
        }
        let mut variable_types = BTreeMap::new();
        for variable in &operation.variables {
            if variable_types
                .insert(variable.name.clone(), variable.ty.clone())
                .is_some()
            {
                diagnostics.push(diagnostic(
                    Severity::Error,
                    format!("Duplicate variable `${}`", variable.name),
                    variable.pos,
                    variable.pos,
                ));
            }
            let named = variable.ty.named_type();
            let is_input = is_builtin_scalar(named)
                || schema.types.get(named).is_some_and(|ty| {
                    matches!(
                        ty.kind,
                        NamedKind::Scalar | NamedKind::Enum { .. } | NamedKind::InputObject { .. }
                    )
                });
            if !schema.types.contains_key(named) && !is_builtin_scalar(named) {
                diagnostics.push(diagnostic(
                    Severity::Error,
                    format!("Unknown type `{named}` for variable `${}`", variable.name),
                    variable.pos,
                    variable.pos,
                ));
            } else if !is_input {
                diagnostics.push(diagnostic(
                    Severity::Error,
                    format!(
                        "Variable `${}` must use an input type, found `{named}`",
                        variable.name
                    ),
                    variable.pos,
                    variable.pos,
                ));
            }
        }
        let root = match operation.kind.as_str() {
            "query" => schema.query.as_deref(),
            "mutation" => schema.mutation.as_deref(),
            "subscription" => schema.subscription.as_deref(),
            _ => None,
        };
        let Some(root) = root else {
            // A bare executable document has no schema to check against; it is
            // still valid on its own.
            if !schema.types.is_empty() {
                diagnostics.push(diagnostic(
                    Severity::Warning,
                    format!(
                        "Operation `{label}` cannot be checked: no {} root type is defined",
                        capitalize(&operation.kind)
                    ),
                    operation.pos,
                    operation.end,
                ));
            }
            continue;
        };
        walk_selections(
            schema,
            &operation.selections,
            Some(root),
            &fragments,
            &variable_types,
            true,
            &mut HashSet::new(),
            diagnostics,
        );
    }
}

/// Object types a selection on `name` can produce: itself for objects, members
/// for unions, implementors for interfaces.
fn possible_object_types(schema: &Schema, name: &str) -> BTreeSet<String> {
    match schema.types.get(name).map(|ty| &ty.kind) {
        Some(NamedKind::Object { .. }) => BTreeSet::from([name.to_string()]),
        Some(NamedKind::Union { members }) => members.iter().cloned().collect(),
        Some(NamedKind::Interface { .. }) => {
            let mut names = schema
                .interface_implementors
                .get(name)
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .collect::<BTreeSet<_>>();
            names.extend(
                schema
                    .types
                    .values()
                    .filter(|ty| match &ty.kind {
                        NamedKind::Object { interfaces, .. } => {
                            interfaces.iter().any(|interface| interface == name)
                        }
                        _ => false,
                    })
                    .map(|ty| ty.name.clone()),
            );
            names
        }
        _ => BTreeSet::new(),
    }
}

fn is_composite_type(schema: &Schema, name: &str) -> bool {
    matches!(
        schema.types.get(name).map(|ty| &ty.kind),
        Some(NamedKind::Object { .. } | NamedKind::Interface { .. } | NamedKind::Union { .. })
    )
}

/// GraphQL variable-to-argument compatibility: the variable type must be at
/// least as strict as the argument type (non-null and list shapes included).
fn variable_type_compatible(variable: &TypeRef, argument: &TypeRef) -> bool {
    match (variable, argument) {
        (_, TypeRef::NonNull(argument_inner)) => match variable {
            TypeRef::NonNull(variable_inner) => {
                variable_type_compatible(variable_inner, argument_inner)
            }
            _ => false,
        },
        (TypeRef::NonNull(variable_inner), _) => variable_type_compatible(variable_inner, argument),
        (TypeRef::List(variable_inner), TypeRef::List(argument_inner)) => {
            variable_type_compatible(variable_inner, argument_inner)
        }
        (TypeRef::Named(variable_name), TypeRef::Named(argument_name)) => {
            variable_name == argument_name
        }
        _ => false,
    }
}

/// Splits a GraphQL literal list/object body on top-level commas.
fn split_top_level(value: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    let mut start = 0usize;
    for (index, ch) in value.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '[' | '{' | '(' => depth += 1,
            ']' | '}' | ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(value[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }
    let tail = value[start..].trim();
    if !tail.is_empty() {
        parts.push(tail);
    }
    parts
}

/// Best-effort literal type check against a GraphQL input type.
fn check_literal(schema: &Schema, ty: &TypeRef, raw: &str) -> Result<(), String> {
    let raw = raw.trim();
    if raw == "null" {
        return if ty.is_non_null() {
            Err("`null` is not allowed for a non-null type".to_string())
        } else {
            Ok(())
        };
    }
    match ty {
        TypeRef::NonNull(inner) => check_literal(schema, inner, raw),
        TypeRef::List(inner) => {
            if raw.starts_with('[') && raw.ends_with(']') {
                for item in split_top_level(&raw[1..raw.len() - 1]) {
                    check_literal(schema, inner, item)?;
                }
                Ok(())
            } else {
                check_literal(schema, inner, raw)
            }
        }
        TypeRef::Named(name) => match name.as_str() {
            "Int" => raw
                .parse::<i64>()
                .map(|_| ())
                .map_err(|_| format!("`{raw}` is not an Int")),
            "Float" => raw
                .parse::<f64>()
                .map(|_| ())
                .map_err(|_| format!("`{raw}` is not a Float")),
            "String" => {
                if raw.starts_with('"') {
                    Ok(())
                } else {
                    Err(format!("`{raw}` is not a String"))
                }
            }
            "Boolean" => {
                if raw == "true" || raw == "false" {
                    Ok(())
                } else {
                    Err(format!("`{raw}` is not a Boolean"))
                }
            }
            "ID" => {
                if raw.starts_with('"') || raw.parse::<i64>().is_ok() {
                    Ok(())
                } else {
                    Err(format!("`{raw}` is not an ID"))
                }
            }
            _ => match schema.types.get(name).map(|named| &named.kind) {
                Some(NamedKind::Enum { values }) => {
                    if values.iter().any(|value| value.name == raw) {
                        Ok(())
                    } else {
                        Err(format!("`{raw}` is not a value of enum `{name}`"))
                    }
                }
                Some(NamedKind::InputObject { fields }) => {
                    if raw.starts_with('{') && raw.ends_with('}') {
                        for entry in split_top_level(&raw[1..raw.len() - 1]) {
                            let Some((field_name, field_value)) = entry.split_once(':') else {
                                return Err(format!("`{entry}` is not a valid input field"));
                            };
                            let field_name = field_name.trim();
                            if let Some(field) =
                                fields.iter().find(|field| field.name == field_name)
                            {
                                check_literal(schema, &field.ty, field_value)?;
                            } else {
                                return Err(format!(
                                    "Unknown input field `{field_name}` on `{name}`"
                                ));
                            }
                        }
                        Ok(())
                    } else {
                        Err(format!("Expected an object for input type `{name}`"))
                    }
                }
                _ => Ok(()),
            },
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn walk_selections(
    schema: &Schema,
    selections: &[Selection],
    parent: Option<&str>,
    fragments: &BTreeMap<String, &FragmentDef>,
    variable_types: &BTreeMap<String, TypeRef>,
    check_variables: bool,
    visited_fragments: &mut HashSet<String>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for selection in selections {
        match selection {
            Selection::Field(field) => {
                if field.name == "__typename" {
                    continue;
                }
                let Some(parent_name) = parent else {
                    continue;
                };
                let Some(parent_type) = schema.types.get(parent_name) else {
                    continue;
                };
                let Some(definition) = parent_type
                    .kind
                    .fields()
                    .iter()
                    .find(|candidate| candidate.name == field.name)
                else {
                    diagnostics.push(diagnostic(
                        Severity::Error,
                        format!("Unknown field `{}` on type `{parent_name}`", field.name),
                        field.pos,
                        field.end,
                    ));
                    continue;
                };
                for (argument_name, value) in &field.args {
                    let Some(argument) = definition
                        .args
                        .iter()
                        .find(|argument| &argument.name == argument_name)
                    else {
                        diagnostics.push(diagnostic(
                            Severity::Warning,
                            format!(
                                "Unknown argument `{argument_name}` on field `{parent_name}.{}`",
                                field.name
                            ),
                            field.pos,
                            field.end,
                        ));
                        continue;
                    };
                    if let Some(variable) = value.strip_prefix('$') {
                        if !check_variables {
                            continue;
                        }
                        match variable_types.get(variable) {
                            Some(variable_type) => {
                                if !variable_type_compatible(variable_type, &argument.ty) {
                                    diagnostics.push(diagnostic(
                                        Severity::Error,
                                        format!(
                                            "Variable `${variable}` of type `{variable_type}` cannot be used for argument `{argument_name}` of type `{}`",
                                            argument.ty
                                        ),
                                        field.pos,
                                        field.end,
                                    ));
                                }
                            }
                            None => diagnostics.push(diagnostic(
                                Severity::Error,
                                format!(
                                    "Unknown variable `${variable}` used by argument `{argument_name}`"
                                ),
                                field.pos,
                                field.end,
                            )),
                        }
                    } else if let Err(error) = check_literal(schema, &argument.ty, value) {
                        diagnostics.push(diagnostic(
                            Severity::Error,
                            format!("Invalid value for argument `{argument_name}`: {error}"),
                            field.pos,
                            field.end,
                        ));
                    }
                }
                for argument in &definition.args {
                    if argument.ty.is_non_null()
                        && argument.default.is_none()
                        && !field.args.iter().any(|(name, _)| name == &argument.name)
                    {
                        diagnostics.push(diagnostic(
                            Severity::Warning,
                            format!(
                                "Missing required argument `{}` on field `{parent_name}.{}`",
                                argument.name, field.name
                            ),
                            field.pos,
                            field.end,
                        ));
                    }
                }
                walk_selections(
                    schema,
                    &field.selections,
                    Some(definition.ty.named_type()),
                    fragments,
                    variable_types,
                    check_variables,
                    visited_fragments,
                    diagnostics,
                );
            }
            Selection::InlineFragment {
                type_condition,
                selections,
                pos,
            } => {
                let target = match type_condition {
                    Some(condition) => {
                        if !schema.types.contains_key(condition) {
                            diagnostics.push(diagnostic(
                                Severity::Error,
                                format!("Unknown type condition `{condition}`"),
                                *pos,
                                *pos,
                            ));
                            continue;
                        }
                        if !is_composite_type(schema, condition) {
                            diagnostics.push(diagnostic(
                                Severity::Error,
                                format!(
                                    "Type condition `{condition}` must be an object, interface or union type"
                                ),
                                *pos,
                                *pos,
                            ));
                            continue;
                        }
                        if let Some(parent_name) = parent {
                            let parent_types = possible_object_types(schema, parent_name);
                            let condition_types = possible_object_types(schema, condition);
                            if !parent_types.is_empty()
                                && !condition_types.is_empty()
                                && parent_types.is_disjoint(&condition_types)
                            {
                                diagnostics.push(diagnostic(
                                    Severity::Warning,
                                    format!(
                                        "Fragment on `{condition}` can never match type `{parent_name}`"
                                    ),
                                    *pos,
                                    *pos,
                                ));
                            }
                        }
                        Some(condition.as_str())
                    }
                    None => parent,
                };
                walk_selections(
                    schema,
                    selections,
                    target,
                    fragments,
                    variable_types,
                    check_variables,
                    visited_fragments,
                    diagnostics,
                );
            }
            Selection::FragmentSpread { name, pos } => {
                let Some(fragment) = fragments.get(name) else {
                    diagnostics.push(diagnostic(
                        Severity::Error,
                        format!("Unknown fragment `{name}`"),
                        *pos,
                        *pos,
                    ));
                    continue;
                };
                if !visited_fragments.insert(name.clone()) {
                    continue;
                }
                if schema.types.contains_key(&fragment.type_condition) {
                    walk_selections(
                        schema,
                        &fragment.selections,
                        Some(&fragment.type_condition),
                        fragments,
                        variable_types,
                        check_variables,
                        visited_fragments,
                        diagnostics,
                    );
                }
                visited_fragments.remove(name);
            }
        }
    }
}

fn capitalize(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn check_field_types(
    diagnostics: &mut Vec<Diagnostic>,
    known: &impl Fn(&str) -> bool,
    input_type: &impl Fn(&str) -> bool,
    owner: &str,
    field: &FieldDef,
) {
    if !known(field.ty.named_type()) {
        diagnostics.push(diagnostic(
            Severity::Error,
            format!(
                "Unknown type `{}` referenced by field `{}.{}`",
                field.ty.named_type(),
                owner,
                field.name
            ),
            field.pos,
            field.end,
        ));
    }
    let mut seen = BTreeSet::new();
    for arg in &field.args {
        if !seen.insert(arg.name.clone()) {
            diagnostics.push(diagnostic(
                Severity::Error,
                format!(
                    "Duplicate argument `{}` on `{}.{}`",
                    arg.name, owner, field.name
                ),
                arg.pos,
                arg.pos,
            ));
        }
        if !known(arg.ty.named_type()) {
            diagnostics.push(diagnostic(
                Severity::Error,
                format!(
                    "Unknown type `{}` referenced by argument `{}` of `{}.{}`",
                    arg.ty.named_type(),
                    arg.name,
                    owner,
                    field.name
                ),
                arg.pos,
                arg.pos,
            ));
        } else if !input_type(arg.ty.named_type()) {
            diagnostics.push(diagnostic(
                Severity::Error,
                format!(
                    "Argument `{}` of `{}.{}` must use an input type, found `{}`",
                    arg.name,
                    owner,
                    field.name,
                    arg.ty.named_type()
                ),
                arg.pos,
                arg.pos,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphql::parser::parse_sdl;

    fn schema(source: &str) -> Schema {
        let document = parse_sdl(source).expect("parses");
        let (schema, mut diagnostics) = Schema::from_doc(document);
        diagnostics.extend(validate(&schema));
        assert!(
            diagnostics.is_empty(),
            "unexpected diagnostics: {diagnostics:?}"
        );
        schema
    }

    #[test]
    fn resolves_implicit_and_explicit_roots() {
        let implicit = schema("type Query { hello: String } type Mutation { set: Boolean }");
        assert_eq!(implicit.query.as_deref(), Some("Query"));
        assert_eq!(implicit.mutation.as_deref(), Some("Mutation"));
        assert_eq!(implicit.subscription, None);
        let explicit = schema("schema { query: Root } type Root { hello: String }");
        assert_eq!(explicit.query.as_deref(), Some("Root"));
        assert_eq!(explicit.root_types().len(), 1);
    }

    #[test]
    fn validates_argument_values_variables_and_type_conditions() {
        let document = parse_sdl(
            "type Query { user(id: ID!, limit: Int, role: Role): User }\ntype User { id: ID! }\nenum Role { ADMIN USER }\nquery Bad { user(id: 1, limit: \"x\", role: NOPE) { id } }\nquery WrongVar($id: String) { user(id: $id) { id } }\nfragment G on Nope { id }\nfragment H on User { id }\nquery UsesH { user(id: 1) { ...H ... on Role { id } } }",
        )
        .expect("parses");
        let (schema, _) = Schema::from_doc(document);
        let messages = validate(&schema)
            .iter()
            .map(|diagnostic| diagnostic.message.clone())
            .collect::<Vec<_>>();
        assert!(
            messages
                .iter()
                .any(|message| message.contains("`\"x\"` is not an Int")),
            "{messages:?}"
        );
        assert!(
            messages
                .iter()
                .any(|message| message.contains("`NOPE` is not a value of enum `Role`")),
            "{messages:?}"
        );
        assert!(
            messages
                .iter()
                .any(|message| message.contains("cannot be used for argument `id`")),
            "{messages:?}"
        );
        assert!(
            messages
                .iter()
                .any(|message| message.contains("unknown type condition `Nope`")),
            "{messages:?}"
        );
        assert!(
            messages
                .iter()
                .any(|message| message.contains("Type condition `Role` must be")),
            "{messages:?}"
        );
    }

    #[test]
    fn merges_extensions() {
        let document =
            parse_sdl("type Query { a: String } extend type Query { b: Int }").expect("parses");
        let (schema, diagnostics) = Schema::from_doc(document);
        assert!(diagnostics.is_empty());
        let fields = schema.types["Query"].kind.fields();
        assert_eq!(fields.len(), 2);
        assert_eq!(fields[1].name, "b");
    }

    #[test]
    fn validates_unknown_types_and_duplicates() {
        let document = parse_sdl(
            "type Query { a: Missing b: String b: Int }\nunion U = Query | Nope\nenum E {}\ntype Dup { x: String }\ntype Dup { y: String }",
        )
        .expect("parses");
        let (schema, mut diagnostics) = Schema::from_doc(document);
        diagnostics.extend(validate(&schema));
        let messages = diagnostics
            .iter()
            .map(|diagnostic| diagnostic.message.as_str())
            .collect::<Vec<_>>();
        assert!(
            messages
                .iter()
                .any(|message| message.contains("Unknown type `Missing`"))
        );
        assert!(
            messages
                .iter()
                .any(|message| message.contains("Duplicate field `b`"))
        );
        assert!(
            messages
                .iter()
                .any(|message| message.contains("unknown type `Nope`"))
        );
        assert!(
            messages
                .iter()
                .any(|message| message.contains("Enum `E` must define"))
        );
        assert!(
            messages
                .iter()
                .any(|message| message.contains("Duplicate type definition `Dup`"))
        );
    }

    #[test]
    fn reads_servers_from_comments() {
        let schema =
            schema("# @server https://api.example.com/graphql\ntype Query { hello: String }");
        assert_eq!(schema.servers, vec!["https://api.example.com/graphql"]);
    }

    #[test]
    fn converts_introspection_results() {
        let value: Value = serde_json::from_str(
            r#"{
              "__schema": {
                "queryType": { "name": "Query" },
                "mutationType": null,
                "subscriptionType": null,
                "types": [
                  { "kind": "OBJECT", "name": "Query", "fields": [
                    { "name": "hello", "args": [], "type": { "kind": "SCALAR", "name": "String" } }
                  ] },
                  { "kind": "SCALAR", "name": "String" },
                  { "kind": "ENUM", "name": "Color", "enumValues": [ { "name": "RED" } ] }
                ],
                "directives": [
                  { "name": "auth", "description": "Requires authentication",
                    "locations": ["FIELD_DEFINITION"],
                    "args": [ { "name": "role", "type": { "kind": "SCALAR", "name": "String" }, "defaultValue": null } ] }
                ]
              }
            }"#,
        )
        .unwrap();
        let (schema, diagnostics) = Schema::from_introspection(&value).expect("converts");
        assert!(diagnostics.is_empty());
        assert_eq!(schema.query.as_deref(), Some("Query"));
        assert!(schema.types.contains_key("Query"));
        assert!(schema.types.contains_key("Color"));
        assert!(!schema.types.contains_key("String"));
        let sdl = schema.to_sdl();
        assert!(sdl.contains("type Query"));
        assert!(sdl.contains("enum Color"));
        assert!(sdl.contains("directive @auth"));
        assert!(sdl.contains("on FIELD_DEFINITION"));
    }

    #[test]
    fn uses_introspection_possible_types_for_interfaces() {
        let value: Value = serde_json::from_str(
            r#"{
              "__schema": {
                "queryType": { "name": "Query" },
                "types": [
                  { "kind": "OBJECT", "name": "Query", "interfaces": [], "fields": [
                    { "name": "node", "args": [], "type": { "kind": "INTERFACE", "name": "Node" } }
                  ] },
                  { "kind": "INTERFACE", "name": "Node", "fields": [
                    { "name": "id", "args": [], "type": { "kind": "SCALAR", "name": "ID" } }
                  ], "possibleTypes": [ { "kind": "OBJECT", "name": "User" } ] },
                  { "kind": "OBJECT", "name": "User", "interfaces": [], "fields": [
                    { "name": "id", "args": [], "type": { "kind": "SCALAR", "name": "ID" } }
                  ] }
                ]
              }
            }"#,
        )
        .unwrap();
        let (schema, _) = Schema::from_introspection(&value).expect("converts");
        assert_eq!(schema.interface_implementors["Node"], vec!["User"]);
        assert_eq!(
            possible_object_types(&schema, "Node")
                .into_iter()
                .collect::<Vec<_>>(),
            vec!["User"]
        );
    }

    #[test]
    fn exports_introspection_results() {
        let original = schema(
            "type Query { user(id: ID!): User } type User implements Node { id: ID! name: String } interface Node { id: ID! } enum Role { ADMIN } input Filter { name: String } union Search = User type Mutation { create(input: Filter!): User }",
        );
        let introspection = original.to_introspection();
        let (round_tripped, diagnostics) =
            Schema::from_introspection(&introspection).expect("round trips");
        assert!(diagnostics.is_empty());
        assert_eq!(round_tripped.query, original.query);
        assert_eq!(round_tripped.mutation, original.mutation);
        assert!(round_tripped.types.contains_key("User"));
        assert!(round_tripped.types.contains_key("Role"));
        assert_eq!(round_tripped.interface_implementors["Node"], vec!["User"]);
        let sdl = round_tripped.to_sdl();
        assert!(sdl.contains("type User"));
        assert!(sdl.contains("name: String"));
    }

    #[test]
    fn prints_round_trippable_sdl() {
        let original = schema(
            "type Query implements Node { user(id: ID!, limit: Int = 10): User }\ninterface Node { id: ID! }\ntype User { id: ID! name: String }\nunion Search = User\ntype Mutation { set: Boolean }\nenum Role { ADMIN USER }\ninput Filter { name: String }",
        );
        let sdl = original.to_sdl();
        let reparsed = schema(&sdl);
        assert_eq!(reparsed.types.len(), original.types.len());
        assert_eq!(reparsed.query, original.query);
        assert_eq!(reparsed.mutation, original.mutation);
    }
}
