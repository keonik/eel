use super::lex::{Token, lex};
use serde_json::{Map, Value, json};

const MAX_DEPTH: usize = 500;

const LOCATIONS: [&str; 21] = [
    "QUERY", "MUTATION", "SUBSCRIPTION", "FIELD", "FRAGMENT_DEFINITION", "FRAGMENT_SPREAD", "INLINE_FRAGMENT", "VARIABLE_DEFINITION", "FRAGMENT_VARIABLE_DEFINITION", "SCHEMA", "SCALAR", "OBJECT",
    "FIELD_DEFINITION", "ARGUMENT_DEFINITION", "INTERFACE", "UNION", "ENUM", "ENUM_VALUE", "INPUT_OBJECT", "INPUT_FIELD_DEFINITION", "DIRECTIVE_DEFINITION",
];

type Parsed<T = Value> = Result<T, String>;

struct Node(Map<String, Value>);

impl Node {
    fn new(kind: &str) -> Node {
        let mut map = Map::new();
        map.insert("kind".into(), kind.into());
        Node(map)
    }

    fn with(mut self, key: &str, value: impl Into<Value>) -> Node {
        self.0.insert(key.into(), value.into());
        self
    }

    fn maybe(mut self, key: &str, value: Option<impl Into<Value>>) -> Node {
        if let Some(value) = value {
            self.0.insert(key.into(), value.into());
        }
        self
    }

    fn done(self) -> Value {
        Value::Object(self.0)
    }
}

struct Parser {
    tokens: Vec<(Token, usize)>,
    at: usize,
    depth: usize,
}

impl Parser {
    fn token(&self) -> &Token {
        &self.tokens[self.at].0
    }

    fn lookahead(&self) -> &Token {
        &self.tokens[(self.at + 1).min(self.tokens.len() - 1)].0
    }

    fn advance(&mut self) -> Token {
        let token = self.token().clone();
        self.at = (self.at + 1).min(self.tokens.len() - 1);
        token
    }

    fn fail<T>(&self, wanted: &str) -> Parsed<T> {
        let (token, line) = &self.tokens[self.at];
        Err(format!("line {line}: expected {wanted}, found {}", token.describe()))
    }

    fn peek(&self, punct: &str) -> bool {
        matches!(self.token(), Token::Punct(p) if *p == punct)
    }

    fn optional(&mut self, punct: &str) -> bool {
        let found = self.peek(punct);
        if found {
            self.advance();
        }
        found
    }

    fn expect(&mut self, punct: &str) -> Parsed<()> {
        if self.optional(punct) { Ok(()) } else { self.fail(&format!("`{punct}`")) }
    }

    fn optional_keyword(&mut self, word: &str) -> bool {
        let found = matches!(self.token(), Token::Name(n) if n == word);
        if found {
            self.advance();
        }
        found
    }

    fn keyword(&mut self, word: &str) -> Parsed<()> {
        if self.optional_keyword(word) { Ok(()) } else { self.fail(&format!("`{word}`")) }
    }

    fn nested<T>(&mut self, parse: impl FnOnce(&mut Self) -> Parsed<T>) -> Parsed<T> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(format!("line {}: nested more than {MAX_DEPTH} deep", self.tokens[self.at].1));
        }
        let parsed = parse(self);
        self.depth -= 1;
        parsed
    }

    fn any(&mut self, open: &str, close: &str, item: impl Fn(&mut Self) -> Parsed) -> Parsed<Vec<Value>> {
        self.expect(open)?;
        let mut nodes = vec![];
        while !self.optional(close) {
            nodes.push(item(self)?);
        }
        Ok(nodes)
    }

    fn many(&mut self, open: &str, close: &str, item: impl Fn(&mut Self) -> Parsed) -> Parsed<Vec<Value>> {
        self.expect(open)?;
        let mut nodes = vec![item(self)?];
        while !self.optional(close) {
            nodes.push(item(self)?);
        }
        Ok(nodes)
    }

    fn optional_many(&mut self, open: &str, close: &str, item: impl Fn(&mut Self) -> Parsed) -> Parsed<Option<Vec<Value>>> {
        if self.peek(open) { self.many(open, close, item).map(Some) } else { Ok(None) }
    }

    fn delimited(&mut self, delimiter: &str, item: impl Fn(&mut Self) -> Parsed) -> Parsed<Vec<Value>> {
        self.optional(delimiter);
        let mut nodes = vec![item(self)?];
        while self.optional(delimiter) {
            nodes.push(item(self)?);
        }
        Ok(nodes)
    }

    fn name(&mut self) -> Parsed {
        match self.token() {
            Token::Name(_) => match self.advance() {
                Token::Name(value) => Ok(Node::new("Name").with("value", value).done()),
                _ => self.fail("a name"),
            },
            _ => self.fail("a name"),
        }
    }

    fn named_type(&mut self) -> Parsed {
        Ok(Node::new("NamedType").with("name", self.name()?).done())
    }

    fn type_reference(&mut self) -> Parsed {
        let inner = if self.optional("[") {
            let item = self.nested(Self::type_reference)?;
            self.expect("]")?;
            Node::new("ListType").with("type", item).done()
        } else {
            self.named_type()?
        };
        Ok(if self.optional("!") { Node::new("NonNullType").with("type", inner).done() } else { inner })
    }

    fn peek_description(&self) -> bool {
        matches!(self.token(), Token::Str(..))
    }

    fn string(&mut self) -> Parsed {
        match self.advance() {
            Token::Str(value, block) => Ok(Node::new("StringValue").with("value", value).with("block", block).done()),
            _ => self.fail("a string"),
        }
    }

    fn description(&mut self) -> Parsed<Option<Value>> {
        if self.peek_description() { self.string().map(Some) } else { Ok(None) }
    }

    fn variable(&mut self) -> Parsed {
        self.expect("$")?;
        Ok(Node::new("Variable").with("name", self.name()?).done())
    }

    fn value(&mut self, constant: bool) -> Parsed {
        match self.token().clone() {
            Token::Punct("[") => {
                let values = self.nested(|p| p.any("[", "]", |p| p.value(constant)))?;
                Ok(Node::new("ListValue").with("values", values).done())
            }
            Token::Punct("{") => {
                let fields = self.nested(|p| {
                    p.any("{", "}", |p| {
                        let name = p.name()?;
                        p.expect(":")?;
                        Ok(Node::new("ObjectField").with("name", name).with("value", p.value(constant)?).done())
                    })
                })?;
                Ok(Node::new("ObjectValue").with("fields", fields).done())
            }
            Token::Int(text) => {
                self.advance();
                Ok(Node::new("IntValue").with("value", text).done())
            }
            Token::Float(text) => {
                self.advance();
                Ok(Node::new("FloatValue").with("value", text).done())
            }
            Token::Str(..) => self.string(),
            Token::Name(word) => {
                self.advance();
                Ok(match word.as_str() {
                    "true" | "false" => Node::new("BooleanValue").with("value", word == "true").done(),
                    "null" => Node::new("NullValue").done(),
                    _ => Node::new("EnumValue").with("value", word).done(),
                })
            }
            Token::Punct("$") if !constant => self.variable(),
            _ => self.fail("a value"),
        }
    }

    fn argument(&mut self, constant: bool) -> Parsed {
        let name = self.name()?;
        self.expect(":")?;
        Ok(Node::new("Argument").with("name", name).with("value", self.value(constant)?).done())
    }

    fn arguments(&mut self, constant: bool) -> Parsed<Option<Vec<Value>>> {
        self.optional_many("(", ")", |p| p.argument(constant))
    }

    fn directives(&mut self, constant: bool) -> Parsed<Option<Vec<Value>>> {
        let mut found = vec![];
        while self.optional("@") {
            let name = self.name()?;
            found.push(Node::new("Directive").with("name", name).maybe("arguments", self.arguments(constant)?).done());
        }
        Ok((!found.is_empty()).then_some(found))
    }

    fn selection_set(&mut self) -> Parsed {
        let selections = self.nested(|p| p.any("{", "}", Self::selection))?;
        Ok(Node::new("SelectionSet").with("selections", selections).done())
    }

    fn selection(&mut self) -> Parsed {
        if self.optional("...") {
            return self.fragment();
        }
        let first = self.name()?;
        let (alias, name) = if self.optional(":") { (Some(first), self.name()?) } else { (None, first) };
        let arguments = self.arguments(false)?;
        let directives = self.directives(false)?;
        let selections = if self.peek("{") { Some(self.selection_set()?) } else { None };
        Ok(Node::new("Field").maybe("alias", alias).with("name", name).maybe("arguments", arguments).maybe("directives", directives).maybe("selectionSet", selections).done())
    }

    fn fragment(&mut self) -> Parsed {
        let conditional = self.optional_keyword("on");
        if !conditional && matches!(self.token(), Token::Name(_)) {
            let name = self.name()?;
            return Ok(Node::new("FragmentSpread").with("name", name).maybe("directives", self.directives(false)?).done());
        }
        let condition = if conditional { Some(self.named_type()?) } else { None };
        let directives = self.directives(false)?;
        Ok(Node::new("InlineFragment").maybe("typeCondition", condition).maybe("directives", directives).with("selectionSet", self.selection_set()?).done())
    }

    fn operation_type(&mut self) -> Parsed<String> {
        match self.token() {
            Token::Name(n) if matches!(n.as_str(), "query" | "mutation" | "subscription") => {
                let word = n.clone();
                self.advance();
                Ok(word)
            }
            _ => self.fail("`query`, `mutation` or `subscription`"),
        }
    }

    fn variable_definition(&mut self) -> Parsed {
        let description = self.description()?;
        let variable = self.variable()?;
        self.expect(":")?;
        let kind = self.type_reference()?;
        let default = if self.optional("=") { Some(self.value(true)?) } else { None };
        let directives = self.directives(true)?;
        Ok(Node::new("VariableDefinition").maybe("description", description).with("variable", variable).with("type", kind).maybe("defaultValue", default).maybe("directives", directives).done())
    }

    fn operation(&mut self) -> Parsed {
        if self.peek("{") {
            return Ok(Node::new("OperationDefinition").with("operation", "query").with("selectionSet", self.selection_set()?).done());
        }
        let description = self.description()?;
        let operation = self.operation_type()?;
        let name = if matches!(self.token(), Token::Name(_)) { Some(self.name()?) } else { None };
        let variables = self.optional_many("(", ")", Self::variable_definition)?;
        let directives = self.directives(false)?;
        Ok(Node::new("OperationDefinition").with("operation", operation).maybe("description", description).maybe("name", name).maybe("variableDefinitions", variables).maybe("directives", directives).with("selectionSet", self.selection_set()?).done())
    }

    fn fragment_definition(&mut self) -> Parsed {
        let description = self.description()?;
        self.keyword("fragment")?;
        if matches!(self.token(), Token::Name(n) if n == "on") {
            return self.fail("a fragment name");
        }
        let name = self.name()?;
        self.keyword("on")?;
        let condition = self.named_type()?;
        let directives = self.directives(false)?;
        Ok(Node::new("FragmentDefinition").maybe("description", description).with("name", name).with("typeCondition", condition).maybe("directives", directives).with("selectionSet", self.selection_set()?).done())
    }

    fn input_value(&mut self) -> Parsed {
        let description = self.description()?;
        let name = self.name()?;
        self.expect(":")?;
        let kind = self.type_reference()?;
        let default = if self.optional("=") { Some(self.value(true)?) } else { None };
        let directives = self.directives(true)?;
        Ok(Node::new("InputValueDefinition").maybe("description", description).with("name", name).with("type", kind).maybe("defaultValue", default).maybe("directives", directives).done())
    }

    fn field_definition(&mut self) -> Parsed {
        let description = self.description()?;
        let name = self.name()?;
        let arguments = self.optional_many("(", ")", Self::input_value)?;
        self.expect(":")?;
        let kind = self.type_reference()?;
        let directives = self.directives(true)?;
        Ok(Node::new("FieldDefinition").maybe("description", description).with("name", name).maybe("arguments", arguments).with("type", kind).maybe("directives", directives).done())
    }

    fn enum_value(&mut self) -> Parsed {
        let description = self.description()?;
        if matches!(self.token(), Token::Name(n) if matches!(n.as_str(), "true" | "false" | "null")) {
            return self.fail("an enum value other than true, false or null");
        }
        let name = self.name()?;
        Ok(Node::new("EnumValueDefinition").maybe("description", description).with("name", name).maybe("directives", self.directives(true)?).done())
    }

    fn operation_type_definition(&mut self) -> Parsed {
        let operation = self.operation_type()?;
        self.expect(":")?;
        Ok(Node::new("OperationTypeDefinition").with("operation", operation).with("type", self.named_type()?).done())
    }

    fn interfaces(&mut self) -> Parsed<Option<Vec<Value>>> {
        if self.optional_keyword("implements") { self.delimited("&", Self::named_type).map(Some) } else { Ok(None) }
    }

    fn union_members(&mut self) -> Parsed<Option<Vec<Value>>> {
        if self.optional("=") { self.delimited("|", Self::named_type).map(Some) } else { Ok(None) }
    }

    fn location(&mut self) -> Parsed {
        match self.token() {
            Token::Name(n) if LOCATIONS.contains(&n.as_str()) => self.name(),
            _ => self.fail("a directive location"),
        }
    }

    fn type_system(&mut self, extension: bool) -> Parsed {
        let description = if extension { None } else { self.description()? };
        if extension {
            self.keyword("extend")?;
        }
        let word = match self.advance() {
            Token::Name(word) => word,
            _ => return self.fail("a definition"),
        };
        let kind = |base: &str| format!("{base}{}", if extension { "Extension" } else { "Definition" });
        let type_kind = |base: &str| format!("{base}Type{}", if extension { "Extension" } else { "Definition" });
        let node = |kind: &str| Node::new(kind).maybe("description", description.clone());
        match word.as_str() {
            "schema" => {
                let directives = self.directives(true)?;
                let operations = if extension { self.optional_many("{", "}", Self::operation_type_definition)? } else { Some(self.many("{", "}", Self::operation_type_definition)?) };
                if extension && directives.is_none() && operations.is_none() {
                    return self.fail("a directive or `{`");
                }
                Ok(node(&kind("Schema")).maybe("directives", directives).maybe("operationTypes", operations).done())
            }
            "scalar" => {
                let name = self.name()?;
                let directives = self.directives(true)?;
                if extension && directives.is_none() {
                    return self.fail("a directive");
                }
                Ok(node(&type_kind("Scalar")).with("name", name).maybe("directives", directives).done())
            }
            "type" | "interface" => {
                let name = self.name()?;
                let interfaces = self.interfaces()?;
                let directives = self.directives(true)?;
                let fields = self.optional_many("{", "}", Self::field_definition)?;
                if extension && interfaces.is_none() && directives.is_none() && fields.is_none() {
                    return self.fail("`implements`, a directive or `{`");
                }
                let base = type_kind(if word == "type" { "Object" } else { "Interface" });
                Ok(node(&base).with("name", name).maybe("interfaces", interfaces).maybe("directives", directives).maybe("fields", fields).done())
            }
            "union" => {
                let name = self.name()?;
                let directives = self.directives(true)?;
                let types = self.union_members()?;
                if extension && directives.is_none() && types.is_none() {
                    return self.fail("a directive or `=`");
                }
                Ok(node(&type_kind("Union")).with("name", name).maybe("directives", directives).maybe("types", types).done())
            }
            "enum" => {
                let name = self.name()?;
                let directives = self.directives(true)?;
                let values = self.optional_many("{", "}", Self::enum_value)?;
                if extension && directives.is_none() && values.is_none() {
                    return self.fail("a directive or `{`");
                }
                Ok(node(&type_kind("Enum")).with("name", name).maybe("directives", directives).maybe("values", values).done())
            }
            "input" => {
                let name = self.name()?;
                let directives = self.directives(true)?;
                let fields = self.optional_many("{", "}", Self::input_value)?;
                if extension && directives.is_none() && fields.is_none() {
                    return self.fail("a directive or `{`");
                }
                Ok(node(&type_kind("InputObject")).with("name", name).maybe("directives", directives).maybe("fields", fields).done())
            }
            "directive" => {
                self.expect("@")?;
                let name = self.name()?;
                if extension {
                    let Some(directives) = self.directives(true)? else { return self.fail("a directive") };
                    return Ok(node("DirectiveExtension").with("name", name).with("directives", directives).done());
                }
                let arguments = self.optional_many("(", ")", Self::input_value)?;
                let directives = self.directives(true)?;
                let repeatable = self.optional_keyword("repeatable");
                self.keyword("on")?;
                let locations = self.delimited("|", Self::location)?;
                Ok(node("DirectiveDefinition").with("name", name).maybe("arguments", arguments).maybe("directives", directives).with("repeatable", repeatable).with("locations", json!(locations)).done())
            }
            _ => self.fail("a definition"),
        }
    }

    fn definition(&mut self) -> Parsed {
        if self.peek("{") {
            return self.operation();
        }
        let described = self.peek_description();
        let keyword = if described { self.lookahead() } else { self.token() };
        let Token::Name(word) = keyword else { return self.fail("a definition") };
        match word.as_str() {
            "schema" | "scalar" | "type" | "interface" | "union" | "enum" | "input" | "directive" => self.type_system(false),
            "query" | "mutation" | "subscription" => self.operation(),
            "fragment" => self.fragment_definition(),
            "extend" if !described => self.type_system(true),
            _ => self.fail("a definition"),
        }
    }
}

pub(super) fn parse(src: &str) -> Parsed {
    let mut parser = Parser { tokens: lex(src)?, at: 0, depth: 0 };
    let mut definitions = vec![parser.definition()?];
    while *parser.token() != Token::Eof {
        definitions.push(parser.definition()?);
    }
    Ok(Node::new("Document").with("definitions", definitions).done())
}
