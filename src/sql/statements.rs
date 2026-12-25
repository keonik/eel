use super::cursor::{Cursor, ends_type, is_index, plain_columns, split_commas, strings, type_text};
use super::lex::{Kind, Lexer, Tok, line_of};
use super::{Column, ForeignKey, Name, Schema, Table, Unique};

impl Schema {
    pub(super) fn script(&mut self, src: &str, mysql: bool) -> Result<(), String> {
        let mut lexer = Lexer::new(src, mysql);
        let mut toks = Vec::new();
        while lexer.statement(&mut toks)? {
            self.statement(&toks, lexer.source())?;
        }
        Ok(())
    }

    fn statement(&mut self, toks: &[Tok], src: &str) -> Result<(), String> {
        let mut c = Cursor::new(toks);
        if c.eat(&["create", "unique", "index"]) {
            self.unique_index(c);
        } else if c.eat(&["create"]) {
            c.eat(&["or", "replace"]);
            while ["global", "local", "temporary", "temp", "unlogged"].iter().any(|w| c.eat(&[w])) {}
            if c.eat(&["table"]) {
                self.create_table(c).map_err(|e| format!("line {}: {e}", line_of(src, toks[0].at)))?;
            } else if c.eat(&["type"])
                && let Some(name) = c.name().filter(|_| c.eat(&["as", "enum"]))
            {
                self.enums.insert(name.qualified().to_lowercase(), c.group().map(strings).unwrap_or_default());
            }
        } else if c.eat(&["alter", "table"]) {
            self.alter_table(c);
        } else if c.eat(&["alter", "type"]) {
            self.alter_type(c);
        } else if c.eat(&["alter", "index"]) {
            self.alter_index(c);
        } else if c.eat(&["drop"]) {
            self.drop_statement(c);
        } else if c.eat(&["rename", "table"]) {
            self.rename_tables(c);
        } else if c.eat(&["comment", "on", "column"]) {
            self.column_comment(c);
        } else if c.eat(&["do"]) {
            self.anonymous_block(c)?;
        } else if c.eat(&["reading"])
            && let Some(start) = toks.windows(2).position(|w| w[0].is("create") && ["table", "type"].iter().any(|k| w[1].is(k)))
        {
            self.statement(&toks[start..], src)?;
        }
        Ok(())
    }

    fn anonymous_block(&mut self, mut c: Cursor) -> Result<(), String> {
        while let Some(t) = c.peek() {
            c.i += 1;
            if t.kind != Kind::Str || !t.text.starts_with('$') {
                continue;
            }
            let tag = t.text[1..].find('$').map_or(1, |i| i + 2);
            let body = &t.text[tag..t.text.len() - tag];
            let mut lexer = Lexer::new(body, false);
            let mut toks = Vec::new();
            while lexer.statement(&mut toks)? {
                if let Some(start) = toks.iter().position(|t| ["create", "alter", "drop"].iter().any(|w| t.is(w))) {
                    self.statement(&toks[start..], body)?;
                }
            }
        }
        Ok(())
    }

    fn create_table(&mut self, mut c: Cursor) -> Result<(), String> {
        c.eat(&["if", "not", "exists"]);
        let name = c.name().ok_or("CREATE TABLE without a table name")?;
        if name.name.to_lowercase().starts_with("sqlite_") || self.index.contains_key(&name.key()) {
            return Ok(());
        }
        if c.eat(&["partition", "of"]) {
            if let Some(parent) = c.name() {
                self.partition_parents.insert(name.key(), parent);
            }
            return Ok(());
        }
        if !c.peek_is(0, "(") {
            return Ok(());
        }
        let body = c.group().ok_or_else(|| format!("CREATE TABLE {} has no closing `)`", name.name))?;
        let at = self.tables.len();
        self.index.insert(name.key(), at);
        self.tables.push(Some(Table { name, ..Table::default() }));
        for part in split_commas(body) {
            self.element(at, Cursor::new(part));
        }
        Ok(())
    }

    fn element(&mut self, at: usize, mut c: Cursor) {
        let named = c.eat(&["constraint"]);
        let name = if named && !["primary", "unique", "foreign", "check"].iter().any(|w| c.peek_is(0, w)) { c.ident() } else { None };
        if !self.table_constraint(at, &mut c, name) && !named && !is_index(&c) {
            self.column(at, c, None);
        }
    }

    fn table_constraint(&mut self, at: usize, c: &mut Cursor, name: Option<String>) -> bool {
        if c.eat(&["primary", "key"]) {
            let columns = c.column_list();
            if let Some(t) = self.table(at).filter(|_| !columns.is_empty()) {
                t.primary = columns;
                t.primary_name = name;
            }
        } else if c.eat(&["unique"]) {
            let name = name.or_else(|| index_name(c));
            let columns = c.column_list();
            self.add_unique(at, name, columns);
        } else if c.eat(&["foreign", "key"]) {
            let name = name.or_else(|| index_name(c));
            let columns = c.column_list();
            if c.eat(&["references"]) {
                self.references(at, name, columns, c);
            }
        } else {
            return false;
        }
        true
    }

    fn add_unique(&mut self, at: usize, name: Option<String>, columns: Vec<String>) {
        if let Some(t) = self.table(at).filter(|_| !columns.is_empty()) {
            let name = name.unwrap_or_else(|| format!("{}_{}_key", t.name.name, columns.join("_")));
            t.unique.push(Unique { name, columns });
        }
    }

    fn references(&mut self, at: usize, name: Option<String>, columns: Vec<String>, c: &mut Cursor) {
        let Some(target) = c.name() else { return };
        c.group();
        let seq = self.next_key;
        self.next_key += 1;
        if let Some(t) = self.table(at).filter(|_| !columns.is_empty()) {
            let name = name.unwrap_or_else(|| format!("{}_{}_fkey", t.name.name, columns.join("_")));
            t.foreign.push(ForeignKey { seq, name, columns, target });
        }
    }

    fn column(&mut self, at: usize, mut c: Cursor, replaces: Option<String>) {
        let Some(name) = c.ident() else { return };
        let start = c.i;
        while !c.done() && !ends_type(&c) {
            c.skip_one();
        }
        let ty = &c.toks[start..c.i];
        let listed = ty.first().is_some_and(|t| t.is("enum") || t.is("set"));
        let mut column = Column {
            name: name.clone(),
            ty: if listed { ty[0].text.to_lowercase() } else { type_text(ty) },
            not_null: false,
            comment: String::new(),
            values: if listed { strings(ty) } else { vec![] },
        };
        let replaced = replaces.as_deref().and_then(|old| {
            self.rename_column(at, old, &name);
            self.table(at)?.column(&name)
        });
        let mut constraint = None;
        while !c.done() {
            if c.eat(&["not", "null"]) {
                column.not_null = true;
            } else if c.eat(&["constraint"]) {
                constraint = c.ident();
            } else if c.eat(&["unique", "key"]) || c.eat(&["unique"]) {
                self.add_unique(at, constraint.take(), vec![name.clone()]);
            } else if c.eat(&["primary", "key"]) || c.eat(&["key"]) {
                let constraint = constraint.take();
                if let Some(t) = self.table(at).filter(|t| !t.primary.iter().any(|p| p.eq_ignore_ascii_case(&name))) {
                    t.primary.push(name.clone());
                    t.primary_name = constraint.or_else(|| t.primary_name.take());
                }
            } else if c.eat(&["references"]) {
                self.references(at, constraint.take(), vec![name.clone()], &mut c);
            } else if c.eat(&["comment"]) {
                column.comment = c.ident().unwrap_or_default();
            } else if c.eat(&["default"]) || !c.eat(&["set", "null"]) {
                c.skip_one();
            }
        }
        let Some(t) = self.table(at) else { return };
        match replaced {
            Some(i) => t.columns[i] = column,
            None if t.column(&column.name).is_none() => t.columns.push(column),
            None => {}
        }
    }

    fn unique_index(&mut self, mut c: Cursor) {
        c.eat(&["concurrently"]);
        c.eat(&["if", "not", "exists"]);
        let name = if c.peek_is(0, "on") { None } else { c.name().map(|n| n.name) };
        while !c.done() && !c.eat(&["on"]) {
            c.i += 1;
        }
        c.eat(&["only"]);
        let Some(table) = c.name() else { return };
        while !c.done() && !c.peek_is(0, "(") {
            c.i += 1;
        }
        let Some(columns) = c.group().and_then(plain_columns) else { return };
        let partial = c.toks[c.i..].iter().any(|t| t.is("where"));
        if let Some(at) = self.find(&table, "").filter(|_| !partial) {
            self.add_unique(at, name, columns);
        }
    }

    fn alter_table(&mut self, mut c: Cursor) {
        c.eat(&["if", "exists"]);
        c.eat(&["only"]);
        let Some(name) = c.name() else { return };
        c.eat(&["*"]);
        if c.eat(&["attach", "partition"]) {
            if let Some(child) = c.name() {
                self.partition_parents.insert(child.key(), name);
            }
            return;
        }
        if c.eat(&["detach", "partition"]) {
            if let Some(child) = c.name() {
                self.partition_parents.remove(&child.key());
            }
            return;
        }
        let Some(at) = self.find(&name, "") else { return };
        for part in split_commas(&c.toks[c.i..]) {
            let mut action = Cursor::new(part);
            if action.eat(&["add"]) {
                self.add(at, action);
            } else if action.eat(&["drop"]) {
                self.drop_part(at, action);
            } else if action.eat(&["rename"]) {
                self.rename_part(at, action);
            } else if action.eat(&["alter"]) {
                action.eat(&["column"]);
                self.alter_column(at, action);
            } else if action.eat(&["modify"]) {
                action.eat(&["column"]);
                if let Some(old) = action.peek().map(|t| t.unquoted()) {
                    self.column(at, action, Some(old));
                }
            } else if action.eat(&["change"]) {
                action.eat(&["column"]);
                if let Some(old) = action.ident() {
                    self.column(at, action, Some(old));
                }
            } else if action.eat(&["set", "schema"])
                && let Some(schema) = action.ident()
                && let Some(t) = self.table(at)
            {
                let moved = Name { schema, name: t.name.name.clone() };
                self.rename_table(at, moved);
            }
        }
    }

    fn add(&mut self, at: usize, mut c: Cursor) {
        if c.eat(&["column"]) {
            c.eat(&["if", "not", "exists"]);
            self.column(at, c, None);
        } else if let Some(many) = c.group() {
            for part in split_commas(many) {
                self.element(at, Cursor::new(part));
            }
        } else {
            self.element(at, c);
        }
    }

    fn drop_part(&mut self, at: usize, mut c: Cursor) {
        let Some(t) = self.table(at) else { return };
        if c.eat(&["primary", "key"]) {
            t.primary.clear();
        } else if c.eat(&["foreign", "key"]) || c.eat(&["constraint"]) || c.eat(&["index"]) || c.eat(&["key"]) {
            c.eat(&["if", "exists"]);
            if let Some(name) = c.ident() {
                t.drop_constraint(&name);
            }
        } else if !c.peek_is(0, "partition") {
            c.eat(&["column"]);
            c.eat(&["if", "exists"]);
            if let Some(column) = c.ident() {
                t.drop_column(&column);
            }
        }
    }

    fn rename_part(&mut self, at: usize, mut c: Cursor) {
        if c.eat(&["to"]) || c.eat(&["as"]) {
            if let Some(new) = c.name() {
                let schema = self.table(at).map(|t| t.name.schema.clone()).unwrap_or_default();
                let schema = if new.schema.is_empty() { schema } else { new.schema };
                self.rename_table(at, Name { schema, name: new.name });
            }
        } else if c.eat(&["constraint"]) || c.eat(&["index"]) || c.eat(&["key"]) {
            if let Some(old) = c.ident().filter(|_| c.eat(&["to"]))
                && let Some(new) = c.ident()
                && let Some(t) = self.table(at)
            {
                t.rename_constraint(&old, &new);
            }
        } else {
            c.eat(&["column"]);
            if let Some(old) = c.ident().filter(|_| c.eat(&["to"]))
                && let Some(new) = c.ident()
            {
                self.rename_column(at, &old, &new);
            }
        }
    }

    fn rename_column(&mut self, at: usize, old: &str, new: &str) {
        let Some(t) = self.table(at) else { return };
        let Some(i) = t.column(old) else { return };
        t.columns[i].name = new.to_string();
        let keys = t.unique.iter_mut().map(|u| &mut u.columns).chain(t.foreign.iter_mut().map(|f| &mut f.columns)).chain([&mut t.primary]);
        for column in keys.flatten().filter(|c| c.eq_ignore_ascii_case(old)) {
            *column = new.to_string();
        }
    }

    fn rename_table(&mut self, at: usize, new: Name) {
        let referring: Vec<(usize, usize)> = self
            .live()
            .flat_map(|(i, t)| t.foreign.iter().enumerate().filter(|(_, f)| self.find(&f.target, &t.name.scope()) == Some(at)).map(move |(k, _)| (i, k)))
            .collect();
        for (i, k) in referring {
            if let Some(t) = self.table(i) {
                t.foreign[k].target = new.clone();
            }
        }
        let Some(t) = self.tables[at].as_mut() else { return };
        let old = std::mem::replace(&mut t.name, new);
        let key = t.name.key();
        self.index.remove(&old.key());
        self.index.insert(key, at);
    }

    fn rename_tables(&mut self, c: Cursor) {
        for part in split_commas(c.toks.get(c.i..).unwrap_or_default()) {
            let mut c = Cursor::new(part);
            if let Some(old) = c.name().filter(|_| c.eat(&["to"]))
                && let Some(new) = c.name()
                && let Some(at) = self.find(&old, "")
            {
                self.rename_table(at, new);
            }
        }
    }

    fn alter_column(&mut self, at: usize, mut c: Cursor) {
        let Some(name) = c.ident() else { return };
        let Some(t) = self.table(at) else { return };
        let Some(i) = t.column(&name) else { return };
        if c.eat(&["set", "not", "null"]) {
            t.columns[i].not_null = true;
        } else if c.eat(&["drop", "not", "null"]) {
            t.columns[i].not_null = false;
        } else if c.eat(&["type"]) || c.eat(&["set", "data", "type"]) {
            let start = c.i;
            while !c.done() && !c.peek_is(0, "using") && !ends_type(&c) {
                c.skip_one();
            }
            t.columns[i].ty = type_text(&c.toks[start..c.i]);
            t.columns[i].values.clear();
        }
    }

    fn alter_type(&mut self, mut c: Cursor) {
        let Some(name) = c.name() else { return };
        let key = name.qualified().to_lowercase();
        if c.eat(&["add", "value"]) {
            c.eat(&["if", "not", "exists"]);
            let Some(value) = c.ident() else { return };
            let before = c.eat(&["before"]);
            let neighbour = if before || c.eat(&["after"]) { c.ident() } else { None };
            if let Some(values) = self.enums.get_mut(&key).filter(|v| !v.contains(&value)) {
                let at = neighbour.and_then(|n| values.iter().position(|v| *v == n)).map(|i| i + usize::from(!before));
                values.insert(at.unwrap_or(values.len()), value);
            }
        } else if c.eat(&["rename", "value"]) {
            if let Some(old) = c.ident().filter(|_| c.eat(&["to"]))
                && let Some(new) = c.ident()
                && let Some(value) = self.enums.get_mut(&key).and_then(|v| v.iter_mut().find(|v| **v == old))
            {
                *value = new;
            }
        } else if c.eat(&["rename", "to"])
            && let Some(new) = c.ident()
        {
            let new = Name { schema: name.schema, name: new }.qualified();
            if let Some(values) = self.enums.remove(&key) {
                self.enums.insert(new.to_lowercase(), values);
            }
            for column in self.tables.iter_mut().flatten().flat_map(|t| &mut t.columns) {
                let base = column.ty.trim_end_matches("[]");
                if base.eq_ignore_ascii_case(&key) {
                    column.ty = format!("{new}{}", &column.ty[base.len()..]);
                }
            }
        }
    }

    fn alter_index(&mut self, mut c: Cursor) {
        c.eat(&["if", "exists"]);
        if let Some(old) = c.name().filter(|_| c.eat(&["rename", "to"]))
            && let Some(new) = c.ident()
        {
            for t in self.tables.iter_mut().flatten() {
                t.rename_constraint(&old.name, &new);
            }
        }
    }

    fn drop_statement(&mut self, mut c: Cursor) {
        if c.eat(&["table"]) || c.eat(&["temporary", "table"]) {
            let (names, cascade) = dropped(&mut c);
            for name in names {
                if let Some(at) = self.find(&name, "") {
                    self.drop_table(at, cascade);
                }
            }
        } else if c.eat(&["type"]) {
            for name in dropped(&mut c).0 {
                self.enums.remove(&name.qualified().to_lowercase());
            }
        } else if c.eat(&["index"]) {
            c.eat(&["concurrently"]);
            let (names, _) = dropped(&mut c);
            let on = if c.eat(&["on"]) { c.name().and_then(|table| self.find(&table, "")) } else { None };
            for (at, t) in self.tables.iter_mut().enumerate() {
                if let Some(t) = t.as_mut().filter(|_| on.is_none_or(|on| on == at)) {
                    t.unique.retain(|u| !names.iter().any(|n| u.name.eq_ignore_ascii_case(&n.name)));
                }
            }
        } else if c.eat(&["schema"]) {
            let (names, cascade) = dropped(&mut c);
            if cascade {
                let inside: Vec<usize> = self.live().filter(|(_, t)| names.iter().any(|n| t.name.schema.eq_ignore_ascii_case(&n.name))).map(|(i, _)| i).collect();
                for at in inside {
                    self.drop_table(at, true);
                }
            }
        }
    }

    fn drop_table(&mut self, at: usize, cascade: bool) {
        if cascade {
            let referring: Vec<(usize, u32)> = self.live().flat_map(|(i, t)| t.foreign.iter().filter(|f| self.find(&f.target, &t.name.scope()) == Some(at)).map(move |f| (i, f.seq))).collect();
            for (i, seq) in referring {
                if let Some(t) = self.table(i) {
                    t.foreign.retain(|f| f.seq != seq);
                }
            }
        }
        if let Some(t) = self.tables[at].take() {
            self.index.remove(&t.name.key());
            self.partition_parents.remove(&t.name.key());
        }
    }

    fn column_comment(&mut self, mut c: Cursor) {
        let mut parts = vec![];
        while let Some(p) = c.ident() {
            parts.push(p);
            if !c.eat(&["."]) {
                break;
            }
        }
        let text = if c.eat(&["is"]) { c.peek().filter(|t| t.kind == Kind::Str).map(|t| t.unquoted()) } else { None };
        let (Some(column), Some(table), Some(text)) = (parts.pop(), parts.pop(), text) else { return };
        let name = Name { schema: parts.pop().unwrap_or_default(), name: table };
        if let Some(t) = self.find(&name, "").and_then(|at| self.table(at))
            && let Some(i) = t.column(&column)
        {
            t.columns[i].comment = text;
        }
    }
}

fn index_name(c: &mut Cursor) -> Option<String> {
    let _ = c.eat(&["key"]) || c.eat(&["index"]);
    if c.peek_is(0, "(") || c.peek_is(0, "using") { None } else { c.ident() }
}

fn dropped(c: &mut Cursor) -> (Vec<Name>, bool) {
    c.eat(&["if", "exists"]);
    let mut names = vec![];
    while let Some(name) = c.name() {
        names.push(name);
        if !c.eat(&[","]) {
            break;
        }
    }
    let cascade = c.toks.get(c.i..).unwrap_or_default().iter().any(|t| t.is("cascade"));
    (names, cascade)
}
